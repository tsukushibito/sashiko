use sashiko_renderer_core::{
    ImageFormat,
    program::{
        BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
        ManagedProgram, ShaderBinaries, ShaderImportError, ShaderStages,
    },
};

const fn slot(group: u32, binding: u32, kind: BindingType) -> BindingLayout {
    BindingLayout {
        group,
        binding,
        kind,
        stages: ShaderStages::COMPUTE,
        min_size: 0,
    }
}

static LAYOUT: ComputeProgramDescriptor<'static> = ComputeProgramDescriptor {
    entry: "main",
    workgroup_size: [8, 8, 1],
    bindings: &[
        slot(0, 0, BindingType::SampledImage),
        slot(0, 1, BindingType::SampledImage),
        slot(0, 2, BindingType::SampledImage),
        slot(0, 3, BindingType::SampledImage),
        slot(0, 4, BindingType::SampledImage),
        BindingLayout {
            min_size: super::RESOLVE_BYTES,
            ..slot(0, 5, BindingType::Uniform)
        },
        slot(0, 6, BindingType::SampledImage),
        slot(
            1,
            0,
            BindingType::StorageImageWrite(ImageFormat::Rgba16Float),
        ),
        slot(
            1,
            1,
            BindingType::StorageImageWrite(ImageFormat::Rgba8Unorm),
        ),
    ],
    dispatch: DispatchContract {
        workgroups: DispatchWorkgroups::Image2d {
            group: 1,
            binding: 0,
        },
        bytes: &[0, 0, 0, 0, 0, super::RESOLVE_BYTES, 0, 0, 0],
    },
    shaders: ShaderBinaries::metadata_only(),
};

pub(super) fn metadata() -> ManagedProgram {
    // SAFETY: this descriptor contains no executable shader.
    unsafe { ManagedProgram::from_trusted_descriptor(&LAYOUT) }
}

pub(super) fn import(
    format: crate::shader_assets::ShaderFormat,
    bytes: &[u8],
) -> Result<ManagedProgram, ShaderImportError> {
    let shaders = crate::shader_assets::module(format, super::MODULE, bytes, &[])?;
    // SAFETY: the digest selects the reviewed 8x8 kernel with exactly this layout.
    // Reads are bounded by each source extent. Every in-range thread writes only its
    // own color and statistics pixels, guarded by both output dimensions.
    unsafe {
        ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
            shaders,
            ..LAYOUT
        })
    }
}

pub(super) fn motion(
    format: crate::shader_assets::ShaderFormat,
    bytes: &[u8],
) -> Result<ManagedProgram, ShaderImportError> {
    const SIZE: u64 = super::history::SIZE;
    let shaders = crate::shader_assets::module(format, super::MOTION_MODULE, bytes, &[])?;
    // SAFETY: the digest selects the reviewed 8x8 kernel. Its uniform array
    // indices are bounded by 32 * 7 rows, even for arbitrary input bytes.
    // Texture reads clamp to the source dimensions and each thread exclusively
    // writes one in-range pixel of each equally sized storage image.
    unsafe {
        ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
            entry: "main",
            workgroup_size: [8, 8, 1],
            bindings: &[
                BindingLayout {
                    min_size: SIZE,
                    ..slot(0, 0, BindingType::Uniform)
                },
                slot(0, 1, BindingType::SampledDepth),
                slot(0, 2, BindingType::SampledImage),
                slot(0, 3, BindingType::SampledImage),
                slot(
                    1,
                    0,
                    BindingType::StorageImageWrite(ImageFormat::Rgba16Float),
                ),
                slot(
                    1,
                    1,
                    BindingType::StorageImageWrite(ImageFormat::Rgba16Float),
                ),
            ],
            dispatch: DispatchContract {
                workgroups: DispatchWorkgroups::Image2d {
                    group: 1,
                    binding: 0,
                },
                bytes: &[SIZE, 0, 0, 0, 0, 0],
            },
            shaders,
        })
    }
}

pub(super) fn clouds(
    format: crate::shader_assets::ShaderFormat,
    bytes: &[u8],
) -> Result<ManagedProgram, ShaderImportError> {
    const SIZE: u64 = super::history::SIZE;
    let shaders = crate::shader_assets::module(format, super::CLOUD_MODULE, bytes, &[])?;
    // SAFETY: The reviewed kernel reads fixed View rows, clamps every depth
    // fetch and writes only its own in-bounds RGBA16F output texel.
    unsafe {
        ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
            entry: "main",
            workgroup_size: [8, 8, 1],
            bindings: &[
                BindingLayout {
                    min_size: SIZE,
                    ..slot(0, 0, BindingType::Uniform)
                },
                slot(0, 1, BindingType::SampledDepth),
                slot(
                    1,
                    0,
                    BindingType::StorageImageWrite(ImageFormat::Rgba16Float),
                ),
            ],
            dispatch: DispatchContract {
                workgroups: DispatchWorkgroups::Image2d {
                    group: 1,
                    binding: 0,
                },
                bytes: &[SIZE, 0, 0],
            },
            shaders,
        })
    }
}
