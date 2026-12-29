//! View state committed only by accepted display submissions.
use super::*;
use sashiko_environment::sky::SkyFrame;

fn row(v: impl Into<[f32; 3]>, w: f32) -> [f32; 4] {
    let [x, y, z] = v.into();
    [x, y, z, w]
}
use crate::{
    passes::{
        froxel,
        post::CameraMotion,
        temporal::{self, Atmosphere, CloudLayer, TemporalPrograms},
    },
    pbr::{Sun, ViewInput},
};

#[derive(Default)]
pub(crate) struct ViewHistory {
    pub(crate) temporal: Option<Box<temporal::History>>,
    pub(crate) fog: Option<Box<froxel::History>>,
    pub(crate) atmosphere: Option<Atmosphere>,
    pub(super) sky: Option<(SkyFrame, ImageHandle)>,
    displayed_sky: Option<SkyFrame>,
    clouds: Option<(CloudLayer, [f32; 2])>,
    view: Option<ViewInput>,
    index: u64,
    pub(super) accepted_graph: Option<u64>,
    pending: Option<ViewInput>,
}

impl ViewHistory {
    pub(crate) fn prepared(
        motion: Option<&TemporalPrograms>,
        fog: Option<&froxel::FroxelPrograms>,
        display: [u32; 2],
    ) -> Result<Self, GraphError> {
        Ok(Self {
            temporal: motion.map(temporal::History::prepared),
            fog: fog
                .map(|f| froxel::History::prepared(f, display))
                .transpose()?,
            ..Default::default()
        })
    }

    pub(crate) fn begin(&mut self) -> &mut Self {
        if let Some(t) = &mut self.temporal {
            t.begin();
        }
        if let Some(f) = &mut self.fog {
            f.begin();
        }
        self.atmosphere = None;
        self.clouds = None;
        self.sky = None;
        self.pending = None;
        self
    }

    fn reset_view(&mut self) {
        self.view = None;
        self.displayed_sky = None;
        self.pending = None;
        self.index = 0;
        self.accepted_graph = None;
    }

    pub(crate) fn cut(&mut self) {
        self.reset_view();
        if let Some(t) = &mut self.temporal {
            t.cut();
        }
    }

    /// A changed resolve extent leaves the display-sized fog grid intact.
    pub(crate) fn discard_temporal(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        if let Some(t) = &mut self.temporal {
            t.close(rt)?;
        }
        Ok(())
    }

    pub(crate) fn close(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.reset_view();
        self.discard_temporal(rt)?;
        if let Some(f) = &mut self.fog {
            f.close(rt)?;
        }
        Ok(())
    }

    pub(crate) fn accept(&mut self, submission: &FrameSubmission) -> PipelineResult<()> {
        // A film snapshot can export a fog slot, but must not advance the
        // displayed camera, its sample sequence or the previous fog field.
        if let Some(f) = &mut self.fog {
            f.accept(submission, self.pending.is_some())?;
        }
        if let Some(view) = self.pending.take() {
            if let Some(t) = &mut self.temporal {
                t.accept(submission, self.index)?;
            }
            self.view = Some(view);
            self.accepted_graph = Some(submission.graph_id());
            self.displayed_sky = self.sky.map(|p| p.0);
            self.index = self.index.wrapping_add(1);
        }
        Ok(())
    }

    pub(super) fn motion_context(&self) -> CameraMotion {
        if let Some(t) = &self.temporal {
            t.motion_context(self.view, self.index)
        } else {
            CameraMotion {
                previous: self.view,
                frame_index: self.index,
                ..Default::default()
            }
        }
    }

    pub(super) fn coverage_phase(&self) -> f32 {
        self.temporal
            .as_ref()
            .map_or(0., |t| t.coverage_phase(self.index))
    }

    pub(super) fn project(
        &mut self,
        view: ViewInput,
        extent: [u32; 2],
        output: [u32; 2],
        programs: &TemporalPrograms,
    ) -> Result<ViewInput, GraphError> {
        match &mut self.temporal {
            Some(t) => t.project(view, extent, output, programs, self.index),
            None => Ok(view),
        }
    }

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

    fn sky_constants(&self, view: ViewInput, sun: Sun) -> [[f32; 4]; 33] {
        let mut data = [[0.; 4]; 33];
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
            data[6..8].copy_from_slice(&illumination);
        }
        if let Some((sky, _)) = self.sky {
            let previous = self.displayed_sky.unwrap_or(sky);
            let pre = view.pre_exposure;
            let diffuse = sky.sky_color;
            let y = (0.2126 * diffuse[0] + 0.7152 * diffuse[1] + 0.0722 * diffuse[2]).max(1e-6);
            data[7] = row(
                diffuse.map(|v| v * (sky.sky_lux * pre / (std::f32::consts::PI * y))),
                0.,
            );
            let b = &mut data[9..];
            b[0] = row(sky.sun.direction, 2. * (sky.sun.diameter_rad * 0.25).sin());
            b[1] = row(sky.sun.radiance, pre);
            b[2] = row(sky.star_axis, sky.star_angle);
            b[3] = [
                sky.star_gain,
                sky.twinkle,
                sky.scintillation,
                if sky.show_bands {
                    sky.density
                } else {
                    -1. - sky.density
                },
            ];
            for (i, m) in sky.moons.iter().enumerate() {
                b[4 + i * 4] = row(m.direction, (0.5 * m.diameter_rad).tan());
                b[5 + i * 4] = row(m.radiance, m.rotation_rad);
                b[6 + i * 4] = row(m.light, m.illuminated);
                b[7 + i * 4] = row(previous.moons[i].direction, 0.);
            }
            b[20] = [previous.star_angle - sky.star_angle, 0.001, 0., 0.];
            let clip = view.clip_from_world();
            for (dst, k) in b[21..24].iter_mut().zip([0, 1, 3]) {
                *dst = [clip[0][k], clip[1][k], clip[2][k], 0.];
            }
        }
        data[5] = [ex, ey, ez, (((self.index % 61) * 23) % 61) as f32 / 61.];
        if let Some((layer, [x, z])) = self.clouds {
            data[2] = layer.slab;
            data[8] = layer.front.plane();
            data[3][3] = x;
            data[4][3] = z;
        }
        data
    }

    pub(crate) fn start_fog<'a>(
        &mut self,
        programs: &'a froxel::FroxelPrograms,
        g: &mut Graph,
        snapshot: bool,
        view: ViewInput,
        sun: Sun,
        has_lights: bool,
    ) -> Result<froxel::FogFrame<'a>, GraphError> {
        let params = froxel::FogView {
            inverse_clip: view.inverse()?.columns(),
            sky: self.sky_constants(view, sun),
            atlas: self.sky.map(|p| p.1),
            previous: self.view,
            exposure: view.pre_exposure,
            has_lights,
            temporal_aa: self.temporal.as_ref().is_some_and(|t| t.jittered()),
            snapshot,
        };
        self.fog
            .as_mut()
            .ok_or_else(|| GraphError::invalid_input("missing froxel view"))?
            .start(g, programs, params)
    }

    pub(super) fn record_view(&mut self, view: ViewInput) {
        self.pending = Some(view);
    }

    pub(crate) fn record(
        &mut self,
        programs: &TemporalPrograms,
        g: &mut Graph,
        view: ViewInput,
        sun: Sun,
        depth: ImageHandle,
        images: (ImageHandle, Option<temporal::MotionSources<'_>>),
    ) -> Result<(ImageHandle, ImageHandle), GraphError> {
        let mut sky = self.sky_constants(view, sun);
        if self.fog.is_some() {
            // Froxel compositing has already applied scattering and the
            // background. Keep celestial motion for the temporal pass.
            sky[..5].fill([0.; 4]);
            sky[8] = [0.; 4];
        }
        let atlas = self.sky.map(|p| p.1);
        let result = self
            .temporal
            .as_mut()
            .ok_or_else(|| GraphError::invalid_input("missing temporal state"))?
            .record(programs, g, (view, self.view), (sky, atlas), depth, images)?;
        self.record_view(view);
        Ok(result)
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
    fn clouds_validate_and_expose_only_for_the_requested_frame() {
        let mut view = perspective();
        view.pre_exposure = 0.5;
        let mut h = ViewHistory::default();
        let cloud = |base| CloudLayer::new([base, 120.], 0.52, 0.06);
        assert!(cloud(121.).is_err() && cloud(f32::NAN).is_err());
        assert!(h.set_clouds(cloud(55.).unwrap(), [f32::NAN, 0.]).is_err());
        h.set_clouds(cloud(55.).unwrap(), [5., 8.]).unwrap();
        let sun = Sun::from_rgb_lux([0., 1., 0.], [7000.; 3]).unwrap();
        h.atmosphere = Some(Atmosphere::new(0.003, 80., [1.; 3]).unwrap());
        let sky = h.sky_constants(view, sun);
        assert_eq!(sky[0], [1., 1., 1., 0.003]);
        assert_eq!(sky[1][2..], [80., 1.]);
        assert_eq!(sky[2], [55., 120., 0.52, 0.06]);
        assert_eq!(sky[3], [0., 1., 0., 5.]);
        let lit = 7000. * (view.pre_exposure / std::f32::consts::PI);
        assert_eq!(sky[4], [lit, lit, lit, 8.]);
        let reset = h.begin().sky_constants(view, sun);
        assert_eq!(reset[2], [0.; 4]);
        assert_eq!(reset[1][2], 0.);
    }
}
