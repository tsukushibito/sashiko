//! Regroup the smaller folded shoots into local lobes. Every lobe has
//! a front, a back and its own depth and follows the original nodes in
//! object space. No camera-facing rotation or whole-crown projection.
use super::facets;
use crate::{Error, Mesh, Vec3, Vertex, grass::blade::tangent_frame, model::Canopy};
mod hull;
mod tips;
pub use hull::Hull;

/// Append a single broadleaf or its replacement shoot. Keep the vertices
/// in petiole/right/left order for later reductions. Select the front of
/// the triangle from the outward normals used for canopy shading.
pub fn push_leaf(mesh: &mut Mesh, vertices: [Vertex; 3]) {
    let first = mesh.vertices.len() as u32;
    let [a, b, c] = vertices;
    let face = (b.position - a.position).cross(c.position - a.position);
    let front = face.dot(a.normal + b.normal + c.normal) >= 0.;
    mesh.vertices.extend(vertices);
    if front {
        mesh.indices.extend([first, first + 1, first + 2]);
    } else {
        mesh.indices.extend([first, first + 2, first + 1]);
    }
}

// Reserved wood sample inside the lower half of the branch atlas.
const WOOD: [f32; 2] = [128. / 1024., 0.5 + 248. / 1024.];
#[derive(Clone, Copy)]
struct Bud {
    center: Vec3,
    tip: Vec3,
    right: Vec3,
    normal: Vec3,
    tile: usize,
}
fn unit(v: Vec3, fallback: Vec3) -> Vec3 {
    let a = v.normalize_or_zero();
    if a.dot(a) > 0.99 { a } else { fallback }
}
// Each group of four reduced broad leaves contributes one bud with its
// own position and frame. Shrubs supply two groups per shoot, oaks three.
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
                center: center * 0.25,
                normal: unit(normal, v[2].normal),
                tip: a * span,
                right: b * span,
                tile,
            })
        })
        .collect()
}

fn cedar_buds(sprays: &Mesh) -> Result<Vec<Bud>, Error> {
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
fn finish(mesh: &mut Mesh, first: u32, folded: bool) {
    let v = &mut mesh.vertices[first as usize..];
    let (a, b, c, d) = (v[0].position, v[1].position, v[2].position, v[3].position);
    let du = (b - a) + (c - d);
    let dv = (a - d) + (b - c);
    for corner in v {
        let n = corner.normal;
        let sign = if n.cross(du).dot(dv) > 0. { 1. } else { -1. };
        corner.tangent = tangent_frame(n, du, sign);
    }
    if !folded {
        mesh.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
        return;
    }
    for i in 0..4 {
        mesh.indices
            .extend([first + i, first + (i + 1) % 4, first + 4]);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Habit {
    Oak,
    Shrub,
    Cedar,
}

#[derive(Clone, Copy, PartialEq)]
enum Layer {
    Tips,
    Crown,
    Skyline,
}

fn layer(
    mesh: &mut Mesh,
    hull: &Hull<'_>,
    items: &mut [Bud],
    count: usize,
    habit: Habit,
    lod: Layer,
) {
    let c = hull.atlas;
    if count > 1 && items.len() > 1 {
        let (n, budget) = divide(items, count);
        let (a, b) = items.split_at_mut(n);
        layer(mesh, hull, a, budget, habit, lod);
        layer(mesh, hull, b, count - budget, habit, lod);
        return;
    }
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for b in &*items {
        for (k, v) in b.center.to_array().into_iter().enumerate() {
            low[k] = low[k].min(v);
            high[k] = high[k].max(v);
        }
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
    let cedar = habit == Habit::Cedar;
    // Reserve columns 2–3 for individual broadleaf tips. Cedar uses
    // the entire row for its downturned sprays.
    let columns = if cedar { 4 } else { super::TIP_COLUMN };
    let tile = |i| 8 + habitat + (closest.tile + i) % columns;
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
    let source = (Vec3::from(high) - Vec3::from(low)).length();
    let shrub = habit == Habit::Shrub;
    let factor = match habit {
        Habit::Cedar => match lod {
            Layer::Tips => 0.366,
            Layer::Crown => 0.471,
            Layer::Skyline => 0.540,
        },
        Habit::Shrub => 0.254,
        Habit::Oak => 0.201 * 0.98,
    };
    let sparse = items.len() > 17;
    // A few broad fans must not turn the single leader into a blunt dome.
    let tip = if cedar && lod != Layer::Tips {
        1. - 0.135 * ((center.y() / c.height() - 0.846) * 8.9).clamp(0., 1.)
    } else {
        1.
    };
    let radius = (area.sqrt() * if shrub && sparse { 0.87 } else { 1. })
        .min((source + closest.right.length() + closest.tip.length()) * 1.5)
        * factor
        * tip;
    let bend = (closest.tile as f32 - 11.5) * 0.052;

    let point = |mesh: &mut Mesh, branch: usize, v: Vec3, u: f32, t: f32| {
        let tile = tile(branch);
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
        // Preserve the angle of leaves near the centre of each fork.
        // Purely radial normals would light the lobes as separate balls.
        let gradient = if cedar {
            normal * 0.53 + v * 0.82 + envelope * 0.70 + bent * 0.29
        } else {
            normal * 0.92 + closest.normal * 0.64 + v * 0.83 + envelope * 0.48 + bent * 0.39
        };
        let n = unit(gradient, normal);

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
            let first = mesh.vertices.len() as u32;
            let tip = along * (t + bend) + side * (s + shift) + up * (u + 0.07 + shift);
            let foot = along * a + side * (0.16 * s - bend) + up * (0.18 - 0.11 * a);
            let w = unit((tip - foot).cross(up + side * (s + bend) + along * u), side);
            let lift = unit(w.cross(tip - foot), up);
            let bow = up * (0.43 + 0.85 * shift) + lift * 0.13;
            let rear_side = w * (1.04 + shift) + lift * (s * 0.49);
            let front_side = w * (0.80 - bend) - lift * (u * 0.51);
            point(mesh, j, foot - rear_side - bow, 0.007, 0.993);
            point(mesh, j, foot + rear_side - bow * 0.61, 0.993, 0.993);
            point(mesh, j, tip + front_side - lift * 0.21, 0.993, 0.009);
            point(mesh, j, tip - front_side - lift * 0.33, 0.007, 0.009);
            point(mesh, j, (tip + foot) * 0.5 - bow + lift * 0.47, 0.5, 0.52);
            finish(mesh, first, true);
        }
        return;
    }
    // Split along real bud directions. Two separate branches have an
    // asymmetric, creased centre and curl away from the adjoining shoot.
    // The texture carries leaves around each edge without exposing a seam.
    let a0 = unit(axis + normal * 0.42, axis);
    let b0 = unit(right + binormal * 0.54 + axis * bend, right);
    for (j, (dir, side)) in boughs(a0, b0, bend).into_iter().enumerate() {
        let first = mesh.vertices.len() as u32;
        let ridge = unit(side.cross(dir), binormal);
        let offset = if j == 0 {
            -b0 * (0.17 + shift)
        } else {
            a0 * (0.28 - bend)
        };
        let root = -dir * 1.57 + side * (0.13 + shift) - ridge * 0.13 + offset;
        let top = dir * 1.61 - side * 0.09 + ridge * 0.19 + offset;
        point(mesh, j, root - side * 1.14 - ridge * 0.49, 0.006, 0.994);
        point(mesh, j, root + side * 1.40 + ridge * 0.19, 0.994, 0.994);
        point(
            mesh,
            j,
            top + side * 1.36 - ridge * (0.26 + bend),
            0.994,
            0.006,
        );
        point(mesh, j, top - side * 1.52 - ridge * 0.25, 0.006, 0.006);
        finish(mesh, first, false);
    }
}

// The main stem of the reduced wood starts with six sides and a
// duplicated UV seam. Attachments follow the original swept axis in
// the open lower bole. Only the upper stem can skip rings.
fn distant_stem(stem: &Mesh, height: f32, broad: bool) -> Mesh {
    let (rings, tail) = stem.vertices.as_chunks::<7>();
    if !tail.is_empty() || rings.len() < 2 {
        return stem.clone();
    }
    let mut m = Mesh::default();
    for (i, ring) in rings.iter().enumerate() {
        let stride = if ring[0].position.y() > height * 0.67 {
            3
        } else {
            1
        };
        let stride = stride * if broad { 2 } else { 1 };
        if !i.is_multiple_of(stride) && i + 1 != rings.len() {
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

// Each sweep is a connected strip with three sides and a duplicated
// fourth vertex for the bark seam. A new limb starts on a fresh ring.
// Follow the index topology, not the randomly phased bark coordinates.
fn sweep_segments(indices: &[u32], first: usize) -> usize {
    indices
        .as_chunks::<18>()
        .0
        .iter()
        .enumerate()
        .take_while(|&(i, segment)| {
            let a = (first + 4 * i) as u32;
            segment[..6] == [a, a + 1, a + 5, a + 5, a + 4, a]
        })
        .count()
}

fn center(ring: &[Vertex; 4]) -> Vec3 {
    (ring[0].position + ring[1].position + ring[2].position) / 3.
}

// For LOD 4 spend the single extra joint at the most pronounced
// bend. Its location remains the same from every viewing direction.
fn elbow(rings: &[[Vertex; 4]]) -> usize {
    let base = center(&rings[0]);
    let axis = unit(center(rings.last().unwrap()) - base, Vec3::Y);
    let distance = |i| {
        let d = center(&rings[i]) - base;
        let h = d.cross(axis);
        h.dot(h)
    };
    (1..rings.len() - 1)
        .max_by(|&a, &b| distance(a).total_cmp(&distance(b)))
        .unwrap()
}

fn distant_branch(mesh: &mut Mesh, rings: &[[Vertex; 4]], height: f32) {
    let mut first = mesh.vertices.len() as u32;
    mesh.vertices.extend_from_slice(&rings[0][..3]);
    if rings[0][0].position.y() < height * 0.48 && rings.len() > 2 {
        mesh.vertices.extend_from_slice(&rings[elbow(rings)][..3]);
        for j in 0..3 {
            let a = first + j;
            let b = first + (j + 1) % 3;
            mesh.indices.extend([a, b, b + 3, b + 3, a + 3, a]);
        }
        first += 3;
    }
    let end = rings.last().unwrap();
    let mut tip = end[0];
    tip.position = center(end);
    mesh.vertices.push(tip);
    for j in 0..3 {
        mesh.indices
            .extend([first + j, first + (j + 1) % 3, first + 3]);
    }
}

/// Keep the original bark chart through LOD 3. The two distant meshes
/// pack the remaining wood into the foliage draw.
fn arms(wood: &Mesh, c: &Canopy, habit: Habit) -> (Mesh, Mesh, Mesh) {
    let mut middle = facets::stem(wood);
    let broad = habit != Habit::Cedar;
    let mut skyline = distant_stem(&middle, c.height(), broad);
    for v in &mut skyline.vertices {
        v.uv = WOOD;
    }
    let mut far = skyline.clone();
    // The compact terminal twigs are already represented by the
    // atlas. Stop at the first one, after the last closed sweep.
    let mut vertex = middle.vertices.len();
    let mut index = middle.indices.len();
    loop {
        let n = sweep_segments(&wood.indices[index..], vertex);
        let rings = wood.vertices[vertex..].as_chunks::<4>().0;
        if n == 0 || n >= rings.len() {
            break;
        }
        let primary = broad && n > 2;
        if primary && rings[0][0].position.y() <= c.height() * 0.64 {
            distant_branch(&mut far, &rings[..=n], c.height());
        }
        vertex += 4 * (n + 1);
        index += 18 * n;
    }
    middle
        .vertices
        .extend_from_slice(&wood.vertices[middle.vertices.len()..vertex]);
    middle
        .indices
        .extend_from_slice(&wood.indices[middle.indices.len()..index]);
    for v in &mut far.vertices[skyline.vertices.len()..] {
        v.uv = WOOD;
    }
    (middle, far, skyline)
}

#[derive(Debug, PartialEq)]
pub struct Volumes {
    pub errors: [f32; 5],
    /// LOD 3 uses the same bark material as the individual leaves' branches.
    pub wood: Mesh,
    pub leaves: Mesh,
    /// LOD 4 includes the coarse bole and the outer sprays in one mesh.
    pub distant: Mesh,
    /// LOD 5 preserves the silhouette at small projected sizes.
    pub skyline: Mesh,
}

impl Volumes {
    pub fn triangles(&self) -> [usize; 3] {
        [
            (self.wood.indices.len() + self.leaves.indices.len()) / 3,
            self.distant.indices.len() / 3,
            self.skyline.indices.len() / 3,
        ]
    }
}

/// The placement count comes from the same shoot library that expands
/// LODs 0 and 1. A bent tree's bounding box cannot identify its species.
pub fn build(c: &Canopy, wood: &Mesh, sprays: &Mesh, shoots: usize) -> Result<Volumes, Error> {
    let hull = Hull::new(c)?;
    let (habit, mut list) = if sprays.vertices.first().is_some_and(|v| v.uv[1] < 0.5) {
        let blades = sprays.vertices.len() / 3;
        let habit = match blades.checked_div(shoots) {
            Some(super::OAK_BLADES) => Habit::Oak,
            Some(super::SHRUB_BLADES) => Habit::Shrub,
            _ => return Err(Error::Invalid("woodland shoot layout")),
        };
        if !blades.is_multiple_of(shoots) {
            return Err(Error::Invalid("woodland shoot length"));
        }
        (habit, rosettes(sprays)?)
    } else {
        (Habit::Cedar, cedar_buds(sprays)?)
    };
    let cedar = habit == Habit::Cedar;
    let (wood, mut distant, mut skyline) = arms(wood, c, habit);
    let leaves = if cedar {
        let mut mesh = Mesh::default();
        layer(&mut mesh, &hull, &mut list, 210, habit, Layer::Tips);
        mesh
    } else {
        tips::build(sprays, c.height(), habit == Habit::Oak)
    };
    let far = if cedar { 96 } else { 84 };
    let groups = if cedar { 44 } else { 48 };
    layer(&mut distant, &hull, &mut list, far, habit, Layer::Crown);
    layer(
        &mut skyline,
        &hull,
        &mut list,
        groups,
        habit,
        Layer::Skyline,
    );
    for mesh in [&wood, &leaves, &distant, &skyline] {
        crate::model::validate(mesh)?;
    }
    Ok(Volumes {
        errors: facets::errors(c, sprays, habit),
        wood,
        leaves,
        distant,
        skyline,
    })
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
