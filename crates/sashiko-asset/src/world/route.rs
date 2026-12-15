//! Cooked centre lines shared by terrain, scatter, water geometry and queries.
//! A knot's Y is an absolute road surface or water level, never the river bed.
use super::{Grid, identifier, invalid};
use crate::Digest;
use serde::{Deserialize, Serialize};
use std::io;

#[cfg(feature = "world-cook")]
mod spline;
#[cfg(feature = "world-cook")]
pub use spline::{Curve, Route};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Knot {
    pub xz: [f32; 2],
    pub y: f32,
    /// Full width, in metres.
    pub width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Section {
    /// Rise over horizontal run, not degrees.
    Road {
        max_grade: f32,
    },
    River {
        depth: f32,
        speed: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    pub point: Knot,
    pub distance: f32,
    pub tangent: [f32; 2],
}

impl Station {
    pub fn offset(self, metres: f32) -> [f32; 2] {
        let [x, z] = self.point.xz;
        [x - self.tangent[1] * metres, z + self.tangent[0] * metres]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ribbon {
    id: String,
    section: Section,
    material: String,
    shoulder: f32,
    stations: Vec<Station>,
    #[serde(skip)]
    bounds: [[f32; 2]; 2],
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Projection {
    pub station: Station,
    pub lateral: f32,
    /// Shortest horizontal distance to the centre line (includes end caps).
    pub radius: f32,
    pub weight: f32,
    pub past_end: bool,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Water {
    pub level: f32,
    pub depth: f32,
    pub velocity: [f32; 2],
}

pub(super) fn difference(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
pub(super) fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
pub(super) fn length(a: [f32; 2]) -> f32 {
    dot(a, a).sqrt()
}
pub(super) fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Knot {
    fn check(self, grid: &Grid, shoulder: f32) -> bool {
        let margin = self.width * 0.5 + shoulder;
        self.y.is_finite()
            && self.width >= f32::from(grid.step_m)
            && self.xz.into_iter().enumerate().all(|(i, p)| {
                let low = grid.origin[i] as f32;
                let high = low + f32::from(grid.dimensions[i]) * f32::from(grid.region_m);
                p - margin >= low && p + margin <= high
            })
    }

    fn lerp(self, b: Self, t: f32) -> Self {
        if t == 0. {
            return self;
        }
        if t == 1. {
            return b;
        }
        Self {
            xz: std::array::from_fn(|i| mix(self.xz[i], b.xz[i], t)),
            y: mix(self.y, b.y, t),
            width: mix(self.width, b.width, t),
        }
    }
}

impl Section {
    pub fn is_river(self) -> bool {
        matches!(self, Self::River { .. })
    }
    fn valid(self) -> bool {
        match self {
            Self::Road { max_grade } => max_grade.is_finite() && max_grade > 0.,
            Self::River { depth, speed } => {
                depth.is_finite() && depth > 0. && speed.is_finite() && speed >= 0.
            }
        }
    }
}

impl Ribbon {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn section(&self) -> Section {
        self.section
    }
    pub fn material(&self) -> &str {
        &self.material
    }
    pub fn shoulder(&self) -> f32 {
        self.shoulder
    }
    pub fn stations(&self) -> &[Station] {
        &self.stations
    }
    pub fn bounds(&self) -> [[f32; 2]; 2] {
        self.bounds
    }

    fn prepare(&mut self, grid: &Grid) -> io::Result<()> {
        if !identifier(&self.id)
            || !identifier(&self.material)
            || !self.section.valid()
            || !self.shoulder.is_finite()
            || self.shoulder < f32::from(grid.step_m)
            || self.stations.len() < 2
            || self.stations[0].distance != 0.
        {
            return Err(invalid(format!(
                "invalid route or cross-section: {}",
                self.id
            )));
        }
        self.bounds = [[f32::INFINITY; 2], [f32::NEG_INFINITY; 2]];
        for s in &self.stations {
            if !s.point.check(grid, self.shoulder)
                || !s.distance.is_finite()
                || !length(s.tangent).is_finite()
                || (length(s.tangent) - 1.).abs() > 0.001
            {
                return Err(invalid(format!(
                    "{}: invalid station or footprint outside grid at {:?}",
                    self.id, s.point.xz
                )));
            }
            let margin = s.point.width * 0.5 + self.shoulder;
            for i in 0..2 {
                self.bounds[0][i] = self.bounds[0][i].min(s.point.xz[i] - margin);
                self.bounds[1][i] = self.bounds[1][i].max(s.point.xz[i] + margin);
            }
        }
        for pair in self.stations.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let delta = difference(b.point.xz, a.point.xz);
            let run = length(delta);
            let rise = b.point.y - a.point.y;
            if run < 0.001
                || b.distance <= a.distance
                || (a.distance + run - b.distance).abs() > 0.001
                || [-0.5, 0.5].iter().any(|side| {
                    dot(
                        delta,
                        difference(
                            b.offset(side * b.point.width),
                            a.offset(side * a.point.width),
                        ),
                    ) <= 0.
                })
            {
                return Err(invalid(format!(
                    "{}: coincident points or folded bend at {:?}",
                    self.id, a.point.xz
                )));
            }
            match self.section {
                Section::Road { max_grade } if rise.abs() > max_grade * run + 0.00001 => {
                    return Err(invalid(format!(
                        "{}: road grade {:.3} exceeds {} at {:?}",
                        self.id,
                        rise.abs() / run,
                        max_grade,
                        a.point.xz
                    )));
                }
                Section::River { .. } if rise > 0. => {
                    return Err(invalid(format!(
                        "{}: river flows uphill at {:?}",
                        self.id, a.point.xz
                    )));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Nearest point along the baked polyline. The distance along the line and
    /// the two margins are interpolated from the same segment as the water.
    pub fn project(&self, xz: [f32; 2]) -> Option<Projection> {
        if xz
            .iter()
            .enumerate()
            .any(|(i, x)| !(self.bounds[0][i]..=self.bounds[1][i]).contains(x))
        {
            return None;
        }
        let mut best = None;
        let mut min = f32::INFINITY;
        for pair in self.stations.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let v = difference(b.point.xz, a.point.xz);
            let t = dot(difference(xz, a.point.xz), v) / dot(v, v);
            let u = t.clamp(0., 1.);
            let p = a.point.lerp(b.point, u);
            let d = difference(xz, p.xz);
            let r2 = dot(d, d);
            if r2 < min {
                min = r2;
                best = Some((a, b, p, t, d, v));
            }
        }
        let (a, b, p, t, d, v) = best?;
        let radius = min.sqrt();
        let blend = ((radius - p.width * 0.5) / self.shoulder).clamp(0., 1.);
        if blend >= 1. {
            return None;
        }
        let tangent = v.map(|k| k / length(v));
        let past_end = (a.distance == 0. && t < 0.)
            || (b.distance == self.stations.last()?.distance && t > 1.);
        Some(Projection {
            station: Station {
                point: p,
                tangent,
                distance: mix(a.distance, b.distance, t.clamp(0., 1.)),
            },
            radius,
            lateral: tangent[0] * d[1] - tangent[1] * d[0],
            past_end,
            weight: 1. - blend * blend * (3. - 2. * blend),
        })
    }

    pub fn water(&self, xz: [f32; 2], ground: f32) -> Option<Water> {
        let Section::River { speed, .. } = self.section else {
            return None;
        };
        let hit = self.project(xz)?;
        let level = hit.station.point.y;
        if hit.past_end
            || hit.radius > hit.station.point.width * 0.5
            || !ground.is_finite()
            || ground >= level
        {
            return None;
        }
        Some(Water {
            level,
            depth: level - ground,
            velocity: hit.station.tangent.map(|v| speed * v),
        })
    }
}

/// A compact, bounded record of the derived tracks. The source stamp also
/// distinguishes edits hidden beneath a road whose final heights are identical.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Routes {
    source: Digest,
    lines: Vec<Ribbon>,
}

const MAX_STATIONS: usize = 16384;
const MAX_ROUTES: usize = 128;
pub(super) const BYTE_LIMIT: usize = 8 << 20;

impl Routes {
    pub fn lines(&self) -> &[Ribbon] {
        &self.lines
    }
    pub fn at(&self, xz: [f32; 2]) -> Option<(&Ribbon, Projection)> {
        self.lines
            .iter()
            .find_map(|r| r.project(xz).map(|hit| (r, hit)))
    }
    pub fn water(&self, xz: [f32; 2], ground: f32) -> Option<Water> {
        self.lines.iter().find_map(|r| r.water(xz, ground))
    }
    pub(super) fn decode(data: &[u8], grid: &Grid) -> io::Result<Self> {
        let mut routes: Self = serde_json::from_slice(data)?;
        if !(1..=MAX_ROUTES).contains(&routes.lines.len())
            || routes.lines.iter().map(|r| r.stations.len()).sum::<usize>() > MAX_STATIONS
            || routes.lines.windows(2).any(|w| w[0].id >= w[1].id)
        {
            return Err(invalid("invalid route order or capacity"));
        }
        for line in &mut routes.lines {
            line.prepare(grid)?;
        }
        Ok(routes)
    }
}
