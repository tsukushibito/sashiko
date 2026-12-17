//! The committed binaries are byte-checked by xtask/shaders/build_physics.py.
use sashiko_renderer_core::program::{
    BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
    ManagedProgram, ShaderBinaries, ShaderStages,
};

pub(super) const THREADS: usize = 64;
pub(super) const GROUPS: u32 = 65_535;
pub(super) const SCENE_MAX: usize = 4096;
pub(super) const SCENE_BYTES: usize = 16 + 80 * SCENE_MAX;
pub(super) const BOX_BYTES: usize = 64;
pub(super) const RAY_BYTES: usize = 32;
pub(super) const OUTPUT_BYTES: usize = 32;
const BOX_STRIDE: u64 = (BOX_BYTES * THREADS) as u64;
const RAY_STRIDE: u64 = (RAY_BYTES * THREADS) as u64;
const OUTPUT_STRIDE: u64 = (OUTPUT_BYTES * THREADS) as u64;

macro_rules! binary {
    ($name:literal) => {{
        #[cfg(feature = "vulkan")]
        const SPV: &[u8] = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/shaders/",
            $name,
            ".comp.spv"
        ));
        #[cfg(all(windows, feature = "d3d12"))]
        const DXIL: &[u8] = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/shaders/",
            $name,
            ".comp.dxil"
        ));
        #[cfg(all(feature = "vulkan", windows, feature = "d3d12"))]
        {
            ShaderBinaries::both(SPV, DXIL)
        }
        #[cfg(all(feature = "vulkan", not(all(windows, feature = "d3d12"))))]
        {
            ShaderBinaries::vulkan(SPV)
        }
        #[cfg(not(feature = "vulkan"))]
        {
            ShaderBinaries::d3d12(DXIL)
        }
    }};
}

const fn slot(binding: u32, kind: BindingType, min_size: u64) -> BindingLayout {
    BindingLayout {
        group: 0,
        binding,
        kind,
        min_size,
        stages: ShaderStages::COMPUTE,
    }
}

const BOX_LAYOUT: ComputeProgramDescriptor = ComputeProgramDescriptor {
    entry: "main",
    workgroup_size: [THREADS as u32, 1, 1],
    bindings: &[
        slot(0, BindingType::StorageRead, BOX_STRIDE),
        slot(1, BindingType::StorageWrite, OUTPUT_STRIDE),
    ],
    dispatch: DispatchContract {
        workgroups: DispatchWorkgroups::BufferGrid2d {
            group: 0,
            binding: 1,
            max_workgroups: [GROUPS, 1],
            read_bindings: &[(0, 0)],
        },
        bytes: &[BOX_STRIDE, OUTPUT_STRIDE],
    },
    shaders: binary!("independent"),
};
const RAY_LAYOUT: ComputeProgramDescriptor = ComputeProgramDescriptor {
    entry: "main",
    workgroup_size: [THREADS as u32, 1, 1],
    bindings: &[
        slot(0, BindingType::StorageRead, SCENE_BYTES as u64),
        slot(1, BindingType::StorageRead, RAY_STRIDE),
        slot(2, BindingType::StorageWrite, OUTPUT_STRIDE),
    ],
    dispatch: DispatchContract {
        workgroups: DispatchWorkgroups::BufferGrid2d {
            group: 0,
            binding: 2,
            max_workgroups: [GROUPS, 1],
            read_bindings: &[(0, 1)],
        },
        bytes: &[SCENE_BYTES as u64, RAY_STRIDE, OUTPUT_STRIDE],
    },
    shaders: binary!("rays"),
};

pub(super) fn boxes() -> ManagedProgram {
    // SAFETY: The reviewed cs_6_0 / SPIR-V 1.3 kernel has no shared storage
    // or optional features. Global X alone selects one 64-byte input and one
    // fully initialized 32-byte output, even for padding or arbitrary bits.
    unsafe { ManagedProgram::from_trusted_descriptor(&BOX_LAYOUT) }
}

pub(super) fn rays() -> ManagedProgram {
    // SAFETY: The shader clamps the scene count to 4096 for every possible
    // header. The final load ends within byte 16 + 80*4096. Each global X
    // reads only its own 32-byte ray and writes one whole, unique 32-byte
    // result, including misses. No shared data, barriers or extra features.
    unsafe { ManagedProgram::from_trusted_descriptor(&RAY_LAYOUT) }
}
