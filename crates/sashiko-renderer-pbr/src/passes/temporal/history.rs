//! Per-view reprojection and history. Only an accepted submission commits a pose.
use super::*;
use crate::core::{
    graph::ImportImage,
    runtime::{FrameSubmission, Runtime},
};
use crate::passes::post::CameraMotion;
use crate::{PipelineResult, inverse::Inverse, pbr::Transform};

pub const MAX_MOTION_VOLUMES: usize = 32;
const CLOUDS: usize = 10 + 7 * MAX_MOTION_VOLUMES;
const ROWS: usize = CLOUDS + 31;
pub(super) const SIZE: u64 = (ROWS * 16) as u64;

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
    #[cfg(all(
        feature = "quality-capture",
        windows,
        any(feature = "vulkan", feature = "d3d12")
    ))]
    pub(crate) capture: Option<crate::quality::TemporalPlanes>,
    pub(crate) reactive: Option<ImageHandle>,
    archive: Option<archive::Retained>,
    images: [Option<ImportImage>; 2],
    statistics: [Option<ImportImage>; 2],
    continuous: bool,
    jitter: Option<TemporalJitter>,
    previous_jitter: Option<TemporalJitter>,
    last: usize,
    prior: Pose,
    current: Pose,
    pending: Option<TemporalHistory>,
    geometry: geometry::GeometryHistory,
    pub(crate) water: Option<crate::passes::water::StageHistory>,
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
        if let Some(h) = &mut self.water {
            h.begin();
        }
        #[cfg(all(
            feature = "quality-capture",
            windows,
            any(feature = "vulkan", feature = "d3d12")
        ))]
        {
            self.capture = None;
        }
        self.jitter = None;
        self.reactive = None;
        self.pending = None;
        self.current.len = 0;
        self
    }
    pub(crate) fn cut(&mut self) {
        if let Some(archive) = &mut self.archive {
            archive.cut();
        }
        self.continuous = false;
        self.previous_jitter = None;
    }
    pub(crate) fn close(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.cut();
        self.geometry.close(rt)?;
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
    pub(crate) fn accept(
        &mut self,
        submission: &FrameSubmission,
        index: u64,
    ) -> PipelineResult<()> {
        self.geometry.accept(submission)?;
        if let Some(h) = &mut self.water {
            h.accept();
        }
        if let Some(image) = self.pending.take() {
            let slot = 1 - self.last;
            let color = submission.export_image(image.color)?;
            let stats = submission.export_image(image.statistics)?;
            if let Some(archive) = &mut self.archive {
                archive.accept(&mut self.images[self.last], index);
            }
            self.images[slot] = Some(color);
            self.statistics[slot] = Some(stats);
            self.last = slot;
        }
        self.previous_jitter = self.jitter;
        self.continuous = true;
        let len = self.current.len;
        self.prior.transforms[..len].copy_from_slice(&self.current.transforms[..len]);
        self.prior.len = len;
        Ok(())
    }
    pub(crate) fn jittered(&self) -> bool {
        self.jitter.is_some()
    }

    /// A rank rotation independent of the power-of-two projection cycle.
    /// The two rates are low discrepancy over short frame intervals.
    pub(crate) fn coverage_phase(&self, index: u64) -> f32 {
        if self.jitter.is_some() {
            ((index % 17) * 7 % 17) as f32 / 17.
        } else {
            0.
        }
    }

    pub(crate) fn raster_shift(&self) -> [f32; 2] {
        self.jitter.map(TemporalJitter::offset).unwrap_or_default()
    }

    pub(crate) fn motion_context(&self, previous: Option<ViewInput>, index: u64) -> CameraMotion {
        let previous = previous.filter(|_| self.continuous);
        let delta = if previous.is_some() {
            self.jitter.map(|j| j.delta).unwrap_or_default()
        } else {
            [0.; 2]
        };
        CameraMotion {
            previous,
            jitter_delta: delta,
            frame_index: index,
            raster_shift: self.raster_shift(),
        }
    }
    pub(crate) fn project(
        &mut self,
        view: ViewInput,
        extent: [u32; 2],
        output: [u32; 2],
        programs: &TemporalPrograms,
        index: u64,
    ) -> Result<ViewInput, GraphError> {
        if programs.resolve.is_some() {
            let mut jitter = TemporalJitter::new(extent, programs.history_extent(output)?, index)?;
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
    fn constants(
        &self,
        view: ViewInput,
        previous: Option<ViewInput>,
        sky: Option<[[f32; 4]; 33]>,
    ) -> Result<[[f32; 4]; ROWS], GraphError> {
        let mut data = [[0.; 4]; ROWS];
        data[..4].copy_from_slice(&view.inverse()?.columns());
        if let Some(last) = previous.filter(|v| {
            self.continuous
                && self.prior.len == self.current.len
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
                let local = Inverse::new(now)?.columns();
                // Squared Frobenius norm bounds the deformed unit sphere.
                let r2: f32 = now[..3].iter().flatten().map(|v| v * v).sum();
                region[0] = [now[3][0], now[3][1], now[3][2], r2 * 1.35];
                for j in 0..3 {
                    region[1 + j] = local.map(|c| c[j]);
                    region[4 + j] = prev.map(|c| c[j]);
                }
            }
        }
        if let Some(sky) = sky {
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
    pub(crate) fn record(
        &mut self,
        programs: &TemporalPrograms,
        g: &mut Graph,
        views: (ViewInput, Option<ViewInput>),
        (sky, atlas): ([[f32; 4]; 33], Option<ImageHandle>),
        depth: ImageHandle,
        images: (ImageHandle, Option<MotionSources<'_>>),
    ) -> Result<(ImageHandle, ImageHandle), GraphError> {
        let (view, previous) = views;
        let (hdr, sources) = images;
        let desc = g.image_desc(hdr)?;
        let mut rows = self.constants(view, previous, Some(sky))?;
        // Unused w of the last rotation row, including views without a sky.
        let breeze = sources.and_then(|s| s.breeze);
        rows[ROWS - 1][3] = f32::from(breeze.is_some());
        if programs.resolve.is_none() {
            // A spatial filter cannot accumulate jittered cloud samples.
            rows[CLOUDS + 3][3] = -1.;
        }
        let bytes = rows.map(|row| row.map(f32::to_le_bytes));
        let buffer = g.buffer(CAMERA, BufferDesc { size: SIZE })?;
        g.upload_buffer(CAMERA, buffer, 0, bytes.as_flattened().as_flattened())?;
        let velocity = g.image(MOTION, desc)?;
        let scene = g.image(HAZE, desc)?;
        let camera = Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::Buffer {
                buffer,
                offset: 0,
                size: SIZE,
            },
        };
        let image = |g: &Graph, group, binding, handle| -> Result<Binding, GraphError> {
            Ok(Binding {
                group,
                binding,
                resource: BindingResource::ImageView(g.image_view(handle, 0, 0)?),
            })
        };
        let depth_input = image(g, 0, 1, depth)?;
        let clouds = if rows[CLOUDS][2] + rows[CLOUDS + 6][3] > 0. && rows[CLOUDS][3] > 0. {
            let layer = g.image(CLOUD_LAYER, programs::cloud_desc(desc.width, desc.height))?;
            g.dispatch(
                CLOUD_LAYER,
                &programs.clouds,
                &[camera, depth_input, image(g, 1, 0, layer)?],
            )?;
            layer
        } else {
            // The disabled branch never samples this binding. Reuse an
            // initialized input without creating a pass or a dummy texture.
            hdr
        };
        g.dispatch(
            MOTION,
            &programs.motion,
            &[
                camera,
                depth_input,
                image(g, 0, 2, hdr)?,
                image(g, 0, 3, clouds)?,
                image(g, 0, 4, atlas.unwrap_or(hdr))?,
                image(g, 0, 5, breeze.unwrap_or(hdr))?,
                image(g, 1, 0, velocity)?,
                image(g, 1, 1, scene)?,
            ],
        )?;
        if let (Some(prog), Some(input)) = (&programs.geometry, sources) {
            self.geometry.record(
                g,
                prog,
                input,
                (view, previous.filter(|_| rows[9][0] > 0.)),
                depth,
                velocity,
            )?;
        }
        if let Some(world) = sources.and_then(|input| input.world)
            && let Some(previous) = previous.filter(|_| rows[9][0] > 0.)
        {
            world.motion(g, previous, depth, velocity)?;
        }
        if let Some((water, surface)) = sources.and_then(|input| input.water) {
            let stages = self
                .water
                .as_mut()
                .ok_or_else(|| GraphError::invalid_input("water history not prepared"))?;
            stages.record(
                g,
                water,
                surface,
                previous.filter(|_| rows[9][0] > 0.),
                depth,
                velocity,
            )?;
        }
        let Some(resolve) = &programs.resolve else {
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
        #[cfg(feature = "quality-capture")]
        let decision = if resolve.capture {
            let decision = g.image(crate::quality::DECISION, desc)?;
            #[cfg(all(
                feature = "quality-capture",
                windows,
                any(feature = "vulkan", feature = "d3d12")
            ))]
            {
                self.capture = Some(crate::quality::TemporalPlanes {
                    view,
                    scene,
                    motion: velocity,
                    previous,
                    next,
                    decision,
                    jitter: sample.offset(),
                    previous_jitter: self
                        .previous_jitter
                        .map(TemporalJitter::offset)
                        .unwrap_or_default(),
                    history: sample.display,
                });
            }
            Some(decision)
        } else {
            None
        };
        resolve.record_inner(
            g,
            TemporalInput {
                scene,
                motion: velocity,
                // The water mesh is nearly stationary. Reflection, refraction
                // and foam advect independently of its depth and motion.
                // Leave an application's explicit confidence mask authoritative.
                reactive: self.reactive.or_else(|| {
                    sources
                        .and_then(|s| s.water)
                        .map(|(water, _)| water.reactive.image())
                }),
                archive,
                previous,
                destination: next,
                jitter: Some(sample),
            },
            #[cfg(feature = "quality-capture")]
            decision,
        )?;
        g.export_image(next.color)?;
        g.export_image(next.statistics)?;
        self.pending = Some(next);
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
    fn pose_correspondence_is_invalidated_at_camera_and_exposure_cuts() {
        let mut view = perspective();
        let mut h = History::default();
        let previous = Some(view);
        assert!(
            h.set_pose(&[Transform::IDENTITY; MAX_MOTION_VOLUMES + 1])
                .is_err()
        );
        h.set_pose(&[Transform::IDENTITY]).unwrap();
        assert_eq!(h.constants(view, previous, None).unwrap()[9][0], 0.);
        h.continuous = true;
        h.prior = h.current;
        let moved = Transform::new([[2., 0., 0., 9.], [0., 1., 0., 2.], [0., 0., 1., 0.]]).unwrap();
        h.begin().set_pose(&[moved]).unwrap();
        let data = h.constants(view, previous, None).unwrap();
        assert_eq!(data[9], [1., 1., 0., 0.]);
        assert_eq!(data[11], [0.5, 0., 0., -4.5]);
        assert_eq!(data[14], [1., 0., 0., 0.]);
        view.pre_exposure *= 2.;
        assert_eq!(h.constants(view, previous, None).unwrap()[9][0], 2.);
        view.pre_exposure *= 32.;
        assert_eq!(h.constants(view, previous, None).unwrap()[9][0], 0.);
        view.pre_exposure /= 32.;
        view.pre_exposure *= 0.5;
        h.cut();
        assert_eq!(h.constants(view, previous, None).unwrap()[9][0], 0.);
    }
}
