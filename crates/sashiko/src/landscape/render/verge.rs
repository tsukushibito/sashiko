//! The humus stain and the objects resting on it use one frame and seed.
//! Sampling is independent of render order, camera position and mesh LOD.
use super::{
    Ground, Result, Vec3,
    geometry::{hash, unit},
    textures::noise,
};
use crate::terrain::GroundTrack;
use std::f32::consts::TAU;
mod loose;
pub(super) use loose::{Chip, Cluster, Kind, clusters, spread};

pub(super) fn plane([x, z]: [f32; 2]) -> Vec3 {
    Vec3::new(x, 0., z)
}

pub(super) fn axis(turn: f32) -> Vec3 {
    let (s, c) = turn.sin_cos();
    Vec3::new(c, 0., s)
}

pub(super) fn across(v: Vec3) -> Vec3 {
    Vec3::new(-v.z(), 0., v.x())
}

// Carry the residual spacing through the knots. Closer control points at
// a hairpin should not produce a conspicuous heap of gravel.
fn sites(
    path: &[[f32; 2]],
    spacing: f32,
    mut visit: impl FnMut(Vec3, Vec3) -> Result<()>,
) -> Result<()> {
    let mut along = spacing * 0.5;
    for pair in path.windows(2) {
        let a = plane(pair[0]);
        let delta = plane(pair[1]) - a;
        let length = delta.length();
        let dir = delta * length.recip();
        while along < length {
            visit(a + dir * along, dir)?;
            along += spacing;
        }
        along -= length;
    }
    Ok(())
}

pub(super) struct Pocket {
    pub at: Vec3,
    pub right: Vec3,
    pub size: [f32; 2],
    pub moss: bool,
    pub seed: u32,
}

pub(super) fn stations(
    land: &Ground,
    mut visit: impl FnMut(&GroundTrack, Vec3, Vec3, u32) -> Result<()>,
) -> Result<()> {
    for (name, lane) in &land.scene.tracks {
        let mut key = name.bytes().fold(0xb717, |s, c| hash(s ^ u32::from(c)));
        let interval = if lane.cart { 1.55 } else { 1.05 };
        sites(&lane.path, interval, |at, dir| {
            key = hash(key.wrapping_add(1));
            visit(lane, at, dir, key)
        })?;
    }
    Ok(())
}

// Keep moss off wheel tracks and exposed dry slopes. In shallow hollows,
// on the shaded side and on less permeable ground the green colonies reach farther.
pub(super) fn pocket(
    land: &Ground,
    lane: &GroundTrack,
    at: Vec3,
    dir: Vec3,
    seed: u32,
) -> Option<Pocket> {
    let cross = dir.cross(Vec3::Y);
    let sign = if seed & 1 == 0 { 1. } else { -1. };
    let p = at + cross * (sign * lane.radius * (0.64 + 0.56 * unit(seed ^ 56)));
    let xz = [p.x(), p.z()];
    let patch = noise(p.x() * 0.36, p.z() * 0.42);
    if patch + unit(seed ^ 69) <= 0.24 {
        return None;
    }
    let hit = land.detail.hit(xz)?;
    let y = hit.ground.elevation;
    if hit.ground.compaction > 0.44
        || land
            .pools
            .river()
            .visible_height(hit, 0.)
            .is_some_and(|h| h > y)
    {
        return None;
    }
    let soil = land.detail.base().query(xz)?;
    if soil.normal.y() < 0.58 {
        return None;
    }
    let hollow = (soil.curvature * 1.8).clamp(-0.3, 0.3);
    let shade = (-soil.normal.z() * 0.28).clamp(-0.14, 0.14);
    let retained = 0.23 * (0.5 - soil.permeability) + hollow + shade;
    let moss = hit.ground.compaction < 0.12 && patch + retained > 0.27 && seed & 4 != 0;
    let angle = (unit(seed ^ 33) - 0.5) * 1.32;
    let scale = if moss { 0.74 } else { 0.91 };
    Some(Pocket {
        at: Vec3::new(p.x(), y, p.z()),
        right: cross * angle.cos() + dir * angle.sin(),
        size: [
            scale * (0.56 + 0.87 * unit(seed ^ 116)),
            scale * (1.1 + unit(seed ^ 87)),
        ],
        moss,
        seed,
    })
}

pub(super) fn dry(land: &Ground, at: Vec3) -> Option<f32> {
    let hit = land.detail.hit([at.x(), at.z()])?;
    if land
        .pools
        .river()
        .visible_height(hit, 0.)
        .is_some_and(|y| y > hit.ground.elevation)
    {
        return None;
    }
    Some(hit.ground.compaction)
}

pub(super) fn contact(land: &Ground, p: Vec3) -> Option<(Vec3, Vec3)> {
    let level = |at: Vec3| land.detail.height([at.x(), at.z()]);
    let y = level(p)?;
    let x = level(p + Vec3::X * 0.05)?;
    let z = level(p + Vec3::Z * 0.05)?;
    let n = Vec3::new(y - x, 0.05, y - z).normalize_or_zero();
    (n.y() > 0.59).then_some((Vec3::new(p.x(), y, p.z()), n))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resampling_does_not_stack_patches_at_knots() {
        let sample = |path: &[[f32; 2]]| {
            let mut points = Vec::new();
            sites(path, 0.5, |p, d| {
                points.push((p, d));
                Ok(())
            })
            .unwrap();
            points
        };
        let p = sample(&[[0., 0.], [2., 0.], [2., 1.]]);
        assert_eq!(p.len(), 6);
        assert_eq!(p[4], (Vec3::new(2., 0., 0.25), Vec3::Z));
        assert_eq!(
            p,
            sample(&[
                [0., 0.],
                [0.25, 0.],
                [1.25, 0.],
                [2., 0.],
                [2., 0.5],
                [2., 1.]
            ])
        );
    }
}
