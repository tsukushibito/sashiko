//! Edits are always computed from an immutable, pre-operation lattice.
//! Public horizontal and vertical units are metres; offsets are stored in cm.
use super::{Area, Point};
use crate::asset::world::{
    Grid, Layers, Sample, WorldSource,
    route::{Routes, Section},
};
use crate::space::sculpt::{Stroke, TerrainEdits};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

/// Project-specific base, protection and capacity for a shared terrain lattice.
#[derive(Clone, Copy)]
pub struct TerrainRules {
    pub base: fn(Point) -> f32,
    pub editable: fn(Point) -> bool,
    pub max_cm: i16,
    pub capacity: usize,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum Grade {
    /// Height at the origin, followed by rise per metre in X and Z.
    Plane {
        origin: [f32; 2],
        y: f32,
        #[serde(default)]
        slope: [f32; 2],
    },
    Smooth {
        strength: f32,
    },
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Measurement {
    pub xz: [f32; 2],
    pub y: f32,
    pub slope_deg: f32,
    pub normal: [f32; 3],
    /// Discrete Laplacian in inverse metres.
    pub curvature: f32,
    pub protected: bool,
}

pub struct Surface<'a> {
    grid: &'a Grid,
    rules: TerrainRules,
    terrain: TerrainEdits,
}

impl<'a> Surface<'a> {
    pub fn new(grid: &'a Grid, rules: TerrainRules, layers: &Layers) -> io::Result<Self> {
        let terrain =
            TerrainEdits::from_samples(layers.terrain.clone()).map_err(io::Error::other)?;
        if grid.step_m == 0 || grid.dimensions.contains(&0) || grid.region_m == 0 {
            return Err(io::Error::other("invalid survey grid"));
        }
        Ok(Self {
            grid,
            rules,
            terrain,
        })
    }
    pub fn height(&self, xz: [f32; 2]) -> f32 {
        self.terrain
            .height(xz.map(|c| c / f32::from(self.grid.step_m)), self.rules.base)
    }
    pub fn measure(&self, xz: [f32; 2]) -> io::Result<Measurement> {
        let step = f32::from(self.grid.step_m);
        let y = self.height(xz);
        let mut gradient = [0.; 2];
        let mut curvature = 0.;
        for i in 0..2 {
            let lo = self.grid.origin[i] as f32;
            let hi = lo + f32::from(self.grid.dimensions[i]) * f32::from(self.grid.region_m);
            if !(lo..=hi).contains(&xz[i]) {
                return Err(io::Error::other("survey outside world"));
            }
            let mut a = xz;
            let mut b = xz;
            a[i] = (a[i] - step).max(lo);
            b[i] = (b[i] + step).min(hi);
            let (before, after) = (self.height(a), self.height(b));
            gradient[i] = (after - before) / (b[i] - a[i]);
            if a[i] < xz[i] && b[i] > xz[i] {
                curvature += 2. * ((after - y) / (b[i] - xz[i]) - (y - before) / (xz[i] - a[i]))
                    / (b[i] - a[i]);
            }
        }
        let [dx, dz] = gradient;
        let norm = (1. + dx * dx + dz * dz).sqrt();
        if !norm.is_finite() || !curvature.is_finite() || !y.is_finite() {
            return Err(io::Error::other("invalid survey height"));
        }
        Ok(Measurement {
            xz,
            y,
            slope_deg: dx.hypot(dz).atan().to_degrees(),
            normal: [-dx / norm, 1. / norm, -dz / norm],
            curvature,
            protected: !(self.rules.editable)(xz.map(|c| (c / step).round() as i16)),
        })
    }
}

fn neighbours([x, z]: Point) -> [Point; 4] {
    [
        [x.saturating_sub(1), z],
        [x.saturating_add(1), z],
        [x, z.saturating_sub(1)],
        [x, z.saturating_add(1)],
    ]
}

impl TerrainRules {
    pub(super) fn brush(
        self,
        grid: &Grid,
        samples: &mut Vec<Sample>,
        stroke: Stroke,
    ) -> Result<(), String> {
        let mut terrain = TerrainEdits::from_samples(std::mem::take(samples))?;
        let step = f32::from(grid.step_m);
        let changed = terrain.apply(
            Stroke {
                center: stroke.center.map(|v| v / step),
                radius: stroke.radius / step,
                ..stroke
            },
            self.capacity,
            self.max_cm,
            self.base,
            |p| grid.owner(p, true).is_ok() && (self.editable)(p),
        )?;
        if !changed {
            return Err("brush outside editable terrain or no effect".into());
        }
        *samples = terrain.samples().collect();
        Ok(())
    }

    fn store(self, next: &mut BTreeMap<Point, i16>, point: Point, y: f32) -> Result<(), String> {
        if !(self.editable)(point) {
            return Err(format!("protected terrain at lattice {point:?}"));
        }
        let cm = ((y - (self.base)(point)) * 100.).round();
        if !cm.is_finite() || cm.abs() > f32::from(self.max_cm) {
            return Err(format!("height limit at lattice {point:?} ({cm} cm)"));
        }
        if cm == 0. {
            next.remove(&point);
        } else {
            next.insert(point, cm as i16);
        }
        Ok(())
    }
    fn finish(self, next: BTreeMap<Point, i16>) -> Result<Vec<Sample>, String> {
        if next.len() > self.capacity {
            return Err(format!(
                "terrain capacity exceeded: {} / {}",
                next.len(),
                self.capacity
            ));
        }
        Ok(next.into_iter().collect())
    }

    pub(super) fn grade(
        self,
        grid: &Grid,
        samples: &mut Vec<Sample>,
        area: &Area,
        grade: Grade,
        feather: f32,
    ) -> Result<(), String> {
        let step = f32::from(grid.step_m);
        if !feather.is_finite() || feather < 0. || step <= 0. {
            return Err("invalid grading feather".into());
        }
        let mask: BTreeSet<_> = area.points(grid)?.into_iter().collect();
        if mask.is_empty() {
            return Err("empty grading area".into());
        }
        let mut next: BTreeMap<_, _> = samples.iter().copied().collect();
        let original = TerrainEdits::from_samples(std::mem::take(samples))?;
        let height = |p| (self.base)(p) + original.offset(p);
        // Manhattan distance to the outside of the selected area, in lattice
        // steps. This also feathers holes and irregular annotation boundaries.
        let mut distance = BTreeMap::new();
        let mut edge = std::collections::VecDeque::new();
        if feather > 0. {
            for &p in &mask {
                if neighbours(p).iter().any(|q| !mask.contains(q)) {
                    edge.push_back(p);
                    distance.insert(p, step);
                }
            }
            while let Some(p) = edge.pop_front() {
                let d = distance[&p] + step;
                if d >= feather {
                    continue;
                }
                for q in neighbours(p) {
                    if mask.contains(&q) && !distance.contains_key(&q) {
                        distance.insert(q, d);
                        edge.push_back(q);
                    }
                }
            }
        }
        for p in mask {
            let old = height(p);
            let target = match grade {
                Grade::Plane { origin, y, slope } => {
                    y + (f32::from(p[0]) * step - origin[0]) * slope[0]
                        + (f32::from(p[1]) * step - origin[1]) * slope[1]
                }
                Grade::Smooth { strength } => {
                    if !(0.0..=1.0).contains(&strength) {
                        return Err("expected smoothing strength in 0..1".into());
                    }
                    let mean = neighbours(p)
                        .map(|q| {
                            if grid.owner(q, true).is_ok() {
                                height(q)
                            } else {
                                old
                            }
                        })
                        .iter()
                        .sum::<f32>()
                        * 0.25;
                    old + (mean - old) * strength
                }
            };
            let t = distance.get(&p).map_or(1., |d| (d / feather).min(1.));
            self.store(&mut next, p, old + (target - old) * t * t * (3. - 2. * t))?;
        }
        *samples = self.finish(next)?;
        Ok(())
    }

    /// Bake from the hand-authored layer each time. Never write a ribbon's
    /// footprint back into the editable offsets or the scatter overrides.
    pub fn bake(self, grid: &Grid, source: &WorldSource) -> io::Result<Layers> {
        let mut layers = source.layers.clone();
        let Some(routes) = Routes::bake(&source.routes, &layers.terrain, grid)? else {
            return Ok(layers);
        };
        let mut next: BTreeMap<_, _> = layers.terrain.iter().copied().collect();
        let mut occupied = BTreeMap::new();
        let step = f32::from(grid.step_m);
        for river in [true, false] {
            for r in routes
                .lines()
                .iter()
                .filter(|r| r.section().is_river() == river)
            {
                let [lo, hi] = r.bounds().map(|p| p.map(|c| c / step));
                for x in lo[0].ceil() as i16..=hi[0].floor() as i16 {
                    for z in lo[1].ceil() as i16..=hi[1].floor() as i16 {
                        let p = [x, z];
                        let Some(hit) = r.project(p.map(|c| f32::from(c) * step)) else {
                            continue;
                        };
                        if let Some(prev) = occupied.insert(p, r.id()) {
                            return Err(io::Error::other(format!(
                                "overlapping routes {prev} and {} at lattice {p:?}",
                                r.id()
                            )));
                        }
                        grid.owner(p, true)?;
                        let old =
                            (self.base)(p) + f32::from(next.get(&p).copied().unwrap_or(0)) * 0.01;
                        let point = hit.station.point;
                        let y = match r.section() {
                            Section::Road { .. } => old + (point.y - old) * hit.weight,
                            Section::River { depth, .. } => {
                                let fraction = (hit.radius * 2. / point.width).min(1.);
                                let bed = point.y - depth * (1. - fraction * fraction);
                                if fraction < 1. {
                                    bed
                                } else {
                                    let t = 1. - hit.weight;
                                    point.y
                                        + (old - point.y) * t
                                        + 4. * t * (1. - t) * ((point.y - old).max(0.) + 0.25)
                                }
                            }
                        };
                        self.store(&mut next, p, y)
                            .map_err(|e| io::Error::other(format!("{}: {e}", r.id())))?;
                    }
                }
            }
        }
        layers.terrain = self.finish(next).map_err(io::Error::other)?;
        layers.routes = Some(routes.into());
        Ok(layers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::world::route::{Curve, Knot, Route};
    use crate::authoring::world::{Operation, apply};

    const RULES: TerrainRules = TerrainRules {
        base: |_| 0.,
        editable: |p| p != [10, 0],
        max_cm: 1200,
        capacity: 1000,
    };
    fn grid() -> Grid {
        Grid {
            world: "crossing".into(),
            base: 1,
            origin: [-32, -32],
            dimensions: [2, 2],
            region_m: 32,
            step_m: 2,
        }
    }
    fn line(z: f32) -> Route {
        Route {
            id: "path".into(),
            curve: Curve::Smooth,
            section: Section::Road { max_grade: 0.2 },
            material: "sand".into(),
            shoulder: 4.,
            points: vec![
                Knot {
                    xz: [-12., z],
                    y: 2.,
                    width: 4.,
                },
                Knot {
                    xz: [12., z],
                    y: 1.,
                    width: 6.,
                },
            ],
        }
    }

    #[test]
    fn grade_uses_metres_and_preserves_a_protected_lattice() {
        let g = grid();
        let make = |x| Operation::Grade {
            area: Area::Circle {
                center: [x, 0.],
                radius: 6.,
            },
            target: Grade::Plane {
                origin: [0., 0.],
                y: 1.,
                slope: [0.25, 0.],
            },
            feather: 4.,
        };
        let source = apply(WorldSource::default(), &g, None, &[make(0.)], RULES).unwrap();
        let s = Surface::new(&g, RULES, &source.layers).unwrap();
        let m = s.measure([0., 0.]).unwrap();
        assert_eq!(m.y, 1.);
        assert!((m.slope_deg - 0.25_f32.atan().to_degrees()).abs() < 0.001);
        assert!(m.normal[0] < 0. && m.curvature.abs() < 0.001);
        assert_eq!(s.height([6., 0.]), 1.25);
        assert!(s.measure([20., 0.]).unwrap().protected);
        assert!(s.measure([32.1, 0.]).is_err());
        assert!(apply(source.clone(), &g, None, &[make(18.)], RULES).is_err());
        assert!(
            apply(
                source.clone(),
                &g,
                None,
                &[make(0.)],
                TerrainRules {
                    capacity: 1,
                    ..RULES
                }
            )
            .is_err()
        );
        assert_eq!(s.height([0., 0.]), 1.);
    }

    #[test]
    fn road_can_be_moved_across_a_seam_and_removed_without_a_scar() {
        let g = grid();
        let mut base = WorldSource::default();
        base.layers.terrain.push(([0, 0], 35));
        let put = |z| Operation::PutRoute { route: line(z) };
        let draft = apply(base.clone(), &g, None, &[put(0.)], RULES).unwrap();
        let layers = RULES.bake(&g, &draft).unwrap();
        assert_eq!(RULES.bake(&g, &draft).unwrap(), layers);
        assert_eq!(
            Surface::new(&g, RULES, &layers).unwrap().height([0., 0.]),
            1.5
        );
        assert_eq!(draft.layers, base.layers);
        let moved = apply(draft, &g, None, &[put(12.)], RULES).unwrap();
        let layers = RULES.bake(&g, &moved).unwrap();
        let surface = Surface::new(&g, RULES, &layers).unwrap();
        assert!((surface.height([0., 0.]) - 0.35).abs() < 0.001);
        assert_eq!(surface.height([0., 12.]), 1.5);
        let cleared = apply(
            moved,
            &g,
            None,
            &[Operation::RemoveRoute { id: "path".into() }],
            RULES,
        )
        .unwrap();
        assert_eq!(cleared, base);
        assert_eq!(RULES.bake(&g, &cleared).unwrap(), base.layers);
    }

    #[test]
    fn river_level_is_distinct_from_bed_and_rejects_uphill_or_crossing() {
        let g = grid();
        let mut river = line(0.);
        river.section = Section::River {
            depth: 2.,
            speed: 1.5,
        };
        river.id = "river".into();
        let mut source = WorldSource {
            routes: vec![river],
            ..Default::default()
        };
        let layers = RULES.bake(&g, &source).unwrap();
        let map = layers.routes.as_ref().unwrap();
        let ground = Surface::new(&g, RULES, &layers).unwrap().height([0., 0.]);
        let water = map.water([0., 0.], ground).unwrap();
        assert_eq!(
            (water.depth, water.level, water.velocity),
            (2., 1.5, [1.5, 0.])
        );
        assert!(map.water([0., 4.], -2.).is_none());
        assert!(map.water([-13., 0.], -2.).is_none());
        source.routes[0].points.reverse();
        assert!(
            RULES
                .bake(&g, &source)
                .unwrap_err()
                .to_string()
                .contains("uphill")
        );
        source.routes[0].points.reverse();
        let mut crossing = line(0.);
        for p in &mut crossing.points {
            p.xz.swap(0, 1);
        }
        source.routes.insert(0, crossing);
        assert!(
            RULES
                .bake(&g, &source)
                .unwrap_err()
                .to_string()
                .contains("crossing")
        );
    }
}
