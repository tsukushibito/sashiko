use crate::{SECOND, Time, Weather, weather::smooth};
use sashiko_math::{Vec2, Vec3};
use std::f32::consts::TAU;

mod prepared;
pub use prepared::PreparedPoints;

/// A travelling train of crests. Its travel is independent of instantaneous
/// wind speed, so a change of heading never teleports existing gusts.
#[derive(Clone, Copy, Debug)]
pub struct Gust {
    pub direction: Vec2,
    pub wavelength_m: f32,
    pub period_s: u32,
}

impl Default for Gust {
    fn default() -> Self {
        Self {
            direction: Vec2::new(1., 0.),
            wavelength_m: 120.,
            period_s: 24,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WindSource {
    pub center: Vec3,
    pub radius_m: f32,
    pub velocity: Vec3,
}

/// Terrain authoring input. At the centre the along-valley component is
/// multiplied by `along`, the transverse component by `across`.
#[derive(Clone, Copy, Debug)]
pub struct Channel {
    pub center: Vec2,
    pub radius_m: f32,
    pub axis: Vec2,
    pub along: f32,
    pub across: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindSettings {
    pub gust: Gust,
    pub source: Option<WindSource>,
    pub channel: Option<Channel>,
    /// Fractional increase from elevation 0 to 100 m. Constant beyond.
    pub shear: f32,
    /// Separate, uniform advection velocity at cloud height, m/s.
    pub aloft: Vec2,
}

impl WindSettings {
    pub(crate) fn valid(self) -> bool {
        let radius = 0.1..=1e6;
        self.shear.abs() <= 1.
            && self.aloft.length() <= 500.
            && (0.001..=1e6).contains(&self.gust.direction.length())
            && radius.contains(&self.gust.wavelength_m)
            && self.gust.period_s > 0
            && self.source.is_none_or(|s| {
                radius.contains(&s.radius_m)
                    && s.center.length() <= 1e7
                    && s.velocity.length() <= 500.
            })
            && self.channel.is_none_or(|c| {
                radius.contains(&c.radius_m)
                    && c.center.length() <= 1e7
                    && (0.001..=1e6).contains(&c.axis.length())
                    && (0.0..=4.).contains(&c.along)
                    && (0.0..=4.).contains(&c.across)
            })
    }
}

/// Immutable coefficients. Each lane maps to a float4 in environment.hlsli.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindField {
    mean: [f32; 4],
    wave: [f32; 4],
    eddies: [f32; 4],
    basin: [f32; 4],
    channel: [f32; 4],
    source: [f32; 4],
    jet: [f32; 4],
}

impl WindField {
    pub const LANES: usize = 7;

    pub fn uniforms(self) -> [[f32; 4]; Self::LANES] {
        [
            self.mean,
            self.wave,
            self.eddies,
            self.basin,
            self.channel,
            self.source,
            self.jet,
        ]
    }

    pub(crate) fn new(s: WindSettings, time: Time, w: Weather, seed: u32) -> Self {
        let g = s.gust;
        let dir = g.direction.normalize_or_zero();
        let phase = |seconds: u32, shift: u32| {
            let period = u64::from(seconds) * SECOND;
            let fraction = (time.wind % period) as f64 / period as f64;
            let offset = f64::from(seed.wrapping_mul(shift)) / 4294967296.;
            ((offset - fraction) * std::f64::consts::TAU) as f32
        };
        let mut field = Self {
            mean: [w.wind.x(), w.wind.y(), w.gust_mps, w.turbulence_mps],
            wave: [
                dir.x(),
                dir.y(),
                TAU / g.wavelength_m,
                phase(g.period_s, 0x9e3779b9),
            ],
            eddies: [
                phase(7, 0x85ebca6b),
                phase(3, 0xc2b2ae35),
                phase(2, 0x27d4eb2d),
                s.shear,
            ],
            ..Default::default()
        };
        if let Some(c) = s.channel {
            let a = c.axis.normalize_or_zero();
            field.basin = [c.center.x(), c.center.y(), 1. / c.radius_m.powi(2), 1.];
            field.channel = [a.x(), a.y(), c.along, c.across];
        }
        if let Some(source) = s.source {
            let [x, y, z] = source.center.to_array();
            field.source = [x, y, z, 1. / source.radius_m.powi(2)];
            let [x, y, z] = source.velocity.to_array();
            field.jet = [x, y, z, 0.];
        }
        field
    }

    /// Physical velocity at the given absolute root/particle position.
    #[inline]
    pub fn sample(&self, p: Vec3) -> Vec3 {
        let xz = Vec2::new(p.x(), p.z());
        let [_, _, gust, noise] = self.mean;
        let [dx, dz, k, phase] = self.wave;
        let [a, b, c, _] = self.eddies;
        let wave = if gust == 0. {
            0.
        } else {
            (Vec2::new(dx, dz).dot(xz) * k + phase).cos()
        };
        let [u, v, swirl] = if noise == 0. {
            [0.; 3]
        } else {
            let [x, y, z] = eddy_offsets(p);
            [(x + a).sin(), (y + b).sin(), (z + c).sin()]
        };
        self.velocity(p, [wave, u, v, swirl])
    }

    #[inline]
    fn velocity(&self, p: Vec3, [wave, u, v, swirl]: [f32; 4]) -> Vec3 {
        let [x, z, gust, noise] = self.mean;
        let [dx, dz, ..] = self.wave;
        let crest = 0.5 + 0.5 * wave;
        let mut flow = Vec2::new(x, z)
            + Vec2::new(dx, dz) * (gust * crest.powi(4))
            + Vec2::new(u + swirl * 0.25, v - swirl * 0.25) * noise;
        flow = flow * (1. + self.eddies[3] * (p.y() * 0.01).clamp(0., 1.));
        let [cx, cz, scale, enabled] = self.basin;
        if enabled != 0. {
            let xz = Vec2::new(p.x(), p.z());
            let weight = smooth(1. - xz.distance_squared(Vec2::new(cx, cz)) * scale);
            let [tx, tz, along, across] = self.channel;
            let axis = Vec2::new(tx, tz);
            let correction = flow * (across - 1.) + axis * (flow.dot(axis) * (along - across));
            flow += correction * weight;
        }
        let wind = Vec3::new(flow.x(), noise * swirl * 0.18, flow.y());
        let [sx, sy, sz, inverse_radius2] = self.source;
        if inverse_radius2 == 0. {
            return wind;
        }
        let weight = smooth(1. - p.distance_squared(Vec3::new(sx, sy, sz)) * inverse_radius2);
        let [jx, jy, jz, _] = self.jet;
        wind + Vec3::new(jx, jy, jz) * weight
    }

    /// Bounded fraction of the authored horizontal bend envelope. A steady
    /// 10 m/s wind reaches full deflection. Both card and mesh paths use it.
    #[inline]
    pub fn bend(&self, root: Vec3) -> Vec2 {
        let velocity = self.sample(root);
        let v = Vec2::new(velocity.x(), velocity.z());
        v / v.dot(v).max(100.).sqrt()
    }
}

#[inline]
fn eddy_offsets(p: Vec3) -> [f32; 3] {
    [
        p.x() * 0.31 + p.z() * 0.18,
        p.z() * 0.53 - p.x() * 0.24,
        p.y() * 0.35 + p.x() * 1.7 + p.z() * 1.3,
    ]
}
