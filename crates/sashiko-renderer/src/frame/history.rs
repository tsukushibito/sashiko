//! View state committed only by accepted display submissions.
use super::*;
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
    clouds: Option<(CloudLayer, [f32; 2])>,
    view: Option<ViewInput>,
    index: u64,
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
        self.pending = None;
        self
    }

    fn reset_view(&mut self) {
        self.view = None;
        self.pending = None;
        self.index = 0;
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

    fn sky_constants(&self, view: ViewInput, sun: Sun) -> [[f32; 4]; 9] {
        let mut data = [[0.; 4]; 9];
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
        let sky = self.fog.is_none().then(|| self.sky_constants(view, sun));
        let result = self
            .temporal
            .as_mut()
            .ok_or_else(|| GraphError::invalid_input("missing temporal state"))?
            .record(programs, g, (view, self.view), sky, depth, images)?;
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
