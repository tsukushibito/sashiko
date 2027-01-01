//! Import reviewed standard shader modules from application-owned assets.

use crate::core::program::{
    D3D12RasterShaders, RasterShaderStages, ShaderBinaries, ShaderImportError,
};
type RasterBinaries<'a> =
    ShaderBinaries<RasterShaderStages<&'a [u8]>, D3D12RasterShaders<&'a [u8]>>;
use sha2::{Digest, Sha256};

pub use crate::core::program::ShaderFormat;

#[cfg(test)]
pub(crate) fn reflection(file: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/reflection")
        .join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}. Run cargo xtask shaders cook first",
            path.display()
        )
    })
}

mod cache;
pub(crate) use cache::RasterStageCache;

// Offline profiles can package VFX stages without linking the VFX runtime.
#[cfg(any(feature = "shader-inventory", feature = "vfx"))]
pub const VFX_MODULES: [&str; 5] = [
    "vfx_reset.comp",
    "vfx_sim.comp",
    "vfx.vert",
    "vfx.frag",
    "vfx_overlay.frag",
];

#[cfg(any(feature = "shader-inventory", feature = "vfx"))]
pub const FROXEL_VFX_MODULES: [&str; 2] = ["froxel_vfx.frag", "froxel_vfx_additive.frag"];

pub fn reviewed_digest(format: ShaderFormat, name: &str) -> Option<[u8; 32]> {
    include!(concat!(env!("OUT_DIR"), "/shader_digests.rs"))
}

/// Check a cooked module for this name and backend and return its SHA-256 digest.
pub fn verify(
    format: ShaderFormat,
    name: &str,
    bytes: &[u8],
) -> Result<[u8; 32], ShaderImportError> {
    reviewed_digest(format, name)
        .filter(|digest| Sha256::digest(bytes)[..] == digest[..])
        .ok_or(ShaderImportError::InvalidDescriptor(
            "unrecognized standard shader bytes",
        ))
}

pub(crate) fn raster<'a>(
    format: ShaderFormat,
    names: (&str, &str),
    vertex: &'a [u8],
    fragment: &'a [u8],
    inline_constants: Option<crate::core::program::D3D12InlineConstantBinding>,
    samplers: &'static [(u32, u32)],
) -> Result<RasterBinaries<'a>, ShaderImportError> {
    verify(format, names.0, vertex)?;
    verify(format, names.1, fragment)?;
    raster_binaries(format, vertex, fragment, inline_constants, samplers)
}

// Only the direct import and the private, verified stage cache can assemble these bytes.
pub(crate) fn raster_binaries<'a>(
    format: ShaderFormat,
    vertex: &'a [u8],
    fragment: &'a [u8],
    inline_constants: Option<crate::core::program::D3D12InlineConstantBinding>,
    samplers: &'static [(u32, u32)],
) -> Result<RasterBinaries<'a>, ShaderImportError> {
    let stages = RasterShaderStages {
        vertex,
        fragment: Some(fragment),
    };
    #[cfg(not(feature = "webgpu"))]
    let _ = samplers;
    match format {
        ShaderFormat::SpirV => Ok(ShaderBinaries::vulkan(stages)),
        ShaderFormat::Dxil => Ok(ShaderBinaries::d3d12(D3D12RasterShaders {
            stages,
            inline_constants,
        })),
        #[cfg(feature = "webgpu")]
        ShaderFormat::Wgsl => Ok(ShaderBinaries::webgpu(stages, samplers)),
        #[cfg(not(feature = "webgpu"))]
        ShaderFormat::Wgsl => Err(ShaderImportError::MissingBinaries),
    }
}

/// Import a single reviewed compute or fragment module for the selected backend.
pub fn module<'a>(
    format: ShaderFormat,
    name: &str,
    bytes: &'a [u8],
    samplers: &'static [(u32, u32)],
) -> Result<ShaderBinaries<&'a [u8]>, ShaderImportError> {
    verify(format, name, bytes)?;
    #[cfg(not(feature = "webgpu"))]
    let _ = samplers;
    match format {
        ShaderFormat::SpirV => Ok(ShaderBinaries::vulkan(bytes)),
        ShaderFormat::Dxil => Ok(ShaderBinaries::d3d12(bytes)),
        #[cfg(feature = "webgpu")]
        ShaderFormat::Wgsl => Ok(ShaderBinaries::webgpu(bytes, samplers)),
        #[cfg(not(feature = "webgpu"))]
        ShaderFormat::Wgsl => Err(ShaderImportError::MissingBinaries),
    }
}

/// Resolve a standard module to its relative asset path in a backend manifest.
pub fn asset_path<'a>(
    manifest: &'a std::collections::BTreeMap<String, String>,
    format: ShaderFormat,
    name: &str,
) -> Result<&'a str, String> {
    let relative = manifest
        .get(name)
        .ok_or_else(|| format!("missing {} shader {name}", format.asset_directory()))?;
    if relative != &module_path(format, name)? {
        return Err(format!("invalid asset path for shader {name}"));
    }
    Ok(relative)
}

/// Canonical restricted path of a stage, including specialized graph stages.
/// Approval of code and its exact layout is checked independently.
pub fn module_path(format: ShaderFormat, name: &str) -> Result<String, String> {
    let valid_name = name.split('/').all(|part| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    });
    if !valid_name {
        return Err(format!("invalid asset path for shader {name}"));
    }
    Ok(format!("{name}.{}", format.extension()))
}

#[test]
fn shared_shader_reviews_match_the_cook_inventory() {
    for name in [
        "canvas.frag",
        "canvas_fill.frag",
        "output/sdr.frag",
        "output/sdr_fxaa.frag",
        "output/sdr_fxaa_linear.frag",
        "output/sdr_linear.frag",
        "output/tone_neutral.frag",
        "skin.comp",
        "skin_uv1.comp",
        "ui.frag",
    ] {
        for format in [ShaderFormat::SpirV, ShaderFormat::Dxil, ShaderFormat::Wgsl] {
            assert_eq!(
                sashiko_renderer::shader_assets::reviewed_digest(format, name),
                reviewed_digest(format, name),
                "{name} {format:?}"
            );
        }
    }
}
