use super::*;
use std::collections::HashMap;

struct Block {
    seed: u64,
    faces: Vec<(Vec3, f32)>,
    split: Option<(Vec3, f32)>,
    age: f32,
    rolled: bool,
    bedded: bool,
    joints: [(Vec3, f32); 3],
}

fn noise(seed: u64, p: Vec3) -> f32 {
    let [x, y, z] = p.to_array().map(|v| v.floor() as i32);
    let [u, v, w] = p.to_array().map(|a| smooth(a - a.floor()));
    let plane = |k| {
        let row = |j| lerp(unit(cell(seed, x, j, k)), unit(cell(seed, x + 1, j, k)), u);
        lerp(row(y), row(y + 1), v)
    };
    lerp(plane(z), plane(z + 1), w) * 2. - 1.
}

impl Block {
    fn new(seed: u64, index: usize, age: f32) -> Self {
        let seed = mix_id(seed ^ mix_id(index as u64 + 37));
        let rand = |i| unit(seed ^ i);
        let mut faces = Vec::new();
        // Six opposing joint faces. Opposite planes have related dip but
        // independent offsets. Secondary truncations break the box silhouette.
        // Low-weathering cliff sections retain bedding and a common system
        // of orthogonal joints. Detached blocks weather on every side.
        let bedded = index % 4 < 2;
        let dip = (rand(6) - 0.5) * if bedded { 0.19 } else { 0.78 };
        for (a, axis) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().enumerate() {
            for side in [-1., 1.] {
                let k = 32 + faces.len() as u64 * 4;
                let mut n = axis * side;
                n[(a + 1) % 3] = 0.58 * (rand(k) - 0.5);
                n[(a + 2) % 3] = 0.48 * (rand(k + 1) - 0.5);
                if bedded {
                    n = axis * side + (n - axis * side) * 0.59;
                }
                if a == 0 {
                    n[1] += side * dip;
                }
                if a == 1 {
                    n[0] -= side * dip;
                }
                faces.push((n.normalize_or_zero(), 0.40 + 0.14 * rand(k + 2)));
            }
        }
        // A few large spalls create long exposed facets. Preserve sharp lips
        // on a fresh fracture even when the old exterior is deeply weathered.
        let cut = Vec3::new(rand(71) * 1.85 - 1., rand(72) * 1.55 - 0.45, 0.72).normalize_or_zero();
        faces.push((cut, if bedded { 0.39 } else { 0.33 } + 0.14 * rand(73)));
        // A second joint intersects the upper weathered surface. Cut the
        // crown to one side of the strike, preserving the full buttress below.
        let skew = if rand(75) > 0.5 { 1. } else { -1. };
        let crown = Vec3::new(
            skew * (0.36 + rand(76) * 0.58),
            0.54 + 0.42 * rand(77),
            0.11 + 0.63 * rand(78),
        )
        .normalize_or_zero();
        // Keep the split origins inside this additional half-space.
        faces.push((crown, 0.344 + rand(79) * 0.116));
        for k in 0..9 + (rand(74) * 15.) as u64 {
            let r = |j| rand(90 + 4 * k + j) * 2. - 1.;
            let n = Vec3::new(r(0), r(1), r(2)).normalize_or_zero();
            if n != Vec3::ZERO {
                let bevel = if bedded { 0.43 } else { 0.37 };
                faces.push((n, bevel + 0.30 * rand(93 + 4 * k)));
            }
        }
        let rolled = RIVER_STONES.contains(&index);
        let split = (!rolled && !index.is_multiple_of(3)).then(|| {
            let n = if index % 3 == 1 {
                Vec3::new(1., dip + 0.09, 0.25 * rand(7) - 0.12)
            } else {
                Vec3::new(-dip, 1., 0.27 * rand(7) - 0.16)
            };
            (n.normalize_or_zero(), rand(8) * 0.22 - 0.11)
        });
        let joints = [
            (Vec3::new(1., dip - 0.14, 0.21), rand(9) * 0.68 - 0.34),
            (Vec3::new(-dip + 0.13, 1., -0.21), rand(10) * 0.6 - 0.3),
            (Vec3::new(0.3, 0.6, 1.), rand(11) * 0.55 - 0.23),
        ];
        Self {
            seed,
            faces,
            split,
            age,
            rolled,
            bedded,
            joints,
        }
    }

    // Give each side of the split a whole chart. Its outer ring follows
    // the intersection of the fracture plane with the intact half-spaces.
    // A generic radial cube would cut a staircase through this rim. Both
    // halves (and all resolutions) now sample the same tangential stations.
    fn direction(&self, d: Vec3, side: f32) -> Vec3 {
        let Some((n, h)) = self.split else { return d };
        let reference = if n.x().abs() > 0.6 { Vec3::Y } else { Vec3::Z };
        let u = (reference - n * n.dot(reference)).normalize_or_zero();
        let tangent = u * d.y() + n.cross(u) * d.z();
        let ring = d.y().abs().max(d.z().abs());
        let in_plane = if ring > 0. {
            let inverse_span = self
                .faces
                .iter()
                .map(|&(normal, offset)| normal.dot(tangent) / (offset - h * normal.dot(n)))
                .fold(0_f32, f32::max);
            let radius = if side * d.x() < -0.999 {
                // Include the contact patch even on the 4×4 indirect
                // shell. Compress just the interior of this chart. The
                // common rim and every neighbouring face stay in place.
                let inner = (0.19 * inverse_span / tangent.length()).min(0.5);
                ring - (1. - 2. * inner) * ring.min(1. - ring)
            } else {
                ring
            };
            tangent * (radius / inverse_span)
        } else {
            Vec3::ZERO
        };
        let depth = if side * d.x() < 0. {
            0.24 - 0.5 * h * side
        } else {
            0.26
        };
        in_plane + n * (d.x() * depth)
    }

    // Star-shaped fragments guarantee a closed sheet even on the fracture
    // plane. The reciprocal of the support distance is a maximum of planes.
    fn vertex(&self, d: Vec3, side: f32) -> Vec3 {
        if self.rolled {
            // Preferential wear on convex corners rounds the joints into a
            // continuous shell. Every LOD, shadow, ray and collision proxy
            // evaluates this same radial field, including on cube seams.
            let p = d.normalize_or_zero();
            let power = 2.14 + 0.94 * unit(self.seed ^ 34);
            let radius = 0.47
                / p.to_array()
                    .map(|v| v.abs().powf(power))
                    .iter()
                    .sum::<f32>()
                    .powf(power.recip());
            // The last few remnants of a planar fracture survive transport.
            // Round the transition by a few percent of the stone diameter.
            // The smooth cap keeps the contour continuous at every LOD.
            let mut trim = 0_f32;
            for &(normal, height) in &self.faces {
                let excess = p.dot(normal) * radius - height;
                let overlap = (0.046 - (trim - excess).abs()).max(0.);
                trim = trim.max(excess) + overlap * overlap / (4. * 0.046);
            }
            let radius = radius - 0.78 * trim;
            let broad = noise(self.seed ^ 75, p * 1.38);
            let chips = noise(self.seed ^ 40, p * 3.82);
            let fines = noise(self.seed ^ 183, p * 9.4);
            let (axis, h) = self.joints[0];
            let vein = (p.dot(axis) - h + 0.12 * chips).abs();
            let wear =
                0.15 * broad + 0.059 * chips + 0.023 * fines - 0.072 * smooth(1. - vein / 0.10);
            return p * (radius * (1. + wear)) + Vec3::new(0.067 * p.y(), 0., 0.035 * p.x());
        }
        let origin = self
            .split
            .map_or(Vec3::ZERO, |(n, h)| n * (h * 0.5 + side * 0.24));
        let mut scale: f32 = 0.;
        let mut clip = |n: Vec3, h: f32, softness: f32| {
            let projection = n.dot(d) / (h - n.dot(origin));
            let k = softness * d.length();
            let a = (k - (scale - projection).abs()).max(0.);
            scale = scale.max(projection) + a * a / (4. * k);
        };
        for &(n, h) in &self.faces {
            let radius = if self.bedded { 0.11 } else { 0.20 };
            clip(n, h, 0.012 + radius * self.age.powi(2));
        }
        if let Some((n, h)) = self.split {
            clip(n * (-side), -side * h, 0.015);
        }
        let r = d / scale;
        let p = origin + r;
        let broad = noise(self.seed ^ 12, p * 2.8);
        let chip = noise(self.seed ^ 16, p * 8.8);
        let grit = noise(self.seed ^ 21, p * 19.);
        let mut damage = 0.028 - 0.052 * broad + 0.029 * chip + 0.014 * grit;
        if self.bedded {
            damage *= 0.92;
        }
        // A spall removes a shallow plate on one side of a joint. Vary its
        // footprint with the parent face so the fracture never encircles it.
        let (axis, level) = self.joints[1];
        let plane = p.dot(axis) - level;
        let patch = smooth(0.31 + 1.2 * noise(self.seed ^ 73, p * 2.8) + 0.24 * chip);
        let lip = smooth((plane + 0.055 * broad + 0.016 * chip) / 0.038);
        let depth = smooth(1. - plane.abs() / 0.34);
        damage += patch * lip * depth * (0.188 - 0.062 * self.age);
        // A chipped furrow has an irregular depth and loses continuity along
        // the fault. The sub-centimetre continuation belongs to the material.
        for (k, &(n, h)) in self.joints.iter().enumerate() {
            let path = (p.dot(n) - h + 0.019 * broad + 0.008 * chip).abs();
            let close = smooth(1. - path / (0.069 + 0.016 * self.age));
            if close > 0. {
                let lost = smooth(0.58 + noise(self.seed ^ (180 + k as u64), p * 4.));
                damage += close * lost * (0.091 - 0.027 * self.age);
            }
        }
        if let Some((n, h)) = self.split {
            // The fracture opens only near the rim. Both halves share a flat
            // contact patch in the interior at every render and collision LOD.
            let gap = (p.dot(n) - h).abs();
            let along = p - n * p.dot(n);
            let reach = along.length();
            let opening = smooth((reach - 0.21) / 0.22);
            let joint = smooth(1. - gap / 0.075);
            // Spalling follows the exposed joint, but does not remove
            // matching material on both lips. Sample on the fracture
            // plane so the patches stay aligned at each mesh resolution.
            let wear = noise(self.seed ^ 141, along * 5.8);
            let edge = noise(self.seed ^ 147, along * 12. + n * side);
            let peel = smooth(0.27 + 1.24 * side * wear + 0.52 * edge);
            let width = 0.003 + 0.006 * self.age + 0.011 * edge.abs();
            let loss = width + 0.31 * damage.max(0.) + peel * (0.088 + 0.028 * broad);
            damage = lerp(damage, opening * loss, joint);
        }
        origin + r * (1. - damage.clamp(0., 0.22))
    }

    fn mesh(&self, n: i32) -> (RockMesh, Vec<Vec<u32>>) {
        let mut mesh = RockMesh {
            positions: vec![],
            triangles: vec![],
        };
        let mut faces = vec![];
        let row = (n + 1) as usize;
        let sides: &[f32] = if self.split.is_some() {
            &[-1., 1.]
        } else {
            &[0.]
        };
        for &side in sides {
            let mut shared = HashMap::new();
            for axis in 0..3 {
                for sign in [-1, 1] {
                    let mut face = Vec::with_capacity(row * row);
                    for j in 0..=n {
                        for i in 0..=n {
                            let mut pt = [0; 3];
                            pt[axis] = n * sign;
                            pt[(axis + 1) % 3] = 2 * i - n;
                            pt[(axis + 2) % 3] = 2 * j - n;
                            let v = *shared.entry(pt).or_insert_with(|| {
                                let q = Vec3::from(pt.map(|a| a as f32)) / n as f32;
                                let id = mesh.positions.len() as u32;
                                mesh.positions
                                    .push(self.vertex(self.direction(q, side), side));
                                id
                            });
                            face.push(v);
                            if i > 0 && j > 0 {
                                let k = face.len() - 1;
                                let (a, b, c) = (face[k - row - 1], face[k - row], face[k - 1]);
                                // Keep each cap triangle within one radial
                                // sector. Cutting across a corner would put
                                // all three points on one straight rim.
                                let mut tris = if (i <= n / 2) == (j <= n / 2) {
                                    [[a, b, v], [a, v, c]]
                                } else {
                                    [[a, b, c], [b, v, c]]
                                };
                                if sign < 0 {
                                    for face in &mut tris {
                                        face.swap(1, 2);
                                    }
                                }
                                mesh.triangles.extend(tris);
                            }
                        }
                    }
                    faces.push(face);
                }
            }
        }
        (mesh, faces)
    }
}

type Surface = (RockMesh, Vec<Vec<u32>>);

// Each quadrant uses the same diagonal at every resolution.
// Compare the corresponding triangle, including silhouette and cleft vertices.
fn deviation(fine: &Surface, low: &Surface, n: usize, m: usize) -> f32 {
    let mut max: f32 = 0.;
    for (a, b) in fine.1.iter().zip(&low.1) {
        for (k, &vertex) in a.iter().enumerate() {
            let u = (k % (n + 1)) * m;
            let v = (k / (n + 1)) * m;
            let i = (u / n).min(m - 1);
            let j = (v / n).min(m - 1);
            let [x, y] = [u - i * n, v - j * n].map(|w| w as f32 / n as f32);
            let at =
                |dx: usize, dy: usize| low.0.positions[b[(j + dy) * (m + 1) + i + dx] as usize];
            let point = if (i < m / 2) == (j < m / 2) {
                at(0, 0) * (1. - x.max(y))
                    + at(1, 1) * x.min(y)
                    + at(1, 0) * (x - y).max(0.)
                    + at(0, 1) * (y - x).max(0.)
            } else {
                at(0, 0) * (1. - x - y).max(0.)
                    + at(1, 1) * (x + y - 1.).max(0.)
                    + at(1, 0) * x.min(1. - y)
                    + at(0, 1) * y.min(1. - x)
            };
            max = max.max(point.distance_squared(fine.0.positions[vertex as usize]));
        }
    }
    max.sqrt()
}

pub fn prototype(seed: u64, index: usize, weathering: f32) -> io::Result<RockPrototype> {
    if index >= RIVER_STONES.end || !(0. ..=1.).contains(&weathering) {
        return Err(invalid("invalid rock prototype settings"));
    }
    let block = Block::new(seed, index, weathering);
    let fine = block.mesh(24);
    let medium = block.mesh(12);
    let low = block.mesh(6);
    let e = deviation(&fine, &medium, 24, 12);
    let error = [0., e, e.max(deviation(&fine, &low, 24, 6))];
    let prototype = RockPrototype {
        error,
        lods: [fine.0, medium.0, low.0],
        collision: block.mesh(8).0,
        indirect: block.mesh(4).0,
    };
    prototype.validate().map_err(invalid)?;
    Ok(prototype)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joints_are_supported_inside_and_open_at_the_rim() {
        for seed in [0, 42, 426781, u64::MAX] {
            for i in 0..PROTOTYPES {
                let block = Block::new(seed, i, (i % 4) as f32 / 3.);
                let Some((normal, h)) = block.split else {
                    continue;
                };
                for n in [4, 6, 8, 12, 24] {
                    let (mesh, _) = block.mesh(n);
                    // Every surface stays star-shaped. The cap must neither
                    // fold back at a shoulder nor wind inside out.
                    let size = mesh.positions.len() / 2;
                    for face in &mesh.triangles {
                        let side = if (face[0] as usize) < size { -1. } else { 1. };
                        let origin = normal * (0.5 * h + 0.24 * side);
                        let [a, b, c] = face.map(|k| mesh.positions[k as usize] - origin);
                        assert!(a.dot(b.cross(c)) > 0., "{seed} {i} {n} {face:?}");
                    }
                    for (half, sign) in mesh
                        .positions
                        .chunks_exact(mesh.positions.len() / 2)
                        .zip([-1., 1.])
                    {
                        let distance = |p: &Vec3| (normal.dot(*p) - h) * sign;
                        assert!(half.iter().all(|p| distance(p) >= -1e-6));
                        let contact = half.iter().filter(|p| distance(p).abs() < 1e-6).count();
                        assert!(contact >= 3, "{seed} {i} {n} {sign} {contact}");
                        assert!(
                            half.iter()
                                .any(|p| distance(p) > 0.002 && distance(p) < 0.12)
                        );
                    }
                }
            }
        }
    }
}
