//! Shade densely overlapping grass after coverage, before post-processing.
//! The existing camera prepass keeps terrain and grass depth in one image.
//! The material pass stores the surviving leaf at each pixel. The lighting
//! draw writes the same HDR and reflection outputs as opaque forward PBR.
use super::*;
use crate::{
    material::{GraphMaterial, MaterialProjection, SPECIAL_ARGUMENT_BYTES},
    meadow::{PAGES, Resolved},
    passes::pbr::meadow,
    pbr::instances::TRANSFORM_BINDING,
    techniques::batch::{buffer_binding, image_binding_placeholder},
};
use sashiko_renderer_core::graph::{
    Attachment, IndexedIndirectArgs, RasterAttachments, RasterBindings, RasterConstants, StoreOp,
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
    light: ManagedRasterProgram,
    draws: Vec<(IndexedIndirectArgs, RasterBindings)>,
}
pub(super) struct Lighting<'a> {
    program: &'a ManagedRasterProgram,
    bindings: [Binding; meadow::LIGHT_BINDINGS],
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
        prep.reserve_raster_pass(PASS, SampleCount::X1, |p| {
            p.attachment()?;
            for (label, desc) in PLANES.into_iter().zip(planes(cfg.extent)) {
                p.transient_attachment(label, desc)?;
            }
            p.indirect_batches(&surface, PAGES)?;
            p.draws(&light, 1)
        })?;
        Ok(Some(Self {
            surface,
            light,
            draws: Vec::with_capacity(PAGES),
        }))
    }

    pub(super) fn record<'a>(
        &'a mut self,
        g: &mut Graph,
        depth: ImageHandle,
        camera: BufferHandle,
        light: &[Binding; 11],
        materials: &[GraphMaterial],
        layer: Resolved<'_>,
    ) -> Result<Lighting<'a>, GraphError> {
        let view = g.image_view(depth, 0, 0)?;
        let desc = g.image_desc(depth)?;
        let mut colors = [Attachment {
            view,
            load: LoadOp::Clear([0.; 4]),
            store: StoreOp::Store,
        }; PLANES.len()];
        let mut bindings = [image_binding_placeholder(); meadow::LIGHT_BINDINGS];
        bindings[0] = buffer_binding(0, camera, 0, VIEW_BYTES as u64);
        for (index, (label, image)) in PLANES
            .into_iter()
            .zip(planes([desc.width, desc.height]))
            .enumerate()
        {
            let handle = g.image(label, image)?;
            let target = g.image_view(handle, 0, 0)?;
            colors[index].view = target;
            bindings[2 + index] = image_binding(1, index as u32, target);
        }
        // Only the common fill colour is used from this material.
        bindings[1] = materials[layer.materials[0]].uniform().binding(g)?;
        bindings[6..].copy_from_slice(light);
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
                for &(args, set) in &self.draws {
                    pass.draw_indirect(&self.surface, args, Some(set), RasterConstants::default())?;
                }
                Ok(())
            },
        )?;
        Ok(Lighting {
            program: &self.light,
            bindings,
        })
    }
}
impl Lighting<'_> {
    pub(super) fn draw(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        pass.draw_fullscreen(self.program, &self.bindings, RasterConstants::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passes::pbr::PbrShaderAssets;
    use sashiko_renderer_core::{
        ImageFormat,
        program::{BindingType, CompareOp, DepthState, ShaderFormat},
    };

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
            let images = planes([127, 63]);
            assert_eq!(write.vertex_stride(), crate::pbr::PbrVertex::STRIDE);
            assert_eq!(
                write.vertex_attributes(),
                &crate::pbr::PbrVertex::ATTRIBUTES[..1]
            );
            assert_eq!(write.parameter_size(), 0);
            assert_eq!(write.color_outputs(), images.map(|image| image.format));
            assert_eq!(write.depth(), depth(CompareOp::LessEqual));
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
