use sashiko_renderer::core::{
    graph::{Binding, BindingResource, BufferHandle},
    program::{
        BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
        ManagedProgram, ShaderBinaries, ShaderStages,
    },
};
pub const N: usize = 576 * 444;
pub const HISTORY: u64 = N as u64 * 16;
pub const MASK: u64 = N as u64 * 4;
pub const PARTIAL: u64 = 8192 * 9 * 4;
pub const ROWS: u64 = 180 * 16 * 4;
pub const PROBES: u64 = 11968;
pub const WINDOWS: u64 = PROBES * (36 * 16 + 16);
pub fn buf(i: u32, b: BufferHandle, n: u64) -> Binding {
    Binding {
        group: 0,
        binding: i,
        resource: BindingResource::Buffer {
            buffer: b,
            offset: 0,
            size: n,
        },
    }
}
pub fn programs(frame: u64, placement: u64) -> super::Result<[ManagedProgram; 2]> {
    use BindingType::{SampledImage, StorageRead as R, StorageReadWrite as U, StorageWrite as W};
    Ok([
        make(
            &[
                (SampledImage, 0),
                (R, MASK),
                (U, HISTORY),
                (W, PARTIAL),
                (R, frame),
            ],
            128,
            include_bytes!("pixels.spv"),
        )?,
        make(
            &[(R, PARTIAL), (R, placement), (U, ROWS), (R, frame)],
            16,
            include_bytes!("totals.spv"),
        )?,
    ])
}
pub fn policy_programs(sizes: &[u64], log: bool) -> super::Result<[ManagedProgram; 3]> {
    use BindingType::{StorageRead as R, StorageReadWrite as U};
    // One Sponza level, 321 vec4 atlas texels and one appended timestamp per
    // probe. Reject a legacy cache before any trusted shader can address it.
    if sizes[3] != PROBES * 321 * 16 || sizes[5] != 4 * (384 + (3 + 1106 + 4 + 1) * PROBES) {
        return Err(
            "sleep study requires the augmented single-level capture (build.py --sleep)".into(),
        );
    }
    let slots = [(R, sizes[3]), (U, sizes[5]), (R, sizes[1]), (U, WINDOWS)];
    Ok([
        make(
            &slots,
            PROBES.div_ceil(64) as u32,
            include_bytes!("snapshot.spv"),
        )?,
        make(
            &slots,
            PROBES.div_ceil(64) as u32,
            include_bytes!("observe.spv"),
        )?,
        make(
            &slots,
            1,
            if log {
                include_bytes!("decide-log.spv")
            } else {
                include_bytes!("decide.spv")
            },
        )?,
    ])
}
fn make(
    slots: &[(BindingType, u64)],
    groups: u32,
    shader: &'static [u8],
) -> super::Result<ManagedProgram> {
    let bindings: Vec<_> = slots
        .iter()
        .enumerate()
        .map(|(i, &(kind, min_size))| BindingLayout {
            group: 0,
            binding: i as u32,
            kind,
            min_size,
            stages: ShaderStages::COMPUTE,
        })
        .collect();
    let bytes: Vec<_> = slots.iter().map(|x| x.1).collect();
    let desc = ComputeProgramDescriptor {
        entry: "main",
        workgroup_size: [64, 1, 1],
        bindings: &bindings,
        dispatch: DispatchContract {
            bytes: &bytes,
            workgroups: DispatchWorkgroups::Fixed([groups, 1, 1]),
        },
        shaders: ShaderBinaries::vulkan(shader),
    };
    // SAFETY: pixels assigns each of 576*444 texels to one of 8192 lanes and
    // covers all nine partial arrays. totals writes 16 fields at a checked
    // frame index and reads the seven counters of each of exactly 11968 probes.
    // The policy kernels check the fixed probe extent and only address the
    // matching one-level atlas, augmented convergence cache and window records.
    Ok(unsafe { ManagedProgram::from_trusted_owned_descriptor(desc) }?)
}
