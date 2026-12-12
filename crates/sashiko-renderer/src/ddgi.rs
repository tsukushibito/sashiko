//! DDGI using opaque hardware ray queries or compute distance fields.
//! Coordinates are Y-up. Results are linear RGB irradiance divided by pi.
mod adaptive;
mod placement;
mod route;
pub use crate::ddgi_sdf::{SdfGrid, SdfPose, SdfWorld};
pub use placement::DdgiPlacement;
pub use route::{DdgiPath, DdgiSelection, DdgiTraceMode};
mod tracking;
mod volume;
pub use tracking::{DdgiCamera, DdgiTracking};
pub use volume::{DdgiPanel, DdgiVolume, MAX_PANELS, PROBE_TEXELS, RAYS_PER_PROBE};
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
    pub sun: crate::pbr::Sun,
    /// The shared snapshot holds up to eight local emitters, including explicit panels.
    pub lights: &'a [crate::pbr::LocalLight],
    /// Additional authored two-sided emitters for ray-only scenes.
    pub panels: &'a [DdgiPanel],
}
impl<'a> DdgiLighting<'a> {
    pub fn from_scene(
        frame: u32,
        seed: u32,
        sky: [f32; 3],
        scene: crate::pipeline::SceneInput<'a>,
    ) -> Self {
        Self {
            frame,
            seed,
            sky,
            sun: scene.sun,
            lights: scene.lights,
            panels: &[],
        }
    }
    pub fn from_panels(frame: u32, seed: u32, sky: [f32; 3], panels: &'a [DdgiPanel]) -> Self {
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
    programs: Vec<ManagedProgram>,
    tracking: Option<DdgiTracking>,
    upload: Vec<[u8; 4]>,
    placement_bytes: u64,
    ray_bytes: u64,
    atlas_bytes: u64,
    volume: DdgiVolume,
    world_bytes: u64,
    sdf: bool,
    receiver_bytes: u64,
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
    pub fn new(
        scene: StaticRayQueryScene,
        placement: &DdgiPlacement,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        Self::build(Some(scene), None, placement, receiver_groups)
    }

    /// Use an ordinary Vulkan runtime. No acceleration structures, device
    /// addresses or ray query extensions are required by these kernels.
    pub fn new_sdf(
        world: &SdfWorld,
        placement: &DdgiPlacement,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        Self::build(None, Some(world), placement, receiver_groups)
    }
    /// Test layout limits for the complete DDGI profile before committing to
    /// this route. Runtime and scene allocation failures still propagate.
    pub fn supports_layout_on(&self, runtime: &crate::core::vulkan::VulkanRuntime) -> bool {
        let extent = self
            .tracking
            .map_or(self.volume.image_extent(), DdgiTracking::image_extent);
        extent
            .into_iter()
            .all(|axis| axis <= runtime.max_image_dimension_2d())
            && self
                .programs
                .iter()
                .all(|p| runtime.supports_compute_layout(p))
    }

    /// Size for the selected path, including regional guide scratch.
    pub fn ray_bytes(&self) -> u64 {
        self.ray_bytes
    }

    #[allow(unsafe_code)]
    fn build(
        scene: Option<StaticRayQueryScene>,
        world: Option<&SdfWorld>,
        placement: &DdgiPlacement,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        let sdf = world.is_some();
        let volume = placement.volume;
        let tracking = placement.tracking;
        let placement_bytes = placement.initial_data().len() as u64;
        if sdf && tracking.is_some_and(|c| c.adgi || c.variability.is_some()) {
            return Err(ShaderImportError::InvalidDescriptor(
                "SDF requires standard or regional DDGI",
            ));
        }
        let triangles = match (scene.as_ref(), world) {
            (Some(scene), None) => scene.primitive_count().get(),
            (None, Some(world)) => world.triangle_count() as u32,
            _ => return Err(ShaderImportError::InvalidDescriptor("DDGI scene")),
        };
        if placement.triangles != triangles as usize {
            return Err(ShaderImportError::InvalidDescriptor(
                "DDGI surface geometry count",
            ));
        }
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
        let ray_bytes = if sdf && tracking.is_some_and(|c| c.regional) {
            (160 * 32 * u64::from(updates)).max(8 * u64::from(probes))
        } else {
            ray_bytes
        };
        if triangles > u32::MAX / 2 || !(1..=65535).contains(&receiver_groups) {
            return Err(ShaderImportError::InvalidDescriptor(
                "DDGI scene or receiver count",
            ));
        }
        let world_bytes = world.map_or(32 * u64::from(triangles), |w| w.bytes().len() as u64);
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
            // bordered tiles and receivers. Tracked blend validates both directions of
            // the slot/lane map before scattering; even forged bytes cannot alias
            // two workgroups. Scene IDs are bounded by the static TLAS contract.
            // Software traversal checks the pose table, slot, triangle and
            // material indices against the bound SSBO even for forged contents.
            // Its regional rows cover 144 ray records plus 6 guide records.
            // Trace uses finite ray origins and intervals. Blend shares the old placement
            // within its workgroup and publishes borders after all interior writes.
            // Publication checks its image extent and source indices. ADGI
            // checks the grid and cache extent before indexing a probe. Pilot
            // records and chain states have unique writers. Adaptive samples
            // that hit the same directional texel serialize their FP32 updates
            // with a 32-bit atomic count/lock word.
            // The guide reads a frozen feedback mip. Dispatch boundaries order
            // filtering, selection, sampling, resolution and future readers.
            // Regional preparation writes one selection key per physical slot into
            // ray scratch. Selection owns one disjoint header per cascade. Commit
            // applies the cutoff per slot before tracing overwrites the scratch.
            // A scheduled probe has one blend writer, and its guide is frozen across trace.
            // Placement reads the previous atlas and writes one proposal per slot.
            // Cell table offsets are range-checked beyond all mutable slot records.
            // Commit clears disjoint tiles and uses atomics for shared neighbour
            // dirty flags and convergence wakeups.
            unsafe {
                match scene {
                    Some(scene) => ManagedProgram::from_trusted_ray_query_descriptor(desc, scene),
                    None => ManagedProgram::from_trusted_owned_descriptor(desc),
                }
            }
        };
        let convergence_bytes = tracking.map_or(0, DdgiTracking::convergence_bytes);
        let observed = convergence_bytes != 0;
        let mut trace_slots = vec![
            (Read, world_bytes),
            (frame_binding, full_frame),
            (Read, atlas_bytes),
            (Write, ray_bytes),
        ];
        let mut blend_slots = vec![
            (Read, ray_bytes),
            (Update, atlas_bytes),
            (frame_binding, full_frame),
        ];
        if observed {
            trace_slots.push((Read, convergence_bytes));
            blend_slots.push((Update, convergence_bytes));
        }
        const METRICS: usize = cfg!(feature = "vulkan-diagnostics") as usize;
        if METRICS != 0 {
            trace_slots.push((Update, placement_bytes));
        }
        let regional = tracking.is_some_and(|v| v.regional);
        let stagger_sdf = sdf && tracking.is_some_and(|c| c.regional && !c.sdf_reference);
        let reflections = tracking.is_some_and(|v| v.rough_reflections);
        let adaptive = tracking.is_some_and(|v| v.adgi);
        let paper = |stage: &adaptive::Stage| {
            let cache = (Update, convergence_bytes);
            let workgroups = if stage.walks {
                updates.div_ceil(stage.local)
            } else {
                probes
            };
            let atlas = (
                if stage.index == adaptive::RESOLVE.index {
                    Update
                } else {
                    Read
                },
                atlas_bytes,
            );
            let ray_slots = [
                (Read, world_bytes),
                (Read, full_frame),
                atlas,
                cache,
                (Update, placement_bytes),
            ];
            let other_slots = [(Read, full_frame), cache, atlas];
            let shader = stage.shader;
            #[cfg(feature = "vulkan-diagnostics")]
            let shader: &[u8] = match stage.index {
                0 => include_bytes!("../shaders/ddgi/metrics-paper-walk.spv"),
                6 => include_bytes!("../shaders/ddgi/metrics-paper-pilot.spv"),
                12 => include_bytes!("../shaders/ddgi/metrics-paper-dynamic.spv"),
                _ => shader,
            };
            make(
                shader,
                [stage.local, 1, 1],
                DispatchWorkgroups::Fixed([workgroups, 1, 1]),
                if stage.traces {
                    &ray_slots[..4 + METRICS]
                } else {
                    &other_slots[..]
                },
                if stage.traces { scene.clone() } else { None },
            )
        };
        let mut programs = vec![
            if adaptive {
                paper(&adaptive::STATIC)?
            } else {
                make(
                    if sdf {
                        match (regional, tracking.is_some(), METRICS != 0) {
                            (true, _, true) => {
                                include_bytes!("../shaders/ddgi/sdf-regional-metrics-trace.spv")
                            }
                            (true, _, false) => {
                                include_bytes!("../shaders/ddgi/sdf-regional-trace.spv")
                            }
                            (_, true, true) => {
                                include_bytes!("../shaders/ddgi/sdf-tracked-metrics-trace.spv")
                            }
                            (_, true, false) => {
                                include_bytes!("../shaders/ddgi/sdf-tracked-trace.spv")
                            }
                            (_, false, true) => {
                                include_bytes!("../shaders/ddgi/sdf-metrics-trace.spv")
                            }
                            (_, false, false) => include_bytes!("../shaders/ddgi/sdf-trace.spv"),
                        }
                    } else if regional && METRICS != 0 {
                        include_bytes!("../shaders/ddgi/regional-metrics-trace.spv")
                    } else if regional {
                        include_bytes!("../shaders/ddgi/regional-trace.spv")
                    } else if METRICS != 0 && observed {
                        include_bytes!("../shaders/ddgi/variability-metrics-trace.spv")
                    } else if METRICS != 0 && tracking.is_some() {
                        include_bytes!("../shaders/ddgi/tracked-metrics-trace.spv")
                    } else if METRICS != 0 {
                        include_bytes!("../shaders/ddgi/metrics-trace.spv")
                    } else if observed {
                        include_bytes!("../shaders/ddgi/variability-trace.spv")
                    } else if tracking.is_some() {
                        include_bytes!("../shaders/ddgi/tracked-trace.spv")
                    } else {
                        include_bytes!("../shaders/ddgi/trace.spv")
                    },
                    [if regional { 128 } else { 64 }, 1, 1],
                    DispatchWorkgroups::Fixed([updates, 1, 1]),
                    &trace_slots,
                    scene.clone(),
                )?
            },
            if adaptive {
                paper(&adaptive::RESOLVE)?
            } else {
                make(
                    if sdf && reflections {
                        include_bytes!("../shaders/ddgi/sdf-regional-radiance-blend.spv")
                    } else if sdf && regional {
                        include_bytes!("../shaders/ddgi/sdf-regional-blend.spv")
                    } else if sdf && tracking.is_some() {
                        include_bytes!("../shaders/ddgi/sdf-tracked-blend.spv")
                    } else if sdf {
                        include_bytes!("../shaders/ddgi/sdf-blend.spv")
                    } else if reflections {
                        include_bytes!("../shaders/ddgi/regional-radiance-blend.spv")
                    } else if regional {
                        include_bytes!("../shaders/ddgi/regional-blend.spv")
                    } else if observed {
                        include_bytes!("../shaders/ddgi/variability-blend.spv")
                    } else if tracking.is_some() {
                        include_bytes!("../shaders/ddgi/tracked-blend.spv")
                    } else {
                        include_bytes!("../shaders/ddgi/blend.spv")
                    },
                    [64, 1, 1],
                    DispatchWorkgroups::Fixed([updates, 1, 1]),
                    &blend_slots,
                    None,
                )?
            },
            make(
                if sdf {
                    include_bytes!("../shaders/ddgi/sdf-sample.spv")
                } else {
                    include_bytes!("../shaders/ddgi/sample.spv")
                },
                [64, 1, 1],
                DispatchWorkgroups::Fixed([receiver_groups, 1, 1]),
                &[
                    (Read, atlas_bytes),
                    (BindingType::Uniform, FRAME_BYTES),
                    (Read, receiver_bytes),
                    (Write, receiver_bytes),
                    (Read, world_bytes),
                ][..4 + usize::from(sdf)],
                scene.clone(),
            )?,
            make(
                if reflections {
                    include_bytes!("../shaders/ddgi/radiance-publish.spv")
                } else {
                    include_bytes!("../shaders/ddgi/publish.spv")
                },
                [8, 8, 1],
                if reflections {
                    DispatchWorkgroups::Fixed([probes, 1, 1])
                } else {
                    DispatchWorkgroups::Image2d {
                        group: 0,
                        binding: 2,
                    }
                },
                &[
                    (Read, atlas_bytes),
                    (BindingType::Uniform, FRAME_BYTES),
                    (BindingType::StorageImageWrite(ImageFormat::Rgba16Float), 0),
                ],
                None,
            )?,
        ];
        if let Some(config) = tracking {
            let slots = [
                (Read, full_frame),
                (Update, atlas_bytes),
                (Read, convergence_bytes),
                (Write, config.selection_bytes()),
            ];
            programs.push(make(
                if stagger_sdf {
                    include_bytes!("../shaders/ddgi/sdf-regional-prepare.spv")
                } else if regional {
                    include_bytes!("../shaders/ddgi/regional-prepare.spv")
                } else {
                    include_bytes!("../shaders/ddgi/prepare.spv")
                },
                [64, 1, 1],
                DispatchWorkgroups::Fixed([probes.div_ceil(64), 1, 1]),
                &slots[..if regional { 4 } else { 2 }],
                None,
            )?);
        }
        if let Some(config) = tracking.filter(|_| observed) {
            let slots = [
                (Read, full_frame),
                (Update, convergence_bytes),
                (Read, config.selection_bytes()),
            ];
            programs.push(make(
                if stagger_sdf {
                    include_bytes!("../shaders/ddgi/sdf-regional-select.spv")
                } else if regional {
                    include_bytes!("../shaders/ddgi/regional-select.spv")
                } else {
                    include_bytes!("../shaders/ddgi/variability.spv")
                },
                [if regional { 128 } else { 64 }, 1, 1],
                DispatchWorkgroups::Fixed([1 + u32::from(config.far.is_some()), 1, 1]),
                &slots[..if regional { 3 } else { 2 }],
                None,
            )?);
        }
        if adaptive {
            for stage in &adaptive::STAGES {
                programs.push(paper(stage)?);
            }
        }
        let placement_groups = DispatchWorkgroups::Fixed([probes.div_ceil(64), 1, 1]);
        programs.push(make(
            if sdf {
                match (tracking.is_some(), METRICS != 0) {
                    (true, true) => {
                        include_bytes!("../shaders/ddgi/sdf-tracked-metrics-relocate.spv")
                    }
                    (true, false) => include_bytes!("../shaders/ddgi/sdf-tracked-relocate.spv"),
                    (false, true) => include_bytes!("../shaders/ddgi/sdf-metrics-relocate.spv"),
                    (false, false) => include_bytes!("../shaders/ddgi/sdf-relocate.spv"),
                }
            } else {
                match (tracking.is_some(), cfg!(feature = "vulkan-diagnostics")) {
                    (true, true) => include_bytes!("../shaders/ddgi/tracked-metrics-relocate.spv"),
                    (false, true) => include_bytes!("../shaders/ddgi/metrics-relocate.spv"),
                    (true, false) => include_bytes!("../shaders/ddgi/tracked-relocate.spv"),
                    (false, false) => include_bytes!("../shaders/ddgi/relocate.spv"),
                }
            },
            [if sdf { 128 } else { 64 }, 1, 1],
            if sdf {
                // A 2x2x2 block contains at most one probe of the current
                // placement parity. Keep adjacent levels in separate blocks.
                let [x, y, z] = volume.counts.map(|n| n.div_ceil(2));
                let levels = probes / volume.probe_count();
                DispatchWorkgroups::Fixed([x, y, z * levels])
            } else {
                placement_groups
            },
            &[
                (Read, world_bytes),
                (frame_binding, full_frame),
                (Read, atlas_bytes),
                (Update, placement_bytes),
            ],
            scene,
        )?);
        let mut commit_slots = vec![
            (frame_binding, full_frame),
            (Update, atlas_bytes),
            (Update, placement_bytes),
        ];
        if observed {
            commit_slots.push((Update, convergence_bytes));
        }
        programs.push(make(
            if stagger_sdf {
                include_bytes!("../shaders/ddgi/sdf-regional-commit-placement.spv")
            } else if regional {
                include_bytes!("../shaders/ddgi/regional-commit-placement.spv")
            } else if adaptive {
                include_bytes!("../shaders/ddgi/adgi-commit-placement.spv")
            } else if observed {
                include_bytes!("../shaders/ddgi/variability-commit-placement.spv")
            } else if tracking.is_some() {
                include_bytes!("../shaders/ddgi/tracked-commit-placement.spv")
            } else {
                include_bytes!("../shaders/ddgi/commit-placement.spv")
            },
            [64, 1, 1],
            placement_groups,
            &commit_slots,
            None,
        )?);
        Ok(Self {
            volume,
            programs,
            tracking,
            ray_bytes,
            placement_bytes,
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
            sdf,
            receiver_bytes,
        })
    }

    /// Bind a new scene with the same world-record footprint for subsequent Graph passes.
    pub fn set_scene(&mut self, scene: &StaticRayQueryScene) -> Result<(), ShaderImportError> {
        if self.sdf {
            return Err(ShaderImportError::InvalidDescriptor(
                "cannot bind TLAS to SDF",
            ));
        }
        for program in &mut self.programs {
            if program.uses_ray_query() {
                program.set_ray_query_scene(scene)?;
            }
        }
        Ok(())
    }

    pub fn programs(&self) -> &[ManagedProgram] {
        &self.programs
    }

    fn reduction_name(&self) -> &'static str {
        if self.tracking.is_some_and(|config| config.regional) {
            "select regional DDGI updates"
        } else {
            "reduce DDGI probe variability"
        }
    }

    /// Dispatches recorded by an update, in execution order. Use these
    /// names and contracts when reserving a renderer's frame working set.
    pub fn update_programs(&self) -> impl Iterator<Item = (&'static str, &ManagedProgram)> {
        let placement = self.programs.len() - 2;
        let regional = self.tracking.is_some_and(|config| config.regional);
        [
            (5, self.reduction_name(), placement > 5 && !regional),
            (4, "prepare DDGI slots", placement > 4),
            (5, self.reduction_name(), regional),
            (placement, "evaluate DDGI placement", true),
            (placement + 1, "commit DDGI placement", true),
        ]
        .into_iter()
        .filter(|entry| entry.2)
        .chain(
            adaptive::ordered()
                .filter(move |_| placement > 6)
                .map(|s| (s.index, s.name, true)),
        )
        .chain(
            [
                (0, "trace DDGI rays", placement <= 6),
                (1, "integrate DDGI probes", placement <= 6),
            ]
            .into_iter()
            .filter(|entry| entry.2),
        )
        .map(|(i, name, _)| (name, &self.programs[i]))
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
        self.record(g, b, FRAME_BYTES, None)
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
        self.update_tracked(g, b, camera, lighting, None)
    }

    pub fn update_observed_camera(
        &mut self,
        g: &mut Graph,
        b: DdgiBuffers,
        camera: DdgiCamera,
        lighting: DdgiLighting<'_>,
        observation: DdgiObservation,
    ) -> Result<(), GraphError> {
        self.update_tracked(g, b, camera, lighting, Some(observation))
    }

    fn update_tracked(
        &mut self,
        g: &mut Graph,
        b: DdgiBuffers,
        camera: DdgiCamera,
        lighting: DdgiLighting<'_>,
        observation: Option<DdgiObservation>,
    ) -> Result<(), GraphError> {
        let config = self
            .tracking
            .ok_or_else(|| GraphError::invalid_input("prepare a scrolling DDGI layout"))?;
        if config.observes() != observation.is_some() {
            return Err(GraphError::invalid_input(
                "DDGI convergence state does not match layout",
            ));
        }
        let snapshot = self.volume.frame_bytes(lighting)?;
        self.upload[..FRAME_BYTES as usize / 4]
            .as_flattened_mut()
            .copy_from_slice(&snapshot);
        tracking::schedule(config, camera, lighting.frame, &mut self.upload)?;
        if let Some(obs) = observation {
            if !obs.delta_seconds.is_finite() || obs.delta_seconds <= 0. {
                return Err(GraphError::invalid_input("DDGI time step"));
            }
            let tail = self.upload.len() - 177;
            let (frame, key) = self.upload.split_at_mut(tail);
            // Exact equality avoids missed wakeups caused by hash collisions.
            key[..132].copy_from_slice(&frame[16..148]); // sky and all local emitters
            key[132..136].copy_from_slice(&frame[4..8]); // near origin
            key[166..174].copy_from_slice(&frame[148..156]); // directional light and punctual count
            key[136..140].copy_from_slice(&frame[156..160]); // far origin
            key[140] = frame[2]; // seed
            key[141] = frame[15]; // panel count
            key[142] = obs.scene_revision.to_le_bytes();
            for (dst, &value) in key[143..159]
                .iter_mut()
                .zip(obs.view_projection.as_flattened())
            {
                if !value.is_finite() {
                    return Err(GraphError::invalid_input("DDGI view projection"));
                }
                *dst = value.to_le_bytes();
            }
            key[160] = config.budgets[0].to_le_bytes();
            key[161] = config.updates().to_le_bytes();
            key[162] = u32::from(config.adgi).to_le_bytes();
            key[163] = obs.delta_seconds.to_le_bytes();
            if config.adgi {
                key[164] = config.chain_samples.to_le_bytes();
            }
            key[176] = config.variability.unwrap_or(-1.).to_le_bytes();
        }
        let bytes = config.frame_bytes();
        g.upload_buffer(
            "DDGI lighting snapshot",
            b.frame,
            0,
            self.upload.as_flattened(),
        )?;
        if let Some(obs) = observation.filter(|_| config.regional) {
            let state = |binding| slot(binding, obs.convergence, config.convergence_bytes());
            let scratch = |binding| slot(binding, b.rays, config.selection_bytes());
            g.dispatch(
                "prepare DDGI slots",
                &self.programs[4],
                &[
                    slot(0, b.frame, bytes),
                    slot(1, b.atlas, self.atlas_bytes),
                    state(2),
                    scratch(3),
                ],
            )?;
            g.dispatch(
                self.reduction_name(),
                &self.programs[5],
                &[slot(0, b.frame, bytes), state(1), scratch(2)],
            )?;
        } else {
            if let Some(obs) = observation {
                g.dispatch(
                    self.reduction_name(),
                    &self.programs[5],
                    &[
                        slot(0, b.frame, bytes),
                        slot(1, obs.convergence, config.convergence_bytes()),
                    ],
                )?;
            }
            g.dispatch(
                "prepare DDGI slots",
                &self.programs[4],
                &[slot(0, b.frame, bytes), slot(1, b.atlas, self.atlas_bytes)],
            )?;
        }
        self.record(
            g,
            b,
            bytes,
            observation.map(|obs| (obs.convergence, config.convergence_bytes())),
        )
    }

    fn record(
        &self,
        g: &mut Graph,
        b: DdgiBuffers,
        frame_bytes: u64,
        convergence: Option<(BufferHandle, u64)>,
    ) -> Result<(), GraphError> {
        let placement = self.programs.len() - 2;
        g.dispatch(
            "evaluate DDGI placement",
            &self.programs[placement],
            &[
                slot(0, b.world, self.world_bytes),
                slot(1, b.frame, frame_bytes),
                slot(2, b.atlas, self.atlas_bytes),
                slot(3, b.placement, self.placement_bytes),
            ],
        )?;
        let mut commit = [
            slot(0, b.frame, frame_bytes),
            slot(1, b.atlas, self.atlas_bytes),
            slot(2, b.placement, self.placement_bytes),
            slot(3, b.placement, self.placement_bytes),
        ];
        if let Some((buffer, size)) = convergence {
            commit[3] = slot(3, buffer, size);
        }
        g.dispatch(
            "commit DDGI placement",
            &self.programs[placement + 1],
            &commit[..3 + usize::from(convergence.is_some())],
        )?;
        g.export_buffer(b.placement)?;
        let mut trace = [
            slot(0, b.world, self.world_bytes),
            slot(1, b.frame, frame_bytes),
            slot(2, b.atlas, self.atlas_bytes),
            slot(3, b.rays, self.ray_bytes),
            slot(4, b.rays, self.ray_bytes),
            slot(5, b.placement, self.placement_bytes),
        ];
        let mut blend = [
            slot(0, b.rays, self.ray_bytes),
            slot(1, b.atlas, self.atlas_bytes),
            slot(2, b.frame, frame_bytes),
            slot(3, b.rays, self.ray_bytes),
        ];
        let extra = usize::from(convergence.is_some());
        const METRICS: usize = cfg!(feature = "vulkan-diagnostics") as usize;
        if METRICS != 0 && extra == 0 {
            trace[4] = slot(4, b.placement, self.placement_bytes);
        }
        if let Some((buffer, size)) = convergence {
            trace[4] = slot(4, buffer, size);
            blend[3] = slot(3, buffer, size);
        }
        if let Some((buffer, size)) =
            convergence.filter(|_| self.tracking.is_some_and(|config| config.adgi))
        {
            let simple = [
                slot(0, b.frame, frame_bytes),
                slot(1, buffer, size),
                slot(2, b.atlas, self.atlas_bytes),
            ];
            let tracing = [
                slot(0, b.world, self.world_bytes),
                slot(1, b.frame, frame_bytes),
                slot(2, b.atlas, self.atlas_bytes),
                slot(3, buffer, size),
                slot(4, b.placement, self.placement_bytes),
            ];
            for stage in adaptive::ordered() {
                let bindings = if stage.traces {
                    &tracing[..4 + METRICS]
                } else {
                    &simple[..]
                };
                g.dispatch(stage.name, &self.programs[stage.index], bindings)?;
            }
            return Ok(());
        }
        g.dispatch(
            "trace DDGI rays",
            &self.programs[0],
            &trace[..4 + extra + METRICS],
        )?;
        g.dispatch(
            "integrate DDGI probes",
            &self.programs[1],
            &blend[..3 + extra],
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
                slot(4, b.world, self.world_bytes),
            ][..4 + usize::from(self.sdf)],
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
