//! A local, prepared free surface shared by drawing, rain and walking.
//! Neither the hydrology network nor its stored river volume changes.
use super::{Pond, TerrainRuntime};
use crate::{
    math::{Vec2, Vec3},
    terrain::{RockField, StreamReach, TerrainDetail, WaterSheet},
};
use std::{collections::HashMap, ops::Range};

mod rocks;
use rocks::{Reaction, Shoals};
#[cfg(test)]
mod tests;

fn xz(p: Vec3) -> Vec2 {
    Vec2::new(p.x(), p.z())
}
fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// The largest possible rise is less than 6 cm of head and 2 cm of waves.
const CEILING: f32 = 0.08;

/// Visible water contact at a single instant. A dry hit has zero depth
/// and current; the normal describes the water, not the dry ground.
#[derive(Clone, Copy, Debug)]
pub struct StreamContact {
    pub elevation: f32,
    pub depth: f32,
    pub current: Vec2,
    pub normal: Vec3,
}

#[cfg(any(test, all(windows, feature = "terrain-rendering")))]
pub(super) struct Burst {
    pub origin: Vec3,
    pub current: Vec2,
    pub age: f32,
    pub energy: f32,
    pub fade: f32,
    pub seed: u32,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Station {
    pub position: Vec3,
    pub bed: f32,
    pub flow: Vec2,
    pub foam: f32,
    pub swell: [f32; 4],
    pub wash: f32,
    pub impact: f32,
}

impl Station {
    fn height(self, phase: [f32; 4]) -> f32 {
        self.position.y()
            + self
                .swell
                .iter()
                .zip(phase)
                .map(|(a, b)| a * b)
                .sum::<f32>()
    }
    fn new(p: Vec3, bed: f32, flow: Vec2, weight: f32, rock: Reaction) -> Self {
        let mut sample = Self {
            position: p,
            bed,
            flow,
            ..Self::default()
        };
        let speed = flow.length();
        let depth = p.y() - bed;
        if weight <= 0. || speed < 0.04 || depth <= 0. {
            return sample;
        }
        let moving = smooth((speed - 0.05) / 0.83);
        let fast = smooth((speed - 0.65) / 1.37);
        let shallow = smooth(depth / 0.13);
        let wet = weight * shallow;
        let incidence = (-flow.dot(rock.normal)).max(0.);
        // Stagnation head and faster shoulders. Keep the mean adjustment
        // below a fraction of the available water at the shallowest edge.
        let head = (speed * speed / (2. * 9.81)).min(0.185);
        let rise = head * (0.30 * rock.pressure - 0.118 * rock.flank - 0.047 * rock.wake) * wet;
        sample.position += Vec3::Y * rise;
        let tangent = flow + rock.normal * (incidence * rock.influence * 0.89);
        sample.flow = flow + ((tangent * (1. + 0.43 * rock.flank - 0.48 * rock.wake)) - flow) * wet;
        // Breaking follows the incident jet and the two shear lines
        // peeling off the sides. There is no white ring around the stone.
        let impact = rock.pressure.max(rock.spray * 0.89);
        sample.foam = wet
            * (0.20 * moving + 0.80 * fast)
            * (0.86 * impact + 0.56 * rock.seam + 0.21 * rock.wake + 0.17 * rock.flank).min(1.);
        sample.wash = wet * moving * rock.influence * (0.014 + 0.043 * impact + 0.013 * rock.flank);
        sample.impact = wet * fast * rock.spray;
        let agitated = (0.8 * impact + rock.seam + 0.41 * rock.wake + 0.51 * rock.flank).min(1.);
        let amplitude = wet * moving * (0.003 + 0.003 * fast + 0.009 * agitated);
        sample.swell = wave(xz(p), flow.normalize_or_zero(), agitated).map(|a| amplitude * a);
        sample
    }
}

// Blend local wave trains in overlapping metre-scale cells. Taking a
// dot product with absolute world position would shear the crests apart
// wherever the channel turns. The two clocks are common to every vertex.
fn wave(p: Vec2, axis: Vec2, breaking: f32) -> [f32; 4] {
    let cell = p / 2.6;
    let base = Vec2::new(cell.x().floor(), cell.y().floor());
    let u = smooth(cell.x() - base.x());
    let v = smooth(cell.y() - base.y());
    let mut w = [0.; 4];
    for (i, a) in [(0., 1. - u), (1., u)] {
        for (j, b) in [(0., 1. - v), (1., v)] {
            let k = base + Vec2::new(i, j);
            let d = (cell - k) * 2.6;
            let dx = d.dot(axis);
            let dz = d.dot(Vec2::new(-axis.y(), axis.x()));
            let angle = 1.84 * k.x() - 2.35 * k.y();
            let (s, c) = (angle - 4.13 * dx + 0.66 * (angle + dz * 3.1).sin()).sin_cos();
            let (t, r) = (angle * 2.87 - 7.14 * dx + 1.24 * (dz * 3.74 - angle).sin()).sin_cos();
            let short = 0.31 + 0.22 * breaking;
            let x = a * b * (1. - short);
            let y = a * b * short;
            w[0] += x * c;
            w[1] += x * s;
            w[2] += y * r;
            w[3] += y * t;
        }
    }
    w
}

struct Strip {
    face: usize,
    children: Range<usize>,
}

/// Prepared once per generation; small waves are evaluated from four
/// time coefficients. No transient vertices, timers or camera dependencies.
#[derive(Default)]
pub struct StreamSurface {
    bounds: Option<StreamReach>,
    strips: Vec<Strip>,
    faces: Vec<[u32; 3]>,
    stations: Vec<Station>,
    jets: Vec<u32>,
}

impl StreamSurface {
    /// Prepare with the same detailed sheet that will be installed in the
    /// terrain's drainage network. A scene without a stream uses no storage.
    pub(super) fn prepare(
        detail: &TerrainDetail,
        sheet: &WaterSheet,
        bounds: Option<StreamReach>,
        field: Option<&RockField>,
    ) -> Self {
        let Some(area) = bounds else {
            return Self::default();
        };
        let mut out = Self {
            bounds,
            ..Self::default()
        };
        let shoals = Shoals::prepare(area, detail, sheet, field);
        let mut indices = HashMap::new();
        // A bed lookup can search a full cell of detailed triangles. Do
        // it once per original corner. Midpoints lie on that same edge.
        let mut station = |p: Vec3, bed: Option<f32>| {
            let key = p.to_array().map(f32::to_bits);
            let id = *indices.entry(key).or_insert_with(|| {
                let k = out.stations.len() as u32;
                let point = xz(p);
                let bed =
                    bed.unwrap_or_else(|| detail.height(point.to_array()).expect("river bed"));
                let weight = smooth(area.margin(point.to_array()) / 1.6);
                let flow = Vec2::from(
                    detail
                        .base()
                        .flow_at(point.to_array())
                        .expect("river inside terrain"),
                );
                let rock = if weight > 0. {
                    shoals.sample(point, flow)
                } else {
                    Reaction::default()
                };
                let s = Station::new(p, bed, flow, weight, rock);
                if s.impact > 0.16 {
                    out.jets.push(k)
                }
                out.stations.push(s);
                k
            });
            (id, out.stations[id as usize].bed)
        };
        for (face, t) in sheet.triangles().enumerate() {
            if (0..2).any(|i| {
                t.iter().all(|&p| xz(p)[i] < area.min[i])
                    || t.iter().all(|&p| xz(p)[i] > area.max[i])
            }) {
                continue;
            }
            let corners = t.map(|p| station(p, None));
            let mid = std::array::from_fn(|i| {
                let j = (i + 1) % 3;
                let p = (t[i] + t[j]) * 0.5;
                let point = xz(p);
                let elevation = (corners[i].1 + corners[j].1) * 0.5;
                if xz(t[i]).distance_squared(xz(t[j])) < 0.018
                    || area.margin(point.to_array()) <= 0.
                    || p.y() <= elevation
                {
                    return None;
                }
                // Decide on the shared edge alone. The neighbouring face
                // will create the same midpoint or neither face will.
                let rock = shoals.sample(point, Vec2::ZERO);
                (rock.influence > 0.22).then(|| station(p, Some(elevation)).0)
            });
            let start = out.faces.len();
            split(corners.map(|c| c.0), mid, &mut out.faces);
            out.strips.push(Strip {
                face,
                children: start..out.faces.len(),
            });
        }
        out.strips.shrink_to_fit();
        out.faces.shrink_to_fit();
        out.stations.shrink_to_fit();
        out.jets.shrink_to_fit();
        out
    }

    /// Two angular frequencies in radians per second. Wind time can stop
    /// or jump independently of the frame number.
    pub fn phase(seconds: f32) -> [f32; 4] {
        let (a, b) = (4.67 * seconds).sin_cos();
        let (c, d) = (9.13 * seconds).sin_cos();
        [a, b, c, d]
    }

    fn range(&self, face: usize) -> Option<Range<usize>> {
        if face < self.strips.first()?.face || face > self.strips.last()?.face {
            return None;
        }
        let i = self.strips.binary_search_by_key(&face, |s| s.face).ok()?;
        Some(self.strips[i].children.clone())
    }

    pub(super) fn triangles(&self, face: usize) -> impl Iterator<Item = [Station; 3]> + '_ {
        let range = self.range(face).unwrap_or_default();
        self.faces[range]
            .iter()
            .map(|t| t.map(|i| self.stations[i as usize]))
    }

    fn sample(&self, face: usize, point: Vec2, phase: [f32; 4]) -> Option<StreamContact> {
        for [a, b, c] in self.triangles(face) {
            let ab = xz(b.position) - xz(a.position);
            let ac = xz(c.position) - xz(a.position);
            let d = point - xz(a.position);
            let det = |a: Vec2, b: Vec2| a.x() * b.y() - a.y() * b.x();
            let k = det(ab, ac);
            let u = det(d, ac) / k;
            let v = det(ab, d) / k;
            if u >= -1e-5 && v >= -1e-5 && u + v <= 1.00001 {
                let y = a.height(phase);
                let dy1 = b.height(phase) - y;
                let dy2 = c.height(phase) - y;
                let elevation = y + dy1 * u + dy2 * v;
                let bed = a.bed + (b.bed - a.bed) * u + (c.bed - a.bed) * v;
                let normal = Vec3::new(ab.x(), dy1, ab.y())
                    .cross(Vec3::new(ac.x(), dy2, ac.y()))
                    .normalize_or_zero();
                return Some(StreamContact {
                    elevation,
                    depth: elevation - bed,
                    current: a.flow + (b.flow - a.flow) * u + (c.flow - a.flow) * v,
                    normal,
                });
            }
        }
        None
    }

    /// A short ballistic burst starts on a rising crest. Its seed and
    /// origin are fixed at launch, independent of the camera path.
    #[cfg(any(test, all(windows, feature = "terrain-rendering")))]
    pub(super) fn spray(&self, eye: Vec3, seconds: f32) -> impl Iterator<Item = Burst> + '_ {
        let seed = self.bounds.map_or(0, |b| b.seed);
        self.jets.iter().filter_map(move |&i| {
            let s = self.stations[i as usize];
            let d = eye.distance_squared(s.position);
            if d > 81. {
                return None;
            }
            let key = seed
                ^ s.position.x().to_bits().wrapping_mul(0x9e3779b9)
                ^ s.position.z().to_bits().wrapping_mul(0x85ebca6b);
            let period = 0.27 + 0.62 * (1. - s.impact);
            let epoch = seconds / period + (key >> 8) as f32 / 16777216.;
            let age = epoch.fract() * period;
            if age >= 0.16 {
                return None;
            }
            let y = s.height(Self::phase(seconds - age));
            let rise = y - s.height(Self::phase(seconds - age - 0.055));
            if rise < 0. || y < s.position.y() - 0.002 {
                return None;
            }
            Some(Burst {
                origin: Vec3::new(s.position.x(), y + 0.002, s.position.z()),
                current: s.flow,
                age,
                energy: s.impact,
                fade: smooth((81. - d) / 45.),
                seed: key ^ (epoch as u32).wrapping_mul(0x85ebca6b),
            })
        })
    }
}

// Conforming red/green subdivision, preserving winding for every mask.
fn split(t: [u32; 3], m: [Option<u32>; 3], out: &mut Vec<[u32; 3]>) {
    if let [Some(x), Some(y), Some(z)] = m {
        let [a, b, c] = t;
        out.extend([[a, x, z], [x, b, y], [z, y, c], [x, y, z]]);
    } else if let Some(i) = (0..3).find(|&i| m[i].is_some() && m[(i + 2) % 3].is_none()) {
        let [a, b, c] = [t[i], t[(i + 1) % 3], t[(i + 2) % 3]];
        let x = m[i].unwrap();
        out.push([a, x, c]);
        if let Some(y) = m[(i + 1) % 3] {
            out.extend([[x, b, y], [x, y, c]])
        } else {
            out.push([x, b, c])
        }
    } else {
        out.push(t)
    }
}

impl TerrainRuntime {
    /// Moving surface for visible effects. The mean water used for
    /// placement, gameplay and storage remains available through contact().
    pub fn stream_contact(
        &self,
        p: [f32; 2],
        levels: &[Pond],
        phase: [f32; 4],
    ) -> Option<StreamContact> {
        // Faces that intersect the window share vertices on either side.
        // Include the entire boundary cell, as the mesh builder does.
        if self
            .stream
            .bounds
            .is_some_and(|area| area.margin(p) >= -self.detail.base().grid().spacing())
            && let Some(hit) = self.detail.hit(p)
            && let Some(i) = self.pools.river().triangle_index(hit)
            && let Some(sample) = self.stream.sample(i, p.into(), phase)
        {
            if sample.depth > 0. {
                return Some(sample);
            }
            // A wave can uncover a sliver where the mean channel was wet.
            let bed = hit.ground.elevation;
            let y = self
                .pools
                .at(hit)
                .and_then(|id| levels.get(id as usize))
                .map_or(bed, |pond| pond.level_m.max(bed));
            return Some(StreamContact {
                elevation: y,
                depth: y - bed,
                current: Vec2::ZERO,
                normal: Vec3::Y,
            });
        }
        let (y, depth) = self.contact(p, levels)?;
        let flow = if depth > 0. {
            self.detail
                .base()
                .query(p)
                .filter(|s| s.river_depth > 0.)
                .map_or(Vec2::ZERO, |s| s.flow.into())
        } else {
            Vec2::ZERO
        };
        Some(StreamContact {
            elevation: y,
            depth,
            current: flow,
            normal: Vec3::Y,
        })
    }

    /// Intersect a falling segment with the matching moving triangles.
    pub fn stream_impact(
        &self,
        a: Vec3,
        b: Vec3,
        levels: &[Pond],
        phase: [f32; 4],
    ) -> Option<Vec3> {
        let Some(area) = self.stream.bounds else {
            return self.impact(a, b, levels);
        };
        if area.margin(xz(b).to_array())
            < -(xz(a) - xz(b)).length() - self.detail.base().grid().spacing()
        {
            return self.impact(a, b, levels);
        }
        self.intersection(a, b, CEILING, |p| {
            self.stream_contact(p, levels, phase).map(|q| q.elevation)
        })
    }
}
