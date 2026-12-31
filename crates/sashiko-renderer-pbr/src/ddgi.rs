//! DDGI using opaque hardware ray queries or compute distance fields.
//! Coordinates are Y-up. Results are linear RGB irradiance divided by pi.
//!
//! Preparation selects the shader variants and resource contracts in
//! `kernels`. The resulting `plan` drives both reservation and recording.
//! `layout` defines buffer footprints and the observation key.
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
mod surfaces;
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
pub use surfaces::{DdgiFrame, DdgiSurfaces};
#[cfg(all(
    windows,
    feature = "vulkan",
    feature = "d3d12",
    feature = "presentation"
))]
mod window;
#[cfg(all(
    windows,
    feature = "vulkan",
    feature = "d3d12",
    feature = "presentation"
))]
pub use window::{WetLayout, WindowProbeSchedule, WindowProbes};
mod kernels;
mod layout;
mod placement;
mod plan;
mod route;
mod tracking;
mod volume;

pub use crate::ddgi_sdf::{SdfGrid, SdfPose, SdfWorld};
pub use placement::DdgiPlacement;
pub use plan::DdgiPass;
pub use route::{DdgiPath, DdgiSelection, DdgiTraceMode};
pub use tracking::{DdgiCamera, DdgiTracking};
pub use volume::{DdgiPanel, DdgiVolume, MAX_PANELS, PROBE_TEXELS, RAYS_PER_PROBE};

#[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
use crate::core::program::StaticRayQueryScene;
use crate::core::{
    graph::{BufferHandle, Graph, GraphError, ImageDesc, ImageHandle, ImageView},
    program::{ManagedProgram, ShaderImportError},
};
use kernels::{Backend, Profile};
use plan::{Inputs, Plan};

/// Lighting snapshot shared by all passes, excluding the camera schedule.
pub const FRAME_BYTES: u64 = layout::FRAME_BYTES as u64;
pub const RECEIVER_BYTES: u64 = 32;

/// Linear RGB sky radiance in cd/m^2, excluding the solar disc.
#[derive(Clone, Copy, Debug)]
pub enum DdgiSky {
    /// Constant ambient term at opaque hits and direct sample receivers.
    Ambient([f32; 3]),
    /// Light enters the probe field only through unobstructed rays with positive world Y.
    UpperHemisphere([f32; 3]),
}

#[derive(Clone, Copy)]
pub struct DdgiLighting<'a> {
    pub frame: u32,
    pub seed: u32,
    pub sky: DdgiSky,
    pub sun: crate::pbr::Sun,
    /// The shared snapshot holds up to eight local emitters, including explicit panels.
    pub lights: &'a [crate::pbr::LocalLight],
    /// Additional authored two-sided emitters for ray-only scenes.
    pub panels: &'a [DdgiPanel],
}
impl<'a> DdgiLighting<'a> {
    pub fn from_lights(
        frame: u32,
        seed: u32,
        sky: DdgiSky,
        sun: crate::pbr::Sun,
        lights: &'a [crate::pbr::LocalLight],
    ) -> Self {
        Self {
            frame,
            seed,
            sky,
            sun,
            lights,
            panels: &[],
        }
    }
    pub fn from_panels(frame: u32, seed: u32, sky: DdgiSky, panels: &'a [DdgiPanel]) -> Self {
        Self {
            frame,
            seed,
            sky,
            sun: crate::pbr::Sun::OFF,
            lights: &[],
            panels,
        }
    }
}
/// View and invalidation identity for adaptive sampling and convergence. Increment
/// scene_revision when a change is not represented in the lighting snapshot.
#[derive(Clone, Copy)]
pub struct DdgiObservation {
    /// Unjittered column-major clip-from-world matrix (depth 0..w).
    pub view_projection: [[f32; 4]; 4],
    pub scene_revision: u32,
    /// Seconds elapsed since the previous submitted update.
    pub delta_seconds: f32,
    /// Persist beside this atlas and zero-initialize before the first update.
    pub convergence: BufferHandle,
}
pub struct PreparedDdgi {
    plan: Plan,
    tracking: Option<DdgiTracking>,
    upload: Vec<[u8; 4]>,
    ray_bytes: u64,
    volume: DdgiVolume,
    #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
    sdf: bool,
}
#[derive(Clone, Copy)]
pub struct DdgiBuffers {
    /// Two vec4s per world-space material record, addressed by instance custom
    /// index plus the BLAS triangle index. Lambertian hits use
    /// (unit normal, 0) and (linear diffuse reflectance, 0). Metallic-roughness
    /// hits use (unit normal, 1 + perceptual roughness) and (linear base color,
    /// metallic). Each material channel and roughness/metallic is in [0, 1].
    /// For software tracing, upload the entire SdfWorld including this prefix.
    pub world: BufferHandle,
    /// Persistent per-atlas placement state, initialized with DdgiPlacement::initial_data().
    pub placement: BufferHandle,
    /// Capacity is FRAME_BYTES for a fixed grid or DdgiTracking::frame_bytes()
    /// for scrolling. The update publishes one immutable lighting and scheduling snapshot.
    pub frame: BufferHandle,
    pub rays: BufferHandle,
    /// Zero-initialize on reset. Preserved across submissions.
    pub atlas: BufferHandle,
}

#[derive(Default)]
struct Update {
    observation: Option<DdgiObservation>,
    reset_history: bool,
    wet: Option<BufferHandle>,
}

impl PreparedDdgi {
    #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
    pub fn new(
        scene: StaticRayQueryScene,
        placement: &DdgiPlacement,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        if placement.triangles != scene.primitive_count().get() as usize {
            return Err(ShaderImportError::InvalidDescriptor(
                "DDGI surface geometry count",
            ));
        }
        Self::build(Backend::Hardware(&scene), placement, receiver_groups)
    }

    /// Probe seeding uses the supplied reference geometry. Dynamic hit indices
    /// address the manager's fixed-size record table, including unused ranges.
    #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
    pub fn new_managed(
        view: &crate::acceleration::RayTracingSceneView,
        placement: &DdgiPlacement,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        let mut prepared = Self::build(
            Backend::Hardware(&view.binding()),
            placement,
            receiver_groups,
        )?;
        prepared.clear_scene();
        Ok(prepared)
    }

    #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
    fn clear_scene(&mut self) {
        for p in &mut self.plan.programs {
            p.clear_ray_query_scene();
        }
    }

    /// Use the compute path on Vulkan, D3D12 or WebGPU. No acceleration structures, device
    /// addresses or ray query extensions are required by these kernels.
    pub fn new_sdf(
        world: &SdfWorld,
        placement: &DdgiPlacement,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        Self::build(Backend::Sdf(world), placement, receiver_groups)
    }

    /// Test layout limits for the complete DDGI profile before committing to
    /// this route. Runtime and scene allocation failures still propagate.
    #[cfg(feature = "vulkan")]
    pub fn supports_layout_on(&self, runtime: &crate::core::vulkan::VulkanRuntime) -> bool {
        let extent = self
            .tracking
            .map_or(self.volume.image_extent(), DdgiTracking::image_extent);
        extent
            .into_iter()
            .all(|axis| axis <= runtime.max_image_dimension_2d())
            && self
                .plan
                .programs
                .iter()
                .all(|p| runtime.supports_compute_layout(p))
    }

    /// Size for the selected path, including regional guide scratch.
    pub fn ray_bytes(&self) -> u64 {
        self.ray_bytes
    }

    fn build(
        backend: Backend<'_>,
        placement: &DdgiPlacement,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        Self::from_profile(
            Profile::new(backend, placement, receiver_groups)?,
            placement,
        )
    }

    fn from_profile(
        profile: Profile<'_>,
        placement: &DdgiPlacement,
    ) -> Result<Self, ShaderImportError> {
        Ok(Self {
            plan: Plan::prepare(&profile)?,
            tracking: placement.tracking,
            volume: placement.volume,
            ray_bytes: profile.ray_bytes,
            #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
            sdf: profile.sdf(),
            upload: vec![
                [0; 4];
                placement
                    .tracking
                    .map_or(0, |c| c.frame_bytes() as usize / 4)
            ],
        })
    }

    /// Bind a new scene with the same world-record footprint for subsequent Graph passes.
    #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
    pub fn set_scene(&mut self, scene: &StaticRayQueryScene) -> Result<(), ShaderImportError> {
        if self.sdf {
            return Err(ShaderImportError::InvalidDescriptor(
                "cannot bind TLAS to SDF",
            ));
        }
        for program in &mut self.plan.programs {
            if program.uses_ray_query() {
                program.set_ray_query_scene(scene)?;
            }
        }
        Ok(())
    }

    /// Complete batch for runtime preparation. The storage order is private.
    pub fn programs(&self) -> &[ManagedProgram] {
        &self.plan.programs
    }

    /// Retrieve an individual kernel for a custom graph, if used by this profile.
    pub fn program(&self, pass: DdgiPass) -> Option<&ManagedProgram> {
        self.plan.get(pass)
    }

    /// Reserve the update dispatches in the same order as graph recording.
    pub fn update_programs(&self) -> impl Iterator<Item = (&'static str, &ManagedProgram)> {
        self.plan.update_programs()
    }

    /// Reserve publication separately. Several cameras can share one image.
    pub fn publication_program(&self) -> (&'static str, &ManagedProgram) {
        self.plan.entry(&self.plan.publish)
    }

    /// Upload one immutable snapshot for all consumers. Reset the atlas when
    /// replacing its volume or static scene; frame zero discards old history.
    pub fn update(
        &self,
        g: &mut Graph,
        b: DdgiBuffers,
        lighting: DdgiLighting<'_>,
    ) -> Result<(), GraphError> {
        if self.tracking.is_some() {
            return Err(GraphError::invalid_input(
                "camera anchor required for scrolling DDGI",
            ));
        }
        let snapshot = self.volume.frame_bytes(lighting)?;
        g.upload_buffer("DDGI lighting snapshot", b.frame, 0, &snapshot)?;
        self.plan.update(g, b, None, None)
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
        self.update_tracked(g, b, camera, lighting, Update::default())
    }

    pub fn update_observed_camera(
        &mut self,
        g: &mut Graph,
        b: DdgiBuffers,
        camera: DdgiCamera,
        lighting: DdgiLighting<'_>,
        observation: DdgiObservation,
    ) -> Result<(), GraphError> {
        self.update_tracked(
            g,
            b,
            camera,
            lighting,
            Update {
                observation: Some(observation),
                ..Default::default()
            },
        )
    }

    fn update_tracked(
        &mut self,
        g: &mut Graph,
        b: DdgiBuffers,
        camera: DdgiCamera,
        lighting: DdgiLighting<'_>,
        update: Update,
    ) -> Result<(), GraphError> {
        let Update {
            observation,
            reset_history,
            wet,
        } = update;
        let config = self
            .tracking
            .ok_or_else(|| GraphError::invalid_input("prepare a scrolling DDGI layout"))?;
        if config.observes() != observation.is_some() {
            return Err(GraphError::invalid_input(
                "DDGI convergence state does not match layout",
            ));
        }
        // History loss is independent of the application clock. Even
        // consecutive resets must advance a sparse schedule.
        let frame = lighting.frame;
        let reset = frame == 0 || reset_history;
        let snapshot = self.volume.frame_bytes(if reset {
            DdgiLighting {
                frame: 0,
                ..lighting
            }
        } else {
            lighting
        })?;
        self.upload[..FRAME_BYTES as usize / 4]
            .as_flattened_mut()
            .copy_from_slice(&snapshot);
        tracking::schedule(config, camera, frame, reset, &mut self.upload)?;
        if let Some(obs) = observation {
            layout::write_observation(&mut self.upload, config, obs)?;
        }
        g.upload_buffer(
            "DDGI lighting snapshot",
            b.frame,
            0,
            self.upload.as_flattened(),
        )?;
        self.plan
            .update(g, b, observation.map(|obs| obs.convergence), wet)
    }

    pub fn sample(
        &self,
        g: &mut Graph,
        b: DdgiBuffers,
        receivers: BufferHandle,
        samples: BufferHandle,
    ) -> Result<(), GraphError> {
        self.plan
            .record(&self.plan.sample, g, b, Inputs::Sample(receivers, samples))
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
        self.plan
            .record(&self.plan.publish, g, b, Inputs::Publish(view))?;
        Ok(view)
    }
}
