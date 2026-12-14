use crate::{BakeError, BakeScene, ReflectionProbeDesc, Vec3, dot, sub, unit};

struct Receiver {
    point: Vec3,
    normal: Vec3,
    capture: Vec3,
}

fn covers(scene: &BakeScene, probe: &ReflectionProbeDesc, site: &Receiver) -> bool {
    let inside = (0..3).all(|k| site.point[k] > probe.min[k] && site.point[k] < probe.max[k]);
    let delta = sub(probe.position, site.point);
    if !inside || dot(delta, site.normal) <= 0. {
        return false;
    }
    let start = std::array::from_fn(|k| site.point[k] + 0.002 * site.normal[k]);
    let ray = sub(probe.position, start);
    unit(ray).is_ok_and(|dir| {
        scene
            .trace(start, dir, dot(ray, ray).sqrt() - 0.002)
            .is_none()
    })
}

impl BakeScene {
    pub(super) fn receiver_box(&self, position: Vec3, spacing: f32) -> Option<ReflectionProbeDesc> {
        let mut p = ReflectionProbeDesc {
            position,
            min: position,
            max: position,
            blend_distance: spacing.min(2.) * 0.25,
        };
        for axis in 0..3 {
            for sign in [-1., 1.] {
                let mut dir = [0.; 3];
                dir[axis] = sign;
                let reach = 1.5 * spacing;
                let d = self
                    .trace(position, dir, reach)
                    .map_or(reach, |hit| hit.distance);
                let bound = position[axis] + sign * (d + p.blend_distance);
                if sign < 0. {
                    p.min[axis] = bound
                } else {
                    p.max[axis] = bound
                }
            }
        }
        self.clip_reflection_slabs(&mut p);
        p.validate().ok().map(|()| p)
    }

    /// Retain the broad layout and use its last quarter of slots to cover
    /// underrepresented surfaces in the supplied observation rays. Rays may
    /// come from authored cameras, traversal samples or editor selections.
    pub fn refine_reflection_receivers(
        &self,
        probes: &mut Vec<ReflectionProbeDesc>,
        spacing: f32,
        budget: usize,
        rays: impl IntoIterator<Item = (Vec3, Vec3)>,
    ) -> Result<(), BakeError> {
        if !spacing.is_normal() || spacing <= 0. || probes.len() > budget {
            return Err(BakeError("invalid reflection coverage settings"));
        }
        let reserved = budget / 4;
        if reserved == 0 {
            return Ok(());
        }
        let mut sites = Vec::new();
        for (eye, ray) in rays {
            let Ok(dir) = unit(ray) else { continue };
            let Some(hit) = self.trace(eye, dir, f32::INFINITY) else {
                continue;
            };
            if hit.backface || hit.distance < 0.01 {
                continue;
            }
            let point = std::array::from_fn(|k| eye[k] + dir[k] * hit.distance);
            let inset = (spacing * 0.35).min(hit.distance * 0.5);
            let capture = std::array::from_fn(|k| point[k] - dir[k] * inset);
            sites.push(Receiver {
                point,
                normal: hit.normal,
                capture,
            });
        }
        let tail = probes.split_off(probes.len().min(budget - reserved));
        let mut covered: Vec<_> = sites
            .iter()
            .map(|site| probes.iter().any(|p| covers(self, p, site)))
            .collect();
        let mut candidates = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (i, site) in sites.iter().enumerate() {
            if covered[i] {
                continue;
            }
            let cell = site.capture.map(|v| (v / (spacing * 0.5)).floor() as i32);
            if !seen.insert(cell) {
                continue;
            }
            let position = site.capture;
            let Some(p) = self.receiver_box(position, spacing) else {
                continue;
            };
            let visible: Vec<_> = sites
                .iter()
                .enumerate()
                .filter_map(|(j, s)| (!covered[j] && covers(self, &p, s)).then_some(j))
                .collect();
            if !visible.is_empty() {
                candidates.push((p, visible))
            }
        }
        for _ in 0..reserved {
            let Some((i, gain)) = candidates
                .iter()
                .enumerate()
                .map(|(i, (_, visible))| (i, visible.iter().filter(|&&j| !covered[j]).count()))
                .max_by_key(|&(_, gain)| gain)
            else {
                break;
            };
            if gain == 0 {
                break;
            }
            let (p, visible) = candidates.swap_remove(i);
            for j in visible {
                covered[j] = true;
            }
            probes.push(p);
        }
        probes.extend(tail.into_iter().take(budget - probes.len()));
        Ok(())
    }
}
