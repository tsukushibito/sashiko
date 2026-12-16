//! Per-view reprojection and history. Only an accepted submission commits a pose.
use super::*;
use crate::passes::post::CameraMotion;
use crate::{
    pbr::{Sun, Transform},
    pbr_deferred::passes::inverse_bytes,
    pipeline::PipelineResult,
};
use sashiko_renderer_core::{
    graph::ImportImage,
    runtime::{FrameSubmission, Runtime},
};

pub const MAX_MOTION_VOLUMES: usize = 32;
const CLOUDS: usize = 10 + 7 * MAX_MOTION_VOLUMES;
const ROWS: usize = CLOUDS + 6;
pub(super) const SIZE: u64 = (ROWS * 16) as u64;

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
    pub(crate) fog: Option<Box<crate::passes::froxel::History>>,
    pub(crate) atmosphere: Option<Atmosphere>,
    pub(crate) reactive: Option<ImageHandle>,
    clouds: Option<(CloudLayer, [f32; 2])>,
    archive: Option<archive::Retained>,
    images: [Option<ImportImage>; 2],
    statistics: [Option<ImportImage>; 2],
    view: Option<ViewInput>,
    jitter: Option<TemporalJitter>,
    previous_jitter: Option<TemporalJitter>,
    index: u64,
    last: usize,
    prior: Pose,
    current: Pose,
    pending: Option<(Option<TemporalHistory>, ViewInput)>,
    geometry: geometry::GeometryHistory,
}
impl History {
    pub(crate) fn prepared(programs: &TemporalPrograms) -> Box<Self> {
        Box::new(Self {
            archive: programs.retains_frame().then(archive::Retained::default),
            geometry: programs
                .geometry
                .as_ref()
                .map(geometry::GeometryHistory::new)
                .unwrap_or_default(),
            ..Default::default()
        })
    }
    pub(crate) fn begin(&mut self) -> &mut Self {
        self.geometry.begin();
        if let Some(f) = &mut self.fog {
            f.begin();
        }
        self.jitter = None;
        self.atmosphere = None;
        self.reactive = None;
        self.clouds = None;
        self.pending = None;
        self.current.len = 0;
        self
    }
    pub(crate) fn cut(&mut self) {
        if let Some(archive) = &mut self.archive {
            archive.cut();
        }
        self.view = None;
        self.previous_jitter = None;
        self.index = 0;
    }
    pub(crate) fn close(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.cut();
        self.geometry.close(rt)?;
        if let Some(f) = &mut self.fog {
            f.close(rt)?;
        }
        for slot in self
            .images
            .iter_mut()
            .chain(&mut self.statistics)
            .chain(self.archive.iter_mut().map(|a| &mut a.image))
        {
            if let Some(image) = slot {
                rt.delete(image.key())?;
                *slot = None;
            }
        }
        Ok(())
    }
    pub(crate) fn accept(&mut self, submission: &FrameSubmission) -> PipelineResult<()> {
        if let Some(f) = &mut self.fog {
            f.accept(submission, self.pending.is_some())?;
        }
        if let Some((image, view)) = self.pending.take() {
            self.geometry.accept(submission)?;
            if let Some(image) = image {
                let slot = 1 - self.last;
                let color = submission.export_image(image.color)?;
                let stats = submission.export_image(image.statistics)?;
                if let Some(archive) = &mut self.archive {
                    archive.accept(&mut self.images[self.last], self.index);
                }
                self.images[slot] = Some(color);
                self.statistics[slot] = Some(stats);
                self.last = slot;
            }
            self.previous_jitter = self.jitter;
            self.view = Some(view);
            self.index = self.index.wrapping_add(1);
            self.prior = self.current;
        }
        Ok(())
    }
    /// A rank rotation independent of the power-of-two projection cycle.
    /// The two rates are low discrepancy over short frame intervals.
    pub(crate) fn coverage_phase(&self) -> f32 {
        if self.jitter.is_some() {
            ((self.index % 17) * 7 % 17) as f32 / 17.
        } else {
            0.
        }
    }

    pub(crate) fn raster_shift(&self) -> [f32; 2] {
        self.jitter.map(TemporalJitter::offset).unwrap_or_default()
    }

    pub(crate) fn motion_context(&self) -> CameraMotion {
        let delta = if self.view.is_some() {
            self.jitter.map(|j| j.delta).unwrap_or_default()
        } else {
            [0.; 2]
        };
        CameraMotion {
            previous: self.view,
            jitter_delta: delta,
            frame_index: self.index,
            raster_shift: self.raster_shift(),
        }
    }
    pub(crate) fn project(
        &mut self,
        view: ViewInput,
        extent: [u32; 2],
        output: [u32; 2],
        programs: &TemporalPrograms,
    ) -> Result<ViewInput, GraphError> {
        if programs.resolve.is_some() {
            let mut jitter =
                TemporalJitter::new(extent, programs.history_extent(output)?, self.index)?;
            if let Some(previous) = self.previous_jitter {
                jitter = jitter.with_previous(previous);
            }
            let projected = jitter.project(view)?;
            if let Some(archive) = &mut self.archive {
                archive.current = Some(view);
            }
            self.jitter = Some(jitter);
            Ok(projected)
        } else {
            Ok(view)
        }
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
    fn sky_constants(&self, view: ViewInput, sun: Sun) -> [[f32; 4]; 8] {
        let mut data = [[0.; 4]; 8];
        let [ex, ey, ez] = view.eye();
        if let Some(air) = self.atmosphere {
            let (aerosols, profile) = air.coefficients(ey);
            data[0] = aerosols;
            data[1][2..].copy_from_slice(&profile);
        }
        if self.atmosphere.is_some() || self.clouds.is_some() || self.fog.is_some() {
            // Share the scene's calibrated sunlight. Phase functions in the
            // shader include a factor of pi to match this Lambertian scale.
            let scale = view.pre_exposure / std::f32::consts::PI;
            let [r, g, b] = sun.rgb_lux().map(|v| (v * scale).min(65504.));
            let [sx, sy, sz] = sun.direction();
            data[3] = [sx, sy, sz, 0.];
            data[4] = [r, g, b, 0.];
            let illumination = Atmosphere::daylight(data[1][3], sy, [r, g, b]);
            data[6..].copy_from_slice(&illumination);
        }
        data[5] = [ex, ey, ez, (((self.index % 61) * 23) % 61) as f32 / 61.];
        if let Some((layer, [x, z])) = self.clouds {
            data[2] = layer.0;
            data[3][3] = x;
            data[4][3] = z;
        }
        data
    }

    pub(crate) fn start_fog<'a>(
        &mut self,
        programs: &'a crate::passes::froxel::FroxelPrograms,
        g: &mut Graph,
        snapshot: bool,
        view: ViewInput,
        sun: Sun,
        has_lights: bool,
    ) -> Result<crate::passes::froxel::FogFrame<'a>, GraphError> {
        let params = crate::passes::froxel::FogView {
            inverse_clip: inverse(view.clip_from_world())?,
            sky: self.sky_constants(view, sun),
            previous: self.view,
            exposure: view.pre_exposure,
            has_lights,
            temporal_aa: self.jitter.is_some(),
            snapshot,
        };
        self.fog
            .as_mut()
            .ok_or_else(|| GraphError::invalid_input("missing froxel view"))?
            .start(g, programs, params)
    }

    fn constants(&self, view: ViewInput, sun: Sun) -> Result<[[f32; 4]; ROWS], GraphError> {
        let mut data = [[0.; 4]; ROWS];
        data[..4].copy_from_slice(&inverse(view.clip_from_world())?);
        if let Some(last) = self.view.filter(|v| {
            self.prior.len == self.current.len
                && (0.0625..=16.).contains(&(view.pre_exposure / v.pre_exposure))
        }) {
            data[4..8].copy_from_slice(&last.clip_from_world());
            data[9][..2].copy_from_slice(&[
                view.pre_exposure / last.pre_exposure,
                self.current.len as f32,
            ]);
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
        if self.fog.is_none() {
            let sky = self.sky_constants(view, sun);
            data[8] = sky[0];
            data[9][2..].copy_from_slice(&sky[1][2..]);
            data[CLOUDS..].copy_from_slice(&sky[2..]);
        } else {
            // The atmosphere was composited before transparent surfaces.
            // Motion still needs the current eye for rotation-only sky rays.
            data[CLOUDS + 3][..3].copy_from_slice(&view.eye());
        }
        Ok(data)
    }
    /// Advance only the view when the frame did not require motion vectors.
    pub(crate) fn record_view(&mut self, view: ViewInput) {
        self.pending = Some((None, view));
    }

    pub(crate) fn record(
        &mut self,
        programs: &TemporalPrograms,
        g: &mut Graph,
        view: ViewInput,
        sun: Sun,
        depth: ImageHandle,
        images: (ImageHandle, Option<crate::pipeline::SceneInput<'_>>),
    ) -> Result<(ImageHandle, ImageHandle), GraphError> {
        let (hdr, geometry) = images;
        let desc = g.image_desc(hdr)?;
        let mut rows = self.constants(view, sun)?;
        if programs.resolve.is_none() {
            // A spatial filter cannot accumulate jittered cloud samples.
            rows[CLOUDS + 3][3] = -1.;
        }
        let bytes = rows.map(|row| row.map(f32::to_le_bytes));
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
        if let (Some(prog), Some(input)) = (&programs.geometry, geometry) {
            self.geometry.record(
                g,
                prog,
                input,
                (view, self.view.filter(|_| rows[9][0] > 0.)),
                depth,
                velocity,
            )?;
        }
        if let Some(world) = geometry.and_then(|input| input.world)
            && let Some(previous) = self.view.filter(|_| rows[9][0] > 0.)
        {
            world.motion(g, previous, depth, velocity)?;
        }
        let Some(resolve) = &programs.resolve else {
            self.record_view(view);
            return Ok((scene, velocity));
        };
        let sample = self
            .jitter
            .ok_or_else(|| GraphError::invalid_input("temporal view was not projected"))?;
        let [w, h] = sample.display;
        let desc = ImageDesc::rgba16_float(w, h);
        let previous = match (&self.images[self.last], &self.statistics[self.last]) {
            (Some(color), Some(statistics)) if rows[9][0] > 0. => Some(TemporalHistory {
                color: g.import_image(HISTORY, color)?,
                statistics: g.import_image(STATISTICS, statistics)?,
            }),
            _ => None,
        };
        let slot = 1 - self.last;
        let next = TemporalHistory {
            color: match &self.images[slot] {
                Some(image) => g.import_image(NEXT, image)?,
                None => g.image(NEXT, desc)?,
            },
            statistics: match &self.statistics[slot] {
                Some(image) => g.import_image(NEXT_STATISTICS, image)?,
                None => g.image(NEXT_STATISTICS, ImageDesc::rgba8(desc.width, desc.height))?,
            },
        };
        let archive = self
            .archive
            .as_mut()
            .map(|a| a.record(g, previous.is_some()))
            .transpose()?
            .flatten();
        resolve.record(
            g,
            TemporalInput {
                scene,
                motion: velocity,
                reactive: self.reactive,
                archive,
                previous,
                destination: next,
                jitter: Some(sample),
            },
        )?;
        g.export_image(next.color)?;
        g.export_image(next.statistics)?;
        self.pending = Some((Some(next), view));
        let resolved = if let Some(reduce) = &programs.reduce {
            crate::passes::bloom::filter(
                g,
                REDUCE,
                reduce,
                ImageDesc::rgba16_float(w / 2, h / 2),
                next.color,
            )?
        } else {
            next.color
        };
        Ok((resolved, velocity))
    }
}

pub(super) fn inverse(matrix: [[f32; 4]; 4]) -> Result<[[f32; 4]; 4], GraphError> {
    let bytes = inverse_bytes(matrix)?;
    Ok(std::array::from_fn(|i| {
        std::array::from_fn(|j| f32::from_le_bytes(bytes.as_chunks::<4>().0[4 * i + j]))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let cloud = |base| CloudLayer::new([base, 120.], 0.52, 0.06);
        assert!(cloud(121.).is_err() && cloud(f32::NAN).is_err());
        assert!(h.set_clouds(cloud(55.).unwrap(), [f32::NAN, 0.]).is_err());
        h.set_clouds(cloud(55.).unwrap(), [5., 8.]).unwrap();
        let sun = Sun::from_rgb_lux([0., 1., 0.], [7000.; 3]).unwrap();
        h.atmosphere = Some(Atmosphere::new(0.003, 80., [1.; 3]).unwrap());
        let sky = h.constants(view, sun).unwrap();
        assert_eq!(sky[8], [1., 1., 1., 0.003]);
        assert_eq!(sky[9][2..], [80., 1.]);
        assert_eq!(sky[CLOUDS], [55., 120., 0.52, 0.06]);
        assert_eq!(sky[CLOUDS + 1], [0., 1., 0., 5.]);
        let lit = 7000. * (view.pre_exposure / std::f32::consts::PI);
        assert_eq!(sky[CLOUDS + 2], [lit, lit, lit, 8.]);
        let reset = h.begin().constants(view, sun).unwrap();
        assert_eq!(reset[CLOUDS], [0.; 4]);
        assert_eq!(reset[9][2], 0.);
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
        assert_eq!(h.constants(view, Sun::OFF).unwrap()[9][0], 0.);
        h.view = Some(view);
        h.prior = h.current;
        let moved = Transform::new([[2., 0., 0., 9.], [0., 1., 0., 2.], [0., 0., 1., 0.]]).unwrap();
        h.begin().set_pose(&[moved]).unwrap();
        let data = h.constants(view, Sun::OFF).unwrap();
        assert_eq!(data[9], [1., 1., 0., 0.]);
        assert_eq!(data[11], [0.5, 0., 0., -4.5]);
        assert_eq!(data[14], [1., 0., 0., 0.]);
        view.pre_exposure *= 2.;
        assert_eq!(h.constants(view, Sun::OFF).unwrap()[9][0], 2.);
        view.pre_exposure *= 32.;
        assert_eq!(h.constants(view, Sun::OFF).unwrap()[9][0], 0.);
        view.pre_exposure /= 32.;
        view.pre_exposure *= 0.5;
        h.cut();
        assert_eq!(h.constants(view, Sun::OFF).unwrap()[9][0], 0.);
    }
}
