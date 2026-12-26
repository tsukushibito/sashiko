//! Trusted fragment programs for the standard tone mapping and SDR presets.

use crate::core::ImageFormat;
use crate::core::program::{
    BindingLayout, BindingType, ManagedRasterProgram, RasterParameterLayout,
    RasterProgramDescriptor, SampledImageSamplerPair, ShaderStages, fullscreen_triangle_shaders,
};
use crate::shader_binaries::sampled;

use super::TONE_LAYOUT;
/// Reviewed sky and physical film composite for an application's target backend.
#[derive(Clone, Debug)]
pub struct FilmProgram(pub(crate) ManagedRasterProgram);

impl FilmProgram {
    pub const MODULE: &'static str = "film_composite.frag";

    pub fn import(
        format: crate::shader_assets::ShaderFormat,
        bytes: &[u8],
    ) -> Result<Self, crate::core::program::ShaderImportError> {
        let stages = crate::shader_assets::module(format, Self::MODULE, bytes, &[])?;
        let shaders = fullscreen_triangle_shaders(
            stages,
            Some(crate::core::program::D3D12InlineConstantBinding {
                register: 7,
                space: 0,
            }),
        );
        // SAFETY: the reviewed fragment digest fixes the sampled images, sky sampler
        // and six inline vectors. Core supplies the matching fullscreen vertex stage.
        Ok(Self(unsafe {
            ManagedRasterProgram::from_trusted_template(&FILM_COMPOSITE, shaders)?
        }))
    }
}

static FILM_COMPOSITE: RasterProgramDescriptor = RasterProgramDescriptor {
    parameters: RasterParameterLayout {
        size: 96,
        stages: ShaderStages::FRAGMENT,
    },
    bindings: &[
        sampled(0),
        sampled(1),
        BindingLayout {
            group: 0,
            binding: 2,
            kind: BindingType::Sampler,
            min_size: 0,
            stages: ShaderStages::FRAGMENT,
        },
    ],
    binding_bytes: &[0, 0, 0],
    sampling_pairs: &[SampledImageSamplerPair {
        image_group: 0,
        image_binding: 1,
        sampler_group: 0,
        sampler_binding: 2,
    }],
    ..TONE_LAYOUT
};
use crate::core::program::{
    ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups, ManagedProgram,
    ShaderImportError,
};

/// The camera supports switching between automatic and fixed exposure at runtime.
#[derive(Clone, Debug)]
pub struct DisplayPrograms {
    pub(super) meter: ManagedProgram,
    pub(super) adapt: ManagedRasterProgram,
    pub(super) curve: ManagedRasterProgram,
    pub(super) tone_curve: super::ToneCurve,
}

impl DisplayPrograms {
    pub const fn modules(curve: super::ToneCurve) -> [&'static str; 3] {
        [
            "exposure_meter.comp",
            "exposure_adapt.frag",
            match curve {
                super::ToneCurve::Neutral => "display_curve.frag",
                super::ToneCurve::AgX => "display_agx.frag",
            },
        ]
    }

    pub fn import<E: From<ShaderImportError>>(
        tone_curve: super::ToneCurve,
        format: crate::shader_assets::ShaderFormat,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        let [meter, adapt, curve] = Self::modules(tone_curve);
        let bytes = read(meter)?;
        let shaders = crate::shader_assets::module(format, meter, &bytes, &[])?;
        // SAFETY: the digest pins the 64-lane histogram to its reviewed dispatch and storage ABI.
        let meter = unsafe {
            ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                shaders,
                ..METER
            })
        }?;
        // These fragments use texture loads. Only sampler bindings may be marked nonfiltering.
        let mut raster = |module, layout| -> Result<_, E> {
            let bytes = read(module)?;
            let stages = crate::shader_assets::module(format, module, &bytes, &[])?;
            let shaders = fullscreen_triangle_shaders(
                stages,
                Some(crate::core::program::D3D12InlineConstantBinding {
                    register: 7,
                    space: 0,
                }),
            );
            // SAFETY: the selected fragment digest fixes its sampled inputs and inline constants.
            Ok(unsafe { ManagedRasterProgram::from_trusted_template(layout, shaders)? })
        };
        let adapt = raster(adapt, &ADAPT)?;
        let curve = match tone_curve {
            super::ToneCurve::Neutral => raster(curve, &DISPLAY)?,
            super::ToneCurve::AgX => raster(curve, &AGX)?,
        };
        Ok(Self {
            meter,
            adapt,
            curve,
            tone_curve,
        })
    }
}

const ADAPT: RasterProgramDescriptor = RasterProgramDescriptor {
    parameters: RasterParameterLayout {
        size: 32,
        stages: ShaderStages::FRAGMENT,
    },
    bindings: &[sampled(0), sampled(1)],
    binding_bytes: &[0; 2],
    sampling_pairs: &[],
    ..TONE_LAYOUT
};
const DISPLAY: RasterProgramDescriptor = RasterProgramDescriptor {
    parameters: RasterParameterLayout {
        size: 8,
        stages: ShaderStages::FRAGMENT,
    },
    ..ADAPT
};
const AGX: RasterProgramDescriptor = RasterProgramDescriptor {
    bindings: &[sampled(0), sampled(1), sampled(2)],
    binding_bytes: &[0; 3],
    ..DISPLAY
};
const METER: ComputeProgramDescriptor = ComputeProgramDescriptor {
    entry: "main",
    workgroup_size: [64, 1, 1],
    bindings: &[
        BindingLayout {
            stages: ShaderStages::COMPUTE,
            ..sampled(0)
        },
        BindingLayout {
            group: 1,
            binding: 0,
            stages: ShaderStages::COMPUTE,
            kind: BindingType::StorageImageWrite(ImageFormat::Rgba16Float),
            min_size: 0,
        },
    ],
    dispatch: DispatchContract {
        workgroups: DispatchWorkgroups::Image2d {
            group: 1,
            binding: 0,
        },
        bytes: &[0, 0],
    },
    shaders: crate::core::program::ShaderBinaries::metadata_only(),
};
