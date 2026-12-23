//! Narrow the rounded highlight at a joint without exposing stair steps
//! along a whole row of hard triangle edges. Positions and the index buffer
//! remain identical to the closed, angle-weighted shell.
use crate::terrain::RockMesh;
use sashiko_math::Vec3;

pub(super) fn normals(shell: &RockMesh) -> Vec<Vec3> {
    let mut normals = shell.normals();
    let mut ring = vec![Vec3::ZERO; normals.len()];
    for &tri in &shell.triangles {
        let [i, j, k] = tri.map(|k| k as usize);
        ring[i] += normals[j] + normals[k];
        ring[j] += normals[k] + normals[i];
        ring[k] += normals[i] + normals[j];
    }
    for (n, nearby) in normals.iter_mut().zip(ring) {
        let mean = nearby.normalize_or_zero();
        let cosine = n.dot(mean);
        // Add only the tangential part. The correction is bounded by
        // 0.64 sin(theta) cos(theta) <= 0.32 and fades at foldovers.
        let slope = *n * cosine - mean;
        *n = (*n + slope * (0.64 * cosine.clamp(0., 1.))).normalize_or_zero();
    }
    normals
}
