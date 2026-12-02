//! Fixed 2 m opaque-scene DDGI volume for the Lucy evaluation workload.
//! Coordinates are Y-up. Results are linear RGB irradiance divided by pi.
use crate::core::{
    graph::{Binding, BindingResource, BufferHandle, Graph, GraphError},
    program::{
        BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
        ManagedProgram, ShaderBinaries, ShaderImportError, ShaderStages, StaticRayQueryScene,
    },
};
use BindingType::{StorageRead as Read, StorageReadWrite as Update, StorageWrite as Write};

pub const ATLAS_BYTES: u64 = 512 * 54 * 32;
pub const RAY_BYTES: u64 = 512 * 64 * 32;
pub const RECEIVER_BYTES: u64 = 32;

/// Sizes in bytes cover full fixed-dispatch footprints. Receivers are padded to
/// complete 64-thread groups at preparation, including camera surface samples.
pub struct FixedDdgi {
    programs: [ManagedProgram; 3],
    world_bytes: u64,
    receiver_bytes: u64,
}

#[derive(Clone, Copy)]
pub struct DdgiBuffers {
    /// Four vec4s (sky, horizontal panel centre, X/Z size, emission), then
    /// normal, diffuse reflectance and emitted radiance vec4s per triangle.
    pub world: BufferHandle,
    /// Frame number, panel intensity (f32 bits), sampling seed and one padding word.
    pub frame: BufferHandle,
    pub rays: BufferHandle,
    /// Zero-initialize on reset. Preserved across submissions.
    pub atlas: BufferHandle,
    /// Position and geometric normal, padded to two vec4s per receiver.
    pub receivers: BufferHandle,
    /// Indirect and receiver-evaluated direct E/pi, two vec4s per receiver.
    pub samples: BufferHandle,
}

impl FixedDdgi {
    /// Prepare fixed footprints using the primitive bound certified at AS construction.
    #[allow(unsafe_code)]
    pub fn new(
        scene: StaticRayQueryScene,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        let triangles = scene.primitive_count().get();
        if triangles > (u32::MAX - 4) / 3 || !(1..=65535).contains(&receiver_groups) {
            return Err(ShaderImportError::InvalidDescriptor(
                "DDGI scene or receiver count",
            ));
        }
        let world_bytes = (4 + 3 * u64::from(triangles)) * 16;
        let receiver_bytes = u64::from(receiver_groups) * 64 * RECEIVER_BYTES;
        let make = |shader: &'static [u8],
                    local,
                    groups,
                    slots: &[(BindingType, u64)],
                    scene: Option<StaticRayQueryScene>| {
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
            let bytes: Vec<_> = slots.iter().map(|s| s.1).collect();
            let desc = ComputeProgramDescriptor {
                entry: "main",
                workgroup_size: [local, 1, 1],
                bindings: &bindings,
                dispatch: DispatchContract {
                    bytes: &bytes,
                    workgroups: DispatchWorkgroups::Fixed([groups, 1, 1]),
                },
                shaders: ShaderBinaries::vulkan(shader),
            };
            // SAFETY: Each shader invocation writes its disjoint ray, directional bin
            // or receiver. Probe and face indices are clamped, scene IDs are bounded
            // by the immutable scene contract, and all reads fit these fixed prefixes.
            unsafe {
                match scene {
                    Some(scene) => ManagedProgram::from_trusted_ray_query_descriptor(desc, scene),
                    None => ManagedProgram::from_trusted_owned_descriptor(desc),
                }
            }
        };
        let programs = [
            make(
                include_bytes!("../shaders/ddgi/trace.spv"),
                64,
                512,
                &[
                    (Read, world_bytes),
                    (Read, 16),
                    (Read, ATLAS_BYTES),
                    (Write, RAY_BYTES),
                ],
                Some(scene.clone()),
            )?,
            make(
                include_bytes!("../shaders/ddgi/blend.spv"),
                54,
                512,
                &[(Read, RAY_BYTES), (Update, ATLAS_BYTES), (Read, 16)],
                None,
            )?,
            make(
                include_bytes!("../shaders/ddgi/sample.spv"),
                64,
                receiver_groups,
                &[
                    (Read, 64),
                    (BindingType::Uniform, 16),
                    (Read, ATLAS_BYTES),
                    (Read, receiver_bytes),
                    (Write, receiver_bytes),
                ],
                Some(scene),
            )?,
        ];
        Ok(Self {
            programs,
            world_bytes,
            receiver_bytes,
        })
    }

    pub fn programs(&self) -> &[ManagedProgram] {
        &self.programs
    }

    /// Record all three passes. The caller retains/exports the atlas and consumes
    /// the sample buffer, then reimports the accepted generation for the next frame.
    pub fn record(&self, g: &mut Graph, b: DdgiBuffers) -> Result<(), GraphError> {
        let slot = |binding, buffer, size| Binding {
            group: 0,
            binding,
            resource: BindingResource::Buffer {
                buffer,
                offset: 0,
                size,
            },
        };
        g.dispatch(
            "trace DDGI rays",
            &self.programs[0],
            &[
                slot(0, b.world, self.world_bytes),
                slot(1, b.frame, 16),
                slot(2, b.atlas, ATLAS_BYTES),
                slot(3, b.rays, RAY_BYTES),
            ],
        )?;
        g.dispatch(
            "integrate DDGI probes",
            &self.programs[1],
            &[
                slot(0, b.rays, RAY_BYTES),
                slot(1, b.atlas, ATLAS_BYTES),
                slot(2, b.frame, 16),
            ],
        )?;
        g.dispatch(
            "sample DDGI receivers",
            &self.programs[2],
            &[
                slot(0, b.world, 64),
                slot(1, b.frame, 16),
                slot(2, b.atlas, ATLAS_BYTES),
                slot(3, b.receivers, self.receiver_bytes),
                slot(4, b.samples, self.receiver_bytes),
            ],
        )?;
        Ok(())
    }
}
