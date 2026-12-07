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
        Ok(unsafe { ManagedProgram::from_trusted_owned_descriptor(desc) }?)
    }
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
