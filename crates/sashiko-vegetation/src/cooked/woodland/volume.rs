//! Regroup the smaller folded shoots into local lobes. Every lobe has
//! a front, a back and its own depth and follows the original nodes in
//! object space. No camera-facing rotation or whole-crown projection.
use super::facets;
use crate::{Error, Mesh, Vec3, Vertex, grass::blade::tangent_frame, model::Canopy};
mod hull;
use hull::Hull;

// Reserved wood sample inside the lower half of the branch atlas.
const WOOD: [f32; 2] = [128. / 1024., 0.5 + 248. / 1024.];
#[derive(Clone, Copy)]
struct Bud {
    center: Vec3,
    tip: Vec3,
    right: Vec3,
    normal: Vec3,
    tile: usize,
    cedar: bool,
}
fn unit(v: Vec3, fallback: Vec3) -> Vec3 {
    let a = v.normalize_or_zero();
    if a.dot(a) > 0.99 { a } else { fallback }
}
// Each reduced broadleaf shoot provides two groups of four triangular
// leaves. Each group contributes one bud with its own position and frame.
fn rosettes(leaves: &Mesh) -> Result<Vec<Bud>, Error> {
    let (chunks, tail) = leaves.vertices.as_chunks::<12>();
    if !tail.is_empty() || chunks.is_empty() {
        return Err(Error::Invalid("woodland rosette"));
    }
    chunks
        .iter()
        .map(|v| {
            let mut normal = Vec3::ZERO;
            let mut center = Vec3::ZERO;
            let mut forward = Vec3::ZERO;
            let mut area = 0.;
            for leaf in v.as_chunks::<3>().0 {
                let source = leaf[0].position;
                let tip = (leaf[1].position + leaf[2].position) * 0.5 - source;
                center += source + tip * 0.37;
                normal += leaf[2].normal;
                forward += tip;
                area += tip.cross(leaf[1].position - leaf[2].position).length();
            }
            let [u, w] = v[0].uv;
            if !(0.0..1.).contains(&u) || !(0.0..0.5).contains(&w) {
                return Err(Error::Invalid("woodland leaf chart"));
            }
            let tile = 8 + (4. * w) as usize * 4 + (4. * u) as usize;
            let a = unit(forward, v[2].normal);
            let r = v[1].position - v[2].position;
            let b = unit(r - a * r.dot(a), unit(a.cross(Vec3::Y), Vec3::X));
            let span = (area * 1.141).sqrt();
            Ok(Bud {
                cedar: false,
                center: center * 0.25,
                normal: unit(normal, v[2].normal),
                tip: a * span,
                right: b * span,
                tile,
            })
        })
        .collect()
}

fn buds(sprays: &Mesh) -> Result<Vec<Bud>, Error> {
    if sprays.vertices.first().is_some_and(|v| v.uv[1] < 0.5) {
        return rosettes(sprays);
    }
    // The cedar sweep has three vertices at its base, three along
    // the fold and one leading point. Preserve that final point here.
    let (chunks, tail) = sprays.vertices.as_chunks::<7>();
    if !tail.is_empty() || chunks.is_empty() {
        return Err(Error::Invalid("woodland shoots"));
    }
    chunks
        .iter()
        .map(|v| {
            let [u, w] = v[4].uv;
            if !(0.0..1.).contains(&u) || !(0.5..1.).contains(&w) {
                return Err(Error::Invalid("woodland shoot chart"));
            }
            let tile = (4. * w) as usize * 4 + (4. * u) as usize;
            Ok(Bud {
                cedar: true,
                center: v[4].position,
                tip: v[6].position - v[1].position,
                normal: v[4].normal,
                right: v[5].position - v[3].position,
                tile,
            })
        })
        .collect()
}
// Preserve openings between branch tips. A straight median split of an
// unevenly populated crown often assigns an isolated spray to a dense mass
// across a gap. Minimise within-cluster squared distance in original space.
fn divide(items: &mut [Bud], count: usize) -> (usize, usize) {
    let total = items.iter().fold(Vec3::ZERO, |s, b| s + b.center);
    let n = items.len();
    let order = |b: &Bud, j: usize| b.center.to_array()[j];
    let mut best = (0f32, 0, n / 2);
    for j in 0..3 {
        items.sort_unstable_by(|a, b| order(a, j).total_cmp(&order(b, j)));
        let mut left = Vec3::ZERO;
        for i in 1..n {
            left += items[i - 1].center;
            let fraction = i as f32 / n as f32;
            let d = left - total * fraction;
            // Equivalent to maximising the between-cluster variance.
            let score = d.dot(d) / (fraction * (1. - fraction));
            if score > best.0 {
                best = (score, j, i);
            }
        }
    }
    let (_, j, at) = best;
    items.sort_unstable_by(|a, b| order(a, j).total_cmp(&order(b, j)));
    let cost = |buds: &[Bud]| {
        let mean = buds.iter().fold(Vec3::ZERO, |s, b| s + b.center) / buds.len() as f32;
        let variance = buds
            .iter()
            .map(|b| {
                let d = b.center - mean;
                d.dot(d) + b.tip.dot(b.tip) * 0.5
            })
            .sum::<f32>();
        (buds.len() as f32 * variance).sqrt()
    };
    let a = cost(&items[..at]);
    let b = cost(&items[at..]);
    let share = 0.79 * (a / (a + b).max(1e-10)) + 0.21 * at as f32 / n as f32;
    let quota = (count as f32 * share).round() as usize;
    let max = count.min(n);
    (
        at,
        quota.clamp(1.max(max.saturating_sub(n - at)), at.min(max - 1)),
    )
}

// Bud tangents and normals can agree at a tip. Project the available
// lateral onto the plane perpendicular to the leader. Rotating the
// *texture* through a quarter turn in that plane leaves both shoots
// edge-on in exactly the same directions. Turn the second growth plane
// out of the first around the fork, with an independent axis and roll.
fn boughs(leader: Vec3, wide: Vec3, bend: f32) -> [(Vec3, Vec3); 2] {
    let cross = unit(leader.cross(wide), crate::grass::blade::radial(leader, 0.));
    let side = cross.cross(leader);
    let adjacent = unit(
        -side * 0.86 + leader * (0.37 + bend) + cross * (0.47 - bend),
        cross,
    );
    let across = cross + leader * (0.46 + bend) + side * (0.12 + bend);
    [
        (leader, side),
        (
            adjacent,
            unit(across - adjacent * across.dot(adjacent), cross),
        ),
    ]
}

// Derive the atlas frame from the two surviving edges after fitting to
// the original crown. The shading normal still describes the leaf mass.
fn finish(mesh: &mut Mesh, first: u32) {
    let v = &mut mesh.vertices[first as usize..first as usize + 5];
    let (a, b, c, d) = (v[0].position, v[1].position, v[2].position, v[3].position);
    let du = (b - a) + (c - d);
    let dv = (a - d) + (b - c);
    for corner in v {
        let n = corner.normal;
        let sign = if n.cross(du).dot(dv) > 0. { 1. } else { -1. };
        corner.tangent = tangent_frame(n, du, sign);
    }
    for i in 0..4 {
        mesh.indices
            .extend([first + i, first + (i + 1) % 4, first + 4]);
    }
}

fn layer(mesh: &mut Mesh, hull: &Hull<'_>, items: &mut [Bud], count: usize, close: bool) {
    let c = hull.atlas;
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for b in &*items {
        for (k, v) in b.center.to_array().into_iter().enumerate() {
            low[k] = low[k].min(v);
            high[k] = high[k].max(v);
        }
    }
    if count > 1 && items.len() > 1 {
        let (n, budget) = divide(items, count);
        let (a, b) = items.split_at_mut(n);
        layer(mesh, hull, a, budget, close);
        layer(mesh, hull, b, count - budget, close);
        return;
    }
    let sum = |f: fn(&Bud) -> Vec3| items.iter().map(f).fold(Vec3::ZERO, |a, b| a + b);
    let center = sum(|b| b.center) / items.len() as f32;
    let closest = *items
        .iter()
        .min_by(|a, b| {
            (a.center - center)
                .length()
                .total_cmp(&(b.center - center).length())
        })
        .unwrap();
    let area = items
        .iter()
        .map(|b| b.tip.cross(b.right).length())
        .sum::<f32>();
    let delta = center - c.center;
    let radial = unit(Vec3::new(delta.x(), 0., delta.z()), Vec3::Z);
    let (bent, open) = hull.sky(center);
    let habitat = if open < 0.276 {
        0
    } else if open > 0.73 {
        4
    } else {
        closest.tile & 4
    };
    let tile = 8 + habitat + closest.tile % 4;
    let normal = unit(
        sum(|b| b.normal) + radial * (items.len() as f32 * 0.56),
        radial,
    );
    let axis = unit(
        sum(|b| b.tip) + closest.tip * (items.len() as f32 * 0.51),
        normal,
    );
    let left = unit(axis.cross(Vec3::Y), Vec3::X);
    let right = unit(closest.right - axis * closest.right.dot(axis), left);
    let binormal = unit(right.cross(axis), Vec3::Y);
    let cedar = closest.cedar;
    let source = (Vec3::from(high) - Vec3::from(low)).length();
    let shrub = c.height() < 4.;
    let broad = if shrub { 0.254 } else { 0.201 };
    let factor = if cedar {
        if close { 0.366 } else { 0.471 }
    } else {
        broad
            * if close {
                0.956
            } else if shrub {
                1.030
            } else {
                0.992
            }
    };
    let sparse = items.len() > 17;
    // A few broad fans must not turn the single leader into a blunt dome.
    let tip = if cedar && !close {
        1. - 0.135 * ((center.y() / c.height() - 0.846) * 8.9).clamp(0., 1.)
    } else {
        1.
    };
    let radius = (area.sqrt() * if shrub && sparse { 0.87 } else { 1. })
        .min((source + closest.right.length() + closest.tip.length()) * 1.5)
        * factor
        * tip;
    let bend = (closest.tile as f32 - 11.5) * 0.052;
    let first = mesh.vertices.len() as u32;

    let point = |mesh: &mut Mesh, v: Vec3, u: f32, t: f32| {
        let local_tile = (mesh.vertices.len() as u32 - first) / 5;
        let tile = if local_tile > 0 {
            8 + habitat + (closest.tile + local_tile as usize) % 4
        } else {
            tile
        };
        let side = closest.tip.length() + closest.right.length() * 0.52;
        let h = if cedar { 0.50 * side } else { 0.42 * side };
        let w = 0.98 * radius;
        let spread = |j: usize| {
            ((high[j] - low[j]) * if cedar { 0.85 } else { 0.79 } + h)
                .clamp(0.57 * radius, 1.08 * radius)
        };
        let p = center
            + Vec3::new(
                v.x() * spread(0),
                v.y() * spread(1).min(w),
                v.z() * spread(2),
            );
        let p = hull.fit(center, p);
        let envelope = unit(
            Vec3::new(radial.x(), 4.8 * delta.y() / c.size[1] - 0.74, radial.z()),
            normal,
        );
        let n = unit(
            normal * 0.53 + v * if cedar { 0.82 } else { 1.27 } + envelope * 0.70 + bent * 0.29,
            normal,
        );

        let h = (p.y() / c.height()).clamp(0., 1.);
        let uv = [
            ((tile % 4) as f32 + u) * 0.25,
            ((tile / 4) as f32 + t) * 0.25,
        ];
        mesh.vertices.push(Vertex {
            position: p,
            normal: n,
            tangent: [0.; 4],
            uv,
            wind: [h * h, 0.],
        });
    };
    let shift = bend * 0.87;
    if cedar {
        // An upswept leader and two hanging laterals. The middle
        // point of each shoot is free to sag and roll independently.
        let height = ((delta.y() / c.size[1] - 0.22) * 3.85).clamp(0., 1.);
        let along = unit(
            axis * 0.64 + radial * 0.70 + Vec3::Y * (height * 1.68 - 0.03),
            radial,
        );
        let side = unit(along.cross(Vec3::Y), right);
        let up = unit(side.cross(along), binormal);
        for (j, [a, s, t, u]) in [
            [-1.10, -0.94, 0.91, 0.62],
            [-1.04, 0.72, 0.95, -0.78],
            [-0.71, -0.09, 1.51, 0.42],
        ]
        .into_iter()
        .enumerate()
        {
            let tip = along * (t + bend) + side * (s + shift) + up * (u + 0.07 + shift);
            let foot = along * a + side * (0.16 * s - bend) + up * (0.18 - 0.11 * a);
            let w = unit((tip - foot).cross(up + side * (s + bend) + along * u), side);
            let lift = unit(w.cross(tip - foot), up);
            let bow = up * (0.43 + 0.85 * shift) + lift * 0.13;
            let rear_side = w * (1.04 + shift) + lift * (s * 0.49);
            let front_side = w * (0.80 - bend) - lift * (u * 0.51);
            point(mesh, foot - rear_side - bow, 0.007, 0.993);
            point(mesh, foot + rear_side - bow * 0.61, 0.993, 0.993);
            point(mesh, tip + front_side - lift * 0.21, 0.993, 0.009);
            point(mesh, tip - front_side - lift * 0.33, 0.007, 0.009);
            point(mesh, (tip + foot) * 0.5 - bow + lift * 0.47, 0.5, 0.52);
            finish(mesh, first + 5 * j as u32);
        }
        return;
    }
    // Split along real bud directions. Two separate branches have an
    // asymmetric, creased centre and curl away from the adjoining shoot.
    // The texture carries leaves around each edge without exposing a seam.
    let a0 = unit(axis + normal * 0.42, axis);
    let b0 = unit(right + binormal * 0.54 + axis * bend, right);
    for (j, (dir, side)) in boughs(a0, b0, bend).into_iter().enumerate() {
        let ridge = unit(side.cross(dir), binormal);
        let offset = if j == 0 {
            -b0 * (0.17 + shift)
        } else {
            a0 * (0.28 - bend)
        };
        let root = -dir * 1.57 + side * (0.13 + shift) - ridge * 0.13 + offset;
        let top = dir * 1.61 - side * 0.09 + ridge * 0.19 + offset;
        point(mesh, root - side * 1.14 - ridge * 0.32, 0.006, 0.994);
        point(mesh, root + side * 1.40 - ridge * 0.19, 0.994, 0.994);
        point(
            mesh,
            top + side * 1.36 - ridge * (0.26 + bend),
            0.994,
            0.006,
        );
        point(mesh, top - side * 1.52 - ridge * 0.25, 0.006, 0.006);
        point(
            mesh,
            dir * 0.13 + ridge * (0.33 + shift) + side * bend + offset,
            0.5,
            0.51,
        );
        finish(mesh, first + 5 * j as u32);
    }
}

// The main stem of the reduced wood starts with six sides and a
// duplicated UV seam. Attachments follow the original swept axis in
// the open lower bole. Only the upper stem can skip rings.
fn distant_stem(stem: &Mesh, height: f32) -> Mesh {
    let (rings, tail) = stem.vertices.as_chunks::<7>();
    if !tail.is_empty() || rings.len() < 2 {
        return stem.clone();
    }
    let mut m = Mesh::default();
    for (i, ring) in rings.iter().enumerate() {
        if ring[0].position.y() > height * 0.67 && i % 3 != 0 && i + 1 != rings.len() {
            continue;
        }
        let row = m.vertices.len() as u32;
        // Preserve the perimeter when reducing a hexagon to a triangle.
        let mut axis = Vec3::ZERO;
        for v in &ring[..6] {
            axis += v.position / 6.;
        }
        for j in [0, 2, 4] {
            let mut v = ring[j];
            v.position = axis + (v.position - axis) * (2. / 3f32.sqrt());
            m.vertices.push(v);
        }
        if i == 0 {
            continue;
        }
        for j in 0..3 {
            let a = row + j;
            let b = row + (j + 1) % 3;
            m.indices.extend([a - 3, b - 3, b, b, a, a - 3]);
        }
    }
    m
}

/// The longest original branches meet the leaves without any billboard of
/// the stem. Preserve the three-dimensional fork as the leaf count falls.
fn arms(wood: &Mesh, c: &Canopy, close: bool, cedar: bool) -> Mesh {
    let stem = facets::stem(wood);
    let mut v = stem.vertices.len();
    let mut mesh = if close {
        stem
    } else {
        distant_stem(&stem, c.height())
    };
    if !cedar {
        // Level two has three-sided sweeps followed by the compact twigs.
        while let Some(ring) = wood.vertices.get(v..v + 4) {
            if ring[0].uv[1] != ring[3].uv[1]
                || (ring[0].position - ring[3].position).length() > 0.0005
            {
                break;
            }
            let mut end = v + 4;
            while let Some(next) = wood.vertices.get(end..end + 4) {
                if (ring[0].uv[0] - next[0].uv[0]).abs() > 0.0001
                    || (next[0].position - next[3].position).length() > 0.0005
                {
                    break;
                }
                end += 4;
            }
            if end == v + 4 {
                break;
            }
            if !close && ring[0].position.y() > c.height() * 0.64 {
                v = end;
                continue;
            }
            let mut first = mesh.vertices.len() as u32;
            mesh.vertices.extend_from_slice(&ring[..3]);
            // Keep the bend in the exposed lower scaffolds. The second
            // ring is from the same sweep as the tip (including its
            // taper and roll). Only upper forks buried in foliage can
            // shrink to one cone at the last distance.
            if end >= v + 12 && (close || ring[0].position.y() < c.height() * 0.48) {
                mesh.vertices
                    .extend_from_slice(&wood.vertices[v + 4..v + 7]);
                for j in 0..3 {
                    let a = first + j;
                    let b = first + (j + 1) % 3;
                    mesh.indices.extend([a, b, b + 3, b + 3, a + 3, a]);
                }
                first += 3;
            }
            let last = &wood.vertices[end - 4..end - 1];
            let mut tip = last[0];
            tip.position = (last[0].position + last[1].position + last[2].position) / 3.;
            mesh.vertices.push(tip);
            mesh.indices
                .extend([first, first + 1, first + 3, first + 1, first + 2, first + 3]);
            if close {
                mesh.indices.extend([first + 2, first, first + 3]);
            }
            v = end;
        }
    }
    for v in &mut mesh.vertices {
        v.uv = WOOD;
    }
    mesh
}
pub fn build(c: &Canopy, wood: &Mesh, sprays: &Mesh) -> Result<[Mesh; 2], Error> {
    let hull = Hull::new(c)?;
    let mut list = buds(sprays)?;
    let far = if list[0].cedar { 96 } else { 44 };
    let mut create = |n, close| {
        let mut mesh = arms(wood, c, close, list[0].cedar);
        layer(&mut mesh, &hull, &mut list, n, close);
        crate::model::validate(&mesh)?;
        Ok(mesh)
    };
    Ok([create(210, true)?, create(far, false)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_boughs_remain_distinct_when_viewed_along_a_sheet() {
        for d in [Vec3::X, Vec3::Y, Vec3::Z] {
            for side in [d, Vec3::Z, -Vec3::X, Vec3::Y] {
                for tile in 8..16 {
                    let [a, b] = boughs(d, side, (tile as f32 - 11.5) * 0.052);
                    for (axis, lateral) in [a, b] {
                        assert!(axis.dot(lateral).abs() < 0.0001);
                        assert!((axis.cross(lateral).length() - 1.).abs() < 0.0001);
                    }
                    assert!(a.0.cross(a.1).dot(b.0.cross(b.1)).abs() < 0.68);
                }
            }
        }
    }
}
