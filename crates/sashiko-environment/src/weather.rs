use crate::{SECOND, Time};
use sashiko_math::{Vec2, Vec3};

/// Regional targets at reference elevation. Moisture is an authored baseline
/// for material blending. It does not represent accumulated surface water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    pub temperature_c: f32,
    pub humidity: f32,
    pub pressure_pa: f32,
    pub cloud_cover: f32,
    pub cloud_base_m: f32,
    pub cloud_depth_m: f32,
    pub rain_mm_h: f32,
    pub extinction_per_m: f32,
    pub moisture: f32,
    /// Horizontal velocity towards (+X, +Z), metres per second.
    pub wind: Vec2,
    pub gust_mps: f32,
    pub turbulence_mps: f32,
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            temperature_c: 20.,
            humidity: 0.5,
            pressure_pa: 101325.,
            cloud_cover: 0.,
            cloud_base_m: 1000.,
            cloud_depth_m: 300.,
            rain_mm_h: 0.,
            extinction_per_m: 0.0001,
            moisture: 0.,
            wind: Vec2::ZERO,
            gust_mps: 0.,
            turbulence_mps: 0.,
        }
    }
}

impl Weather {
    pub(crate) fn valid(&self) -> bool {
        let unit = 0.0..=1.;
        (-150.0..=150.).contains(&self.temperature_c)
            && unit.contains(&self.humidity)
            && (1.0..=200000.).contains(&self.pressure_pa)
            && unit.contains(&self.cloud_cover)
            && (-1e5..=1e5).contains(&self.cloud_base_m)
            && (1.0..=1e5).contains(&self.cloud_depth_m)
            && (0.0..=1e4).contains(&self.rain_mm_h)
            && unit.contains(&self.extinction_per_m)
            && unit.contains(&self.moisture)
            && self.wind.length() <= 500.
            && (0.0..=500.).contains(&self.gust_mps)
            && (0.0..=500.).contains(&self.turbulence_mps)
    }

    pub(crate) fn blend(self, end: Self, t: f32) -> Self {
        if t <= 0. {
            return self;
        }
        if t >= 1. {
            return end;
        }
        let mix = |a: f32, b: f32| a * (1. - t) + b * t;
        Self {
            temperature_c: mix(self.temperature_c, end.temperature_c),
            humidity: mix(self.humidity, end.humidity),
            pressure_pa: mix(self.pressure_pa, end.pressure_pa),
            cloud_cover: mix(self.cloud_cover, end.cloud_cover),
            cloud_base_m: mix(self.cloud_base_m, end.cloud_base_m),
            cloud_depth_m: mix(self.cloud_depth_m, end.cloud_depth_m),
            rain_mm_h: mix(self.rain_mm_h, end.rain_mm_h),
            extinction_per_m: mix(self.extinction_per_m, end.extinction_per_m),
            moisture: mix(self.moisture, end.moisture),
            wind: self.wind * (1. - t) + end.wind * t,
            gust_mps: mix(self.gust_mps, end.gust_mps),
            turbulence_mps: mix(self.turbulence_mps, end.turbulence_mps),
        }
    }
}

/// A moving band of extra cloud cover carrying the profile's precipitation.
/// The centre line passes through `origin` when the weather clock reads zero.
#[derive(Clone, Copy, Debug)]
pub struct RainBand {
    pub origin: Vec2,
    pub velocity: Vec2,
    pub half_width_m: f32,
    pub extra_cover: f32,
}

/// A compact weather front shared with shaders. The signed normalized distance
/// at a point is dot(xz, plane.xy) + plane.z. The last lane is peak extra cover.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Front([f32; 4]);

impl RainBand {
    pub(crate) fn valid(self) -> bool {
        self.origin.length() <= 1e7
            && (0.001..=500.).contains(&self.velocity.length())
            && (0.1..=1e6).contains(&self.half_width_m)
            && (0.0..=1.).contains(&self.extra_cover)
    }

    pub(crate) fn at(self, time: Time) -> Front {
        let n = self.velocity.normalize_or_zero() / self.half_width_m;
        let travel = time.weather as f64 / SECOND as f64 * f64::from(n.dot(self.velocity));
        Front([
            n.x(),
            n.y(),
            (-f64::from(n.dot(self.origin)) - travel) as f32,
            self.extra_cover,
        ])
    }
}

impl Front {
    pub fn plane(self) -> [f32; 4] {
        self.0
    }

    /// A missing band (zero plane) gives uniform precipitation.
    #[inline]
    pub fn weight(self, xz: Vec2) -> f32 {
        let [nx, nz, c, _] = self.0;
        let d = xz.x() * nx + xz.y() * nz + c;
        smooth(1. - d.abs())
    }

    pub fn coverage(self, base: f32, xz: Vec2) -> f32 {
        self.add_cover(base, self.weight(xz))
    }

    #[inline]
    fn add_cover(self, base: f32, weight: f32) -> f32 {
        (base + self.0[3] * weight).min(1.)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub center: Vec2,
    pub radius_m: f32,
    pub temperature_delta_c: f32,
    pub humidity_delta: f32,
    pub extra_extinction_per_m: f32,
}

impl Region {
    pub(crate) fn valid(self) -> bool {
        self.center.length() <= 1e7
            && (0.1..=1e6).contains(&self.radius_m)
            && self.temperature_delta_c.abs() <= 100.
            && self.humidity_delta.abs() <= 1.
            && (0.0..=1.).contains(&self.extra_extinction_per_m)
    }
}

#[inline]
pub(crate) fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Weather {
    #[inline]
    pub(crate) fn local(mut self, p: Vec3, region: Option<Region>, front: Front) -> Self {
        let xz = Vec2::new(p.x(), p.z());
        if let Some(r) = region {
            let d2 = xz.distance_squared(r.center);
            let radius2 = r.radius_m.powi(2);
            if d2 < radius2 {
                let w = smooth(1. - d2 / radius2);
                self.temperature_c += r.temperature_delta_c * w;
                self.humidity = (self.humidity + r.humidity_delta * w).clamp(0., 1.);
                self.extinction_per_m =
                    (self.extinction_per_m + r.extra_extinction_per_m * w).min(1.);
            }
        }
        self.temperature_c -= 0.0065 * p.y();
        let weight = front.weight(xz);
        self.cloud_cover = front.add_cover(self.cloud_cover, weight);
        self.rain_mm_h *= weight;
        self
    }

    /// Distance at which contrast falls to 2%, absent other occluders.
    /// None denotes zero extinction, avoiding infinities in recorded traces.
    pub fn visibility_m(&self) -> Option<f64> {
        (self.extinction_per_m > 0.).then(|| 3.912023005428146 / f64::from(self.extinction_per_m))
    }
}
