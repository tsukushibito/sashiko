//! Scene-configured DDGI for a static opaque TLAS and dynamic rectangular emitters.
//! Coordinates are Y-up. Results are linear RGB irradiance divided by pi.
mod tracking;
mod volume;
pub use tracking::{DdgiCamera, DdgiTracking};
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
#[derive(Clone, Copy)]
pub struct DdgiLighting<'a> {
    pub frame: u32,
    pub seed: u32,
    pub sky: [f32; 3],
    pub panels: &'a [DdgiPanel],
}
pub struct PreparedDdgi {
    programs: Vec<ManagedProgram>,
    tracking: Option<DdgiTracking>,
    upload: Vec<[u8; 4]>,
    ray_bytes: u64,
    atlas_bytes: u64,
    volume: DdgiVolume,
    world_bytes: u64,
    receiver_bytes: u64,
}
#[derive(Clone, Copy)]
pub struct DdgiBuffers {
    /// Two vec4s per TLAS primitive in build order. Lambertian hits use
    /// (unit normal, 0) and (linear diffuse reflectance, 0). Metallic-roughness
    /// hits use (unit normal, 1 + perceptual roughness) and (linear base color,
    /// metallic). Each material channel and roughness/metallic is in [0, 1].
    pub world: BufferHandle,
    /// Capacity is FRAME_BYTES for a fixed grid or DdgiTracking::frame_bytes()
    /// for scrolling. The update publishes one immutable lighting and scheduling snapshot.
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
    /// Prepare a stationary, full-update volume.
    pub fn new(
        scene: StaticRayQueryScene,
        volume: DdgiVolume,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        Self::prepare(scene, volume, receiver_groups, None)
    }
    pub fn tracking(
        scene: StaticRayQueryScene,
        config: DdgiTracking,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        Self::prepare(scene, config.near, receiver_groups, Some(config))
    }
    #[allow(unsafe_code)]
    fn prepare(
        scene: StaticRayQueryScene,
        volume: DdgiVolume,
        receiver_groups: u32,
        tracking: Option<DdgiTracking>,
    ) -> Result<Self, ShaderImportError> {
        let probes = tracking.map_or(volume.probe_count(), DdgiTracking::probes);
        let updates = tracking.map_or(probes, DdgiTracking::updates);
        let full_frame = tracking.map_or(FRAME_BYTES, DdgiTracking::frame_bytes);
        let frame_binding = if tracking.is_some() {
            Read
        } else {
            BindingType::Uniform
        };
        let ray_bytes = tracking.map_or(volume.ray_bytes(), DdgiTracking::ray_bytes);
        let atlas_bytes = tracking.map_or(volume.atlas_bytes(), DdgiTracking::atlas_bytes);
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
            // SAFETY: Dispatch footprints bound compact rays, per-slot preparation,
            // atlas bins and receivers. Tracked blend validates both directions of
            // the slot/lane map before scattering; even forged bytes cannot alias
            // two workgroups. Scene IDs are bounded by the static TLAS contract.
            // Each bin queries the bound TLAS at a finite origin over a positive finite
            // interval. Blend writes no placement words read by sibling invocations.
            // Publication checks its image extent and source indices.
            unsafe {
                match scene {
                    Some(scene) => ManagedProgram::from_trusted_ray_query_descriptor(desc, scene),
                    None => ManagedProgram::from_trusted_owned_descriptor(desc),
                }
            }
        };
        let mut programs = vec![
            make(
                if tracking.is_some() {
                    include_bytes!("../shaders/ddgi/tracked-trace.spv")
                } else {
                    include_bytes!("../shaders/ddgi/trace.spv")
                },
                [64, 1, 1],
                DispatchWorkgroups::Fixed([updates, 1, 1]),
                &[
                    (Read, world_bytes),
                    (frame_binding, full_frame),
                    (Read, atlas_bytes),
                    (Write, ray_bytes),
                ],
                Some(scene.clone()),
            )?,
            make(
                if tracking.is_some() {
                    include_bytes!("../shaders/ddgi/tracked-blend.spv")
                } else {
                    include_bytes!("../shaders/ddgi/blend.spv")
                },
                [54, 1, 1],
                DispatchWorkgroups::Fixed([updates, 1, 1]),
                &[
                    (Read, ray_bytes),
                    (Update, atlas_bytes),
                    (frame_binding, full_frame),
                ],
                Some(scene.clone()),
            )?,
            make(
                include_bytes!("../shaders/ddgi/sample.spv"),
                [64, 1, 1],
                DispatchWorkgroups::Fixed([receiver_groups, 1, 1]),
                &[
                    (Read, atlas_bytes),
                    (BindingType::Uniform, FRAME_BYTES),
                    (Read, receiver_bytes),
                    (Write, receiver_bytes),
                ],
                Some(scene.clone()),
            )?,
            make(
                include_bytes!("../shaders/ddgi/publish.spv"),
                [8, 8, 1],
                DispatchWorkgroups::Image2d {
                    group: 0,
                    binding: 2,
                },
                &[
                    (Read, atlas_bytes),
                    (BindingType::Uniform, FRAME_BYTES),
                    (BindingType::StorageImageWrite(ImageFormat::Rgba16Float), 0),
                ],
                None,
            )?,
        ];
        if tracking.is_some() {
            programs.push(make(
                include_bytes!("../shaders/ddgi/prepare.spv"),
                [64, 1, 1],
                DispatchWorkgroups::Fixed([probes.div_ceil(64), 1, 1]),
                &[
                    (Read, world_bytes),
                    (Read, full_frame),
                    (Update, atlas_bytes),
                ],
                Some(scene),
            )?);
        }
        Ok(Self {
            volume,
            programs,
            tracking,
            ray_bytes,
            atlas_bytes,
            upload: vec![
                [0; 4];
                if tracking.is_some() {
                    full_frame as usize / 4
                } else {
                    0
                }
            ],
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
        if self.tracking.is_some() {
            return Err(GraphError::invalid_input(
                "camera anchor required for scrolling DDGI",
            ));
        }
        let snapshot = self.volume.frame_bytes(frame, seed, sky, panels)?;
        g.upload_buffer("DDGI lighting snapshot", b.frame, 0, &snapshot)?;
        self.record(g, b, FRAME_BYTES)
    }

    /// Record a bounded update. A failed recording or submission can be retried
    /// with identical inputs. History is owned by the caller's atlas.
    pub fn update_camera(
        &mut self,
        g: &mut Graph,
        b: DdgiBuffers,
        camera: DdgiCamera,
        lighting: DdgiLighting<'_>,
    ) -> Result<(), GraphError> {
        let config = self
            .tracking
            .ok_or_else(|| GraphError::invalid_input("prepare a scrolling DDGI layout"))?;
        let snapshot = self.volume.frame_bytes(
            lighting.frame,
            lighting.seed,
            lighting.sky,
            lighting.panels,
        )?;
        self.upload[..FRAME_BYTES as usize / 4]
            .as_flattened_mut()
            .copy_from_slice(&snapshot);
        tracking::schedule(config, camera, lighting.frame, &mut self.upload)?;
        let bytes = config.frame_bytes();
        g.upload_buffer(
            "DDGI lighting snapshot",
            b.frame,
            0,
            self.upload.as_flattened(),
        )?;
        g.dispatch(
            "prepare DDGI slots",
            &self.programs[4],
            &[
                slot(0, b.world, self.world_bytes),
                slot(1, b.frame, bytes),
                slot(2, b.atlas, self.atlas_bytes),
            ],
        )?;
        self.record(g, b, bytes)
    }

    fn record(&self, g: &mut Graph, b: DdgiBuffers, frame_bytes: u64) -> Result<(), GraphError> {
        g.dispatch(
            "trace DDGI rays",
            &self.programs[0],
            &[
                slot(0, b.world, self.world_bytes),
                slot(1, b.frame, frame_bytes),
                slot(2, b.atlas, self.atlas_bytes),
                slot(3, b.rays, self.ray_bytes),
            ],
        )?;
        g.dispatch(
            "integrate DDGI probes",
            &self.programs[1],
            &[
                slot(0, b.rays, self.ray_bytes),
                slot(1, b.atlas, self.atlas_bytes),
                slot(2, b.frame, frame_bytes),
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
                slot(0, b.atlas, self.atlas_bytes),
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
        let [w, h] = self
            .tracking
            .map_or(self.volume.image_extent(), DdgiTracking::image_extent);
        g.require_image_desc(image, ImageDesc::rgba16_float(w, h))?;
        let view = g.image_view(image, 0, 0)?;
        g.dispatch(
            "publish DDGI irradiance",
            &self.programs[3],
            &[
                slot(0, b.atlas, self.atlas_bytes),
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
