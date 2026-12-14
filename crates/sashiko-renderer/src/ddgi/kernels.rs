//! Reviewed DDGI program definitions. Only used while preparing a volume.
use super::{
    DdgiPass, DdgiPlacement, DdgiTracking, FRAME_BYTES, RECEIVER_BYTES, SdfWorld,
    plan::MAX_BINDINGS,
    tracking::{History as Mode, SdfSchedule},
};
use crate::core::{
    ImageFormat,
    program::{
        BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
        ManagedProgram, ShaderBinaries, ShaderImportError, ShaderStages,
    },
};
use BindingType::{StorageRead as Read, StorageReadWrite as Update, StorageWrite as Write};
use DispatchWorkgroups::Fixed;

pub(super) enum Backend<'a> {
    #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
    Hardware(&'a super::StaticRayQueryScene),
    Sdf(&'a SdfWorld),
}

pub(super) struct Profile<'a> {
    backend: Backend<'a>,
    pub tracking: Option<DdgiTracking>,
    counts: [u32; 3],
    probes: u32,
    updates: u32,
    levels: u32,
    receiver_groups: u32,
    world: u64,
    frame: u64,
    atlas: u64,
    placement: u64,
    pub ray_bytes: u64,
}

impl<'a> Profile<'a> {
    pub fn new(
        backend: Backend<'a>,
        placement: &DdgiPlacement,
        receiver_groups: u32,
    ) -> Result<Self, ShaderImportError> {
        let volume = placement.volume;
        let tracking = placement.tracking;
        let sdf = matches!(backend, Backend::Sdf(_));
        if sdf && tracking.is_some_and(|c| c.observes() && !c.regional()) {
            return Err(ShaderImportError::InvalidDescriptor(
                "SDF requires standard or regional DDGI",
            ));
        }
        let (triangles, world) = match backend {
            #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
            Backend::Hardware(scene) => {
                let triangles = scene.primitive_count().get();
                (triangles, 32 * u64::from(triangles))
            }
            Backend::Sdf(data) => (data.triangle_count() as u32, data.bytes().len() as u64),
        };
        if sdf && placement.triangles != triangles as usize {
            return Err(ShaderImportError::InvalidDescriptor(
                "DDGI surface geometry count",
            ));
        }
        if triangles > u32::MAX / 2 || !(1..=65535).contains(&receiver_groups) {
            return Err(ShaderImportError::InvalidDescriptor(
                "DDGI scene or receiver count",
            ));
        }
        Ok(Self {
            backend,
            tracking,
            counts: volume.counts,
            probes: tracking.map_or(volume.probe_count(), DdgiTracking::probes),
            updates: tracking.map_or(volume.probe_count(), DdgiTracking::updates),
            levels: 1 + u32::from(tracking.is_some_and(|c| c.far.is_some())),
            receiver_groups,
            world,
            frame: tracking.map_or(FRAME_BYTES, DdgiTracking::frame_bytes),
            atlas: tracking.map_or(volume.atlas_bytes(), DdgiTracking::atlas_bytes),
            placement: placement.initial_data().len() as u64,
            ray_bytes: tracking.map_or(volume.ray_bytes(), |c| c.ray_storage(sdf)),
        })
    }

    pub fn compile(
        &self,
        pass: DdgiPass,
    ) -> Result<(ManagedProgram, Box<[Source]>), ShaderImportError> {
        let kernel = Kernel::for_pass(pass, self);
        let program = kernel.import(self)?;
        let inputs = kernel.slots.into_iter().map(|(source, _)| source).collect();
        Ok((program, inputs))
    }

    pub fn sdf(&self) -> bool {
        matches!(self.backend, Backend::Sdf(_))
    }

    fn bytes(&self, source: Source) -> u64 {
        match source {
            Source::World => self.world,
            Source::Frame => self.frame,
            Source::Header => FRAME_BYTES,
            Source::Atlas => self.atlas,
            Source::Placement => self.placement,
            Source::Rays => self.ray_bytes,
            Source::Selection => self.tracking.expect("regional DDGI").selection_bytes(),
            Source::History => self.tracking.expect("tracked DDGI").convergence_bytes(),
            Source::Receivers | Source::Samples => {
                u64::from(self.receiver_groups) * 64 * RECEIVER_BYTES
            }
            Source::Image => 0,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Source {
    World,
    Frame,
    Header,
    Atlas,
    Rays,
    Selection,
    Placement,
    History,
    Receivers,
    Samples,
    Image,
}

struct Kernel {
    shader: &'static str,
    local: [u32; 3],
    groups: DispatchWorkgroups<'static>,
    slots: Vec<(Source, BindingType)>,
    ray_query: bool,
}

fn bytes(name: &str, ext: &str) -> Option<&'static [u8]> {
    include!(concat!(env!("OUT_DIR"), "/ddgi_shaders.rs"))
}

pub(super) fn binaries(name: &str) -> ShaderBinaries<&'static [u8]> {
    // Instrumentation is Vulkan-only. Other backends run the corresponding
    // non-instrumented code and never write the optional counters.
    #[cfg(feature = "vulkan-diagnostics")]
    let base = name.replace("metrics-", "");
    #[cfg(feature = "vulkan-diagnostics")]
    let base = base.as_str();
    #[cfg(not(feature = "vulkan-diagnostics"))]
    let base = name;
    let native = match (bytes(name, "spv"), bytes(base, "dxil")) {
        (Some(vk), Some(dx)) => ShaderBinaries::both(vk, dx).with_d3d12_dispatch_info(),
        (Some(vk), None) => ShaderBinaries::vulkan(vk),
        (None, Some(dx)) => ShaderBinaries::d3d12(dx).with_d3d12_dispatch_info(),
        _ => ShaderBinaries::metadata_only(),
    };
    #[cfg(feature = "webgpu")]
    if let Some(wgsl) = bytes(base, "wgsl") {
        return native.with_webgpu(wgsl, &[]);
    }
    native
}

// Only the selected diagnostic variant enters the build.
macro_rules! instrumented {
    ($base:literal, $metrics:literal) => {{
        #[cfg(feature = "vulkan-diagnostics")]
        {
            $metrics
        }
        #[cfg(not(feature = "vulkan-diagnostics"))]
        {
            $base
        }
    }};
}

impl Kernel {
    fn new(
        shader: &'static str,
        local: u32,
        groups: DispatchWorkgroups<'static>,
        slots: &[(Source, BindingType)],
    ) -> Self {
        Self {
            shader,
            local: [local, 1, 1],
            groups,
            slots: slots.to_vec(),
            ray_query: false,
        }
    }

    // Trace and ADGI pilot/walk kernels optionally write counters in placement storage.
    fn trace(mut self, profile: &Profile<'_>) -> Self {
        self.ray_query = !profile.sdf();
        #[cfg(feature = "vulkan-diagnostics")]
        self.slots.push((Source::Placement, Update));
        self
    }

    fn for_pass(pass: DdgiPass, p: &Profile<'_>) -> Self {
        use DdgiPass::*;
        use Source::*;
        let tracked = p.tracking.is_some();
        let observed = p.tracking.is_some_and(DdgiTracking::observes);
        let regional = p.tracking.is_some_and(DdgiTracking::regional);
        let glossy = p.tracking.is_some_and(DdgiTracking::rough_reflections);
        let stagger = p.sdf()
            && p.tracking
                .is_some_and(|c| c.regional() && c.sdf_schedule == SdfSchedule::Staggered);
        let frame = (Frame, if tracked { Read } else { BindingType::Uniform });
        let header = (Header, BindingType::Uniform);
        let per_slot = Fixed([p.probes.div_ceil(64), 1, 1]);
        let per_level = Fixed([p.levels, 1, 1]);
        match pass {
            Prepare => {
                let shader = if stagger {
                    "sdf-regional-prepare"
                } else if regional {
                    "regional-prepare"
                } else {
                    "prepare"
                };
                let mut k = Self::new(shader, 64, per_slot, &[frame, (Atlas, Update)]);
                if regional {
                    k.slots.extend([(History, Read), (Selection, Write)]);
                }
                k
            }
            Variability => Self::new("variability", 64, per_level, &[frame, (History, Update)]),
            SelectRegional => Self::new(
                if stagger {
                    "sdf-regional-select"
                } else {
                    "regional-select"
                },
                128,
                per_level,
                &[frame, (History, Update), (Selection, Read)],
            ),
            Relocate => Self::relocate(p, frame),
            Commit => {
                let shader = if stagger {
                    "sdf-regional-commit-placement"
                } else if regional {
                    "regional-commit-placement"
                } else if p.tracking.is_some_and(DdgiTracking::adaptive) {
                    "adgi-commit-placement"
                } else if observed {
                    "variability-commit-placement"
                } else if tracked {
                    "tracked-commit-placement"
                } else {
                    "commit-placement"
                };
                let mut k = Self::new(
                    shader,
                    64,
                    per_slot,
                    &[frame, (Atlas, Update), (Placement, Update)],
                );
                if observed {
                    k.slots.push((History, Update));
                }
                k
            }
            Trace | Integrate => Self::lighting(pass, p, frame),
            Sample => {
                let mut k = Self::new(
                    if p.sdf() { "sdf-sample" } else { "sample" },
                    64,
                    Fixed([p.receiver_groups, 1, 1]),
                    &[(Atlas, Read), header, (Receivers, Read), (Samples, Write)],
                );
                if p.sdf() {
                    k.slots.push((World, Read));
                }
                k.ray_query = !p.sdf();
                k
            }
            Publish => Self {
                shader: if glossy {
                    "radiance-publish"
                } else {
                    "publish"
                },
                local: [8, 8, 1],
                groups: if glossy {
                    Fixed([p.probes, 1, 1])
                } else {
                    DispatchWorkgroups::Image2d {
                        group: 0,
                        binding: 2,
                    }
                },
                slots: vec![
                    (Atlas, Read),
                    header,
                    (
                        Image,
                        BindingType::StorageImageWrite(ImageFormat::Rgba16Float),
                    ),
                ],
                ray_query: false,
            },
            Pilot | FilterX | FilterY | Guide | Proxy | StaticWalk | DynamicWalk | DynamicTrace
            | Resolve => Self::adaptive(pass, p),
        }
    }

    fn relocate(p: &Profile<'_>, frame: (Source, BindingType)) -> Self {
        use Source::*;
        let tracked = p.tracking.is_some();
        let shader = match (p.sdf(), tracked) {
            (true, true) => {
                instrumented!("sdf-tracked-relocate", "sdf-tracked-metrics-relocate")
            }
            (true, false) => instrumented!("sdf-relocate", "sdf-metrics-relocate"),
            (false, true) => instrumented!("tracked-relocate", "tracked-metrics-relocate"),
            (false, false) => instrumented!("relocate", "metrics-relocate"),
        };
        // Each 2x2x2 logical block owns at most one probe of the current
        // world-space parity. Keep levels in separate blocks.
        let [x, y, z] = p.counts.map(|n| n.div_ceil(2));
        let mut k = Self::new(
            shader,
            128,
            Fixed([x, y, z * p.levels]),
            &[(World, Read), frame, (Atlas, Read), (Placement, Update)],
        );
        k.ray_query = !p.sdf();
        k
    }

    // Choose a trace and a matching integration kernel as a pair. Distance
    // fields only support fixed, ordinary tracked and regional histories.
    fn lighting(pass: DdgiPass, p: &Profile<'_>, frame: (Source, BindingType)) -> Self {
        use Source::*;
        let (trace, blend) = match (p.sdf(), p.tracking.map(|c| c.history)) {
            (false, None) => (instrumented!("trace", "metrics-trace"), "blend"),
            (true, None) => (instrumented!("sdf-trace", "sdf-metrics-trace"), "sdf-blend"),
            (false, Some(Mode::Standard { sleep: None })) => (
                instrumented!("tracked-trace", "tracked-metrics-trace"),
                "tracked-blend",
            ),
            (true, Some(Mode::Standard { sleep: None })) => (
                instrumented!("sdf-tracked-trace", "sdf-tracked-metrics-trace"),
                "sdf-tracked-blend",
            ),
            (false, Some(Mode::Standard { sleep: Some(_) })) => (
                instrumented!("variability-trace", "variability-metrics-trace"),
                "variability-blend",
            ),
            (false, Some(Mode::Regional { rough_reflections })) => (
                instrumented!("regional-trace", "regional-metrics-trace"),
                if rough_reflections {
                    "regional-radiance-blend"
                } else {
                    "regional-blend"
                },
            ),
            (true, Some(Mode::Regional { rough_reflections })) => (
                instrumented!("sdf-regional-trace", "sdf-regional-metrics-trace"),
                if rough_reflections {
                    "sdf-regional-radiance-blend"
                } else {
                    "sdf-regional-blend"
                },
            ),
            (true, Some(Mode::Standard { sleep: Some(_) })) | (_, Some(Mode::Adaptive { .. })) => {
                unreachable!("profile uses different passes")
            }
        };
        let groups = Fixed([p.updates, 1, 1]);
        let observed = p.tracking.is_some_and(DdgiTracking::observes);
        if pass == DdgiPass::Trace {
            let local = if p.tracking.is_some_and(DdgiTracking::regional) {
                128
            } else {
                64
            };
            let mut k = Self::new(
                trace,
                local,
                groups,
                &[(World, Read), frame, (Atlas, Read), (Rays, Write)],
            );
            if observed {
                k.slots.push((History, Read));
            }
            k.trace(p)
        } else {
            let mut k = Self::new(blend, 64, groups, &[(Rays, Read), (Atlas, Update), frame]);
            if observed {
                k.slots.push((History, Update));
            }
            k
        }
    }

    fn adaptive(pass: DdgiPass, p: &Profile<'_>) -> Self {
        use DdgiPass::*;
        use Source::*;
        let (shader, local) = match pass {
            Pilot => (instrumented!("paper-pilot", "metrics-paper-pilot"), 32),
            FilterX => ("x-paper-guide", 8),
            FilterY => ("y-paper-guide", 8),
            Guide => ("z-paper-guide", 8),
            Proxy => ("paper-proxy", 8),
            StaticWalk => (instrumented!("paper-walk", "metrics-paper-walk"), 64),
            DynamicWalk => ("dynamic-paper-walk", 64),
            DynamicTrace => (instrumented!("paper-dynamic", "metrics-paper-dynamic"), 64),
            Resolve => ("paper-resolve", 64),
            _ => unreachable!("ADGI passes only"),
        };
        let groups = if matches!(pass, StaticWalk | DynamicWalk) {
            p.updates.div_ceil(local)
        } else {
            p.probes
        };
        let groups = Fixed([groups, 1, 1]);
        let cache = (History, Update);
        if matches!(pass, Pilot | StaticWalk | DynamicTrace) {
            Self::new(
                shader,
                local,
                groups,
                &[(World, Read), (Frame, Read), (Atlas, Read), cache],
            )
            .trace(p)
        } else {
            let atlas = if pass == Resolve { Update } else { Read };
            Self::new(
                shader,
                local,
                groups,
                &[(Frame, Read), cache, (Atlas, atlas)],
            )
        }
    }

    #[allow(unsafe_code)]
    fn import(&self, profile: &Profile<'_>) -> Result<ManagedProgram, ShaderImportError> {
        if self.slots.len() > MAX_BINDINGS {
            return Err(ShaderImportError::InvalidDescriptor(
                "DDGI binding capacity",
            ));
        }
        let bindings: Vec<_> = self
            .slots
            .iter()
            .enumerate()
            .map(|(i, &(source, kind))| BindingLayout {
                group: 0,
                binding: i as u32,
                kind,
                min_size: profile.bytes(source),
                stages: ShaderStages::COMPUTE,
            })
            .collect();
        let bytes: Vec<_> = bindings.iter().map(|b| b.min_size).collect();
        let desc = ComputeProgramDescriptor {
            entry: "main",
            workgroup_size: self.local,
            bindings: &bindings,
            dispatch: DispatchContract {
                bytes: &bytes,
                workgroups: self.groups,
            },
            shaders: binaries(self.shader),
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
        // Reviewed shared arrays are static, below 16 KiB including padding
        // (e.g. two 256-entry vec4 ray arrays in standard blend). Backends
        // share the same uniform barrier paths and immutable frame inputs.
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
        // Placement reads the previous atlas. A logical 2x2x2 block has at
        // most one point of each parity. Its scheduling lane is the only
        // writer of that slot's proposal, including after the shared search.
        // Cell table offsets are range-checked beyond all mutable slot records.
        // Commit clears disjoint tiles and uses atomics for shared neighbour
        // dirty flags and convergence wakeups.
        unsafe {
            match (&profile.backend, self.ray_query) {
                #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
                (Backend::Hardware(scene), true) => {
                    ManagedProgram::from_trusted_ray_query_descriptor(desc, (*scene).clone())
                }
                (_, false) => ManagedProgram::from_trusted_owned_descriptor(desc),
                (Backend::Sdf(_), true) => unreachable!("no TLAS for software tracing"),
            }
        }
    }
}
