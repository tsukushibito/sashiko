use crate::core::graph::GraphError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "profile-serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "lowercase")
)]
pub enum PostProcessQuality {
    Low,
    #[default]
    Balanced,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    feature = "profile-serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default, deny_unknown_fields)
)]
pub struct ColorGrade {
    pub kelvin: f32,
    pub tint: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub lift: [f32; 3],
    pub gamma: [f32; 3],
    pub gain: [f32; 3],
}
impl Default for ColorGrade {
    fn default() -> Self {
        Self {
            kelvin: 6500.,
            tint: 0.,
            saturation: 1.,
            contrast: 1.,
            lift: [0.; 3],
            gamma: [1.; 3],
            gain: [1.; 3],
        }
    }
}
impl ColorGrade {
    fn valid(self) -> bool {
        (2000. ..=12000.).contains(&self.kelvin)
            && (-1. ..=1.).contains(&self.tint)
            && (0. ..=3.).contains(&self.saturation)
            && (0. ..=3.).contains(&self.contrast)
            && self.lift.iter().all(|v| (-1. ..=1.).contains(v))
            && self.gamma.iter().all(|v| (0.1..=4.).contains(v))
            && self.gain.iter().all(|v| (0. ..=4.).contains(v))
    }
    fn blend(&mut self, other: Self, t: f32) {
        let mix = |v: &mut f32, b: f32| *v += (b - *v) * t;
        mix(&mut self.kelvin, other.kelvin);
        mix(&mut self.tint, other.tint);
        mix(&mut self.saturation, other.saturation);
        mix(&mut self.contrast, other.contrast);
        for i in 0..3 {
            mix(&mut self.lift[i], other.lift[i]);
            mix(&mut self.gamma[i], other.gamma[i]);
            mix(&mut self.gain[i], other.gain[i]);
        }
    }
}

/// Camera controls. Bloom threshold is relative to pre-exposed white.
/// Adaptation is [min EV, max EV, darken EV/s, brighten EV/s].
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    feature = "profile-serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default, deny_unknown_fields)
)]
pub struct PostProcessSettings {
    pub quality: PostProcessQuality,
    pub auto_exposure: bool,
    pub exposure_ev: f32,
    pub compensation_ev: f32,
    pub adaptation: [f32; 4],
    /// Upper stops of the automatic exposure range available only when
    /// the bright part of the frame leaves room. Zero disables protection.
    pub highlight_protection_ev: f32,
    pub grade: ColorGrade,
    pub bloom: f32,
    pub threshold: f32,
    pub knee: f32,
    pub spread: f32,
    pub gtao: f32,
    pub radius_m: f32,
    pub sharpen: f32,
    /// Motion strengths. Shutter angle is a fraction of a 360-degree frame.
    pub object_blur: f32,
    pub camera_blur: f32,
    pub shutter_degrees: f32,
    pub max_blur_pixels: f32,
    /// A zero radius disables depth of field. 36 mm horizontal sensor.
    pub max_coc_pixels: f32,
    pub focus_m: f32,
    pub focal_length_mm: f32,
    pub f_stop: f32,
    pub ssr: f32,
    pub roughness_cutoff: f32,
    pub sun_flare: f32,
    pub grain: f32,
    pub chromatic_pixels: f32,
    pub vignette: f32,
}
impl Default for PostProcessSettings {
    fn default() -> Self {
        Self {
            quality: PostProcessQuality::Balanced,
            auto_exposure: true,
            exposure_ev: 0.,
            compensation_ev: 0.,
            adaptation: [-24., 4., 3., 1.],
            highlight_protection_ev: 0.,
            grade: Default::default(),
            bloom: 0.,
            threshold: 1.,
            knee: 0.5,
            spread: 0.5,
            gtao: 0.,
            radius_m: 1.8,
            sharpen: 0.,
            object_blur: 0.,
            camera_blur: 0.,
            shutter_degrees: 135.,
            max_blur_pixels: 12.,
            max_coc_pixels: 0.,
            focus_m: 5.,
            focal_length_mm: 50.,
            f_stop: 2.8,
            ssr: 0.,
            roughness_cutoff: 0.48,
            sun_flare: 0.,
            grain: 0.,
            chromatic_pixels: 0.,
            vignette: 0.,
        }
    }
}
impl PostProcessSettings {
    pub(super) fn blur(self) -> bool {
        (self.object_blur > 0. || self.camera_blur > 0.)
            && self.max_blur_pixels > 0.
            && self.shutter_degrees > 0.
    }
    pub(super) fn lens(self) -> bool {
        self.grain > 0. || self.chromatic_pixels > 0. || self.vignette > 0.
    }
    fn validate(&self) -> Result<(), GraphError> {
        let [lo, hi, down, up] = self.adaptation;
        if !((-24. ..=9.).contains(&lo)
            && (lo..=9.).contains(&hi)
            && (0. ..=hi - lo).contains(&self.highlight_protection_ev)
            && [down, up].iter().all(|x| (0. ..=64.).contains(x))
            && [self.compensation_ev, self.exposure_ev]
                .iter()
                .all(|x| (-24. ..=24.).contains(x))
            && self.grade.valid()
            && (0. ..=2.).contains(&self.bloom)
            && (0. ..=65504.).contains(&self.threshold)
            && (0.01..=30.).contains(&self.radius_m)
            && (0. ..=360.).contains(&self.shutter_degrees)
            && (0. ..=64.).contains(&self.max_blur_pixels)
            && (0. ..=32.).contains(&self.max_coc_pixels)
            && (1. ..=500.).contains(&self.focal_length_mm)
            && (self.focal_length_mm * 0.001 + 0.001..=65504.).contains(&self.focus_m)
            && (0.5..=64.).contains(&self.f_stop)
            && (0.05..=1.).contains(&self.roughness_cutoff)
            && (0. ..=8.).contains(&self.chromatic_pixels)
            && [
                self.knee,
                self.spread,
                self.gtao,
                self.sharpen,
                self.object_blur,
                self.camera_blur,
                self.ssr,
                self.sun_flare,
                self.grain,
                self.vignette,
            ]
            .iter()
            .all(|x| (0. ..=1.).contains(x)))
        {
            return Err(GraphError::invalid_input(
                "invalid camera post processing settings",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    feature = "profile-serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case", deny_unknown_fields)
)]
pub enum VolumeShape {
    Sphere { radius: f32 },
    Box { half_extent: [f32; 3] },
}

/// Full influence inside. Outside, smoothstep falls to zero over blend metres.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    feature = "profile-serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct PostProcessVolume {
    pub center: [f32; 3],
    pub shape: VolumeShape,
    pub blend: f32,
    pub priority: i32,
    pub grade: Option<ColorGrade>,
    pub compensation_ev: Option<f32>,
    pub bloom: Option<f32>,
}
impl PostProcessVolume {
    fn weight(self, eye: [f32; 3]) -> f32 {
        let delta = std::array::from_fn::<_, 3, _>(|i| (eye[i] - self.center[i]).abs());
        let norm = |v: [f32; 3]| v[0].hypot(v[1]).hypot(v[2]);
        let d = match self.shape {
            VolumeShape::Sphere { radius } => norm(delta) - radius,
            VolumeShape::Box { half_extent } => {
                norm(std::array::from_fn(|i| (delta[i] - half_extent[i]).max(0.)))
            }
        };
        let x = 1. - (d / self.blend).clamp(0., 1.);
        x * x * (3. - 2. * x)
    }
}

/// Sorted and validated at the loading boundary. Evaluating a view needs no heap.
#[derive(Clone, Debug)]
pub struct PostProcessProfile {
    pub(super) base: PostProcessSettings,
    pub(super) zones: Vec<PostProcessVolume>,
}
#[derive(Clone, Copy, Debug)]
pub struct CameraEffects(pub(super) PostProcessSettings, Option<f32>);
impl CameraEffects {
    /// Estimate the camera EV before compensation when no metering result
    /// is available. Affects pre-exposure only, never the measured target.
    pub fn with_exposure_estimate(mut self, ev: f32) -> Result<Self, GraphError> {
        if !(-24. ..=24.).contains(&ev) {
            return Err(GraphError::invalid_input(
                "invalid camera exposure estimate",
            ));
        }
        self.1 = Some(ev);
        Ok(self)
    }
    pub(crate) fn exposure_estimate(self) -> Option<f32> {
        self.1
    }
    /// Apply an authored focus pull. Zero weight bypasses the pass entirely.
    pub fn focus(mut self, distance_m: f32, weight: f32) -> Result<Self, GraphError> {
        if !(0. ..=1.).contains(&weight)
            || !(self.0.focal_length_mm * 0.001 + 0.001..=65504.).contains(&distance_m)
        {
            return Err(GraphError::invalid_input("invalid lens focus"));
        }
        self.0.focus_m = distance_m;
        self.0.max_coc_pixels *= weight;
        Ok(self)
    }
    pub fn settings(self) -> PostProcessSettings {
        self.0
    }
}
impl PostProcessProfile {
    pub fn new(
        base: PostProcessSettings,
        mut zones: Vec<PostProcessVolume>,
    ) -> Result<Self, GraphError> {
        base.validate()?;
        for v in &zones {
            let size = match v.shape {
                VolumeShape::Sphere { radius } => [radius; 3],
                VolumeShape::Box { half_extent } => half_extent,
            };
            if !v.center.iter().all(|v| v.is_finite())
                || !size
                    .into_iter()
                    .chain([v.blend])
                    .all(|v| v > 0. && v.is_finite())
            {
                return Err(GraphError::invalid_input("invalid post processing volume"));
            }
            PostProcessSettings {
                grade: v.grade.unwrap_or_default(),
                bloom: v.bloom.unwrap_or_default(),
                compensation_ev: v.compensation_ev.unwrap_or_default(),
                ..base
            }
            .validate()?;
        }
        zones.sort_by_key(|v| v.priority);
        Ok(Self { base, zones })
    }
    pub fn camera(&self, eye: [f32; 3]) -> CameraEffects {
        let mut s = self.base;
        for v in &self.zones {
            let t = v.weight(eye);
            if t > 0. {
                if let Some(g) = v.grade {
                    s.grade.blend(g, t)
                }
                if let Some(x) = v.compensation_ev {
                    s.compensation_ev += (x - s.compensation_ev) * t
                }
                if let Some(x) = v.bloom {
                    s.bloom += (x - s.bloom) * t
                }
            }
        }
        CameraEffects(s, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn highlights_can_only_reserve_the_available_range() {
        for (ev, valid) in [
            (-0.01, false),
            (0., true),
            (2., true),
            (2.01, false),
            (f32::NAN, false),
            (f32::INFINITY, false),
        ] {
            let settings = PostProcessSettings {
                adaptation: [-12., -10., 3., 1.],
                highlight_protection_ev: ev,
                ..Default::default()
            };
            assert_eq!(PostProcessProfile::new(settings, vec![]).is_ok(), valid);
        }
    }

    #[test]
    fn exposure_estimate_is_local_to_the_camera_and_keeps_metering() {
        let profile = PostProcessProfile::new(PostProcessSettings::default(), vec![]).unwrap();
        let camera = profile.camera([0.; 3]);
        for bad in [f32::NAN, f32::INFINITY, -25., 25.] {
            assert!(camera.with_exposure_estimate(bad).is_err());
        }
        let estimated = camera.with_exposure_estimate(-12.5).unwrap();
        assert_eq!(estimated.exposure_estimate(), Some(-12.5));
        assert_eq!(estimated.settings(), camera.settings());
        assert!(estimated.settings().auto_exposure);
        assert_eq!(profile.camera([0.; 3]).exposure_estimate(), None);
    }
    #[test]
    fn lens_limits_and_focus_pulls() {
        let lens = PostProcessSettings {
            max_coc_pixels: 6.,
            focal_length_mm: 50.,
            ..Default::default()
        };
        for bad in [
            PostProcessSettings {
                focus_m: 0.05,
                ..lens
            },
            PostProcessSettings { f_stop: 0., ..lens },
            PostProcessSettings {
                camera_blur: f32::NAN,
                ..lens
            },
            PostProcessSettings {
                shutter_degrees: 361.,
                ..lens
            },
            PostProcessSettings { ssr: 1.01, ..lens },
        ] {
            assert!(PostProcessProfile::new(bad, vec![]).is_err());
        }
        let c = PostProcessProfile::new(lens, vec![])
            .unwrap()
            .camera([0.; 3]);
        assert!(c.focus(0.05, 1.).is_err());
        assert!(c.focus(2., -0.1).is_err());
        assert_eq!(c.focus(2., 0.5).unwrap().settings().max_coc_pixels, 3.);
        assert_eq!(c.focus(2., 0.).unwrap().settings().max_coc_pixels, 0.);
        assert_eq!(c.settings().focus_m, 5.);
    }
    #[test]
    fn volume_order_and_edges() {
        let a = PostProcessVolume {
            center: [0.; 3],
            shape: VolumeShape::Sphere { radius: 1. },
            blend: 2.,
            priority: 2,
            grade: None,
            bloom: Some(1.),
            compensation_ev: None,
        };
        let b = PostProcessVolume {
            shape: VolumeShape::Box {
                half_extent: [1.; 3],
            },
            priority: 1,
            bloom: Some(0.2),
            ..a
        };
        let p = PostProcessProfile::new(Default::default(), vec![a, b]).unwrap();
        assert_eq!(p.camera([0.; 3]).settings().bloom, 1.);
        assert!((p.camera([2., 0., 0.]).settings().bloom - 0.55).abs() < 1e-6);
        assert_eq!(p.camera([3., 0., 0.]).settings().bloom, 0.);
        assert!(
            PostProcessProfile::new(
                Default::default(),
                vec![PostProcessVolume { blend: 0., ..a }]
            )
            .is_err()
        );
        assert!(
            PostProcessProfile::new(
                PostProcessSettings {
                    threshold: f32::NAN,
                    ..Default::default()
                },
                vec![]
            )
            .is_err()
        );
    }
}
