//! Scene-configured DDGI for a static opaque TLAS and dynamic rectangular emitters.
//! Coordinates are Y-up. Results are linear RGB irradiance divided by pi.
mod volume;
pub use volume::{DdgiPanel, DdgiVolume, MAX_PANELS};
pub const FRAME_BYTES: u64 = volume::FRAME_BYTES as u64;
use crate::core::{
    ImageFormat,
    graph::{
        Binding, BindingResource, BufferHandle, Graph, GraphError, ImageDesc, ImageHandle,
        ImageView,
    },
    program::{
        BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
        ManagedProgram, ShaderBinaries, ShaderImportError, ShaderStages, StaticRayQueryScene,
    },
};
use BindingType::{StorageRead as Read, StorageReadWrite as Update, StorageWrite as Write};

pub const RECEIVER_BYTES: u64 = 32;
pub struct PreparedDdgi {
    programs: [ManagedProgram; 4],
    volume: DdgiVolume,
    world_bytes: u64,
    receiver_bytes: u64,
}
#[derive(Clone, Copy)]
pub struct DdgiBuffers {
    /// Normal and diffuse reflectance (two vec4s) per static TLAS primitive.
    pub world: BufferHandle,
    /// Reserved frame snapshot; written by update before trace and sampling.
    pub frame: BufferHandle,
    pub rays: BufferHandle,
    /// Zero-initialize on reset. Preserved across submissions.
    pub atlas: BufferHandle,
}
fn slot(binding: u32, buffer: BufferHandle, size: u64) -> Binding {
    Binding {
        group: 0,
        binding,
        resource: BindingResource::Buffer {
            buffer,
            offset: 0,
            size,
        },
    }
}
impl PreparedDdgi {
    /// Prepare fixed footprints using the primitive bound certified at AS construction.
    #[allow(unsafe_code)]
    pub fn new(
        scene: StaticRayQueryScene,
        volume: DdgiVolume,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        let triangles = scene.primitive_count().get();
        if triangles > u32::MAX / 2 || !(1..=65535).contains(&receiver_groups) {
            return Err(ShaderImportError::InvalidDescriptor(
                "DDGI scene or receiver count",
            ));
        }
        let world_bytes = 32 * u64::from(triangles);
        let receiver_bytes = u64::from(receiver_groups) * 64 * RECEIVER_BYTES;
        let make = |shader: &'static [u8],
                    local: [u32; 3],
                    workgroups: DispatchWorkgroups,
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
                workgroup_size: local,
                bindings: &bindings,
                dispatch: DispatchContract {
                    bytes: &bytes,
                    workgroups,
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
                [64, 1, 1],
                DispatchWorkgroups::Fixed([volume.probe_count(), 1, 1]),
                &[
                    (Read, world_bytes),
                    (BindingType::Uniform, FRAME_BYTES),
                    (Read, volume.atlas_bytes()),
                    (Write, volume.ray_bytes()),
                ],
                Some(scene.clone()),
            )?,
            make(
                include_bytes!("../shaders/ddgi/blend.spv"),
                [54, 1, 1],
                DispatchWorkgroups::Fixed([volume.probe_count(), 1, 1]),
                &[
                    (Read, volume.ray_bytes()),
                    (Update, volume.atlas_bytes()),
                    (Read, 16),
                ],
                None,
            )?,
            make(
                include_bytes!("../shaders/ddgi/sample.spv"),
                [64, 1, 1],
                DispatchWorkgroups::Fixed([receiver_groups, 1, 1]),
                &[
                    (Read, volume.atlas_bytes()),
                    (BindingType::Uniform, FRAME_BYTES),
                    (Read, receiver_bytes),
                    (Write, receiver_bytes),
                ],
                Some(scene),
            )?,
            make(
                include_bytes!("../shaders/ddgi/publish.spv"),
                [8, 8, 1],
                DispatchWorkgroups::Image2d {
                    group: 0,
                    binding: 2,
                },
                &[
                    (Read, volume.atlas_bytes()),
                    (BindingType::Uniform, FRAME_BYTES),
                    (BindingType::StorageImageWrite(ImageFormat::Rgba16Float), 0),
                ],
                None,
            )?,
        ];
        Ok(Self {
            volume,
            programs,
            world_bytes,
            receiver_bytes,
        })
    }

    pub fn programs(&self) -> &[ManagedProgram] {
        &self.programs
    }

    /// Upload one immutable snapshot for all consumers. Reset the atlas when
    /// replacing its volume or static scene; frame zero discards old history.
    pub fn update(
        &self,
        g: &mut Graph,
        b: DdgiBuffers,
        frame: u32,
        seed: u32,
        sky: [f32; 3],
        panels: &[DdgiPanel],
    ) -> Result<(), GraphError> {
        let snapshot = self.volume.frame_bytes(frame, seed, sky, panels)?;
        g.upload_buffer("DDGI lighting snapshot", b.frame, 0, &snapshot)?;
        g.dispatch(
            "trace DDGI rays",
            &self.programs[0],
            &[
                slot(0, b.world, self.world_bytes),
                slot(1, b.frame, FRAME_BYTES),
                slot(2, b.atlas, self.volume.atlas_bytes()),
                slot(3, b.rays, self.volume.ray_bytes()),
            ],
        )?;
        g.dispatch(
            "integrate DDGI probes",
            &self.programs[1],
            &[
                slot(0, b.rays, self.volume.ray_bytes()),
                slot(1, b.atlas, self.volume.atlas_bytes()),
                slot(2, b.frame, 16),
            ],
        )?;
        Ok(())
    }

    pub fn sample(
        &self,
        g: &mut Graph,
        b: DdgiBuffers,
        receivers: BufferHandle,
        samples: BufferHandle,
    ) -> Result<(), GraphError> {
        g.dispatch(
            "sample DDGI receivers",
            &self.programs[2],
            &[
                slot(0, b.atlas, self.volume.atlas_bytes()),
                slot(1, b.frame, FRAME_BYTES),
                slot(2, receivers, self.receiver_bytes),
                slot(3, samples, self.receiver_bytes),
            ],
        )?;
        Ok(())
    }

    /// Publish the current generation for any standard camera in this Graph.
    pub fn publish(
        &self,
        g: &mut Graph,
        b: DdgiBuffers,
        image: ImageHandle,
    ) -> Result<ImageView, GraphError> {
        let [w, h] = self.volume.image_extent();
        g.require_image_desc(image, ImageDesc::rgba16_float(w, h))?;
        let view = g.image_view(image, 0, 0)?;
        g.dispatch(
            "publish DDGI irradiance",
            &self.programs[3],
            &[
                slot(0, b.atlas, self.volume.atlas_bytes()),
                slot(1, b.frame, FRAME_BYTES),
                Binding {
                    group: 0,
                    binding: 2,
                    resource: BindingResource::ImageView(view),
                },
            ],
        )?;
        Ok(view)
    }
}
