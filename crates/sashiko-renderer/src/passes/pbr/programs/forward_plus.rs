//! Forward+ raster programs with per-tile local light masks.

mod culling;

use super::raster_assets;
use sashiko_renderer_core::graph::{Binding, ImageView};
use sashiko_renderer_core::program::{
    BindingLayout, BindingType, ManagedRasterProgram, RasterProgramDescriptor, ShaderStages,
};

use super::{BLEND, OPAQUE};
use culling::{LIGHTS, TILES, buffer_slot, tile_binding};

#[allow(
    unused_imports,
    reason = "the raw Bistro tests assert the public tile limit"
)]
pub use culling::MAX_TILES;
pub use culling::TileCulling;
pub(crate) use culling::{CULL_PASS, light_binding};
pub use culling::{LocalLight, LocalLightLayout, TILE_SIZE, active_tile_count, append_culling};

#[allow(
    dead_code,
    reason = "the Rust Bistro builds these bindings from the shared shader ABI"
)]
pub fn raster_bindings(
    lights: ImageView,
    tiles: ImageView,
    shadow_atlas: Option<ImageView>,
) -> [Binding; 3] {
    [
        light_binding(lights),
        tile_binding(tiles),
        atlas_binding(shadow_atlas.unwrap_or(lights)),
    ]
}

pub(crate) fn atlas_binding(view: ImageView) -> Binding {
    Binding {
        group: 3,
        binding: 5,
        resource: sashiko_renderer_core::graph::BindingResource::ImageView(view),
    }
}

const fn pbr_bindings<const N: usize>() -> [BindingLayout; N] {
    let mut bindings =
        [buffer_slot(LIGHTS, BindingType::SampledImage, ShaderStages::FRAGMENT, 0); N];
    let mut index = 0;
    while index < OPAQUE.bindings.len() {
        bindings[index] = OPAQUE.bindings[index];
        index += 1;
    }
    if N == OPAQUE.bindings.len() + 3 {
        bindings[N - 2] = buffer_slot(TILES, BindingType::SampledImage, ShaderStages::FRAGMENT, 0);
    }
    bindings[N - 1] = super::image(3, 5);
    bindings
}

const fn pbr_bytes<const N: usize>() -> [u64; N] {
    let mut bytes = [0; N];
    let mut index = 0;
    while index < OPAQUE.binding_bytes.len() {
        bytes[index] = OPAQUE.binding_bytes[index];
        index += 1;
    }
    bytes
}

const TILED_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    bindings: &pbr_bindings::<24>(),
    binding_bytes: &pbr_bytes::<24>(),
    ..super::OPAQUE_LAYOUT
};
pub(in crate::passes::pbr) static TILED_OPAQUE: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: raster_assets!(
        raster: ("pbr.vert", "pbr_forward_plus.frag"),
        inline_constants: None,
        nonfiltering: &[],
    ),
    ..TILED_LAYOUT
};
static TILED_BLEND: RasterProgramDescriptor = RasterProgramDescriptor {
    blend: BLEND.blend,
    depth: BLEND.depth,
    ..TILED_OPAQUE
};

pub(super) const fn layout(blend: bool) -> &'static RasterProgramDescriptor<'static> {
    if blend { &TILED_BLEND } else { &TILED_OPAQUE }
}

pub const fn raster_program(blend: bool) -> ManagedRasterProgram {
    let descriptor = layout(blend);
    // SAFETY: These PBR fragment variants only add read-only images. The
    // shaders clamp decoded headers, light indices, mask words and tile
    // coordinates to the sampled views before loading.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(descriptor) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires cargo xtask shaders cook"]
    fn cooked_shader_raster_reflection_agrees_on_light_data_and_tile_mask_slots() {
        let spirv =
            &crate::shader_assets::reflection("pbr_forward_plus.frag.spirv-reflection.json");
        let dxil = &crate::shader_assets::reflection("pbr_forward_plus.frag.reflection.txt");
        let module: serde_json::Value = serde_json::from_str(spirv).unwrap();
        let images = module["separate_images"].as_array().unwrap();
        let program = raster_program(false);
        let slots = &program.bindings()[OPAQUE.bindings.len()..];
        let light = images
            .iter()
            .find(|image| image["name"] == "local_lights")
            .unwrap();
        assert_eq!(light["binding"], slots[0].binding);
        assert_eq!(light["set"], slots[0].group);
        assert_eq!(light["type"], "texture2D");
        assert!(dxil.split_whitespace().any(|word| word == "t2"));
        let mask = module["separate_images"]
            .as_array()
            .unwrap()
            .iter()
            .find(|image| image["name"] == "tile_masks");
        let mask = mask.unwrap();
        assert_eq!(mask["binding"], slots[1].binding);
        assert_eq!(mask["set"], slots[1].group);
        assert_eq!(mask["type"], "texture2D");
        assert_eq!(slots[1].kind, BindingType::SampledImage);
        assert!(dxil.split_whitespace().any(|word| word == "t3"));
    }
}
