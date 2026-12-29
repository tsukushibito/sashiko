//! Shade densely overlapping foliage after coverage, before post-processing.
//! The existing camera prepass keeps terrain and grass depth in one image.
//! The material pass stores the surviving leaf at each pixel. The lighting
//! draw writes the same HDR and reflection outputs as opaque forward PBR.
use super::*;
use crate::core::graph::{
    Attachment, IndexedIndirectArgs, RasterAttachments, RasterBindings, RasterConstants, StoreOp,
};
use crate::{
    material::{GraphMaterial, MaterialProjection, SPECIAL_ARGUMENT_BYTES},
    meadow::{PAGES, Resolved},
    passes::pbr::meadow,
    pbr::instances::TRANSFORM_BINDING,
    techniques::batch::{buffer_binding, image_binding_placeholder},
};

const PASS: &str = "meadow surfaces";
const PLANES: [&str; 4] = [
    "meadow position",
    "meadow receiver",
    "meadow albedo",
    "meadow detail",
];

pub(super) struct Deferred {
    surface: ManagedRasterProgram,
    crowns: ManagedRasterProgram,
    light: ManagedRasterProgram,
    draws: Vec<(IndexedIndirectArgs, RasterBindings)>,
}
pub(super) struct Lighting<'a> {
    program: &'a ManagedRasterProgram,
    bindings: [Binding; meadow::LIGHT_BINDINGS],
    crown_fill: Option<[f32; 3]>,
}
impl Lighting<'_> {
    pub(super) fn includes(&self, draw: &Draw, materials: &[GraphMaterial]) -> bool {
        include(self.crown_fill, draw, materials)
    }
}

// Only direct, unbaked instances are eligible. Needles require a different
// directional response. Per-pixel illuminants other than the common fill
// cannot be recovered from these four attachments.
pub(super) fn include(fill: Option<[f32; 3]>, draw: &Draw, materials: &[GraphMaterial]) -> bool {
    fill.is_some()
        && matches!(draw, Draw::Instanced { .. })
        && materials[draw.material()].crown_fill() == fill
}

pub(super) struct Crowns<'a> {
    pub batch: &'a mut Batch,
    pub programs: &'a ScenePrograms,
    pub transforms: Option<InstanceBuffer>,
    pub draws: &'a [Draw],
}

fn crown_sets(draws: usize, materials: usize, transforms: usize) -> usize {
    use crate::pbr::instances::InstanceTier;
    if transforms <= InstanceTier::Small.records() {
        return 0;
    }
    let pages = transforms.div_ceil(InstanceTier::Full.records());
    materials.saturating_mul(pages).min(draws)
}

fn planes([w, h]: [u32; 2]) -> [ImageDesc; 4] {
    let u = ImageDesc::rg32_uint(w, h);
    let f = ImageDesc::rgba16_float(w, h);
    [u, u, f, u]
}
impl Deferred {
    pub(super) fn prepare(
        prep: &mut Preparation,
        cfg: &PbrConfig,
        limits: SceneLimits,
    ) -> Result<Option<Self>, GraphError> {
        let assets = &cfg.shader_assets;
        if !assets.meadow
            || assets.surfaces != 3
            || !cfg.depth_prepass
            || cfg.samples != SampleCount::X1
        {
            return Ok(None);
        }
        let surface = meadow::surface(assets)?;
        let light = meadow::lighting(assets)?;
        let crowns = meadow::crowns(assets)?;
        prep.reserve_raster_pass(PASS, SampleCount::X1, |p| {
            p.attachment()?;
            for (label, desc) in PLANES.into_iter().zip(planes(cfg.extent)) {
                p.transient_attachment(label, desc)?;
            }
            p.indirect_batches(&surface, PAGES)?;
            p.draws(&light, 1)
        })?;
        // These draws replace forward commands (with a shorter binding
        // prefix). Reuse the graph and batch capacity, but reserve the
        // descriptor sets of their own layout in each in-flight arena.
        let sets = crown_sets(
            limits.max_draws,
            limits.max_materials,
            limits.max_transforms,
        );
        if sets != 0 {
            // An unrelated forward draw can share the same material
            // and transform page, so the two binding caches can overlap.
            prep.add_requirements(
                crate::core::capacity::GraphRequirements {
                    bindings: checked(sets.checked_mul(crowns.bindings().len()))?,
                    ..Default::default()
                },
                crate::core::capacity::WorkingSet {
                    raster: &[crate::core::program::RasterPipelineRequest {
                        program: crowns.clone(),
                        sample_count: SampleCount::X1,
                        binding_sets: Some(sets),
                    }],
                    ..Default::default()
                },
            )?;
        }
        Ok(Some(Self {
            surface,
            crowns,
            light,
            draws: Vec::with_capacity(PAGES),
        }))
    }

    pub(super) fn surfaces(
        &mut self,
        g: &mut Graph,
        depth: ImageHandle,
        camera: BufferHandle,
        materials: &[GraphMaterial],
        layer: Resolved<'_>,
        trees: Crowns<'_>,
    ) -> Result<Surfaces, GraphError> {
        let view = g.image_view(depth, 0, 0)?;
        let desc = g.image_desc(depth)?;
        let mut colors = [Attachment {
            view,
            load: LoadOp::Clear([0.; 4]),
            store: StoreOp::Store,
        }; PLANES.len()];
        let mut bindings = [image_binding_placeholder(); 6];
        bindings[0] = buffer_binding(0, camera, 0, VIEW_BYTES as u64);
        for (index, (label, image)) in PLANES
            .into_iter()
            .zip(planes([desc.width, desc.height]))
            .enumerate()
        {
            let handle = g.image(label, image)?;
            let target = g.image_view(handle, 0, 0)?;
            colors[index].view = target;
            if index == 2
                && let Some(out) = layer.draw.surface
            {
                out.set(handle)
                    .map_err(|_| GraphError::invalid_input("duplicate meadow surface"))?;
            }
            bindings[2 + index] = image_binding(1, index as u32, target);
        }
        // Only the common fill colour is used from this material.
        bindings[1] = materials[layer.materials[0]].uniform().binding(g)?;
        self.draws.clear();
        let mut slots = [image_binding_placeholder(); 11];
        slots[0] = bindings[0];
        let table = layer.table();
        for (page, id, args) in layer.commands() {
            materials[id].write_bindings(
                g,
                MaterialProjection::Surface,
                SPECIAL_ARGUMENT_BYTES as u64,
                &mut slots[1..10],
            )?;
            slots[10] = buffer_binding(
                TRANSFORM_BINDING,
                table.handle,
                table.page_offset(page),
                table.page_bytes,
            );
            self.draws
                .push((args, g.raster_bindings(&self.surface, &slots)?));
        }
        // The camera depth batch is already in the graph. Borrow the
        // opaque batch scratch until the forward pass starts recording.
        let mut crown_fill = None;
        if let Some(table) = trees.transforms
            && table.page_bytes == crate::pbr::instances::InstanceTier::Full.bytes() as u64
            && !trees.draws.is_empty()
        {
            crown_fill = materials[layer.materials[0]].meadow_fill();
            trees.batch.reset_bindings(materials.len());
            trees.batch.record(
                g,
                &self.crowns,
                Bindings::Scene {
                    camera,
                    programs: trees.programs,
                    lighting: &[],
                    fog: None,
                    shadow_view: None,
                    half: None,
                    stage: ShadowStage::Off,
                    local_lights: false,
                    packed_light_slot: None,
                },
                materials,
                trees
                    .draws
                    .iter()
                    .filter(|d| include(crown_fill, d, materials))
                    .copied(),
                Some((&self.crowns, table)),
            )?;
        }
        g.raster(
            PASS,
            RasterAttachments {
                colors: &colors,
                color_resolves: &[],
                depth: Some(Attachment {
                    view,
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                }),
            },
            |pass| {
                if crown_fill.is_some() && !trees.batch.is_empty() {
                    trees.batch.draw(pass, &self.crowns, Some(&self.crowns))?;
                }
                for &(args, set) in &self.draws {
                    pass.draw_indirect(&self.surface, args, Some(set), RasterConstants::default())?;
                }
                Ok(())
            },
        )?;
        Ok(Surfaces {
            bindings,
            crown_fill,
        })
    }
    pub(super) fn lighting(
        &self,
        surfaces: Surfaces,
        camera: BufferHandle,
        light: &[Binding; 11],
    ) -> Lighting<'_> {
        let Surfaces {
            bindings: base,
            crown_fill,
        } = surfaces;
        let mut bindings = [base[0]; meadow::LIGHT_BINDINGS];
        bindings[..6].copy_from_slice(&base);
        bindings[0] = buffer_binding(0, camera, 0, VIEW_BYTES as u64);
        bindings[6..].copy_from_slice(light);
        Lighting {
            program: &self.light,
            crown_fill,
            bindings,
        }
    }
}
#[derive(Clone, Copy)]
pub(super) struct Surfaces {
    bindings: [Binding; 6],
    crown_fill: Option<[f32; 3]>,
}
impl Lighting<'_> {
    pub(super) fn draw(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        pass.draw_fullscreen(self.program, &self.bindings, RasterConstants::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        ImageFormat,
        program::{BindingType, CompareOp, DepthState, ShaderFormat},
    };
    use crate::passes::pbr::PbrShaderAssets;

    #[test]
    fn full_pages_need_one_set_per_material_and_used_page() {
        assert_eq!(crown_sets(240, 9, 64), 0);
        assert_eq!(crown_sets(240, 9, 1024), 9);
        assert_eq!(crown_sets(240, 9, 1025), 18);
        assert_eq!(crown_sets(7, 9, 4096), 7);
    }

    #[test]
    #[ignore = "requires cargo xtask shaders cook"]
    fn cooked_shader_meadow_checks_native_modules_and_enabled_lighting_inputs() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("standard-shaders");
        let depth = |compare| DepthState::Required {
            compare,
            write: false,
            require_load: true,
        };
        for (format, enabled) in [
            (ShaderFormat::SpirV, cfg!(feature = "vulkan")),
            (ShaderFormat::Dxil, cfg!(all(windows, feature = "d3d12"))),
        ] {
            let assets = PbrShaderAssets::from_directory(format, &root);
            let write = meadow::surface(&assets).unwrap();
            let crowns = meadow::crowns(&assets).unwrap();
            assert_eq!(
                crowns.vertex_attributes(),
                crate::pbr::PbrVertex::ATTRIBUTES
            );
            assert_eq!(crowns.parameter_size(), 4);
            assert_eq!(crowns.bindings(), write.bindings());
            assert_eq!(crowns.color_outputs(), write.color_outputs());
            assert_eq!(crowns.depth(), write.depth());
            let images = planes([127, 63]);
            assert_eq!(write.vertex_stride(), crate::pbr::PbrVertex::STRIDE);
            assert_eq!(
                write.vertex_attributes(),
                &crate::pbr::PbrVertex::ATTRIBUTES[..1]
            );
            assert_eq!(write.parameter_size(), 0);
            assert_eq!(write.color_outputs(), images.map(|image| image.format));
            assert_eq!(
                write.depth(),
                DepthState::Required {
                    compare: CompareOp::LessEqual,
                    write: true,
                    require_load: true,
                }
            );
            // Core only embeds the fullscreen vertex for enabled backends.
            // Still check the cooked lighting fragment for both formats.
            if !enabled {
                let name = "meadow_light.frag";
                let (_, bytes) = assets.lighting_stage(name).unwrap();
                crate::shader_assets::verify(format, name, &bytes).unwrap();
                continue;
            }
            let read = meadow::lighting(&assets).unwrap();
            for (index, image) in images.into_iter().enumerate() {
                let slot = read.bindings()[index + 2];
                assert_eq!((slot.group, slot.binding), (1, index as u32));
                let expected = match image.format {
                    ImageFormat::Rg32Uint => BindingType::SampledUint,
                    ImageFormat::Rgba16Float => BindingType::SampledImage,
                    _ => panic!("unexpected meadow surface format"),
                };
                assert_eq!(slot.kind, expected);
            }
            assert_eq!(read.color_outputs(), &[ImageFormat::Rgba16Float; 4]);
            assert_eq!(read.depth(), depth(CompareOp::Always));
        }
    }
}
