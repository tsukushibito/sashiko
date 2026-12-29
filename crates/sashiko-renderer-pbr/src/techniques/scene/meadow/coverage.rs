//! Masked strip draws that supplement dedicated receiver maps or forward
//! lighting. Both use the same indirect pages and camera-space coverage.
use super::*;
use crate::meadow::{MOTION_PAGES, bends};
use crate::pbr::instances::InstanceTier;

const RECEIVERS: &str = "meadow receiver depth";
const MOTION: &str = "meadow motion";

type Commands = Vec<(IndexedIndirectArgs, RasterBindings)>;

pub(in crate::techniques::scene) struct Coverage {
    receivers: Option<ManagedRasterProgram>,
    motion: Option<ManagedRasterProgram>,
    draws: Commands,
}

fn receiver_program(config: &PbrConfig) -> Result<ManagedRasterProgram, GraphError> {
    config
        .shader_assets
        .resolve(crate::passes::pbr::model_depth_program(InstanceTier::Full))
}

impl Coverage {
    pub(in crate::techniques::scene) fn reserve_receivers(
        prep: &mut Preparation,
        config: &PbrConfig,
    ) -> Result<(), GraphError> {
        let program = receiver_program(config)?;
        prep.reserve_raster_pass(RECEIVERS, SampleCount::X1, |p| {
            p.attachment()?;
            p.indirect_batches(&program, PAGES)
        })
    }

    pub(in crate::techniques::scene) fn prepare(
        prep: &mut Preparation,
        config: &PbrConfig,
    ) -> Result<Self, GraphError> {
        let assets = &config.shader_assets;
        let receivers = assets
            .dedicated_meadow_receivers
            .then(|| receiver_program(config))
            .transpose()?;
        let motion = if assets.meadow_motion && config.samples == SampleCount::X1 {
            let program = meadow::motion(assets)?;
            let [w, h] = config.extent;
            prep.reserve_raster_pass(MOTION, SampleCount::X1, |p| {
                p.attachment()?;
                p.transient_attachment(MOTION, ImageDesc::rgba16_float(w, h))?;
                p.indirect_batches(&program, MOTION_PAGES)
            })?;
            Some(program)
        } else {
            None
        };
        let capacity = if receivers.is_some() {
            PAGES
        } else if motion.is_some() {
            MOTION_PAGES
        } else {
            0
        };
        Ok(Self {
            receivers,
            motion,
            draws: Vec::with_capacity(capacity),
        })
    }

    pub(in crate::techniques::scene) fn receivers(
        &mut self,
        graph: &mut Graph,
        depth: ImageView,
        camera: BufferHandle,
        materials: &[GraphMaterial],
        layer: Resolved<'_>,
    ) -> Result<(), GraphError> {
        let program = self
            .receivers
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("meadow receiver depth not prepared"))?;
        record(
            &mut self.draws,
            graph,
            program,
            camera,
            materials,
            layer,
            |_| true,
        )?;
        let constants = RasterConstants::new(&[u32::MAX])?;
        crate::passes::pbr::add_depth_pass(graph, RECEIVERS, depth, LoadOp::Load, |pass| {
            draw(pass, program, &self.draws, constants)
        })
    }

    pub(in crate::techniques::scene) fn motion(
        &mut self,
        graph: &mut Graph,
        depth: ImageHandle,
        camera: BufferHandle,
        materials: &[GraphMaterial],
        layer: Resolved<'_>,
    ) -> Result<Option<ImageHandle>, GraphError> {
        let Some(program) = &self.motion else {
            return Ok(None);
        };
        record(
            &mut self.draws,
            graph,
            program,
            camera,
            materials,
            layer,
            bends,
        )?;
        if self.draws.is_empty() {
            return Ok(None);
        }
        let desc = graph.image_desc(depth)?;
        let target = graph.image(MOTION, ImageDesc::rgba16_float(desc.width, desc.height))?;
        graph.raster(
            MOTION,
            RasterAttachments {
                colors: &[Attachment {
                    view: graph.image_view(target, 0, 0)?,
                    load: LoadOp::Clear([0.; 4]),
                    store: StoreOp::Store,
                }],
                color_resolves: &[],
                depth: Some(Attachment {
                    view: graph.image_view(depth, 0, 0)?,
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                }),
            },
            |pass| draw(pass, program, &self.draws, RasterConstants::default()),
        )?;
        Ok(Some(target))
    }
}

fn record(
    draws: &mut Commands,
    graph: &mut Graph,
    program: &ManagedRasterProgram,
    camera: BufferHandle,
    materials: &[GraphMaterial],
    layer: Resolved<'_>,
    include: impl Fn(usize) -> bool,
) -> Result<(), GraphError> {
    draws.clear();
    let table = layer.table();
    let stage = Bindings::CameraDepth { camera };
    for (page, slot, args) in layer.commands() {
        if include(page as usize) {
            let bindings = stage.bind(graph, program, materials[slot], Some((table, page)))?;
            draws.push((args, bindings));
        }
    }
    Ok(())
}

fn draw(
    pass: &mut RasterPass<'_, '_>,
    program: &ManagedRasterProgram,
    draws: &[(IndexedIndirectArgs, RasterBindings)],
    constants: RasterConstants,
) -> Result<(), GraphError> {
    for &(args, bindings) in draws {
        pass.draw_indirect(program, args, Some(bindings), constants)?;
    }
    Ok(())
}
