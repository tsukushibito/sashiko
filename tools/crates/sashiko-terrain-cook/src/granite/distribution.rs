//! Deterministic jointed outcrops and debris. Candidate cells are fixed in
//! metres in the world, independent of mesh tessellation or traversal order.
//! A root and its children have a single home even across a tile boundary.
use super::{RockLibrary, RockRecipe, RockSupport, Vec3, invalid, mix_id, unit};
use sashiko_terrain::{
    BedrockMap, BedrockSample, Geology, RockInstance, RockKind, RockPose, TerrainGrid,
    TerrainSnapshot,
};
use serde::{Deserialize, Serialize};
use std::{
    f32::consts::{FRAC_PI_2, TAU},
    io,
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RockRule {
    pub id: u32,
    pub spacing_m: u16,
    pub cliff_density: f32,
    pub rubble_density: f32,
    pub min_exposure: f32,
    pub fragments: u8,
}

impl Default for RockRule {
    fn default() -> Self {
        Self {
            id: 1,
            spacing_m: 16,
            cliff_density: 0.72,
            rubble_density: 0.63,
            min_exposure: 0.36,
            fragments: 8,
        }
    }
}

impl RockRule {
    fn cells(self, g: TerrainGrid) -> [[i32; 2]; 2] {
        let [lo, hi] = g.bounds();
        let period = f32::from(self.spacing_m);
        [
            lo.map(|v| (v / period).floor() as i32),
            hi.map(|v| (v / period).ceil() as i32),
        ]
    }
    pub(super) fn validate(self, grid: TerrainGrid) -> io::Result<u64> {
        if self.id == 0
            || !(6..=128).contains(&self.spacing_m)
            || self.fragments > 12
            || [self.cliff_density, self.rubble_density, self.min_exposure]
                .iter()
                .any(|v| !(0. ..=1.).contains(v))
        {
            return Err(invalid("invalid outcrop rule"));
        }
        let [[x, z], [u, v]] = self.cells(grid);
        let width = (i64::from(u) - i64::from(x)) as u64;
        let height = (i64::from(v) - i64::from(z)) as u64;
        Ok(width
            .saturating_mul(height)
            .saturating_mul(2 + 2 * u64::from(self.fragments)))
    }
}

fn address(seed: u64, rule: u32, x: i32, z: i32, foot: bool) -> u64 {
    let pair = u64::from(x as u32) << 32 | u64::from(z as u32);
    // Keep the rule domain separate from the packed lattice coordinates.
    // Symmetric XOR aliases (0, 2, cliff) with (0, 3, foot) for rule 1.
    let stream =
        mix_id(seed.wrapping_add(0x13ae_7b25_bfb0_efca) ^ (u64::from(rule) << 1 | u64::from(foot)));
    mix_id(pair ^ stream)
}

mod guide;
mod reuse;
#[cfg(test)]
mod tests;
pub use reuse::PlacementWork;
pub(super) use reuse::Prior;

fn feature(key: u64, part: u8) -> u64 {
    // Reserve zero for invalid manual anchors. The hash is also checked
    // for collisions by the field validator before a cook is published.
    (1 << 63) | (mix_id(key ^ mix_id(u64::from(part) + 301)) >> 1)
}

pub(super) struct Reach<'a> {
    bed: &'a TerrainSnapshot,
    strata: &'a BedrockMap,
    library: &'a RockLibrary,
    recipe: &'a RockRecipe,
    excluded: std::collections::BTreeSet<u64>,
    frozen: std::collections::BTreeMap<u64, super::RockPin>,
    reserves: Vec<crate::edit::Path>,
    radii: Vec<f32>,
}

impl<'a> Reach<'a> {
    pub(super) fn new(
        bed: &'a TerrainSnapshot,
        strata: &'a BedrockMap,
        library: &'a RockLibrary,
        recipe: &'a RockRecipe,
    ) -> Self {
        let reserves: Vec<_> = recipe
            .reserves
            .iter()
            .map(|r| crate::edit::Path::new(&r.area))
            .collect();
        let mut radii = Vec::new();
        if !reserves.is_empty() {
            radii.extend(library.prototypes.iter().map(|p| {
                p.lods
                    .iter()
                    .chain([&p.collision])
                    .flat_map(|m| &m.positions)
                    .map(|p| p.dot(*p))
                    .fold(0_f32, f32::max)
                    .sqrt()
            }));
        }
        Self {
            bed,
            strata,
            library,
            recipe,
            reserves,
            radii,
            excluded: recipe.excluded.iter().copied().collect(),
            frozen: recipe.frozen.iter().map(|p| (p.id, *p)).collect(),
        }
    }
}

#[derive(Clone, Copy)]
struct Candidate {
    xz: [f32; 2],
    site: BedrockSample,
    downhill: f32,
    merit: f32,
}

impl Reach<'_> {
    fn candidate(&self, xz: [f32; 2], foot: bool, rule: RockRule) -> Option<Candidate> {
        let s = self.strata.nearest(xz)?;
        if s.protection > 0.05 || s.bank > 0.48 || s.road > 0.18 {
            return None;
        }
        let g = self.bed.grid();
        let ij = g.lattice(xz).map(|v| v.round() as usize);
        let [dx, dz, _] = self.bed.gradient(ij);
        let downhill = (-dx).atan2(-dz);
        let merit = if foot {
            if s.slope_rad > 0.57 {
                return None;
            }
            // A foot fan can run onto alluvium. Find the uphill source or
            // a wetted bank without placing anything in the watercourse.
            let mut cliff = 0_f32;
            let mut river = 0_f32;
            for k in 0..8 {
                let (u, v) = (k as f32 * TAU / 8.).sin_cos();
                if let Some(b) = self.strata.nearest([xz[0] + 3.25 * u, xz[1] + 3.25 * v]) {
                    river = river.max(b.bank);
                    if b.geology == Geology::Granite {
                        cliff = cliff.max(b.exposure);
                    }
                }
            }
            let score = (cliff + 0.3 * s.deposited_m.min(1.)).max(0.91 * river);
            if score < 0.28 {
                return None;
            }
            score
        } else {
            if s.geology != Geology::Granite || s.exposure < rule.min_exposure || s.slope_rad < 0.48
            {
                return None;
            }
            0.61 * s.exposure + 0.28 * s.slope_rad.sin() + 0.11 * s.curvature.abs().min(1.)
        };
        Some(Candidate {
            xz,
            site: s,
            downhill,
            merit,
        })
    }

    fn pick(&self, rule: RockRule, key: u64, x: i32, z: i32, foot: bool) -> Option<Candidate> {
        let density = if foot {
            rule.rubble_density
        } else {
            rule.cliff_density
        };
        if unit(key ^ 0x85) >= density {
            return None;
        }
        let mut best: Option<Candidate> = None;
        let n: u64 = if foot { 4 } else { 3 };
        let span = f32::from(rule.spacing_m);
        for i in 0..n * n {
            let jitter = |k: u64| (0.21 + 0.58 * unit(key ^ k)) / n as f32;
            let at = |base: i32, offset: u64, k: u64| {
                (base as f32 + offset as f32 / n as f32 + jitter(4096 + i * 3 + k)) * span
            };
            let Some(mut q) = self.candidate([at(x, i % n, 0), at(z, i / n, 1)], foot, rule) else {
                continue;
            };
            q.merit *= 0.73 + 0.39 * unit(key ^ (i + 192));
            if best.is_none_or(|b| q.merit > b.merit) {
                best = Some(q);
            }
        }
        best
    }

    fn root(&self, key: u64, site: Candidate, foot: bool) -> Option<RockInstance> {
        let Candidate {
            xz: [x, z],
            site: s,
            downhill,
            ..
        } = site;
        let r = |k: u64| unit(key ^ k);
        let y = self.bed.height([x, z])?;
        // The joint points from +X to +Z. The local X axis of a
        // positive yaw points towards -Z.
        let strike = -s.joint_azimuth_rad;
        let joint = strike + ((downhill - strike) / FRAC_PI_2).round() * FRAC_PI_2;
        let (kind, shape, scale, lift, yaw, tilt) = if foot {
            let side = 0.57 + 2.48 * r(9).powi(2);
            (
                RockKind::Block,
                [3, 6, 9, 11][(r(6) * 4.) as usize],
                [
                    side,
                    side * (0.52 + 0.37 * r(7)),
                    side * (0.72 + 0.51 * r(8)),
                ],
                0.11 + 0.13 * r(10),
                TAU * r(11),
                r(12) * 0.73 - 0.36,
            )
        } else {
            let span = s.joint_spacing_m.clamp(1.35, 3.1);
            let width = span * (2.65 + 3.15 * r(13));
            let height = span * (2.45 + 3.81 * r(14)) * (0.81 + 0.4 * s.exposure);
            let depth = span * (1.07 + 1.07 * r(15));
            let model = [0, 1, 4, 5, 8, 10, 2, 7][(r(6) * 8.) as usize];
            (
                RockKind::Wall,
                model,
                [width, height, depth],
                -0.14 + 0.17 * r(16),
                joint * 0.63 + downhill * 0.37 + 0.24 * r(17) - 0.12,
                0.29 * r(18) - (0.51 - 0.18 * s.slope_rad.sin()),
            )
        };
        let pose = RockPose {
            center: Vec3::new(x, y + lift * scale[1], z),
            size: scale.into(),
            yaw,
            tilt,
        };
        let instance = RockInstance {
            id: feature(key, 0),
            parent: None,
            owner: self.bed.grid().tile_at([x, z])?,
            prototype: shape,
            pose,
            kind,
            weathering: s.weathering,
            wetness: s.wetness,
        };
        self.place(instance)
    }

    fn place(&self, rock: RockInstance) -> Option<RockInstance> {
        // Unguided rules and their children keep the full channel clear.
        self.supported(rock, false)
    }

    fn supported(&self, mut rock: RockInstance, guided: bool) -> Option<RockInstance> {
        let mut pose = rock.pose;
        let p = pose.center;
        if self.excluded.contains(&rock.id) {
            return None;
        }
        if let Some(radius) = self.radii.get(rock.prototype as usize) {
            let pad = radius * pose.size.x().max(pose.size.y()).max(pose.size.z());
            if self
                .reserves
                .iter()
                .any(|path| path.project([p.x(), p.z()], pad).is_some())
            {
                return None;
            }
        }
        // Reserve the footprint of artist-placed forms, even when the
        // selected prototype has a deep notch. IDs can be pinned explicitly.
        if self.recipe.pins.iter().any(|pin| {
            let delta = p - pin.pose.center;
            let diameter = |v: Vec3| v.x().max(v.z());
            pin.id == rock.id
                || (delta.x().hypot(delta.z())
                    < 0.49 * (diameter(pin.pose.size) + diameter(pose.size))
                    && delta.y().abs() < 0.68 * (pin.pose.size.y() + pose.size.y()))
        }) {
            return None;
        }
        let shell = &self.library.prototypes[rock.prototype as usize].collision;
        let inspect = |pose| {
            if guided {
                RockSupport::for_kind(self.bed, self.strata, shell, pose, rock.kind)
            } else {
                RockSupport::inspect(self.bed, self.strata, shell, pose)
            }
        };
        let s = inspect(pose);
        if s.blocked {
            return None;
        }
        if !s.grounded() {
            // One bounded adjustment to the bed, never a chain of retries.
            let dy = -0.5 * (s.min_m + s.max_m);
            if dy.abs() > 0.35 * pose.size.y() {
                return None;
            }
            pose.center += Vec3::Y * dy;
            if !inspect(pose).grounded() {
                return None;
            }
            rock.pose = pose;
        }
        if let Some(pin) = self.frozen.get(&rock.id)
            && pin != &super::RockPin::from(&rock)
        {
            // The pinned pose is emitted by the assembly. Children cannot
            // remain attached to a new root at a different location.
            return None;
        }
        rock.wetness = super::shore::moisture(self.bed, rock.pose.center, rock.wetness);
        Some(rock)
    }

    /// Follow the fall line to its first gentle bench. The front of a wall
    /// and its base may be several metres apart on the horizontal plane.
    /// Stop the fan at a road, channel or protected site.
    fn toe(&self, site: Candidate, root: RockPose) -> Option<[f32; 2]> {
        let mut xz = site.xz;
        let mut previous = self.bed.height(xz)?;
        let mut direction = site.downhill.sin_cos();
        let step = 0.78;
        for i in 1..=24 {
            xz[0] += step * direction.0;
            xz[1] += step * direction.1;
            let p = self.strata.nearest(xz)?;
            let y = self.bed.height(xz)?;
            if p.protection > 0.05 || p.road > 0.18 || p.bank > 0.48 || previous + 0.35 < y {
                return None;
            }
            if step * i as f32 >= root.size.z() * 0.48 && p.slope_rad < 0.52 {
                return Some([xz[0] - site.xz[0], xz[1] - site.xz[1]]);
            }
            previous = y;
            let at = self.bed.grid().lattice(xz).map(|v| v.round() as usize);
            let [dx, dz, _] = self.bed.gradient(at);
            let m = dx.hypot(dz);
            if m > 0.2 {
                let x = direction.0 * 0.64 - 0.36 * dx / m;
                let z = direction.1 * 0.64 - 0.36 * dz / m;
                let l = x.hypot(z);
                direction = (x / l, z / l);
            }
        }
        None
    }

    fn fragment(
        &self,
        key: u64,
        part: u8,
        root: RockInstance,
        site: Candidate,
        toe: Option<[f32; 2]>,
    ) -> Option<RockInstance> {
        let id = feature(key, part);
        let r = |k: u64| unit(id ^ k);
        let slab = root.kind == RockKind::Wall;
        let p = root.pose;
        let (s, c) = p.yaw.sin_cos();
        let (kind, model, dx, dz, size, lift, yaw, tilt) = if slab && part == 2 {
            // An outward broken plinth bridges the full vertical drop. Its
            // top overlaps the parent instead of hanging off the cliff.
            let (a, b) = site.downhill.sin_cos();
            let run = p.size.z() * (0.28 + 0.19 * r(1));
            let shift = p.size.x() * (r(2) - 0.5) * 0.34;
            let dx = a * run + b * shift;
            let dz = b * run - a * shift;
            let low = self.bed.height([p.center.x() + dx, p.center.z() + dz])?;
            let rise = (p.center.y() - low).max(0.);
            let h = (rise * 1.24 + p.size.y() * 0.22).clamp(0.34 * p.size.y(), 1.3 * p.size.y());
            (
                RockKind::Wall,
                [0, 3, 4, 7, 8, 9][(r(3) * 6.) as usize],
                dx,
                dz,
                [
                    p.size.x() * (0.74 + 0.38 * r(4)),
                    h,
                    p.size.z() * (0.91 + 0.48 * r(6)),
                ],
                0.10 + 0.13 * r(7),
                p.yaw + 0.32 * r(8) - 0.16,
                p.tilt - 0.06 + 0.18 * r(9),
            )
        } else if slab && part == 1 {
            // Slightly offset siblings keep the same fracture directions.
            // Their contact is set independently on the sloping rock bed.
            let along = if r(10) > 0.5 { 1. } else { -1. } * p.size.x() * (0.37 + 0.18 * r(1));
            let forward = p.size.z() * (0.07 + 0.38 * r(2));
            (
                RockKind::Wall,
                [0, 1, 2, 4, 5, 7, 8, 10][(r(3) * 8.) as usize],
                along * c + forward * s,
                -along * s + forward * c,
                [
                    p.size.x() * (0.27 + 0.32 * r(4)),
                    p.size.y() * (0.41 + 0.44 * r(5)),
                    p.size.z() * (0.47 + 0.38 * r(6)),
                ],
                0.06 + 0.14 * r(7),
                p.yaw + 0.24 * r(8) - 0.12,
                p.tilt + 0.18 * r(9) - 0.09,
            )
        } else {
            let azimuth = if slab {
                site.downhill + (r(1) - 0.5) * 2.16
            } else {
                r(1) * TAU
            };
            let distance = if slab {
                (0.4 + 0.19 * f32::from(part)) * (0.44 + 1.73 * r(2))
            } else {
                p.size.x() * (0.55 + 1.13 * r(2))
            };
            let side = if slab && part == 3 {
                1.16 + 1.82 * r(4)
            } else if slab && part == 4 {
                0.58 + 0.77 * r(4)
            } else if !slab && part == 1 {
                0.53 + p.size.x() * 0.42 * r(4)
            } else {
                0.12 + 0.36 * r(4)
            };
            let kind = if side > 0.5 {
                RockKind::Block
            } else {
                RockKind::Scree
            };
            let (a, b) = azimuth.sin_cos();
            let [u, v] = if slab { toe? } else { [0., 0.] };
            (
                kind,
                [3, 6, 7, 9, 11][(r(3) * 5.) as usize],
                u + a * distance,
                v + b * distance,
                [
                    side,
                    side * (0.53 + 0.38 * r(5)),
                    side * (0.62 + 0.57 * r(6)),
                ],
                0.13 + 0.15 * r(7),
                p.yaw + TAU * r(8),
                0.96 * r(9) - 0.48,
            )
        };
        let xz = [p.center.x() + dx, p.center.z() + dz];
        let b = self.strata.nearest(xz)?;
        if kind != RockKind::Wall && b.slope_rad > 0.72 {
            return None;
        }
        let y = self.bed.height(xz)?;
        let pose = RockPose {
            center: Vec3::new(xz[0], y + size[1] * lift, xz[1]),
            size: size.into(),
            yaw,
            tilt,
        };
        self.place(RockInstance {
            id,
            parent: Some(root.id),
            owner: root.owner,
            kind,
            prototype: model,
            pose,
            weathering: b.weathering,
            wetness: b.wetness,
        })
    }
}

impl Reach<'_> {
    pub(super) fn scatter(
        &self,
        seed: u64,
        prior: Option<&Prior<'_>>,
        work: &mut PlacementWork,
        instances: &mut Vec<RockInstance>,
    ) -> io::Result<()> {
        let mut rules = self.recipe.rules.clone();
        rules.sort_unstable_by_key(|r| r.id);
        for rule in rules {
            let cached = prior.filter(|p| p.recipe.rules.contains(&rule));
            let span = f32::from(rule.spacing_m);
            let [[x0, z0], [x1, z1]] = rule.cells(self.bed.grid());
            for z in z0..z1 {
                for x in x0..x1 {
                    let center = [x, z].map(|v| (v as f32 + 0.5) * span);
                    for foot in [false, true] {
                        let key = address(seed, rule.id, x, z, foot);
                        if cached.is_some_and(|p| p.copy_group(key, center, span * 0.5, instances))
                        {
                            work.reused += 1;
                            continue;
                        }
                        work.evaluated += 1;
                        let Some(site) = self.pick(rule, key, x, z, foot) else {
                            continue;
                        };
                        let Some(root) = self.root(key, site, foot) else {
                            continue;
                        };
                        instances
                            .try_reserve(1 + usize::from(rule.fragments))
                            .map_err(|_| invalid("rock field capacity"))?;
                        instances.push(root);
                        let toe = (!foot && rule.fragments >= 3)
                            .then(|| self.toe(site, root.pose))
                            .flatten();
                        instances.extend(
                            (1..=rule.fragments)
                                .filter_map(|part| self.fragment(key, part, root, site, toe)),
                        );
                    }
                }
            }
        }
        let mut guides: Vec<_> = self.recipe.guides.iter().collect();
        guides.sort_unstable_by_key(|g| g.id);
        for guide in guides {
            let cached = prior.filter(|p| p.recipe.guides.contains(guide));
            self.along(guide, seed, cached, work, instances)?;
        }
        Ok(())
    }
}
