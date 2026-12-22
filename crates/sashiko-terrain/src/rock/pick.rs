//! Tool-time segment queries against detailed terrain and the visible rock
//! mesh, including decorative stones with no physics body.
use super::{RockField, RockInstance};
use crate::TerrainDetail;
use sashiko_math::Vec3;

// Two-sided triangles. Return the fraction of the finite input segment.
fn triangle(origin: Vec3, delta: Vec3, [a, b, c]: [Vec3; 3]) -> Option<f32> {
    let u = b - a;
    let v = c - a;
    let p = delta.cross(v);
    let det = u.dot(p);
    if det == 0. {
        return None;
    }
    let from = origin - a;
    let q = from.cross(u);
    let x = from.dot(p) / det;
    let y = delta.dot(q) / det;
    let t = v.dot(q) / det;
    (x >= -1e-6 && y >= -1e-6 && x + y <= 1.000001 && (0. ..=1.).contains(&t)).then_some(t)
}

impl TerrainDetail {
    /// First ground intersection, ignoring overhangs, vegetation and water.
    /// Limit each row to the X range traversed by the segment within it.
    pub fn bed_ray(&self, origin: Vec3, delta: Vec3) -> Option<Vec3> {
        if !origin
            .to_array()
            .into_iter()
            .chain((origin + delta).to_array())
            .all(f32::is_finite)
        {
            return None;
        }
        let g = self.base().grid();
        let [w, h] = g.dimensions();
        let [x, z] = g.lattice([origin.x(), origin.z()]);
        let [u, v] = g.lattice([origin.x() + delta.x(), origin.z() + delta.z()]);
        let range = |a: f32, b: f32, n: usize| {
            let lo = (a.min(b) as usize).saturating_sub(1);
            let hi = (a.max(b) as usize).saturating_add(1).min(n - 2);
            lo..=hi
        };
        let mut nearest = f32::INFINITY;
        for j in range(z, v, h) {
            let at = |s: f32| x + (u - x) * ((s - z) / (v - z)).clamp(0., 1.);
            let (a, b) = if z == v {
                (x, u)
            } else {
                (at(j as f32), at((j + 1) as f32))
            };
            for i in range(a, b, w) {
                let (tile, faces) = self.cell([i, j])?;
                for face in faces {
                    if let Some(t) =
                        triangle(origin, delta, face.map(|k| tile.vertices()[k as usize]))
                    {
                        nearest = nearest.min(t);
                    }
                }
            }
        }
        nearest.is_finite().then(|| origin + delta * nearest)
    }
}

impl RockField {
    /// Pick the nearest full-detail surface in an editable region, clipping
    /// against the ground. Does not require the hero mesh to have a collider.
    pub fn pick(
        &self,
        bed: &TerrainDetail,
        origin: Vec3,
        delta: Vec3,
    ) -> Option<(&RockInstance, Vec3)> {
        let len2 = delta.dot(delta);
        if len2 <= 0. || !len2.is_finite() {
            return None;
        }
        let mut nearest = 1.;
        let mut picked = None;
        for rock in &self.instances {
            let pose = rock.pose;
            let center = pose.center - origin;
            let to_axis = center - delta * (center.dot(delta) / len2).clamp(0., nearest);
            // Every normalized vertex has squared radius below four.
            let extent = pose.size.x().max(pose.size.y()).max(pose.size.z());
            if to_axis.dot(to_axis) > 4. * extent * extent {
                continue;
            }
            let mesh = &self.library.prototypes.get(rock.prototype as usize)?.lods[0];
            let axes = [
                pose.rotate(Vec3::X),
                pose.rotate(Vec3::Y),
                pose.rotate(Vec3::Z),
            ];
            let local = |v: Vec3| {
                Vec3::new(
                    axes[0].dot(v) / pose.size.x(),
                    axes[1].dot(v) / pose.size.y(),
                    axes[2].dot(v) / pose.size.z(),
                )
            };
            let start = local(origin - pose.center);
            let ray = local(delta);
            for face in &mesh.triangles {
                if let Some(t) = triangle(start, ray, face.map(|i| mesh.positions[i as usize]))
                    && t <= nearest
                {
                    picked = Some(rock);
                    nearest = t;
                }
            }
        }
        let rock = picked?;
        if bed.bed_ray(origin, delta * nearest).is_some() {
            return None;
        }
        Some((rock, origin + delta * nearest))
    }
}
