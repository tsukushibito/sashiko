//! Authored celestial motion. Directions point from the observer to the body.
//! Angles in recipes are degrees, time uses the absolute solar clock.
use crate::{DAY, Snapshot};
use sashiko_math::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

mod stars;
#[cfg(test)]
mod tests;
pub use stars::{Atlas, Band, Cluster, Star, Stars};

pub const MAX_MOONS: usize = 4;
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sky {
    pub sun: Solar,
    pub moons: Vec<Moon>,
    pub stars: Stars,
    pub star: Vec<Star>,
    pub milky_way: Vec<Band>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Solar {
    /// None uses the site's astronomical Sun.
    pub orbit: Option<Path>,
    pub angular_diameter_deg: f32,
    pub illuminance_lux: f32,
    /// Peak surface luminance, cd/m².
    pub luminance: f32,
    pub color: [f32; 3],
}
impl Default for Solar {
    fn default() -> Self {
        Self {
            orbit: None,
            angular_diameter_deg: 0.53,
            illuminance_lux: 90000.,
            luminance: 900000.,
            color: [1., 0.86, 0.65],
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Path {
    pub azimuth_deg: f32,
    pub altitude_deg: f32,
    pub axis: [f32; 3],
    /// Zero fixes the initial direction. Negative values reverse rotation.
    pub period_days: f32,
}
impl Default for Path {
    fn default() -> Self {
        Self {
            azimuth_deg: 0.,
            altitude_deg: 45.,
            axis: [1., 0., 0.],
            period_days: 0.,
        }
    }
}
fn turns(t: u64, days: f32) -> f32 {
    if days == 0. {
        return 0.;
    }
    let period = (days.abs() as f64 * DAY as f64).round() as u64;
    (t % period) as f32 / period as f32 * days.signum()
}
fn direction(az: f32, el: f32) -> Vec3 {
    let (s, c) = az.to_radians().sin_cos();
    let (y, h) = el.to_radians().sin_cos();
    Vec3::new(s * h, y, -c * h)
}
fn rotate(d: Vec3, axis: Vec3, angle: f32) -> Vec3 {
    let (s, c) = angle.sin_cos();
    d * c + axis.cross(d) * s + axis * (axis.dot(d) * (1. - c))
}
fn valid_angle(a: f32) -> bool {
    a.is_finite() && a.abs() <= 36000.
}
fn valid_period(p: f32) -> bool {
    p == 0. || (0.0001..=100000.).contains(&p.abs())
}
fn valid_axis(a: [f32; 3]) -> bool {
    (0.0001..=10000.).contains(&Vec3::from(a).length())
}
fn valid_color(a: [f32; 3]) -> bool {
    a.iter().all(|v| (0. ..=1.).contains(v)) && a != [0.; 3]
}
impl Path {
    fn valid(&self) -> bool {
        valid_angle(self.azimuth_deg)
            && (-90. ..=90.).contains(&self.altitude_deg)
            && valid_axis(self.axis)
            && valid_period(self.period_days)
    }
    fn at(&self, t: u64) -> Vec3 {
        rotate(
            direction(self.azimuth_deg, self.altitude_deg),
            Vec3::from(self.axis).normalize_or_zero(),
            TAU * turns(t, self.period_days),
        )
        .normalize_or_zero()
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Auto,
    Cycle,
    Fixed,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Moon {
    pub id: String,
    /// With no explicit path the moon follows the sun, offset by its synodic angle.
    pub orbit: Option<Path>,
    pub orbit_days: f32,
    pub phase_mode: Phase,
    /// Turns from new moon. 0.5 is full.
    pub phase_offset: f32,
    pub angular_diameter_deg: f32,
    pub color: [f32; 3],
    pub full_moon_lux: f32,
    pub primary: bool,
    pub rotation_deg: f32,
    pub luminance: f32,
    pub reflectance: f32,
    /// Optional project-local albedo image. A procedural disc is the default.
    pub texture: Option<String>,
}
impl Default for Moon {
    fn default() -> Self {
        Self {
            id: "moon".into(),
            orbit: None,
            orbit_days: 29.53,
            phase_mode: Phase::Auto,
            phase_offset: 0.,
            angular_diameter_deg: 0.52,
            color: [0.82, 0.9, 1.],
            full_moon_lux: 0.08,
            primary: true,
            rotation_deg: 0.,
            luminance: 2400.,
            reflectance: 1.,
            texture: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Disc {
    pub direction: Vec3,
    pub diameter_rad: f32,
    pub radiance: [f32; 3],
    pub rotation_rad: f32,
    /// Light direction in the disc basis (right, up, toward the observer).
    pub light: Vec3,
    pub illuminated: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyFrame {
    pub sun: Disc,
    pub moons: [Disc; MAX_MOONS],
    pub light_direction: Vec3,
    pub light_color: [f32; 3],
    pub direct_lux: f32,
    pub sky_lux: f32,
    pub sky_color: [f32; 3],
    pub star_axis: Vec3,
    pub star_angle: f32,
    pub star_gain: f32,
    pub twinkle: f32,
    pub scintillation: f32,
    pub density: f32,
    pub show_bands: bool,
}
#[derive(Debug)]
pub struct PreparedSky(Sky);
impl Sky {
    pub fn prepare(self) -> Result<PreparedSky, &'static str> {
        let s = &self.sun;
        let size = |a: f32| (0.01..=120.).contains(&a);
        if !size(s.angular_diameter_deg)
            || !valid_color(s.color)
            || !(0. ..=1e6).contains(&s.illuminance_lux)
            || !(0. ..=1e9).contains(&s.luminance)
            || s.orbit.is_some_and(|a| !a.valid())
        {
            return Err("invalid sun");
        }
        if self.moons.len() > MAX_MOONS || self.moons.iter().filter(|m| m.primary).count() > 1 {
            return Err("at most four moons and one primary moon");
        }
        for (i, m) in self.moons.iter().enumerate() {
            if m.id.is_empty()
                || self.moons[..i].iter().any(|a| a.id == m.id)
                || !size(m.angular_diameter_deg)
                || !valid_color(m.color)
                || !(0. ..=1e6).contains(&m.full_moon_lux)
                || !(0. ..=1e9).contains(&m.luminance)
                || !(0. ..=1.).contains(&m.reflectance)
                || !valid_period(m.orbit_days)
                || !valid_angle(m.rotation_deg)
                || !(0. ..=1.).contains(&m.phase_offset)
                || m.orbit.is_some_and(|a| !a.valid())
            {
                return Err("invalid moon or duplicate id");
            }
        }
        self.validate_stars()?;
        Ok(PreparedSky(self))
    }
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let u = ((x - a) / (b - a)).clamp(0., 1.);
    u * u * (3. - 2. * u)
}
/// Clear-sky horizontal twilight references (IALA G1038 table 3).
/// Above the horizon these knots describe only the diffuse part.
fn sky_lux(h: f32) -> f32 {
    let mut last: (f32, f32) = (-18., 0.0008);
    for (a, b) in [
        (-12., 0.00831_f32),
        (-6., 3.4),
        (0., 732.),
        (10., 4100.),
        (45., 13326.),
    ] {
        if h <= a {
            return last.1 * (b / last.1).powf(smooth(last.0, a, h));
        }
        last = (a, b)
    }
    last.1
}
/// Per-view authoring controls. Offsets are in turns, size is an angular multiplier.
#[derive(Clone, Copy, Debug)]
pub struct MoonControl {
    pub visible: bool,
    pub phase: Option<f32>,
    pub size: f32,
}
impl Default for MoonControl {
    fn default() -> Self {
        Self {
            visible: true,
            phase: None,
            size: 1.,
        }
    }
}
impl PreparedSky {
    pub fn settings(&self) -> &Sky {
        &self.0
    }
    pub fn at(&self, s: &Snapshot) -> SkyFrame {
        self.preview(s, [MoonControl::default(); MAX_MOONS])
    }
    pub fn preview(&self, s: &Snapshot, controls: [MoonControl; MAX_MOONS]) -> SkyFrame {
        let cfg = &self.0;
        let t = s.time.solar;
        let d = cfg.sun.orbit.map_or(s.sun.direction, |o| o.at(t));
        let h = d.y().clamp(-1., 1.).asin().to_degrees();
        let cloud = smooth(
            0.45,
            0.9,
            s.front.coverage(s.background.cloud_cover, Vec2::ZERO),
        );
        let low = (1. - d.y() * 2.5).clamp(0., 1.);
        let mut tint = cfg.sun.color;
        tint[1] *= 1. - 0.38 * low;
        tint[2] *= 1. - 0.63 * low;
        let transmission = (1. - 0.72 * low) * (1. - 0.94 * cloud) * smooth(0., 5., h);
        let mut lux = cfg.sun.illuminance_lux * transmission;
        let mut sky = sky_lux(h) * (1. - 0.57 * cloud);
        let mut direction = d;
        let mut color = tint;
        let mut moons = [Disc::default(); MAX_MOONS];

        let mut diffuse = Vec3::from([0.57 + 0.43 * cloud, 0.71 + 0.29 * cloud, 1.]) * sky;
        for ((out, m), control) in moons.iter_mut().zip(&cfg.moons).zip(controls) {
            if !control.visible {
                continue;
            }
            let phase = TAU
                * (m.phase_offset
                    + if m.phase_mode == Phase::Fixed {
                        0.
                    } else {
                        turns(t, m.orbit_days)
                    });
            let v = m.orbit.map_or_else(
                || rotate(d, Vec3::Z, phase).normalize_or_zero(),
                |o| o.at(t),
            );
            let r = v
                .cross(if v.y().abs() < 0.9999 {
                    Vec3::Y
                } else {
                    Vec3::Z
                })
                .normalize_or_zero();
            let phase = control
                .phase
                .filter(|p| p.is_finite())
                .map_or(phase, |p| TAU * p.rem_euclid(1.));
            let light = if m.phase_mode == Phase::Auto && control.phase.is_none() {
                Vec3::new(r.dot(d), r.cross(v).dot(d), -v.dot(d))
            } else {
                Vec3::new(phase.sin(), 0., -phase.cos())
            };
            let lit = (0.5 + 0.5 * light.z()).clamp(0., 1.);
            let beam = m.full_moon_lux
                * m.reflectance
                * lit
                * lit
                * smooth(0., 0.12, v.y())
                * (1. - 0.98 * cloud);
            let main = if m.primary {
                1. - smooth(-6., 0., h)
            } else {
                0.
            };
            if main > 0. && beam > 0. {
                direction = v;
                color = m.color;
                lux = beam * main;
            }
            let scattered = beam * v.y().max(0.) * (1.12 - main);
            sky += scattered;
            diffuse += Vec3::from(m.color) * scattered;
            *out = Disc {
                direction: v,
                diameter_rad: (m.angular_diameter_deg
                    * if control.size.is_finite() {
                        control.size
                    } else {
                        1.
                    })
                .clamp(0.01, 120.)
                .to_radians(),
                radiance: m.color.map(|x| x * m.luminance * m.reflectance),
                rotation_rad: m.rotation_deg.to_radians(),
                light,
                illuminated: lit,
            };
        }
        let stars = &cfg.stars;
        SkyFrame {
            sun: Disc {
                direction: d,
                diameter_rad: cfg.sun.angular_diameter_deg.to_radians(),
                radiance: tint.map(|v| v * transmission * cfg.sun.luminance),
                ..Default::default()
            },
            moons,
            light_direction: direction,
            light_color: color,
            direct_lux: lux,
            sky_lux: sky,
            sky_color: (diffuse / sky).to_array(),
            star_axis: Vec3::from(stars.axis).normalize_or_zero(),
            star_angle: stars.angle_deg.to_radians() + TAU * turns(t, stars.period_days),
            star_gain: 4. * stars.brightness,
            twinkle: stars.twinkle,
            scintillation: TAU
                * ((s.time.wind as f64 / super::SECOND as f64 * f64::from(stars.speed)).fract()
                    as f32),
            density: 1.,
            show_bands: true,
        }
    }
}
