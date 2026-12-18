//! Cooked centre lines shared by terrain, scatter, water geometry and queries.
//! A knot's Y is an absolute road surface or water level, never the river bed.
use super::{Grid, identifier, invalid};
use crate::Digest;
use serde::{Deserialize, Serialize};
use std::io;

mod lookup;
mod water;
use lookup::{Entry, Lookup};
pub use water::Water;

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
pub struct Track {
    pub id: String,
    pub section: Section,
    pub material: String,
    pub shoulder: f32,
    pub stations: Vec<Station>,
}

/// An immutable, checked track. Only cook and decode can prepare the lookup.
/// Its serialized form contains just the track, never the derived index.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Ribbon {
    track: Track,
    #[serde(skip)]
    lookup: Lookup,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Projection {
    pub station: Station,
    pub lateral: f32,
    /// Shortest horizontal distance to the centre line (includes end caps).
    pub radius: f32,
    pub weight: f32,
}

fn cross(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

fn difference(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
fn length(a: [f32; 2]) -> f32 {
    dot(a, a).sqrt()
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Knot {
    pub fn check(self, grid: &Grid, shoulder: f32) -> bool {
        let margin = self.width * 0.5 + shoulder;
        self.y.is_finite()
            && self.width >= f32::from(grid.step_m)
            && self.xz.into_iter().enumerate().all(|(i, p)| {
                let low = grid.origin[i] as f32;
                let high = low + f32::from(grid.dimensions[i]) * f32::from(grid.region_m);
                p - margin >= low && p + margin <= high
            })
    }

    pub fn lerp(self, b: Self, t: f32) -> Self {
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

impl Track {
    fn prepare(self, grid: &Grid, remaining: &mut usize) -> io::Result<Ribbon> {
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
        }
        for pair in self.stations.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let delta = difference(b.point.xz, a.point.xz);
            let run = length(delta);
            let rise = b.point.y - a.point.y;
            let folded = self.section.is_river() && {
                let quad = water::quad(a, b);
                Station::TRIANGLES
                    .iter()
                    .any(|indices| water::area(indices.map(|i| quad[i])) >= 0.)
            };
            if !run.is_finite()
                || run < 0.001
                || !rise.is_finite()
                || b.distance <= a.distance
                || (a.distance + run - b.distance).abs() > 0.001
                || folded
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
        let lookup = Lookup::build(
            &self.stations,
            self.shoulder,
            f32::from(grid.step_m),
            remaining,
        )?;
        Ok(Ribbon {
            track: self,
            lookup,
        })
    }
}

impl Ribbon {
    pub fn id(&self) -> &str {
        &self.track.id
    }
    pub fn section(&self) -> Section {
        self.track.section
    }
    pub fn material(&self) -> &str {
        &self.track.material
    }
    pub fn shoulder(&self) -> f32 {
        self.track.shoulder
    }
    pub fn bounds(&self) -> [[f32; 2]; 2] {
        self.lookup.bounds
    }
    pub fn stations(&self) -> &[Station] {
        &self.track.stations
    }
    pub fn length(&self) -> f32 {
        self.track
            .stations
            .last()
            .expect("validated route")
            .distance
    }

    fn segments<'a>(
        &'a self,
        entries: &'a [Entry],
    ) -> impl Iterator<Item = (Station, Station)> + 'a {
        entries.iter().map(|&(_, i)| {
            let index = usize::from(i);
            (self.track.stations[index], self.track.stations[index + 1])
        })
    }

    /// Nearest point along the centre line, including the rounded end caps
    /// of the terrain footprint. Use water() for the actual wet surface.
    pub fn project(&self, xz: [f32; 2]) -> Option<Projection> {
        self.nearest(xz, self.lookup.near(xz))
    }

    /// Visit each touched lattice point exactly once, even at joins.
    #[cfg(feature = "world-encode")]
    pub fn footprint(&self) -> impl Iterator<Item = ([i16; 2], Projection)> {
        self.lookup
            .lattice()
            .filter_map(|(p, xz, entries)| self.nearest(xz, entries).map(|hit| (p, hit)))
    }

    fn nearest(&self, xz: [f32; 2], entries: &[Entry]) -> Option<Projection> {
        let mut best = None;
        let mut min = f32::INFINITY;
        for (a, b) in self.segments(entries) {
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
        let blend = ((radius - p.width * 0.5) / self.shoulder()).clamp(0., 1.);
        if blend >= 1. {
            return None;
        }
        let tangent = v.map(|k| k / length(v));
        Some(Projection {
            station: Station {
                point: p,
                tangent,
                distance: mix(a.distance, b.distance, t.clamp(0., 1.)),
            },
            radius,
            lateral: cross(tangent, d),
            weight: 1. - blend * blend * (3. - 2. * blend),
        })
    }
}

/// A compact, bounded record of the derived tracks. The source stamp also
/// distinguishes edits hidden beneath a road whose final heights are identical.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Routes {
    source: Digest,
    lines: Vec<Ribbon>,
}

pub const MAX_STATIONS: usize = 16384;
const MAX_ENTRIES: usize = 1 << 19;
const _: () = assert!(MAX_STATIONS <= u16::MAX as usize);

pub const MAX_ROUTES: usize = 128;
pub const BYTE_LIMIT: usize = 8 << 20;

impl Routes {
    pub fn lines(&self) -> &[Ribbon] {
        &self.lines
    }
    pub fn find(&self, id: &str) -> Option<&Ribbon> {
        let i = self.lines.binary_search_by_key(&id, |r| r.id()).ok()?;
        Some(&self.lines[i])
    }

    pub fn at(&self, xz: [f32; 2]) -> Option<(&Ribbon, Projection)> {
        self.lines
            .iter()
            .find_map(|r| r.project(xz).map(|hit| (r, hit)))
    }
    pub fn water(&self, xz: [f32; 2], ground: f32) -> Option<Water> {
        self.lines.iter().find_map(|r| r.water(xz, ground))
    }
    pub fn decode(data: &[u8], grid: &Grid) -> io::Result<Self> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Stored {
            source: Digest,
            lines: Vec<Track>,
        }
        let raw: Stored = serde_json::from_slice(data)?;
        Self::prepare(raw.source, raw.lines, grid)
    }

    pub fn prepare(source: Digest, tracks: Vec<Track>, grid: &Grid) -> io::Result<Self> {
        grid.lattice_bounds()?;
        if !(1..=MAX_ROUTES).contains(&tracks.len())
            || tracks.iter().map(|r| r.stations.len()).sum::<usize>() > MAX_STATIONS
            || tracks.windows(2).any(|w| w[0].id >= w[1].id)
        {
            return Err(invalid("invalid route order or capacity"));
        }
        let mut remaining = MAX_ENTRIES;
        let lines = tracks
            .into_iter()
            .map(|line| line.prepare(grid, &mut remaining))
            .collect::<io::Result<_>>()?;
        Ok(Self { source, lines })
    }
}
