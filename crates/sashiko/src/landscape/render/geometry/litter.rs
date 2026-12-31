//! Persistent trail furniture, small enough to walk over. Sample the same
//! triangles as the boots, including cut banks and wheel grooves. All pieces
//! share one opaque atlas and a fixed mesh, even as the camera turns around.
use super::*;
use crate::terrain::GroundTrack;
use sediment::{hash, unit};

const PATCHES: usize = 2700;
const ROOTS: usize = 384;

fn plane([x, z]: [f32; 2]) -> Vec3 {
    Vec3::new(x, 0., z)
}

fn axis(turn: f32) -> Vec3 {
    let (s, c) = turn.sin_cos();
    Vec3::new(c, 0., s)
}

fn across(v: Vec3) -> Vec3 {
    Vec3::new(-v.z(), 0., v.x())
}

fn uv(tile: u32, u: f32, v: f32) -> [f32; 2] {
    [
        (tile % 8) as f32 + 0.5 + u * 0.36,
        (tile / 8) as f32 + 0.5 + v * 0.36,
    ]
    .map(|v| v * 0.125)
}

// Carry the residual spacing through the knots. Closer control points at
// a hairpin should not produce a conspicuous heap of gravel.
pub(in crate::landscape::render) fn sites(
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

struct Scatter<'a> {
    land: &'a Ground,
    mesh: Buffer,
}

impl Scatter<'_> {
    fn level(&self, p: Vec3) -> Option<f32> {
        self.land.detail.height([p.x(), p.z()])
    }

    fn dry(&self, at: Vec3) -> Option<f32> {
        let hit = self.land.detail.hit([at.x(), at.z()])?;
        if self
            .land
            .pools
            .river()
            .visible_height(hit, 0.)
            .is_some_and(|y| y > hit.ground.elevation)
        {
            return None;
        }
        Some(hit.ground.compaction)
    }

    fn add(&mut self, p: Vec3, lift: f32, n: Vec3, uv: [f32; 2]) -> Result<()> {
        let y = self.level(p).unwrap_or(p.y());
        self.mesh
            .add(Vec3::new(p.x(), y + lift, p.z()), n.normalize_or_zero(), uv)
    }

    // Keep a sharp crease in a decaying leaf. The ends curl in opposite
    // directions and the middle of the midrib lies against the soil.
    fn leaf(&mut self, center: Vec3, up: Vec3, seed: u32) -> Result<()> {
        let dir = axis(unit(seed ^ 41) * TAU);
        let side = across(dir);
        let tile = 16 + (seed & 15);
        let length = 0.037 + 0.067 * unit(seed ^ 24);
        let width = length * (0.30 + 0.33 * unit(seed ^ 75));
        let lean = (unit(seed ^ 14) - 0.5) * 0.54;
        let k = self.mesh.vertices.len() as u32;
        self.add(center - dir * length, 0.002, up, uv(tile, 0., -1.))?;
        for (v, rise, size) in [(-0.34, 0.002, 1.), (0.38, 0.08 * length, 0.77)] {
            for u in [-1_f32, 0., 1.] {
                let curl = length * (0.18 * u.abs() + lean * u * 0.52);
                let p = center + dir * (v * length) + side * ((u * size + v * lean) * width);
                self.add(
                    p,
                    rise + curl,
                    up - side * (u * 0.53 + lean),
                    uv(tile, u, v),
                )?;
            }
        }
        self.add(
            center + dir * length + side * (width * lean),
            length * 0.22,
            up - dir * 0.16,
            uv(tile, 0., 1.),
        )?;
        self.mesh.indices.extend(
            [
                0, 2, 1, 0, 3, 2, 1, 2, 4, 2, 5, 4, 2, 3, 5, 3, 6, 5, 4, 5, 7, 5, 6, 7,
            ]
            .map(|i| k + i),
        );
        Ok(())
    }

    // The skirt intersects the ground all the way round, including
    // across a diagonal in the contact mesh.
    fn lump(&mut self, center: Vec3, up: Vec3, seed: u32, moss: bool) -> Result<()> {
        let r = unit(seed ^ 26);
        let radius = if moss {
            0.048 + 0.134 * r
        } else {
            0.014 + 0.061 * r * r
        };
        let tile = (seed & 15) + if moss { 32 } else { 0 };
        let height = radius
            * if moss {
                0.32
            } else {
                0.35 + 0.44 * unit(seed ^ 29)
            };
        let angle = unit(seed ^ 49) * TAU;
        let long = axis(angle);
        let short = across(long);
        let k = self.mesh.vertices.len() as u32;
        let ring = if moss { 8 } else { 5 };
        self.add(
            center + long * (0.18 * radius),
            height,
            up,
            uv(tile, 0., 0.),
        )?;
        for i in 0..ring {
            let (v, u) = (TAU * (i as f32 + 0.22 * unit(seed ^ (19 + i))) / ring as f32).sin_cos();
            let radial = long * u + short * (v * 0.73);
            let offset = radius * (0.76 + 0.45 * unit(seed ^ (84 + i)));
            self.add(
                center + radial * offset,
                -0.002,
                up + radial * 1.21,
                uv(tile, v, u),
            )?;
            self.mesh
                .indices
                .extend([k, k + 1 + (i + 1) % ring, k + 1 + i]);
        }
        Ok(())
    }

    fn pieces(&mut self, center: Vec3, seed: u32, organic: f32, count: u32) -> Result<()> {
        for i in 0..count {
            let s = hash(seed.wrapping_add(i));
            let at = center + axis(TAU * unit(s ^ 36)) * (0.69 * unit(s ^ 16));
            let Some(compaction) = self.dry(at) else {
                continue;
            };
            if unit(s ^ 53) < compaction * 0.95 {
                continue;
            }
            let Some(y) = self.level(at) else { continue };
            let at = at + Vec3::Y * y;
            let (Some(x), Some(z)) = (
                self.level(at + Vec3::X * 0.06),
                self.level(at + Vec3::Z * 0.06),
            ) else {
                continue;
            };
            let up = Vec3::new(y - x, 0.06, y - z).normalize_or_zero();
            if up.y() < 0.59 {
                continue;
            }
            let kind = unit(s ^ 71);
            if kind < organic * 0.75 && up.y() > 0.73 {
                self.leaf(at, up, s)?;
            } else {
                self.lump(at, up, s, kind < organic && compaction < 0.12)?;
            }
        }
        Ok(())
    }

    // Taper a living root back into the bank, or leave a broken fork
    // lying on it. The child starts on the parent, not on a parallel line.
    fn wood(
        &mut self,
        start: Vec3,
        angle: f32,
        length: f32,
        radius: f32,
        seed: u32,
        root: bool,
    ) -> Result<()> {
        let dir = axis(angle);
        let side = across(dir);
        let tile = 48 + (seed & 15);
        let mut fork = start;
        let segments = if root { 7 } else { 4 };
        let mut previous = None;
        let bend = length * (unit(seed ^ 98) - 0.5) * 0.31;
        for i in 0..=segments {
            let t = i as f32 / segments as f32;
            let offset =
                bend * (t * 4.9).sin() + length * 0.046 * t * (unit(seed ^ (17 + i)) - 0.5);
            let p = start + dir * (length * t) + side * offset;
            if self.dry(p).is_none_or(|c| c > 0.56) {
                break;
            }
            let Some(y) = self.level(p) else { break };
            if i == 2 {
                fork = p
            }
            let r = radius * (1. - 0.83 * t) * (0.84 + 0.32 * unit(seed ^ (36 + i)));
            let k = self.mesh.vertices.len() as u32;
            for u in [-1_f32, 0., 1.] {
                let lift = if u == 0. { r * 1.37 } else { -0.003 };
                self.add(
                    p + Vec3::Y * y + side * (r * u),
                    lift,
                    Vec3::Y + side * (1.85 * u),
                    uv(tile, u, t * 2. - 1.),
                )?;
            }
            if let Some(a) = previous {
                self.mesh.indices.extend([
                    a,
                    a + 1,
                    k,
                    a + 1,
                    k + 1,
                    k,
                    a + 1,
                    a + 2,
                    k + 1,
                    a + 2,
                    k + 2,
                    k + 1,
                ]);
            }
            previous = Some(k);
        }
        if fork != start && (root || radius > 0.009) {
            self.wood(
                fork,
                angle + if seed & 1 == 0 { 0.52 } else { -0.69 },
                length * 0.48,
                (radius * 0.39).min(0.009),
                seed ^ 235,
                false,
            )?;
        }
        Ok(())
    }

    fn patch(&mut self, lane: &GroundTrack, center: Vec3, dir: Vec3, seed: u32) -> Result<()> {
        let side = across(dir) * if seed & 1 == 0 { 1. } else { -1. };
        let edge = unit(seed ^ 72);
        let distance = if edge < 0.22 {
            lane.radius * unit(seed ^ 84) * 0.72
        } else if edge < 0.87 {
            lane.radius * (0.64 + 0.51 * unit(seed ^ 84)) + unit(seed ^ 23) * 0.69
        } else {
            lane.radius + 1. + unit(seed ^ 12) * 6.
        };
        let center = center + side * distance;
        let mix = textures::noise(center.x() * 0.38, center.z() * 0.49);
        let verge = ((distance / lane.radius - 0.17) * 1.24).clamp(0., 1.);
        let organic = (0.53 + 0.78 * mix).clamp(0.04, 0.98) * (0.15 + 0.85 * verge);
        let density = (0.33 + 0.54 * verge + 0.42 * mix.abs()) * unit(seed ^ 49);
        self.pieces(center, seed ^ 2361, organic, 5 + (23. * density) as u32)?;
        if verge > 0.32 && unit(seed ^ 341) < 0.30 {
            self.wood(
                center,
                TAU * unit(seed ^ 17),
                0.23 + 0.55 * unit(seed ^ 42),
                0.007 + 0.014 * unit(seed ^ 96),
                seed ^ 535,
                false,
            )?;
        }
        Ok(())
    }

    fn roots(&mut self) -> Result<()> {
        let mut trees = Vec::new();
        for tree in &self.land.scene.plants {
            if tree.trunk <= 0. || !self.land.scene.woodland.contains_key(&tree.asset) {
                continue;
            }
            let trunk = plane(tree.xz);
            let nearest = self
                .land
                .scene
                .tracks
                .values()
                .map(|t| t.distance_squared(tree.xz))
                .fold(f32::INFINITY, f32::min);
            if nearest < 100. {
                trees.push((nearest, trunk, (tree.trunk * tree.scale).clamp(0.07, 0.44)));
            }
        }
        trees.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (_, base, radius) in trees.into_iter().take(ROOTS) {
            let seed = hash(hash(base.x().to_bits()) ^ base.z().to_bits());
            let phase = TAU * unit(seed ^ 375);
            for i in 0..5 {
                let s = hash(seed ^ i);
                let angle = phase + TAU * (i as f32 + 0.47 * unit(s ^ 21)) / 5.;
                let length = (4. + 5.7 * unit(s ^ 65)) * radius;
                self.wood(base, angle, length, 0.47 * radius, s, true)?;
            }
            self.pieces(base + axis(phase) * (radius * 2.1), seed, 0.97, 14)?;
        }
        Ok(())
    }
}

pub(in crate::landscape::render) fn trail_debris(ground: &Ground) -> Result<Option<MeshData>> {
    let lanes = &ground.scene.tracks;
    let length: f32 = lanes
        .values()
        .flat_map(|t| t.path.windows(2))
        .map(|p| (plane(p[1]) - plane(p[0])).length())
        .sum();
    let spacing = (length / PATCHES as f32).max(0.49);
    let mut scatter = Scatter {
        land: ground,
        mesh: Buffer::default(),
    };
    for (id, lane) in lanes {
        let mut seed = id.bytes().fold(0x8532, |s, b| hash(s ^ u32::from(b)));
        sites(&lane.path, spacing, |center, dir| {
            seed = hash(seed.wrapping_add(1));
            scatter.patch(lane, center, dir, seed)
        })?;
    }
    scatter.roots()?;
    if scatter.mesh.indices.is_empty() {
        return Ok(None);
    }
    scatter.mesh.caster().map(Some)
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
