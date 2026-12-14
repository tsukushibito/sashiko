//! Optional temporal resolve for opaque, scene-linear RGB before tone mapping.
//! Keep a separate history pair per view. Advance it only on successful submission.
//! A camera cut, resize, large exposure cut or lost object correspondence
//! requires a zero previous depth. All inputs must be initialized, even on reset.
use crate::{pbr::ViewInput, shader_assets::ShaderFormat};
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation},
    graph::{Binding, BindingResource, BufferDesc, Graph, GraphError, ImageDesc, ImageHandle},
    program::{ManagedProgram, ShaderImportError},
};

mod atmosphere;
#[cfg(all(test, any(feature = "vulkan", all(windows, feature = "d3d12"))))]
mod atmosphere_gpu;
#[allow(unsafe_code)]
mod geometry;
pub use geometry::MotionId;
mod history;
#[allow(unsafe_code)]
mod program;
pub use atmosphere::{Atmosphere, CloudLayer};
pub(crate) use history::History;
pub use history::{MAX_MOTION_VOLUMES, MOTION_MODULE, TemporalPrograms};

const OFFSETS: &str = "Temporal projection offsets";
const OFFSET_BYTES: u64 = 16;
const PASS: &str = "Temporal resolve";
pub const MODULE: &str = "temporal_resolve.comp";

fn jitter(frame: u64) -> [f32; 2] {
    [
        [-0.125, -0.375],
        [0.375, -0.125],
        [-0.375, 0.125],
        [0.125, 0.375],
    ][(frame % 4) as usize]
}

fn projection_offsets(frame: u64) -> ([f32; 2], [f32; 2]) {
    let current = jitter(frame);
    let previous = jitter(frame.wrapping_sub(1));
    (
        current,
        [previous[0] - current[0], previous[1] - current[1]],
    )
}

/// Apply a centred four-sample pattern to the original (unjittered) camera.
/// Use the same index when retrying submission. Keep the stable view for culling
/// with a suitable guard band and for fitting shadow cascades.
pub fn jittered_view(
    view: ViewInput,
    extent: [u32; 2],
    frame: u64,
) -> Result<ViewInput, GraphError> {
    use crate::pbr::Projection;
    if extent.contains(&0) {
        return Err(GraphError::invalid_input("empty temporal viewport"));
    }
    let [dx, dy] = jitter(frame);
    let mut matrix = view.clip_from_world();
    for column in &mut matrix {
        column[0] += column[3] * 2. * dx / extent[0] as f32;
        column[1] += column[3] * 2. * dy / extent[1] as f32;
    }
    let projection = match view.projection() {
        Projection::Orthographic => Projection::Orthographic,
        _ => Projection::Perspective,
    };
    let mut result = ViewInput::new(
        matrix,
        view.eye(),
        view.forward(),
        view.near_far(),
        projection,
    )?;
    result.indirect_shadows = view.indirect_shadows;
    result.pre_exposure = view.pre_exposure;
    Ok(result)
}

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

/// Immutable program. The host owns all four RGBA16F images, including both
/// generations of history, so a frame never overwrites its own input.
#[derive(Clone)]
pub struct TemporalResolve(ManagedProgram);

impl TemporalResolve {
    pub fn metadata() -> Self {
        Self(program::metadata())
    }

    pub fn import(format: ShaderFormat, bytes: &[u8]) -> Result<Self, ShaderImportError> {
        program::import(format, bytes).map(Self)
    }

    /// Reserve projection constants and one dispatch. Image storage and imports belong to the caller.
    pub fn reserve(&self, plan: &mut Preparation) -> Result<(), GraphError> {
        plan.reserve_buffer(BufferDesc { size: OFFSET_BYTES }, 1)?;
        plan.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            upload_bytes: OFFSET_BYTES as usize,
            name_bytes: 2 * OFFSETS.len(),
            ..Default::default()
        })?;
        plan.reserve_dispatch(PASS, &self.0)
    }

    /// Pass the same index used for [`jittered_view`], advancing it only on
    /// submission. Motion includes both projection offsets. Use `None` for
    /// unjittered inputs. History and output always use fixed pixel centres.
    /// Scene alpha is current / previous pre-exposure (1 for unscaled color).
    /// Previous and destination alpha store linear depth, not opacity. The
    /// destination can feed another pass and/or be exported as the next history.
    pub fn record(
        &self,
        graph: &mut Graph,
        scene: ImageHandle,
        motion: ImageHandle,
        previous: ImageHandle,
        destination: ImageHandle,
        jitter_frame: Option<u64>,
    ) -> Result<(), GraphError> {
        let desc = graph.image_desc(destination)?;
        if desc != ImageDesc::rgba16_float(desc.width, desc.height) {
            return Err(GraphError::invalid_input(
                "temporal resolve requires 1x RGBA16F",
            ));
        }
        for input in [scene, motion, previous] {
            if graph.image_desc(input)? != desc || input == destination {
                return Err(GraphError::invalid_input(
                    "temporal input must match extent and be separate from output",
                ));
            }
        }
        let (shift, delta) = jitter_frame.map(projection_offsets).unwrap_or_default();
        let offsets = [shift, delta].map(|pair| pair.map(f32::to_le_bytes));
        let buffer = graph.buffer(OFFSETS, BufferDesc { size: OFFSET_BYTES })?;
        graph.upload_buffer(OFFSETS, buffer, 0, offsets.as_flattened().as_flattened())?;
        let image = |group, binding, handle| -> Result<Binding, GraphError> {
            Ok(Binding {
                group,
                binding,
                resource: BindingResource::ImageView(graph.image_view(handle, 0, 0)?),
            })
        };
        graph.dispatch(
            PASS,
            &self.0,
            &[
                image(0, 0, scene)?,
                image(0, 1, motion)?,
                image(0, 2, previous)?,
                Binding {
                    group: 0,
                    binding: 3,
                    resource: BindingResource::Buffer {
                        buffer,
                        offset: 0,
                        size: OFFSET_BYTES,
                    },
                },
                image(1, 0, destination)?,
            ],
        )?;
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
            view: jittered_view(now.view, [8, 4], frame).unwrap(),
            ..now
        };
        assert_eq!(
            jitter(1).motion(Some(jitter(0)), [8, 4]),
            [-0.5, -0.25, 1.5, 1.5]
        );
        assert_eq!(
            jitter(4).motion(Some(jitter(0)), [8, 4]),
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
