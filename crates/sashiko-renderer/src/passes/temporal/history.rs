//! Per-view reprojection and history. Only an accepted submission commits a pose.
use super::*;
use crate::{pbr::Transform, pbr_deferred::passes::inverse_bytes, pipeline::PipelineResult};
use sashiko_renderer_core::{
    capacity::GraphRequirements,
    graph::{BufferDesc, ImportImage},
    runtime::{FrameSubmission, Runtime},
};

pub const MAX_MOTION_VOLUMES: usize = 32;
pub const MOTION_MODULE: &str = "temporal_motion.comp";
const CLOUDS: usize = 10 + 7 * MAX_MOTION_VOLUMES;
const ROWS: usize = CLOUDS + 4;
pub(super) const SIZE: u64 = (ROWS * 16) as u64;
const CAMERA: &str = "temporal projection";
const MOTION: &str = "temporal motion";
const HAZE: &str = "aerial perspective";
const HISTORY: &str = "temporal history";
const NEXT: &str = "next temporal history";

/// Homogeneous aerial perspective. Scene-linear radiance and extinction per metre.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Haze([f32; 4]);
impl Haze {
    pub fn new([r, g, b]: [f32; 3], extinction: f32) -> Result<Self, GraphError> {
        let values = [r, g, b, extinction];
        if !values.iter().all(|v| v.is_finite() && *v >= 0.) {
            return Err(GraphError::invalid_input(
                "invalid atmospheric coefficients",
            ));
        }
        Ok(Self(values))
    }
    /// Blend authored zones. Saturate weights outside the transition band.
    pub fn blend(self, other: Self, weight: f32) -> Self {
        if weight.is_nan() || weight <= 0. {
            return self;
        }
        if weight >= 1. {
            return other;
        }
        Self(std::array::from_fn(|i| {
            let a = f64::from(self.0[i]);
            let b = f64::from(other.0[i]);
            (a + (b - a) * f64::from(weight)) as f32
        }))
    }
}

/// A world-space, Y-up cloud slab, evaluated before temporal reconstruction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudLayer {
    slab: [f32; 4],
    sun: [f32; 3],
    light: [f32; 3],
}
impl CloudLayer {
    /// Base and top in metres, fractional coverage, extinction per metre,
    /// direction towards the sun and scene-linear lit cloud radiance.
    pub fn new(
        [base, top]: [f32; 2],
        coverage: f32,
        extinction: f32,
        sun: [f32; 3],
        light: [f32; 3],
    ) -> Result<Self, GraphError> {
        let length = sun[0].hypot(sun[1]).hypot(sun[2]);
        if !base.is_finite()
            || !(0.01..=1e6).contains(&(top - base))
            || !(0.0..=1.).contains(&coverage)
            || !extinction.is_finite()
            || extinction < 0.
            || !length.is_normal()
            || !light.iter().all(|v| v.is_finite() && *v >= 0.)
        {
            return Err(GraphError::invalid_input("invalid cloud layer"));
        }
        Ok(Self {
            slab: [base, top, coverage, extinction],
            sun: sun.map(|v| v / length),
            light,
        })
    }
}

impl History {
    pub(crate) fn set_clouds(
        &mut self,
        layer: CloudLayer,
        offset: [f32; 2],
    ) -> Result<(), GraphError> {
        if !offset.iter().all(|v| v.is_finite()) {
            return Err(GraphError::invalid_input("invalid cloud displacement"));
        }
        self.clouds = Some((layer, offset));
        Ok(())
    }
}

/// Optional perspective, single-sample reconstruction before camera display.
/// The default atmosphere is transparent.
#[derive(Clone)]
pub struct TemporalPrograms {
    motion: ManagedProgram,
    resolve: TemporalResolve,
    atmosphere: Haze,
}
impl TemporalPrograms {
    pub fn import(
        format: ShaderFormat,
        motion: &[u8],
        resolve: &[u8],
    ) -> Result<Self, ShaderImportError> {
        Ok(Self {
            motion: program::motion(format, motion)?,
            resolve: TemporalResolve::import(format, resolve)?,
            atmosphere: Haze::default(),
        })
    }
    /// Homogeneous aerial perspective. Supply scene-linear radiance and extinction per metre.
    pub fn with_haze(mut self, radiance: [f32; 3], extinction: f32) -> Result<Self, GraphError> {
        self.atmosphere = Haze::new(radiance, extinction)?;
        Ok(self)
    }
    pub(crate) fn reserve(&self, p: &mut Preparation, [w, h]: [u32; 2]) -> Result<(), GraphError> {
        let desc = ImageDesc::rgba16_float(w, h);
        p.reserve_buffer(BufferDesc { size: SIZE }, 1)?;
        p.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            upload_bytes: SIZE as usize,
            name_bytes: 2 * CAMERA.len(),
            ..Default::default()
        })?;
        for name in [MOTION, HAZE, NEXT] {
            p.reserve_transient_image(name, desc)?;
        }
        p.reserve_dispatch(MOTION, &self.motion)?;
        p.reserve_image(desc, 2)?;
        for name in [HISTORY, NEXT] {
            p.add_graph_requirements(GraphRequirements::imports(name, 1, 1)?)?;
        }
        self.resolve.reserve(p)
    }
}

#[derive(Clone, Copy)]
struct Pose {
    transforms: [Transform; MAX_MOTION_VOLUMES],
    len: usize,
}
impl Default for Pose {
    fn default() -> Self {
        Self {
            transforms: [Transform::IDENTITY; MAX_MOTION_VOLUMES],
            len: 0,
        }
    }
}

#[derive(Default)]
pub(crate) struct History {
    pub(crate) haze: Option<Haze>,
    clouds: Option<(CloudLayer, [f32; 2])>,
    images: [Option<ImportImage>; 2],
    view: Option<ViewInput>,
    index: u64,
    last: usize,
    prior: Pose,
    current: Pose,
    pending: Option<(ImageHandle, ViewInput)>,
}
impl History {
    pub(crate) fn begin(&mut self) -> &mut Self {
        self.haze = None;
        self.clouds = None;
        self.pending = None;
        self.current.len = 0;
        self
    }
    pub(crate) fn cut(&mut self) {
        self.view = None;
        self.index = 0;
    }
    pub(crate) fn close(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.cut();
        for slot in &mut self.images {
            if let Some(image) = slot {
                rt.delete(image.key())?;
                *slot = None;
            }
        }
        Ok(())
    }
    pub(crate) fn accept(&mut self, submission: &FrameSubmission) -> PipelineResult<()> {
        if let Some((image, view)) = self.pending.take() {
            let slot = 1 - self.last;
            self.images[slot] = Some(submission.export_image(image)?);
            self.last = slot;
            self.view = Some(view);
            self.index = self.index.wrapping_add(1);
            self.prior = self.current;
        }
        Ok(())
    }
    pub(crate) fn project(
        &self,
        view: ViewInput,
        extent: [u32; 2],
    ) -> Result<ViewInput, GraphError> {
        if matches!(view.projection(), crate::pbr::Projection::Orthographic) {
            return Err(GraphError::invalid_input(
                "temporal reconstruction requires perspective",
            ));
        }
        jittered_view(view, extent, self.index)
    }
    pub(crate) fn set_pose(&mut self, pose: &[Transform]) -> Result<(), GraphError> {
        let dst = self
            .current
            .transforms
            .get_mut(..pose.len())
            .ok_or_else(|| GraphError::invalid_input("too many temporal motion volumes"))?;
        dst.copy_from_slice(pose);
        self.current.len = pose.len();
        Ok(())
    }
    fn constants(
        &self,
        view: ViewInput,
        mut haze: [f32; 4],
    ) -> Result<[[f32; 4]; ROWS], GraphError> {
        let mut data = [[0.; 4]; ROWS];
        data[..4].copy_from_slice(&inverse(view.clip_from_world())?);
        for c in &mut haze[..3] {
            *c = (*c * view.pre_exposure).min(65504.);
        }
        data[8] = haze;
        if let Some(last) = self
            .view
            .filter(|v| v.pre_exposure == view.pre_exposure && self.prior.len == self.current.len)
        {
            data[4..8].copy_from_slice(&last.clip_from_world());
            data[9] = [1., self.current.len as f32, 0., 0.];
            for (i, region) in data[10..]
                .as_chunks_mut::<7>()
                .0
                .iter_mut()
                .take(self.current.len)
                .enumerate()
            {
                let now = self.current.transforms[i].columns();
                let prev = self.prior.transforms[i].columns();
                let local = inverse(now)?;
                // Squared Frobenius norm bounds the deformed unit sphere.
                let r2: f32 = now[..3].iter().flatten().map(|v| v * v).sum();
                region[0] = [now[3][0], now[3][1], now[3][2], r2 * 1.35];
                for j in 0..3 {
                    region[1 + j] = local.map(|c| c[j]);
                    region[4 + j] = prev.map(|c| c[j]);
                }
            }
        }
        if let Some((layer, [x, z])) = self.clouds {
            let [r, g, b] = layer.light.map(|v| (v * view.pre_exposure).min(65504.));
            let [sx, sy, sz] = layer.sun;
            let [ex, ey, ez] = view.eye();
            data[CLOUDS..].copy_from_slice(&[
                layer.slab,
                [sx, sy, sz, x],
                [r, g, b, z],
                [ex, ey, ez, (((self.index % 8) * 5) % 8) as f32 / 8.],
            ]);
        }
        Ok(data)
    }
    pub(crate) fn record(
        &mut self,
        programs: &TemporalPrograms,
        g: &mut Graph,
        view: ViewInput,
        depth: ImageHandle,
        hdr: ImageHandle,
    ) -> Result<ImageHandle, GraphError> {
        let desc = g.image_desc(hdr)?;
        let bytes = self
            .constants(view, self.haze.unwrap_or(programs.atmosphere).0)?
            .map(|row| row.map(f32::to_le_bytes));
        let buffer = g.buffer(CAMERA, BufferDesc { size: SIZE })?;
        g.upload_buffer(CAMERA, buffer, 0, bytes.as_flattened().as_flattened())?;
        let velocity = g.image(MOTION, desc)?;
        let scene = g.image(HAZE, desc)?;
        let image = |group, binding, handle| -> Result<Binding, GraphError> {
            Ok(Binding {
                group,
                binding,
                resource: BindingResource::ImageView(g.image_view(handle, 0, 0)?),
            })
        };
        g.dispatch(
            MOTION,
            &programs.motion,
            &[
                Binding {
                    group: 0,
                    binding: 0,
                    resource: BindingResource::Buffer {
                        buffer,
                        offset: 0,
                        size: SIZE,
                    },
                },
                image(0, 1, depth)?,
                image(0, 2, hdr)?,
                image(1, 0, velocity)?,
                image(1, 1, scene)?,
            ],
        )?;
        let previous = if let Some(p) = &self.images[self.last] {
            g.import_image(HISTORY, p)?
        } else {
            hdr
        };
        let next = if let Some(p) = &self.images[1 - self.last] {
            g.import_image(NEXT, p)?
        } else {
            g.image(NEXT, desc)?
        };
        programs
            .resolve
            .record(g, scene, velocity, previous, next)?;
        g.export_image(next)?;
        self.pending = Some((next, view));
        Ok(next)
    }
}

fn inverse(matrix: [[f32; 4]; 4]) -> Result<[[f32; 4]; 4], GraphError> {
    let bytes = inverse_bytes(matrix)?;
    Ok(std::array::from_fn(|i| {
        std::array::from_fn(|j| f32::from_le_bytes(bytes.as_chunks::<4>().0[4 * i + j]))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haze_blend_is_bounded_and_overrides_last_one_frame() {
        let a = Haze::default();
        assert!(Haze::new([1.; 3], -1.).is_err());
        assert!(Haze::new([f32::NAN; 3], 1.).is_err());
        let b = Haze::new([2.; 3], 0.01).unwrap();
        assert_eq!(a.blend(b, 0.5), Haze([1., 1., 1., 0.005]));
        assert_eq!(a.blend(b, f32::NAN), a);
        assert_eq!(a.blend(b, 2.), b);
        let mut history = History::default();
        history.begin().haze = Some(b);
        assert!(history.begin().haze.is_none());
    }
    fn perspective() -> ViewInput {
        ViewInput::new(
            [
                [1., 0., 0., 0.],
                [0., 1., 0., 0.],
                [0., 0., 2., 1.],
                [0., 0., -2., 0.],
            ],
            [0.; 3],
            [0., 0., 1.],
            [1., 2.],
            crate::pbr::Projection::Perspective,
        )
        .unwrap()
    }

    #[test]
    fn clouds_validate_and_expose_only_for_the_requested_frame() {
        let mut view = perspective();
        view.pre_exposure = 0.5;
        let mut h = History::default();
        let cloud = |base| CloudLayer::new([base, 120.], 0.52, 0.06, [1., 2., 0.], [7000.; 3]);
        assert!(cloud(121.).is_err() && cloud(f32::NAN).is_err());
        assert!(h.set_clouds(cloud(55.).unwrap(), [f32::NAN, 0.]).is_err());
        h.set_clouds(cloud(55.).unwrap(), [5., 8.]).unwrap();
        let sky = h.constants(view, [0.; 4]).unwrap();
        assert_eq!(sky[CLOUDS], [55., 120., 0.52, 0.06]);
        assert_eq!(sky[CLOUDS + 1][3], 5.);
        assert_eq!(
            sky[CLOUDS + 2],
            [
                7000. * view.pre_exposure,
                7000. * view.pre_exposure,
                7000. * view.pre_exposure,
                8.
            ]
        );
        assert_eq!(h.begin().constants(view, [0.; 4]).unwrap()[CLOUDS], [0.; 4]);
    }

    #[test]
    fn pose_correspondence_is_invalidated_at_camera_and_exposure_cuts() {
        let mut view = perspective();
        let mut h = History::default();
        assert!(
            h.set_pose(&[Transform::IDENTITY; MAX_MOTION_VOLUMES + 1])
                .is_err()
        );
        h.set_pose(&[Transform::IDENTITY]).unwrap();
        assert_eq!(h.constants(view, [0.; 4]).unwrap()[9][0], 0.);
        h.view = Some(view);
        h.prior = h.current;
        let moved = Transform::new([[2., 0., 0., 9.], [0., 1., 0., 2.], [0., 0., 1., 0.]]).unwrap();
        h.begin().set_pose(&[moved]).unwrap();
        let data = h.constants(view, [0.; 4]).unwrap();
        assert_eq!(data[9], [1., 1., 0., 0.]);
        assert_eq!(data[11], [0.5, 0., 0., -4.5]);
        assert_eq!(data[14], [1., 0., 0., 0.]);
        view.pre_exposure *= 2.;
        assert_eq!(h.constants(view, [0.; 4]).unwrap()[9][0], 0.);
        view.pre_exposure *= 0.5;
        h.cut();
        assert_eq!(h.constants(view, [0.; 4]).unwrap()[9][0], 0.);
    }
}
