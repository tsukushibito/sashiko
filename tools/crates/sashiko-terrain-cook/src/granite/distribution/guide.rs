//! Sample arc length on the same cubic polyline used by the terrain tools.
//! The artist controls the run and width of an outcrop. Individual blocks
//! still follow the local fracture direction, bed height and exclusion masks.
use super::{
    Candidate, PlacementWork, Prior, Reach, RockInstance, RockKind, RockPose, Vec3, feature,
    mix_id, unit,
};
use crate::{edit::Path, granite::RockGuide, invalid};
use std::{
    f32::consts::{PI, TAU},
    io,
};

impl Reach<'_> {
    pub(super) fn along(
        &self,
        guide: &RockGuide,
        seed: u64,
        prior: Option<&Prior<'_>>,
        work: &mut PlacementWork,
        out: &mut Vec<RockInstance>,
    ) -> io::Result<()> {
        let stream = mix_id(seed ^ 0x81a2_bcea_e9d0_6614 ^ mix_id(guide.id));
        let path = Path::new(&guide.path);
        let step = f64::from(guide.step_m);
        let total = path
            .segments()
            .map(|(_, _, len)| f64::from(len))
            .sum::<f64>();
        let mut at = 0_f64;
        let mut station = step.min(total) * 0.28;
        let mut index = 0_u64;
        for (base, dir, length) in path.segments() {
            let end = at + f64::from(length);
            while station < end {
                let key = mix_id(stream ^ mix_id(index));
                let lateral = (unit(key ^ 34) - 0.5) * 1.62 * guide.path.radius;
                let distance = (station - at) as f32;
                let xz = [
                    base[0] + dir[0] * distance - dir[1] * lateral,
                    base[1] + dir[1] * distance + dir[0] * lateral,
                ];
                index += 1;
                station += step;
                if prior.is_some_and(|p| p.copy_group(key, xz, 0., out)) {
                    work.reused += 1;
                    continue;
                }
                work.evaluated += 1;
                let Some((root, site)) = self.anchor(guide, key, xz, dir) else {
                    continue;
                };
                out.try_reserve(13)
                    .map_err(|_| invalid("rock guide capacity"))?;
                out.push(root);
                if guide.kind == RockKind::Scree {
                    out.extend((1..=6).filter_map(|i| self.pebble(key, i, root)));
                } else {
                    let toe = (guide.kind == RockKind::Wall)
                        .then(|| self.toe(site, root.pose))
                        .flatten();
                    let count = if guide.kind == RockKind::Wall { 10 } else { 6 };
                    out.extend((1..=count).filter_map(|i| self.fragment(key, i, root, site, toe)));
                }
            }
            at = end;
        }
        Ok(())
    }

    fn anchor(
        &self,
        g: &RockGuide,
        key: u64,
        xz: [f32; 2],
        dir: [f32; 2],
    ) -> Option<(RockInstance, Candidate)> {
        let [x, z] = xz;
        let s = self.strata.nearest(xz)?;
        let grid = self.bed.grid();
        let [dx, dz, _] = self
            .bed
            .gradient(grid.lattice(xz).map(|v| v.round() as usize));
        let downhill = (-dx).atan2(-dz);
        let site = Candidate {
            xz,
            site: s,
            downhill,
            merit: 1.,
        };
        let r = |i: u64| unit(key ^ i);
        let mut heading = (-dir[1]).atan2(dir[0]);
        if (heading - downhill).cos() < 0. {
            heading += PI;
        }
        let joint = (-s.joint_azimuth_rad - heading + PI / 2.).rem_euclid(PI) - PI / 2.;
        let width = g.span_m * (0.72 + 0.48 * r(2));
        let (model, dimensions, lift, yaw, tilt) = match g.kind {
            RockKind::Wall => {
                let scale = (s.joint_spacing_m * 0.42).clamp(0.68, 1.);
                (
                    [0, 1, 2, 4, 5, 7, 8, 10][(8. * r(3)) as usize],
                    [
                        width,
                        width * (0.52 + 0.54 * r(4)) * scale,
                        width * (0.32 + 0.17 * r(5)),
                    ],
                    -0.09 + 0.23 * r(6),
                    heading + 0.26 * joint + 0.22 * r(7) - 0.11,
                    -0.33 + 0.36 * r(8),
                )
            }
            RockKind::Block => (
                [3, 6, 9, 11][(4. * r(3)) as usize],
                [
                    width,
                    width * (0.47 + 0.38 * r(4)),
                    width * (0.68 + 0.38 * r(5)),
                ],
                0.07 + 0.12 * r(6),
                heading + 1.46 * r(7) - 0.73,
                0.7 * r(8) - 0.35,
            ),
            RockKind::Scree => (
                [3, 6, 7, 9, 11][(5. * r(3)) as usize],
                [
                    width,
                    width * (0.42 + 0.34 * r(4)),
                    width * (0.63 + 0.36 * r(5)),
                ],
                0.09 + 0.12 * r(6),
                r(7) * TAU,
                0.5 * r(8) - 0.25,
            ),
        };
        let y = self.bed.height(xz)? + lift * dimensions[1];
        let instance = RockInstance {
            id: feature(key, 0),
            parent: None,
            owner: grid.tile_at(xz)?,
            prototype: model,
            kind: g.kind,
            pose: RockPose {
                center: Vec3::new(x, y, z),
                size: dimensions.into(),
                yaw,
                tilt,
            },
            weathering: s.weathering,
            wetness: s.wetness,
        };
        Some((self.supported(instance, true)?, site))
    }

    fn pebble(&self, key: u64, part: u8, root: RockInstance) -> Option<RockInstance> {
        let id = feature(key, part);
        let r = |n: u64| unit(id ^ n);
        let (u, v) = (r(1) * TAU).sin_cos();
        let distance = root.pose.size.x() * (0.78 + 3.2 * r(2));
        let x = root.pose.center.x() + u * distance;
        let z = root.pose.center.z() + v * distance;
        let site = self.strata.nearest([x, z])?;
        let side = (root.pose.size.x() * (0.19 + 0.56 * r(3))).max(0.055);
        let height = side * (0.45 + 0.29 * r(4));
        let y = self.bed.height([x, z])? + height * 0.13;
        let pose = RockPose {
            center: Vec3::new(x, y, z),
            size: Vec3::new(side, height, side * (0.56 + 0.44 * r(5))),
            yaw: r(6) * TAU,
            tilt: r(7) * 0.62 - 0.31,
        };
        self.supported(
            RockInstance {
                id,
                parent: Some(root.id),
                pose,
                prototype: [3, 6, 7, 9, 11][(5. * r(8)) as usize],
                weathering: site.weathering,
                wetness: site.wetness,
                ..root
            },
            true,
        )
    }
}
