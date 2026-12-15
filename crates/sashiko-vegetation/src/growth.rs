use super::light::{Canopy, Light};
use super::*;
use std::f32::consts::TAU;

// Growth alone mutates the axes. Published skeletons share the frozen data.
struct Growing<'a> {
    segments: Vec<Segment>,
    species: &'a SpeciesPreset,
    config: GrowthConfig,
}

/// Simulate through the requested age. This is an offline operation.
pub fn grow(d: &Design) -> Result<TreeSkeleton, Error> {
    grow_with_cancel(d, || false)
}

/// Cancellation is checked between annual passes and groups of shoots.
pub fn grow_with_cancel(d: &Design, cancelled: impl Fn() -> bool) -> Result<TreeSkeleton, Error> {
    d.validate()?;
    let mut canopy = Canopy::new(d);
    let mut tree = Growing {
        segments: Vec::new(),
        species: &d.species,
        config: d.growth,
    };
    let p = &d.species;
    let seed = mix(d.growth.seed.wrapping_add(1));
    let phase = unit(seed, 1) * TAU;
    let vigour = 0.87 + 0.26 * unit(seed, 2);
    let mut states = Vec::new();
    for year in 1..=d.growth.age {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let time = (year - 1) as f32 / p.maturity as f32;
        let season = Season {
            p,
            phase,
            year,
            extension: p.extension_m.at(time) * vigour,
            control: p.apical_control.at(time),
        };
        canopy.update(&tree.segments);
        if year == 1 {
            let axis =
                (Vec3::Y + radial(Vec3::Y, phase) * (0.32 * p.crookedness)).normalize_or_zero();
            let tip = axis * season.extension;
            if !canopy.clear(Vec3::ZERO, tip) {
                return Err(Error::Invalid("blocked trunk"));
            }
            tree.segments.push(Segment {
                parent: None,
                tip,
                year,
                order: 0,
                radius: p.twig_radius_m,
                bud: Bud::Growing,
                exposure: 1.,
                id: seed,
            });
            continue;
        }
        distribute(&mut tree.segments, &canopy, &mut states, season.control);
        for (i, state) in states.iter().enumerate() {
            if i % 128 == 0 && cancelled() {
                return Err(Error::Cancelled);
            }
            let s = tree.segments[i];
            if !state.active {
                continue;
            }
            let axis = (s.tip - s.start(&tree.segments)).normalize_or_zero();
            let light = state.light;
            let strength = (0.65 * state.share + 0.35 * light.amount).clamp(0., 1.);
            // A shaded terminal can rest before being lost. A dormant bud
            // does not spawn a second whorl when it resumes.
            if s.order > 0 && strength < 0.53 - 0.42 * p.shade_tolerance {
                tree.segments[i].bud = if s.bud == Bud::Dormant {
                    Bud::Dead
                } else {
                    Bud::Dormant
                };
                continue;
            }
            let site = BudSite {
                parent: i,
                axis,
                light,
                strength,
            };
            let begin = tree.segments.len();
            let steps = state.steps;
            let life = match s.order {
                0 => u16::MAX,
                1 => (10. + 9. * p.lateral_scale) as u16,
                2 => 5,
                3 => 2,
                _ => 1,
            };
            if steps < life {
                season.shoot(&mut tree, &canopy, &site, 0)?;
            }
            if s.bud == Bud::Growing && s.year >= p.first_branch && s.order < 3 {
                let buds = if s.order == 0 { p.lateral_buds } else { 1 };
                for bud in 1..=buds {
                    let odds = if s.order == 0 {
                        0.68 + 0.32 * p.ramification
                    } else {
                        p.ramification / (s.order as f32).sqrt()
                    };
                    if unit(s.id, 100 + u64::from(bud)) <= odds * strength.sqrt() {
                        season.shoot(&mut tree, &canopy, &site, bud)?;
                    }
                }
            }
            tree.segments[i].bud = if begin < tree.segments.len() || steps >= life {
                Bud::Spent
            } else if s.bud == Bud::Dormant {
                Bud::Dead
            } else {
                Bud::Dormant
            };
        }
    }
    finish(&mut tree, &canopy);
    Ok(TreeSkeleton {
        segments: tree.segments.into(),
        species: d.species.clone(),
        config: d.growth,
    })
}

struct State {
    light: Light,
    active: bool,
    steps: u16,
    demand: f32,
    supply: f32,
    share: f32,
    weight: f32,
    total: f32,
}

/// Accumulate photosynthate from the tips. Divide it back down the stem
/// using competing bud demand, with a preference for the leading shoot.
fn distribute(segments: &mut [Segment], canopy: &Canopy, states: &mut Vec<State>, control: f32) {
    states.clear();
    for s in segments.iter_mut() {
        let active = matches!(s.bud, Bud::Growing | Bud::Dormant);
        let light = if active {
            canopy.sample(s.tip)
        } else {
            Light {
                amount: s.exposure,
                direction: Vec3::ZERO,
            }
        };
        s.exposure = light.amount;
        states.push(State {
            light,
            active,
            steps: 1,
            demand: if active { 1. } else { 0. },
            supply: if active { light.amount } else { 0. },
            share: 0.,
            weight: 0.,
            total: 0.,
        });
    }
    for i in (1..segments.len()).rev() {
        let parent = segments[i].parent.unwrap();
        states[parent].demand += states[i].demand;
        states[parent].supply += states[i].supply;
        let leader = segments[i].order == segments[parent].order;
        let priority = if leader { 1. } else { 1. - control * 0.19 };
        states[i].weight = (0.7 * states[i].supply + 0.3 * states[i].demand) * priority;
        states[parent].total += states[i].weight;
    }
    states[0].share = states[0].supply / states[0].demand.max(1.);
    for i in 1..segments.len() {
        let s = segments[i];
        let parent = s.parent.unwrap();
        let continuation = s.order == segments[parent].order;
        if continuation {
            states[i].steps = states[parent].steps + 1;
        }
        let available = states[parent].share * states[parent].demand;
        // Local reserves keep a sunlit twig viable when its neighbours are shaded.
        let from_parent = available * states[i].weight / states[parent].total.max(f32::EPSILON);
        states[i].share = (0.65 * states[i].supply + 0.35 * from_parent) / states[i].demand.max(1.);
    }
}

struct Season<'a> {
    p: &'a SpeciesPreset,
    year: u16,
    phase: f32,
    extension: f32,
    control: f32,
}

/// Conditions shared by the terminal and lateral buds on a single shoot.
struct BudSite {
    parent: usize,
    axis: Vec3,
    light: Light,
    strength: f32,
}

impl Season<'_> {
    fn shoot(
        &self,
        tree: &mut Growing<'_>,
        canopy: &Canopy,
        site: &BudSite,
        bud: u8,
    ) -> Result<(), Error> {
        let p = self.p;
        let BudSite {
            parent: i,
            axis,
            light,
            strength,
        } = *site;
        let parent = tree.segments[i];
        let id = mix(parent.id.wrapping_add(u64::from(bud) + 1));
        let order = parent.order + u8::from(bud != 0);
        let mut dir = axis;
        if bud != 0 {
            let azimuth = self.phase
                + p.divergence_deg.to_radians() * parent.year as f32
                + if parent.order == 0 {
                    TAU * (bud as f32 + 0.36 * unit(id, 1)) / p.lateral_buds as f32
                } else {
                    TAU * unit(id, 1)
                };
            let angle = (p.angle_deg * (0.8 + 0.4 * unit(id, 2))
                / (1. + 0.26 * parent.order as f32))
                .to_radians();
            dir = axis * angle.cos() + radial(axis, azimuth) * angle.sin();
        }
        let jitter = radial(dir, TAU * unit(id, 3)) * p.crookedness * (0.25 + unit(id, 4));
        let bias = light.direction * (p.phototropism * 0.16) + Vec3::Y * p.gravitropism;
        dir = if order == 0 {
            dir * (1. - 0.65 * self.control)
                + Vec3::Y * (0.7 * self.control + 0.15)
                + jitter * (0.85 + 1.8 * (1. - self.control))
                + bias * 0.28
        } else {
            dir + jitter + bias
        };
        dir = dir.normalize_or_zero();
        // As apical control fades, a fan-shaped crown overtakes the leader.
        let rank = if order == 0 {
            0.34 + 0.66 * self.control
        } else {
            p.lateral_scale.powi(order.into()) * (1.14 - 0.36 * self.control)
        };
        let length = self.extension * rank * (0.83 + 0.32 * unit(id, 5)) * (0.55 + 0.45 * strength);
        let origin = parent.tip;
        let mut best = None;
        let mut score = 0.;
        for (index, turn) in [0., 0.37, -0.37, 0.68, -0.68].into_iter().enumerate() {
            let test = (dir + radial(dir, TAU * unit(id, 6) + (index / 3) as f32 * 1.57) * turn)
                .normalize_or_zero();
            let tip = origin + test * length;
            if !canopy.clear(origin, tip) {
                continue;
            }
            let space = canopy.space(origin + test * length.max(tree.config.voxel_m * 1.45));
            let value = space / (1. + turn * turn * 1.85);
            if value > score {
                score = value;
                best = Some(tip);
            }
            if score >= 0.92 {
                break;
            }
        }
        let Some(tip) = best else {
            return Ok(());
        };
        if order > 0 && score < 0.19 + 0.22 * unit(id, 7) {
            return Ok(());
        }
        if tree.segments.len() >= tree.config.max_segments {
            return Err(Error::Capacity("segments"));
        }
        tree.segments.push(Segment {
            parent: Some(i),
            tip,
            year: self.year,
            order,
            id,
            bud: Bud::Growing,
            radius: p.twig_radius_m,
            exposure: light.amount,
        });
        Ok(())
    }
}

/// Transport a radial basis about an axis, including vertical trunks.
pub(crate) fn radial(axis: Vec3, angle: f32) -> Vec3 {
    let reference = if axis.x().abs() < 0.95 {
        Vec3::X
    } else {
        Vec3::Z
    };
    let v = axis.cross(reference).normalize_or_zero();
    let u = v.cross(axis);
    u * angle.cos() + v * angle.sin()
}

/// Pipe area and load are accumulated basipetally. Drop unsupported dead
/// subtrees after two seasons, leaving short-lived bare twigs at the margin.
fn finish(tree: &mut Growing<'_>, canopy: &Canopy) {
    let n = tree.segments.len();
    let mut mass = vec![0.0_f32; n];
    // Light-demanding species shed shaded lower whorls earlier. A
    // neighbour on every side raises the live crown further above ground.
    let lift = if matches!(tree.config.simulation, Simulation::Full | Simulation::Light) {
        let shade = match canopy.habitat() {
            Habitat::Open => 0.,
            Habitat::Edge => 0.05,
            Habitat::Forest => 0.2,
        };
        (0.70 - tree.species.shade_tolerance).max(0.) * 0.83 + shade
    } else {
        0.
    };
    let mut shed = vec![false; n];
    for (i, s) in tree.segments.iter().enumerate() {
        if let Some(parent) = s.parent {
            shed[i] = shed[parent]
                || (s.order == 1
                    && tree.segments[parent].order == 0
                    && (s.year as f32)
                        < tree.config.age as f32 * (lift * (0.86 + 0.31 * unit(s.id, 42))));
        }
    }
    let mut children = vec![false; n];
    let mut alive = vec![false; n];
    for i in (0..n).rev() {
        if shed[i] {
            continue;
        }
        let s = &mut tree.segments[i];
        if !children[i] && s.bud != Bud::Dead {
            alive[i] = true;
        }
        if !alive[i] {
            s.bud = Bud::Dead;
        }
        mass[i] += if children[i] {
            0.22
        } else if alive[i] {
            1.0
        } else {
            0.15
        };
        s.radius = tree.species.twig_radius_m * mass[i].powf(0.46).max(0.7);
        if let Some(parent) = s.parent {
            mass[parent] += mass[i];
            children[parent] = true;
            alive[parent] |= alive[i];
        }
    }
    let mut remap = vec![None::<usize>; n];
    let mut kept = Vec::<Segment>::with_capacity(n);
    for (i, &s) in tree.segments.iter().enumerate() {
        if shed[i] {
            continue;
        }
        let mut segment = s;
        if let Some(parent) = s.parent {
            let Some(new_parent) = remap[parent] else {
                continue;
            };
            if s.bud == Bud::Dead && tree.config.age - s.year > 2 {
                continue;
            }
            let origin = kept[new_parent].tip;
            let offset = s.tip - tree.segments[parent].tip;
            let mut next = origin + offset;
            if tree.config.simulation == Simulation::Full && s.order > 0 {
                let bend = tree.species.flexibility * (mass[i].sqrt() * 0.032).min(0.42);
                next = origin
                    + (offset.normalize_or_zero() - Vec3::Y * bend).normalize_or_zero()
                        * offset.length();
            }
            if !canopy.clear(origin, next) {
                // The parent may have moved. Aim at the previous tip without
                // stretching the internode to reach its old world position.
                next = origin + (s.tip - origin).normalize_or_zero() * offset.length();
            }
            if !canopy.clear(origin, next) || origin.distance_squared(next) < 1e-10 {
                continue;
            }
            segment.tip = next;
            segment.parent = Some(new_parent);
        }
        remap[i] = Some(kept.len());
        kept.push(segment);
    }
    if tree.species.stem_form == StemForm::Sugi {
        stand::taper(&mut kept, tree.species.twig_radius_m);
    }
    tree.segments = kept;
}
