use crate::{
    BakeError, BakeScene, Lighting, ReflectionProbeDesc, ReflectionReceiver, Vec3, dot,
    reflection_quality::{WIDTH, projected_ray, sharp_preview},
    reflections::{direction, filter},
    sub, unit,
};
use std::collections::HashSet;

struct Sample {
    position: Vec3,
    normal: Vec3,
    reflected: Vec3,
    roughness: f32,
    expected: Vec3,
    sky: Vec3,
    response: Vec3,
    holdout: usize,
}

#[derive(Clone, Copy, Default)]
struct Term {
    weight: f32,
    color: Vec3,
    slot: usize,
}

#[derive(Clone, Copy, Default)]
struct Blend([Term; 4]);

impl Blend {
    fn add(&mut self, mut term: Term, limit: usize) {
        for t in &mut self.0[..limit] {
            if term.weight > t.weight || (term.weight == t.weight && term.slot < t.slot) {
                std::mem::swap(t, &mut term);
            }
        }
    }

    fn error(&self, site: &Sample) -> f32 {
        let mut sum = [0.; 3];
        let mut total = 0.;
        for t in self.0 {
            total += t.weight;
            for (s, c) in sum.iter_mut().zip(t.color) {
                *s += t.weight * c;
            }
        }
        let mut e = 0.;
        for (k, s) in sum.into_iter().enumerate() {
            let predicted =
                s / total.max(1.) * site.response[k] + (1. - total).max(0.) * site.sky[k];
            // Relative changes in dark recesses matter as well as bright facades.
            e += (predicted.ln_1p() - site.expected[k].ln_1p()).abs();
        }
        e
    }
}

// Mirrors capture_visibility in reflection_probes.hlsli. Only the angular
// texels touched by the observed surfaces require a bake-time depth query.
fn visibility(offset: Vec3, normal: Vec3, mut depth: impl FnMut(usize, usize, Vec3) -> f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let d = dot(offset, offset).sqrt();
    if d < 0.001 {
        return 1.;
    }
    let plane = dot(normal, offset);
    if plane > 0. {
        return 0.;
    }
    let x = (0.5 + offset[2].atan2(offset[0]) / TAU) * 128. - 0.5;
    let y = (offset[1] / d).clamp(-1., 1.).acos() / PI * 64. - 0.5;
    let fx = x - x.floor();
    let fy = y - y.floor();
    let mut visible = 0.;
    for (j, wy) in [1. - fy, fy].into_iter().enumerate() {
        for (i, wx) in [1. - fx, fx].into_iter().enumerate() {
            let col = (x.floor() as i32 + i as i32).rem_euclid(128) as usize;
            let row = (y.floor() as i32 + j as i32).clamp(0, 63) as usize;
            let tap = direction(col, row, 128, 64);
            let denom = dot(normal, tap);
            let target = if denom < -0.0001 {
                (plane / denom).clamp(0.8 * d, 1.2 * d)
            } else {
                d
            };
            let bias = 0.015f32.max(0.002 * d) / denom.abs().max(0.2);
            if depth(col, row, tap) >= target - bias {
                visible += wx * wy;
            }
        }
    }
    visible
}

struct Candidate {
    probe: ReflectionProbeDesc,
    terms: Vec<(usize, Term)>,
}

impl Candidate {
    fn new(
        scene: &BakeScene,
        probe: ReflectionProbeDesc,
        sites: &[Sample],
        light: Lighting,
    ) -> Self {
        let mut terms = Vec::new();
        let mut capture = None;
        let mut depths = std::collections::HashMap::new();
        for (j, site) in sites.iter().enumerate() {
            let p = site.position;
            let edge = (0..3)
                .map(|k| (p[k] - probe.min[k]).min(probe.max[k] - p[k]))
                .fold(f32::INFINITY, f32::min);
            if edge <= 0. || dot(sub(probe.position, p), site.normal) <= 0. {
                continue;
            }
            let start = std::array::from_fn(|k| p[k] + 0.002 * site.normal[k]);
            let delta = sub(probe.position, start);
            let distance = dot(delta, delta).sqrt();
            if distance > 0.002
                && scene
                    .trace(start, delta.map(|x| x / distance), distance - 0.002)
                    .is_some()
            {
                continue;
            }
            let visibility = visibility(sub(p, probe.position), site.normal, |x, y, tap| {
                *depths.entry((x, y)).or_insert_with(|| {
                    scene
                        .trace(probe.position, tap, f32::INFINITY)
                        .map_or(f32::INFINITY, |hit| hit.distance)
                })
            });
            if visibility <= 0. {
                continue;
            }
            let pixels = capture.get_or_insert_with(|| sharp_preview(scene, probe.position, light));
            let color = filter(
                pixels,
                WIDTH,
                projected_ray(&probe, p, site.reflected),
                site.roughness,
            );
            terms.push((
                j,
                Term {
                    weight: (edge / probe.blend_distance).min(1.) * visibility,
                    color,
                    slot: 0,
                },
            ));
        }
        Self { probe, terms }
    }
}

impl BakeScene {
    /// Fit the observation-dependent quarter of a supported layout against traced
    /// receiver radiance. Each accepted swap must improve independent rays too.
    /// Returns the number of capture slots replaced.
    pub fn fit_reflection_receivers(
        &self,
        probes: &mut [ReflectionProbeDesc],
        spacing: f32,
        blend_limit: usize,
        light: Lighting,
        rays: impl IntoIterator<Item = (Vec3, Vec3)>,
    ) -> Result<usize, BakeError> {
        light.validate(self)?;
        if !spacing.is_normal() || spacing <= 0. || !(1..=4).contains(&blend_limit) {
            return Err(BakeError("invalid reflection fit settings"));
        }
        for p in probes.iter() {
            p.validate()
                .map_err(|_| BakeError("invalid reflection fit box"))?;
        }
        let movable = probes.len() / 4;
        if movable == 0 {
            return Ok(0);
        }
        let mut sites = Vec::new();
        let mut positions = Vec::new();
        let mut cells = HashSet::new();
        for (i, (eye, ray)) in rays.into_iter().enumerate() {
            let dir = unit(ray)?;
            let Some((hit, f0, roughness)) = self.trace_reflection_surface(eye, dir) else {
                continue;
            };
            let normal = hit.normal;
            let view = dir.map(|x| -x);
            let nv = dot(normal, view);
            if hit.backface || nv <= 0. || hit.distance <= 0.01 {
                continue;
            }
            let p = std::array::from_fn(|k| eye[k] + dir[k] * hit.distance);
            let r = ReflectionReceiver {
                position: p,
                geometric_normal: normal,
                shading_normal: normal,
                view,
                f0,
                roughness,
            };
            let reference = self.reflection_reference(&r, light, 32)?;
            let holdout = i % 2;
            sites.push(Sample {
                position: p,
                normal,
                roughness,
                reflected: std::array::from_fn(|k| 2. * nv * normal[k] - view[k]),
                expected: std::array::from_fn(|k| {
                    reference.from_geometry[k] + reference.from_sky[k]
                }),
                sky: reference.unobstructed,
                response: reference.unit_response,
                holdout,
            });
            if holdout != 0 {
                continue;
            }
            // Keep the candidate on the receiving side. Limit stand-off in a
            // narrow passage so the proposed capture cannot cross its other wall.
            let start = std::array::from_fn(|k| p[k] + 0.002 * normal[k]);
            let inset = spacing * 0.25;
            let inset = self
                .trace(start, normal, inset)
                .map_or(inset, |hit| hit.distance * 0.5);
            if inset < 0.01 {
                continue;
            }
            let pos: Vec3 = std::array::from_fn(|k| start[k] + inset * normal[k]);
            let cell = pos.map(|x| (x / (spacing * 0.5)).floor() as i32);
            if cells.insert(cell) {
                positions.push(pos);
            }
        }
        if sites.is_empty() {
            return Ok(0);
        }
        let mut layout: Vec<_> = probes
            .iter()
            .map(|&p| Candidate::new(self, p, &sites, light))
            .collect();
        let mut candidates: Vec<_> = positions
            .into_iter()
            .filter_map(|p| self.receiver_box(p, spacing))
            .map(|p| Candidate::new(self, p, &sites, light))
            .filter(|c| !c.terms.is_empty())
            .collect();
        let mut blends = vec![Blend::default(); sites.len()];
        let mut errors = vec![0.; sites.len()];
        let mut replaced = 0;
        for slot in (probes.len() - movable..probes.len()).rev() {
            blends.fill(Blend::default());
            for (i, c) in layout.iter().enumerate().filter(|(i, _)| *i != slot) {
                for &(j, t) in &c.terms {
                    blends[j].add(Term { slot: i, ..t }, blend_limit);
                }
            }
            for ((base, site), e) in blends.iter().zip(&sites).zip(&mut errors) {
                *e = base.error(site);
            }
            let improvement = |c: &Candidate| {
                let mut gains = [0f64; 2];
                for &(j, t) in &c.terms {
                    let mut b = blends[j];
                    b.add(Term { slot, ..t }, blend_limit);
                    gains[sites[j].holdout] += f64::from(errors[j] - b.error(&sites[j]));
                }
                gains
            };
            let current = improvement(&layout[slot]);
            let best = candidates
                .iter()
                .enumerate()
                .map(|(i, c)| (i, improvement(c)))
                .filter(|&(_, gain)| gain[0] > current[0])
                .max_by(|a, b| a.1[0].total_cmp(&b.1[0]));
            if let Some((i, gain)) = best
                && gain[1] > current[1]
            {
                std::mem::swap(&mut layout[slot], &mut candidates[i]);
                probes[slot] = layout[slot].probe;
                replaced += 1;
            }
        }
        Ok(replaced)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grazing_fold_is_visible_but_a_wall_in_front_or_behind_rejects_the_capture() {
        let offset = [6.75, -1.36, 0.2];
        let n = [0., 1., 0.];
        // One centimetre of curvature measured perpendicular to the receiver.
        let hit = |_: usize, _: usize, tap: Vec3| (offset[1] + 0.01) / tap[1];
        assert!((visibility(offset, n, hit) - 1.).abs() < 1e-5);
        assert_eq!(visibility(offset, n, |_, _, _| 2.), 0.);
        assert_eq!(visibility(offset, [0., -1., 0.], hit), 0.);
    }

    #[test]
    fn candidate_comparison_obeys_blend_budget_and_stable_slot_ties() {
        let mut b = Blend::default();
        for (slot, weight) in [(8, 1.), (2, 0.9), (4, 1.), (1, 0.5)] {
            b.add(
                Term {
                    weight,
                    slot,
                    ..Term::default()
                },
                2,
            );
        }
        assert_eq!([b.0[0].slot, b.0[1].slot], [4, 8]);
        assert_eq!(b.0[2].weight, 0.);
    }
}
