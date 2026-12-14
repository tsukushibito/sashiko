//! Audited shader descriptors for the Bloom compute passes.

use sashiko_renderer_core::ImageFormat;
use sashiko_renderer_core::program::{
    BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
    ManagedProgram, ShaderStages,
};

const GROUP_SIZE: u32 = 8;
const WRITE_HDR: BindingType = BindingType::StorageImageWrite(ImageFormat::Rgba16Float);

const fn slot(group: u32, binding: u32, kind: BindingType) -> BindingLayout {
    BindingLayout {
        group,
        binding,
        kind,
        stages: ShaderStages::COMPUTE,
        min_size: 0,
    }
}

const FILTER_BINDINGS: &[BindingLayout] =
    &[slot(0, 0, BindingType::SampledImage), slot(1, 0, WRITE_HDR)];
const COMBINE_BINDINGS: &[BindingLayout] = &[
    slot(0, 0, BindingType::SampledImage),
    slot(0, 1, BindingType::SampledImage),
    slot(1, 0, WRITE_HDR),
];

#[derive(Clone, Copy)]
pub(in crate::passes) enum Kernel {
    Extract,
    Downsample,
    Tent,
    Box,
    Combine,
}

impl Kernel {
    pub(in crate::passes) const fn module(self) -> &'static str {
        match self {
            Self::Extract => "bloom_extract_downsample.comp",
            Self::Downsample => "bloom_downsample.comp",
            Self::Tent => "bloom_blur_tent.comp",
            Self::Box => "bloom_blur_box.comp",
            Self::Combine => "bloom_combine.comp",
        }
    }

    const fn layout(self) -> ComputeProgramDescriptor<'static> {
        let (bindings, bytes): (_, &[u64]) = match self {
            Self::Combine => (COMBINE_BINDINGS, &[0, 0, 0]),
            _ => (FILTER_BINDINGS, &[0, 0]),
        };
        ComputeProgramDescriptor {
            entry: "main",
            workgroup_size: [GROUP_SIZE, GROUP_SIZE, 1],
            bindings,
            dispatch: DispatchContract {
                workgroups: DispatchWorkgroups::Image2d {
                    group: 1,
                    binding: 0,
                },
                bytes,
            },
            shaders: sashiko_renderer_core::program::ShaderBinaries::metadata_only(),
        }
    }

    pub(in crate::passes) fn import(
        self,
        format: crate::shader_assets::ShaderFormat,
        bytes: &[u8],
    ) -> Result<ManagedProgram, sashiko_renderer_core::program::ShaderImportError> {
        let shaders = crate::shader_assets::module(format, self.module(), bytes, &[])?;
        // SAFETY: The digest pins the audited kernel for this dispatch domain;
        // each invocation bounds and writes a disjoint output texel.
        unsafe {
            ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                shaders,
                ..self.layout()
            })
        }
    }
}

impl Kernel {
    pub(super) const fn metadata(self) -> ManagedProgram {
        static LAYOUTS: [ComputeProgramDescriptor; 5] = [
            Kernel::Extract.layout(),
            Kernel::Downsample.layout(),
            Kernel::Tent.layout(),
            Kernel::Box.layout(),
            Kernel::Combine.layout(),
        ];
        let layout = &LAYOUTS[self as usize];
        // SAFETY: The reviewed layout contains no executable shader bytes.
        unsafe { ManagedProgram::from_trusted_descriptor(layout) }
    }
}
