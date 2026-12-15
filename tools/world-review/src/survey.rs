//! Read-only terrain measurements. Resolve the immutable base and the requested
//! cook explicitly; never inspect a moving game pointer or an unsaved draft.
use crate::{Digest, Result, Review, invalid, landscape::Location};
use sashiko::{
    asset::world::{
        Grid, Layers, WorldSource,
        route::{Ribbon, Route, Section, Water},
    },
    authoring::world::{Area, Measurement, Surface},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_SAMPLES: usize = 8192;
type Xz = [f32; 2];

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurveyQuery {
    #[serde(default)]
    pub points: Vec<Xz>,
    pub area: Option<Area>,
}

#[derive(Debug, Serialize)]
pub struct SurveyPoint {
    #[serde(flatten)]
    pub terrain: Measurement,
    pub landscape: Option<Location>,
    pub route: Option<String>,
    pub water: Option<Water>,
    pub manual: Vec<String>,
    pub pinned: Vec<String>,
    pub generated: BTreeMap<String, usize>,
}

#[derive(Debug, Serialize)]
pub struct Survey {
    pub revision: Digest,
    pub samples: usize,
    pub capacity: usize,
    pub max_offset_cm: i16,
    pub step_m: u16,
    pub points: Vec<SurveyPoint>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileQuery {
    /// Follow an authored centre line or supply a line in world metres.
    pub route: Option<String>,
    #[serde(default)]
    pub line: Vec<Xz>,
    /// Horizontal distance along the route for a cross section.
    pub across_at: Option<f32>,
    pub half_width: Option<f32>,
    pub spacing: Option<f32>,
}

#[derive(Debug, Serialize)]
pub struct ProfilePoint {
    pub distance: f32,
    pub xz: Xz,
    pub before: f32,
    pub after: f32,
    pub water: Option<f32>,
    pub protected: bool,
}

#[derive(Debug, Serialize)]
pub struct Profile {
    pub revision: Digest,
    pub samples: Vec<ProfilePoint>,
}

fn distance(a: Xz, b: Xz) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn find<'a>(layers: &'a Layers, id: &str) -> Option<&'a Ribbon> {
    layers
        .routes
        .as_ref()?
        .lines()
        .iter()
        .find(|r| r.id() == id)
}

fn cross(line: &Ribbon, at: f32, width: Option<f32>) -> Result<Vec<Xz>> {
    let pair = line
        .stations()
        .windows(2)
        .find(|s| s[0].distance <= at && at <= s[1].distance)
        .ok_or_else(|| invalid("cross section lies outside the route"))?;
    let (a, b) = (pair[0], pair[1]);
    let t = (at - a.distance) / (b.distance - a.distance);
    let half = width.unwrap_or(a.point.width.max(b.point.width) * 0.5 + line.shoulder());
    if !half.is_finite() || half <= 0. {
        return Err(invalid("invalid section half_width"));
    }
    Ok([-half, half]
        .map(|d| std::array::from_fn(|k| a.offset(d)[k] * (1. - t) + b.offset(d)[k] * t))
        .to_vec())
}

impl ProfileQuery {
    fn path(&self, base: &Layers, selected: &Layers) -> Result<Vec<Xz>> {
        if let Some(id) = &self.route {
            if !self.line.is_empty() {
                return Err(invalid("specify route or line"));
            }
            let r = find(selected, id)
                .or_else(|| find(base, id))
                .ok_or_else(|| invalid(format!("unknown route {id}")))?;
            if let Some(d) = self.across_at {
                return cross(r, d, self.half_width);
            }
            if self.half_width.is_some() {
                return Err(invalid("half_width requires across_at"));
            }
            Ok(r.stations().iter().map(|s| s.point.xz).collect())
        } else if self.line.len() >= 2 && self.across_at.is_none() && self.half_width.is_none() {
            Ok(self.line.clone())
        } else {
            Err(invalid("expected a route or two or more points"))
        }
    }
}

/// Sample equal horizontal intervals without duplicating interior knots.
fn resample(points: &[Xz], spacing: f32) -> Result<Vec<(f32, Xz)>> {
    if !spacing.is_finite() || spacing <= 0. {
        return Err(invalid("invalid profile spacing"));
    }
    let mut samples = Vec::new();
    let mut start = 0.;
    for p in points.windows(2) {
        let length = distance(p[0], p[1]);
        if !length.is_finite() || length < 0.0001 {
            return Err(invalid("invalid or coincident profile points"));
        }
        while (samples.len() as f32) * spacing < start + length {
            if samples.len() >= MAX_SAMPLES - 1 {
                return Err(invalid("too many profile samples"));
            }
            let d = samples.len() as f32 * spacing;
            let t = (d - start) / length;
            samples.push((
                d,
                std::array::from_fn(|k| p[0][k] + (p[1][k] - p[0][k]) * t),
            ));
        }
        start += length;
    }
    samples.push((
        start,
        *points.last().ok_or_else(|| invalid("empty profile"))?,
    ));
    Ok(samples)
}

impl Review {
    pub fn route_source(&self, revision: Digest) -> Result<Vec<Route>> {
        let source = WorldSource::read(
            &self.version(revision).join("source"),
            &self.project.grid,
            self.project.limits,
        )?;
        Ok(source.routes)
    }

    pub fn survey(&self, revision: Digest, query: SurveyQuery) -> Result<Survey> {
        let grid = &self.project.grid;
        let rules = self.project.terrain;
        let layers = self.layers(revision)?;
        let surface = Surface::new(grid, rules, &layers)?;
        let mut coords = query.points;
        let step = f32::from(grid.step_m);
        if let Some(area) = query.area {
            coords.extend(
                area.points(grid)
                    .map_err(invalid)?
                    .into_iter()
                    .map(|p| p.map(|c| f32::from(c) * step)),
            );
        }
        if !(1..=MAX_SAMPLES).contains(&coords.len()) {
            return Err(invalid("survey requires 1..8192 points"));
        }
        let mut points = Vec::with_capacity(coords.len());
        // Count generated objects by nearest terrain node once per query.
        let mut counts = BTreeMap::<[i32; 2], (BTreeMap<String, usize>, Vec<String>)>::new();
        let key = |xz: Xz| xz.map(|v| (v / step).round() as i32);
        if let Some(map) = &layers.biomes {
            let requested: BTreeSet<_> = coords.iter().copied().map(key).collect();
            for g in map.instances() {
                let at = key(g.xz);
                if requested.contains(&at) {
                    let (by_rule, pins) = counts.entry(at).or_default();
                    *by_rule
                        .entry(map.rules()[g.rule as usize].id.clone())
                        .or_default() += 1;
                    if g.pinned {
                        pins.push(format!("{:016x}", g.id));
                    }
                }
            }
        }
        for xz in coords {
            let terrain = surface.measure(xz)?;
            let (generated, pinned) = counts.get(&key(xz)).cloned().unwrap_or_default();
            points.push(SurveyPoint {
                landscape: layers.biomes.as_ref().and_then(|m| Location::at(m, xz)),
                route: layers
                    .routes
                    .as_ref()
                    .and_then(|n| n.at(xz))
                    .map(|(r, _)| r.id().to_owned()),
                water: layers.routes.as_ref().and_then(|n| n.water(xz, terrain.y)),
                terrain,
                generated,
                pinned,
                manual: layers
                    .placements
                    .iter()
                    .filter(|p| key([p.x.into(), p.z.into()]) == key(xz))
                    .map(|p| p.id.clone())
                    .collect(),
            });
        }
        Ok(Survey {
            revision,
            samples: layers.terrain.len(),
            capacity: rules.capacity,
            max_offset_cm: rules.max_cm,
            step_m: grid.step_m,
            points,
        })
    }

    pub fn profile(&self, revision: Digest, query: &ProfileQuery) -> Result<Profile> {
        let base = self.layers(self.data.base)?;
        let other = (revision != self.data.base)
            .then(|| self.layers(revision))
            .transpose()?;
        let after = other.as_ref().unwrap_or(&base);
        let grid = &self.project.grid;
        let rules = self.project.terrain;
        let original = Surface::new(grid, rules, &base)?;
        let current = Surface::new(grid, rules, after)?;
        let mut samples = Vec::new();
        for (distance, xz) in resample(
            &query.path(&base, after)?,
            query.spacing.unwrap_or(f32::from(grid.step_m) * 0.5),
        )? {
            let m = current.measure(xz)?;
            samples.push(ProfilePoint {
                distance,
                xz,
                before: original.height(xz),
                after: m.y,
                water: after
                    .routes
                    .as_ref()
                    .and_then(|r| r.water(xz, m.y))
                    .map(|w| w.level),
                protected: m.protected,
            });
        }
        Ok(Profile { revision, samples })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Earthworks {
    pub cells: BTreeSet<[u16; 2]>,
    pub cut_m3: f64,
    pub fill_m3: f64,
    pub routes: Vec<LineCheck>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LineCheck {
    pub id: String,
    pub section: Section,
    pub length: f32,
    pub min_width: f32,
    pub max_grade: f32,
    pub max_step: f32,
    pub min_depth: Option<f32>,
    pub warnings: Vec<String>,
}

impl Earthworks {
    pub(crate) fn compare(
        project: &crate::Project,
        base: &Layers,
        selected: &Layers,
    ) -> Result<Self> {
        let mut out = Self::default();
        let grid = &project.grid;
        let mut changes = BTreeMap::new();
        for &(p, d) in &base.terrain {
            changes.insert(p, -i32::from(d));
        }
        for &(p, d) in &selected.terrain {
            *changes.entry(p).or_default() += i32::from(d);
        }
        for (p, delta) in changes {
            if delta == 0 {
                continue;
            }
            // A changed height affects normals one sample beyond its owner.
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let q = [p[0].saturating_add(dx), p[1].saturating_add(dz)];
                    if let Ok(c) = grid.owner(q, true) {
                        out.cells.insert(c);
                    }
                }
            }
            let v = f64::from(delta) * 0.01 * f64::from(grid.step_m).powi(2);
            out.cut_m3 += (-v).max(0.);
            out.fill_m3 += v.max(0.);
        }
        if let Some(routes) = &selected.routes {
            let surface = Surface::new(grid, project.terrain, selected)?;
            for r in routes.lines() {
                out.routes.push(LineCheck::measure(&surface, r, grid)?);
            }
        }
        Ok(out)
    }
}

impl LineCheck {
    fn measure(surface: &Surface<'_>, r: &Ribbon, grid: &Grid) -> Result<Self> {
        let mut out = Self {
            id: r.id().to_owned(),
            section: r.section(),
            length: r.stations().last().unwrap().distance,
            min_width: f32::INFINITY,
            max_grade: 0.,
            max_step: 0.,
            min_depth: None,
            warnings: Vec::new(),
        };
        let mut previous: Option<(f32, f32)> = None;
        let mut leaks = 0;
        for s in r.stations() {
            let p = s.point;
            let ground = surface.height(p.xz);
            out.min_width = out.min_width.min(p.width);
            let h = if r.section().is_river() {
                let depth = p.y - ground;
                out.min_depth = Some(out.min_depth.map_or(depth, |v| v.min(depth)));
                for side in [-1., 1.] {
                    let bank = s.offset(side * (p.width * 0.5 + r.shoulder() * 0.5));
                    if surface.height(bank) < p.y - 0.01 {
                        leaks += 1;
                    }
                }
                p.y
            } else {
                ground
            };
            if let Some((d, y)) = previous {
                let step = (h - y).abs();
                out.max_step = out.max_step.max(step);
                out.max_grade = out.max_grade.max(step / (s.distance - d));
            }
            previous = Some((s.distance, h));
        }
        if out.min_width < 2. * f32::from(grid.step_m) {
            out.warnings.push("幅が地形格子2個分未満です".into());
        }
        if let Section::Road { max_grade } = r.section()
            && out.max_grade > max_grade + 0.01
        {
            out.warnings
                .push("地形に反映した道の勾配が指定を超えます".into());
        }
        if out.min_depth.is_some_and(|d| d <= 0.01) {
            out.warnings.push("中心線の水深が不足しています".into());
        }
        if leaks > 0 {
            out.warnings
                .push(format!("水位より低い河岸が {leaks} 点あります"));
        }
        Ok(out)
    }
}

#[cfg(feature = "studio")]
impl Earthworks {
    pub(crate) fn summary(&self) -> String {
        use std::fmt::Write;
        if self.cells.is_empty() && self.routes.is_empty() {
            return String::new();
        }
        let mut msg = format!(
            "\n\n地形  {} 区画    切土 {:.1} m³    盛土 {:.1} m³",
            self.cells.len(),
            self.cut_m3,
            self.fill_m3
        );
        for r in &self.routes {
            let _ = write!(
                msg,
                "\n{}    {:.1} m    最大勾配 {:.1} %",
                r.id,
                r.length,
                r.max_grade * 100.
            );
            for note in &r.warnings {
                let _ = write!(msg, "\n  {note}");
            }
        }
        msg
    }
}
