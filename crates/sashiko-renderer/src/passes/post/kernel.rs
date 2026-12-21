use super::*;
use sashiko_renderer_core::{
    ImageFormat,
    program::{
        BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
        ShaderImportError, ShaderStages,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pass {
    Blur,
    Defocus,
    Focus,
    ZPair,
    ZReduce,
    Trace,
    Reflect,
    Lens,
    Flare,
    Horizon,
    Occlude,
    Sharpen,
    Extract,
    Down,
    Up,
    Finish,
    Grade,
}
impl Pass {
    pub(super) fn layout(self) -> (&'static str, &'static [BindingType]) {
        use BindingType::SampledImage as Color;
        match self {
            Self::Blur => ("post_blur.comp", &[Color, Color, BindingType::SampledDepth]),
            Self::Defocus => ("post_defocus.comp", &[Color, BindingType::SampledDepth]),
            Self::Focus => (
                "post_focus.comp",
                &[Color, Color, BindingType::SampledDepth],
            ),
            Self::ZPair => ("post_zpair.comp", &[Color, BindingType::SampledDepth]),
            Self::ZReduce => ("post_zreduce.comp", &[Color]),
            Self::Trace => (
                "post_trace.comp",
                &[Color, Color, Color, Color, Color, BindingType::SampledDepth],
            ),
            Self::Reflect => (
                "post_reflect.comp",
                &[Color, Color, Color, Color, BindingType::SampledDepth],
            ),
            Self::Lens => ("post_lens.comp", &[Color]),
            Self::Flare => ("post_flare.comp", &[Color, BindingType::SampledDepth]),
            Self::Horizon => ("post_horizon.comp", &[Color, BindingType::SampledDepth]),
            Self::Occlude => (
                "post_occlude.comp",
                &[Color, Color, Color, Color, BindingType::SampledDepth],
            ),
            Self::Sharpen => ("post_sharpen.comp", &[Color]),
            Self::Extract => ("post_extract.comp", &[Color]),
            Self::Down => ("post_down.comp", &[Color]),
            Self::Up => ("post_up.comp", &[Color, Color]),
            Self::Finish => ("post_finish.comp", &[Color, Color]),
            Self::Grade => ("post_grade.comp", &[Color]),
        }
    }
    pub(super) fn import(
        self,
        format: ShaderFormat,
        bytes: &[u8],
    ) -> Result<ManagedProgram, ShaderImportError> {
        let (name, images) = self.layout();
        let shaders = crate::shader_assets::module(format, name, bytes, &[])?;
        let slot = |group, binding, kind, min_size| BindingLayout {
            group,
            binding,
            kind,
            stages: ShaderStages::COMPUTE,
            min_size,
        };
        let mut bindings = vec![slot(0, 0, BindingType::Uniform, SIZE)];
        for (i, &kind) in images.iter().enumerate() {
            bindings.push(slot(0, i as u32 + 1, kind, 0));
        }
        bindings.push(slot(
            1,
            0,
            BindingType::StorageImageWrite(ImageFormat::Rgba16Float),
            0,
        ));
        let sizes: Vec<_> = bindings.iter().map(|b| b.min_size).collect();
        // SAFETY: the digest selects the fixed ABI above. The 8x8 kernel bounds
        // every read by the selected input and writes only its own output pixel.
        // Occlude initializes its 6x6 tile once per cell. All 64 lanes reach
        // the barrier before bounds checks. The 4x4 cells and halo cover
        // every 3x3 neighborhood, including at partial group edges.
        unsafe {
            ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                entry: "main",
                workgroup_size: [8, 8, 1],
                bindings: &bindings,
                dispatch: DispatchContract {
                    workgroups: DispatchWorkgroups::Image2d {
                        group: 1,
                        binding: 0,
                    },
                    bytes: &sizes,
                },
                shaders,
            })
        }
    }
}
