//! Optional temporal resolve for opaque, scene-linear RGB before tone mapping.
//! Keep a separate history pair per view. Advance it only on successful submission.
//! A camera cut, resize, large exposure cut or lost object correspondence
//! requires a zero previous depth. All inputs must be initialized, even on reset.
use crate::core::{
    capacity::{GraphRequirements, Preparation},
    graph::{Binding, BindingResource, BufferDesc, Graph, GraphError, ImageDesc, ImageHandle},
    program::{ManagedProgram, ShaderImportError},
};
use crate::{pbr::ViewInput, shader_assets::ShaderFormat};

mod archive;
pub use archive::TemporalArchive;
mod atmosphere;
#[cfg(all(test, any(feature = "vulkan", all(windows, feature = "d3d12"))))]
mod atmosphere_gpu;
#[allow(unsafe_code)]
mod geometry;
mod history;
#[allow(unsafe_code)]
mod kernels;
mod programs;
mod sampling;
pub use atmosphere::{Atmosphere, CloudLayer};
pub(crate) use history::History;

/// Current camera geometry plus optional world motion, both on this graph.
#[derive(Clone, Copy)]
pub(crate) struct MotionSources<'a> {
    pub geometry: crate::scene::SceneGeometry<'a>,
    pub breeze: Option<ImageHandle>,
    pub pipeline: Option<&'a crate::pipeline::StandardPipeline>,
    pub water: Option<(super::water::WaterFrame<'a>, super::water::WaterSurface<'a>)>,
    pub world: Option<crate::world::Draw<'a>>,
}

pub use history::MAX_MOTION_VOLUMES;
pub use programs::{CLOUD_MODULE, DOWNSAMPLE_MODULE, MOTION_MODULE, TemporalPrograms};
pub use sampling::TemporalJitter;

const CAMERA: &str = "temporal projection";
const CLOUD_LAYER: &str = "temporal clouds";
const MOTION: &str = "temporal motion";
const HAZE: &str = "aerial perspective";
const HISTORY: &str = "temporal history";
const NEXT: &str = "next temporal history";
const STATISTICS: &str = "temporal statistics";
const NEXT_STATISTICS: &str = "next temporal statistics";
const REDUCE: &str = "Temporal history reduction";
const RESOLVE_PARAMETERS: &str = "Temporal resolve parameters";
const RESOLVE_ROWS: usize = 10;
const RESOLVE_BYTES: u64 = (RESOLVE_ROWS * 16) as u64;
const PASS: &str = "Temporal resolve";
pub const MODULE: &str = "temporal_resolve.comp";

/// A matching world-space surface point at the time this view was rasterized.
/// Use post-deformation positions and the exact projection including any jitter.
#[derive(Clone, Copy, Debug)]
pub struct SurfacePoint {
    pub view: ViewInput,
    pub position: [f32; 3],
}

impl SurfacePoint {
    // Top-origin pixel coordinates and linear eye depth in metres.
    fn project(self, extent: [u32; 2]) -> Option<[f32; 3]> {
        let m = self.view.clip_from_world();
        let [x, y, z] = self.position;
        let clip = |i: usize| m[0][i] * x + m[1][i] * y + m[2][i] * z + m[3][i];
        let w = clip(3);
        let depth = clip(2);
        if !(w > 0. && depth >= 0. && depth <= w && w.is_finite()) {
            return None;
        }
        let pixel = |i: usize| (clip(i) / w + 1.) * 0.5 * extent[i] as f32 - 0.5;
        let eye = self.view.eye();
        let forward = self.view.forward();
        let d = (0..3)
            .map(|i| f64::from(self.position[i] - eye[i]) * forward[i])
            .sum::<f64>() as f32;
        let projected = [pixel(0), pixel(1), d];
        (projected.into_iter().all(f32::is_finite) && d > 0. && d <= 65504.).then_some(projected)
    }

    /// Build the motion/depth texel. XY are offsets from current to previous pixel,
    /// Z is the predicted depth in the previous view, W is current depth.
    /// Pass None for a cut or newly visible geometry without a previous pose.
    pub fn motion(self, previous: Option<Self>, extent: [u32; 2]) -> [f32; 4] {
        let Some([x, y, depth]) = self.project(extent) else {
            return [0.; 4];
        };
        if let Some([px, py, pd]) = previous.and_then(|point| point.project(extent)) {
            let (dx, dy) = (px - x, py - y);
            if dx.abs() <= 65504. && dy.abs() <= 65504. {
                return [dx, dy, pd, depth];
            }
        }
        [0., 0., 0., depth]
    }
}

/// A single generation. Color is RGBA16F, with positive linear eye depth
/// in alpha. Statistics is RGBA8 UNORM and private to the reconstruction
/// algorithm. Neither image can be overwritten while it is sampled.
#[derive(Clone, Copy, Debug)]
pub struct TemporalHistory {
    pub color: ImageHandle,
    pub statistics: ImageHandle,
}

/// Reconstruction cost, independently of render scale and other effects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TemporalQuality {
    /// Bilinear history, compact velocity footprint.
    Performance,
    /// Cubic history reconstruction and full velocity footprint.
    Balanced,
    /// Six-tap reconstruction per axis and an older color buffer for disocclusions.
    #[default]
    High,
}

/// Inputs for one view. Only use an accepted submission as the next history.
#[derive(Clone, Copy, Debug)]
pub struct TemporalInput {
    /// Scene-linear RGB, alpha = current / previous pre-exposure.
    pub scene: ImageHandle,
    /// The RGBA16F motion and depth tuple from [SurfacePoint::motion].
    pub motion: ImageHandle,
    /// Optional RGBA8 UNORM, red = fraction of history to reject. Use for
    /// transparency or rapidly changing effects without surface motion.
    pub reactive: Option<ImageHandle>,
    /// None on first frame, camera cut or other discontinuity.
    pub previous: Option<TemporalHistory>,
    /// Optional retained frame for high-quality disocclusion recovery.
    pub archive: Option<TemporalArchive>,
    pub destination: TemporalHistory,
    /// Projection used for this raster, or None for unjittered input.
    pub jitter: Option<TemporalJitter>,
}

impl TemporalInput {
    fn check(&self, graph: &Graph, quality: TemporalQuality) -> Result<(), GraphError> {
        let TemporalInput {
            scene,
            motion,
            reactive,
            previous,
            destination,
            archive,
            jitter,
        } = *self;
        let desc = graph.image_desc(scene)?;
        let output = graph.image_desc(destination.color)?;
        let render = [desc.width, desc.height];
        let display = [output.width, output.height];
        if jitter.is_some_and(|j| j.render != render || j.display != display)
            || (render != display && jitter.is_none())
            || desc.width > output.width
            || desc.height > output.height
        {
            return Err(GraphError::invalid_input(
                "inconsistent temporal projection or output size",
            ));
        }
        let stats = ImageDesc::rgba8(output.width, output.height);
        if desc != ImageDesc::rgba16_float(desc.width, desc.height)
            || graph.image_desc(motion)? != desc
            || reactive
                .map(|h| graph.image_desc(h))
                .transpose()?
                .is_some_and(|d| d != ImageDesc::rgba8(desc.width, desc.height))
        {
            return Err(GraphError::invalid_input("invalid temporal render buffers"));
        }
        for h in [Some(destination), previous].into_iter().flatten() {
            if graph.image_desc(h.color)? != ImageDesc::rgba16_float(output.width, output.height)
                || graph.image_desc(h.statistics)? != stats
            {
                return Err(GraphError::invalid_input(
                    "invalid temporal history buffers",
                ));
            }
        }
        if let Some(old) = archive
            && (previous.is_none()
                || quality != TemporalQuality::High
                || graph.image_desc(old.color)? != output)
        {
            return Err(GraphError::invalid_input(
                "incompatible retained temporal frame",
            ));
        }
        Ok(())
    }

    fn parameters(&self, quality: TemporalQuality) -> [[[u8; 4]; 4]; RESOLVE_ROWS] {
        let Self {
            previous,
            reactive,
            archive,
            jitter,
            ..
        } = *self;
        let (shift, delta) = jitter.map(|j| (j.offset(), j.delta)).unwrap_or_default();
        let mut rows = [[0.; 4]; RESOLVE_ROWS];
        rows[0] = [shift[0], shift[1], delta[0], delta[1]];
        rows[1][0] = f32::from(previous.is_some());
        rows[1][1] = f32::from(reactive.is_some());
        rows[1][2] = match quality {
            TemporalQuality::Performance => 0.,
            TemporalQuality::Balanced => 1.,
            TemporalQuality::High => 2.,
        };
        if let Some(old) = archive {
            rows[1][3] = old.exposure;
            rows[2..].copy_from_slice(&old.transforms);
        }
        rows.map(|row| row.map(f32::to_le_bytes))
    }
}

/// Immutable program. The host owns the source and history images.
#[derive(Clone)]
pub struct TemporalResolve {
    #[cfg(feature = "quality-capture")]
    capture: bool,
    program: ManagedProgram,
    quality: TemporalQuality,
}

impl TemporalResolve {
    pub fn metadata() -> Self {
        Self {
            program: kernels::metadata(),
            #[cfg(feature = "quality-capture")]
            capture: false,
            quality: TemporalQuality::default(),
        }
    }

    pub fn import(format: ShaderFormat, bytes: &[u8]) -> Result<Self, ShaderImportError> {
        Ok(Self {
            program: kernels::import(format, bytes)?,
            #[cfg(feature = "quality-capture")]
            capture: false,
            quality: TemporalQuality::default(),
        })
    }

    pub fn with_quality(mut self, quality: TemporalQuality) -> Self {
        self.quality = quality;
        self
    }

    /// Reserve projection constants and one dispatch. Image storage and imports belong to the caller.
    pub fn reserve(&self, plan: &mut Preparation) -> Result<(), GraphError> {
        plan.reserve_buffer(
            BufferDesc {
                size: RESOLVE_BYTES,
            },
            1,
        )?;
        plan.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            upload_bytes: RESOLVE_BYTES as usize,
            name_bytes: 2 * RESOLVE_PARAMETERS.len(),
            ..Default::default()
        })?;
        plan.reserve_dispatch(PASS, &self.program)
    }

    /// Resolve at fixed pixel centres. The output may feed post-processing
    /// and be exported for the next frame without a copy.
    pub fn record(&self, graph: &mut Graph, input: TemporalInput) -> Result<(), GraphError> {
        self.record_inner(
            graph,
            input,
            #[cfg(feature = "quality-capture")]
            None,
        )
    }

    fn record_inner(
        &self,
        graph: &mut Graph,
        input: TemporalInput,
        #[cfg(feature = "quality-capture")] decision: Option<ImageHandle>,
    ) -> Result<(), GraphError> {
        input.check(graph, self.quality)?;
        let params = input.parameters(self.quality);
        let TemporalInput {
            scene,
            motion,
            reactive,
            previous,
            destination,
            archive,
            ..
        } = input;
        // A sampled slot must remain bound even if the uniform disables it.
        let prior = previous.unwrap_or(TemporalHistory {
            color: scene,
            statistics: scene,
        });
        let buffer = graph.buffer(
            RESOLVE_PARAMETERS,
            BufferDesc {
                size: RESOLVE_BYTES,
            },
        )?;
        graph.upload_buffer(
            RESOLVE_PARAMETERS,
            buffer,
            0,
            params.as_flattened().as_flattened(),
        )?;
        let image = |group, binding, handle| -> Result<Binding, GraphError> {
            Ok(Binding {
                group,
                binding,
                resource: BindingResource::ImageView(graph.image_view(handle, 0, 0)?),
            })
        };
        let bindings = [
            image(0, 0, scene)?,
            image(0, 1, motion)?,
            image(0, 2, prior.color)?,
            image(0, 3, prior.statistics)?,
            image(0, 4, reactive.unwrap_or(scene))?,
            Binding {
                group: 0,
                binding: 5,
                resource: BindingResource::Buffer {
                    buffer,
                    offset: 0,
                    size: RESOLVE_BYTES,
                },
            },
            image(0, 6, archive.map_or(scene, |a| a.color))?,
            image(1, 0, destination.color)?,
            image(1, 1, destination.statistics)?,
        ];
        #[cfg(feature = "quality-capture")]
        if let Some(output) = decision {
            let [a, b, c, d, e, f, g, h, i] = bindings;
            graph.dispatch(
                PASS,
                &self.program,
                &[a, b, c, d, e, f, g, h, i, image(1, 2, output)?],
            )?;
            return Ok(());
        }
        graph.dispatch(PASS, &self.program, &bindings)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pbr::Projection;

    #[test]
    fn projection_accounts_for_object_motion_camera_motion_and_cuts() {
        let point = |eye: f32, x: f32, z: f32| SurfacePoint {
            view: ViewInput::new(
                [
                    [1., 0., 0., 0.],
                    [0., 1., 0., 0.],
                    [0., 0., 1., 0.],
                    [-eye, 0., -1., 1.],
                ],
                [eye, 0., 0.],
                [0., 0., 1.],
                [1., 2.],
                Projection::Orthographic,
            )
            .unwrap(),
            position: [x, 0., z],
        };
        let now = point(0.25, 0.5, 1.5);
        let jitter = |frame| SurfacePoint {
            view: TemporalJitter::new([8, 4], [8, 4], frame)
                .unwrap()
                .project(now.view)
                .unwrap(),
            ..now
        };
        assert_eq!(
            jitter(1).motion(Some(jitter(0)), [8, 4]),
            [0.125, -0.375, 1.5, 1.5]
        );
        assert_eq!(
            jitter(8).motion(Some(jitter(0)), [8, 4]),
            [0., 0., 1.5, 1.5]
        );
        assert_eq!(
            now.motion(Some(point(0., 0., 1.25)), [8, 4]),
            [-1., 0., 1.25, 1.5]
        );
        assert_eq!(
            now.motion(Some(point(0., 0.5, 1.5)), [8, 4]),
            [1., 0., 1.5, 1.5]
        );
        assert_eq!(now.motion(None, [8, 4]), [0., 0., 0., 1.5]);
        assert_eq!(
            now.motion(Some(point(0., 0.5, -1.)), [8, 4]),
            [0., 0., 0., 1.5]
        );
    }
}
