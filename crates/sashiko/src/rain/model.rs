//! Rain rates are litres per square metre per hour. The number of
//! representative samples never determines the water budget.
use crate::math::{Vec2, Vec3};

const EDGES: [f32; 12] = [0.2, 0.4, 0.65, 0.9, 1.2, 1.6, 2., 2.5, 3., 3.7, 4.6, 6.];
pub(super) const CLASSES: usize = EDGES.len() - 1;

#[derive(Debug, Clone, Copy, Default)]
pub struct RainClass {
    pub diameter_mm: f32,
    pub fall_m_s: f32,
    pub number_m3: f32,
}
impl RainClass {
    pub fn flux_mm_h(self) -> f32 {
        // volume in mm³, one litre = 10^6 mm³
        self.number_m3
            * self.fall_m_s
            * self.diameter_mm.powi(3)
            * std::f32::consts::FRAC_PI_6
            * 0.0036
    }
    pub(super) fn velocity(self, wind: Vec3) -> Vec3 {
        let coupling = 1. / (1. + 0.22 * self.diameter_mm);
        Vec3::new(wind.x() * coupling, -self.fall_m_s, wind.z() * coupling)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RainModel {
    classes: [RainClass; CLASSES],
    projected: f32,
    resolved: f32,
}
impl RainModel {
    /// Marshall–Palmer spectrum (D in mm) with an Atlas-type fall-speed
    /// curve. Discretisation and truncation are corrected in volume flux.
    pub fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() { rate.max(0.) } else { 0. };
        let slope = 4.1 * rate.max(0.001).powf(-0.21);
        let mut classes = std::array::from_fn(|i| {
            let d = (EDGES[i] + EDGES[i + 1]) * 0.5;
            RainClass {
                diameter_mm: d,
                fall_m_s: 9.65 - 10.3 * (-0.6 * d).exp(),
                number_m3: 8000. * (-slope * d).exp() * (EDGES[i + 1] - EDGES[i]),
            }
        });
        let scale = rate / classes.iter().map(|c| c.flux_mm_h()).sum::<f32>();
        let mut projected = 0.;
        let mut resolved = 0.;
        for c in &mut classes {
            c.number_m3 *= scale;
            projected += c.number_m3 * c.diameter_mm.powi(2);
            if c.diameter_mm >= 1.6 {
                resolved += c.flux_mm_h();
            }
        }
        Self {
            classes,
            projected,
            resolved,
        }
    }
    pub fn classes(&self) -> &[RainClass] {
        &self.classes
    }
    /// Integrate only the unresolved part over long paths. Geometric
    /// cross-section is in m² per m³; no second grey overlay is applied.
    pub fn extinction_per_m(&self) -> f32 {
        self.projected * std::f32::consts::FRAC_PI_4 * 1.0e-6
    }
    pub(super) fn projected_fraction(&self, c: RainClass) -> f32 {
        c.number_m3 * c.diameter_mm.powi(2) / self.projected.max(f32::MIN_POSITIVE)
    }
    pub(super) fn resolved_drop(&self, u: f32) -> RainClass {
        let mut amount = u * self.resolved;
        for c in self.classes {
            if c.diameter_mm >= 1.6 {
                amount -= c.flux_mm_h();
                if amount <= 0. {
                    return c;
                }
            }
        }
        self.classes[CLASSES - 1]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RainSurface {
    #[default]
    Soil,
    Gravel,
    Rock,
    Leaf,
    Pool,
    River,
}

#[derive(Clone, Copy, Debug)]
pub struct RainContact {
    pub point: Vec3,
    pub normal: Vec3,
    pub surface: RainSurface,
    /// Film coverage, independent of any exposed open water.
    pub film: f32,
    pub depth_m: f32,
    pub current: Vec2,
}
impl RainContact {
    pub fn at(point: Vec3) -> Self {
        Self {
            point,
            normal: Vec3::Y,
            surface: RainSurface::Soil,
            film: 0.,
            depth_m: 0.,
            current: Vec2::ZERO,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RainImpact {
    pub contact: RainContact,
    pub tick: u32,
    pub fraction: f32,
    pub velocity: Vec3,
    pub diameter_mm: f32,
}
impl RainImpact {
    pub fn relative(self) -> Vec3 {
        let v = self.contact.current;
        self.velocity - Vec3::new(v.x(), 0., v.y())
    }
    pub fn energy_j(self) -> f32 {
        let speed = (-self.relative().dot(self.contact.normal)).max(0.);
        std::f32::consts::FRAC_PI_6 * 0.5e-6 * self.diameter_mm.powi(3) * speed * speed
    }
    pub fn wave_strength(self) -> f32 {
        let depth = (self.contact.depth_m / 0.006).clamp(0., 1.);
        ((self.energy_j() / 0.00035).sqrt() * (0.33 + 0.67 * depth)).clamp(0.06, 2.8)
    }
}
