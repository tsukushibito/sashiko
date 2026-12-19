use super::*;

struct Model {
    vertices: Vec<[f32; 8]>,
    indices: Vec<u32>,
}
fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes(b.try_into().unwrap())
}
impl Model {
    fn read(folder: &Path, name: &str) -> Result<Self> {
        let bytes = std::fs::read(folder.join(format!("{name}.mesh")))?;
        let header = bytes.get(..8).ok_or("missing mesh header")?;
        let n = word(&header[..4]) as usize;
        let count = word(&header[4..]) as usize;
        if n == 0
            || n > 500_000
            || count == 0
            || count > 3_000_000
            || !count.is_multiple_of(3)
            || bytes.len() != 8 + n * 32 + count * 4
        {
            return Err("invalid lab mesh length".into());
        }
        let (data, faces) = bytes[8..].split_at(n * 32);
        let vertices = data
            .as_chunks::<32>()
            .0
            .iter()
            .map(|v| std::array::from_fn(|i| f32::from_bits(word(&v[4 * i..4 * i + 4]))))
            .collect::<Vec<_>>();
        let indices = faces
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| word(b))
            .collect::<Vec<_>>();
        if !vertices.iter().flatten().all(|x| x.is_finite())
            || indices.iter().any(|&i| i as usize >= n)
        {
            return Err("invalid lab mesh data".into());
        }
        Ok(Self { vertices, indices })
    }
    fn place(&self, out: &mut Buffer, p: Vec3, size: [f32; 3], yaw: f32) -> Result<()> {
        let base = out.vertices.len() as u32;
        let (s, c) = yaw.sin_cos();
        let rotate = |x, y, z| Vec3::new(x * c - z * s, y, x * s + z * c);
        let [a, b, d] = size;
        for &[x, y, z, nx, ny, nz, u, v] in &self.vertices {
            out.add(
                p + rotate(x * a, y * b, z * d),
                rotate(nx / a, ny / b, nz / d).normalize_or_zero(),
                [u, v],
            )?;
        }
        out.indices.extend(self.indices.iter().map(|i| base + i));
        Ok(())
    }
}

pub(in crate::desktop) struct Models {
    rocks: [Model; 3],
    plants: [Model; 2],
    cedar: sashiko::vegetation::model::CookedTree,
}

struct Random(u32);
impl Random {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / 16_777_216.
    }
    fn signed(&mut self) -> f32 {
        self.next() * 2. - 1.
    }
}
fn proxy(g: &mut Rays, p: Vec3, x: f32, y: f32, z: f32, rgb: [f32; 3]) {
    let rim = [Vec3::X * x, Vec3::Z * z, -Vec3::X * x, -Vec3::Z * z];
    let h = p + Vec3::Y * y * 0.36;
    for i in 0..4 {
        let a = h + rim[i];
        let b = h + rim[(i + 1) % 4];
        g.push([p + Vec3::Y * y, b, a], rgb);
        g.push([p, a, b], rgb);
    }
}

impl Models {
    pub fn read(root: &Path) -> Result<Self> {
        let load = |key| Model::read(root, key);
        let cedar = sashiko::vegetation::model::CookedTree::decode(&std::fs::read(
            root.join("cedar.tree"),
        )?)?;
        if cedar.parts.len() != 2 {
            return Err("expected cedar bark and foliage".into());
        }
        Ok(Self {
            rocks: [load("rock-0")?, load("rock-1")?, load("rock-2")?],
            plants: [load("shrub-0")?, load("shrub-1")?],
            cedar,
        })
    }
}

// Keep compact placement records even after raster pages have been uploaded.
// Near and distant instances have separate pages. A brush on the bank rarely
// needs to rebuild the forest, and a new DDGI view needs no raster geometry.
#[derive(PartialEq, Clone, Copy)]
struct Instance {
    lod: usize,
    p: Vec3,
    size: [f32; 3],
    yaw: f32,
}
#[derive(PartialEq, Clone, Copy)]
struct Tuft {
    p: Vec3,
    height: f32,
    seed: u32,
}
#[derive(Default)]
pub(in crate::desktop) struct Cover {
    rocks: [Vec<Instance>; 2],
    plants: [Vec<Instance>; 2],
    trees: Vec<Instance>,
    grass: Vec<Tuft>,
}

fn region(x: f32, z: f32) -> usize {
    usize::from(x.abs() > 10. || z.abs() > 13.)
}
impl Cover {
    pub(super) fn scatter(surface: &TerrainSnapshot) -> Self {
        let mut cover = Self::default();
        for i in 1..=1320_u32 {
            // Stable per-instance streams prevent a change on one bank from
            // reseeding all later instances on the other side of the river.
            let mut r = Random(i.wrapping_mul(0x9e3779b9));
            let (x, z, scale) = if i <= 6 {
                [
                    (3.4, -1.7, 3.8),
                    (4.7, -3.7, 1.6),
                    (-6.7, 1.3, 1.7),
                    (-2.1, -4.1, 1.12),
                    (-1.8, 5.4, 0.83),
                    (2.9, 5.7, 2.3),
                ][i as usize - 1]
            } else if i < 402 {
                (
                    r.signed() * 53.,
                    r.signed() * 74.,
                    1.15 + r.next().powi(3) * 10.,
                )
            } else if i <= 880 {
                let z = r.signed() * 16.;
                let bank = if r.next() > 0.5 { -1. } else { 1. };
                (
                    bank * (1.54 + r.next() * 0.97) + 0.31 + 0.22 * (z * 0.75).sin(),
                    z,
                    0.093 + r.next().powi(3) * 0.72,
                )
            } else {
                (
                    r.signed() * 12.,
                    r.signed() * 22.,
                    0.055 + r.next().powi(4) * 0.73,
                )
            };
            let q = surface.query([x, z]).unwrap();
            if q.slope_rad > 0.73
                || (q.material[1] > 0.76 && q.material[2] < 0.035)
                || (z.abs() < 1. && x.abs() < 5. && scale > 0.24)
                || (i > 6 && x.abs() < 8. && scale > 1.2)
                || (q.river_depth < 0.001 && i > 880 && r.next() < 0.48)
            {
                continue;
            }
            let y = q.elevation - (0.043 + q.slope_rad * 0.27) * scale;
            let h = scale * (0.7 + r.next() * 0.98);
            let p = Vec3::new(x, y, z);
            let lod = if i <= 6 {
                0
            } else if z.abs() < 16. && x.abs() < 15. && scale > 0.29 {
                1
            } else {
                2
            };
            let size = [scale, h, scale * (0.7 + r.next())];
            cover.rocks[region(x, z)].push(Instance {
                lod,
                p,
                size,
                yaw: r.next() * TAU,
            });
        }
        for i in 1..=440_u32 {
            let mut r = Random(i.wrapping_mul(0x38ca5e35));
            let (x, z, size) = if i < 190 {
                (
                    r.signed() * 14.,
                    r.signed() * 22.,
                    0.34 + r.next().powi(2) * 1.39,
                )
            } else {
                (r.signed() * 36., r.signed() * 65., 1.2 + r.next() * 3.3)
            };
            let q = surface.query([x, z]).unwrap();
            if q.slope_rad > 0.77
                || q.river_depth > 0.
                || q.material[2] < 0.05
                || q.material[1] > 0.73
                // Keep the full crown clear of the ford, including the
                // east-bank landing at the end of the capsule traversal.
                || (z.abs() < 1.1 + size * 0.6 && x.abs() < 7. + size * 0.6)
                || ((x + 4.).abs() < 1.25 && z.abs() < 12.)
            {
                continue;
            }
            let p = Vec3::new(x, q.elevation - 0.14 * size, z);
            let lod = usize::from(x.abs() > 9. || z.abs() > 11.);
            let size = [size, size * (0.63 + r.next() * 0.55), size];
            cover.plants[region(x, z)].push(Instance {
                lod,
                p,
                size,
                yaw: r.next() * TAU,
            });
        }
        for i in 1..=228_u32 {
            let mut r = Random(i.wrapping_mul(0x732a153b));
            let (x, z) = if i <= 9 {
                [
                    (-8.9, -7.5),
                    (8.5, -9.5),
                    (7.8, 4.),
                    (-7.2, -16.),
                    (10.1, -7.6),
                    (9.6, -19.),
                    (-8.5, 4.3),
                    (5.2, -13.2),
                    (5.6, -16.4),
                ][i as usize - 1]
            } else if i < 57 {
                (r.signed() * 19., r.signed() * 32.)
            } else {
                (r.signed() * 41., r.signed() * 81.)
            };
            let q = surface.query([x, z]).unwrap();
            if q.river_depth > 0.
                || q.slope_rad > 0.91
                || (q.material[1] > 0.78 && q.material[2] < 0.05)
                || (x < 0. && x > -10. && z > 0. && z < 12.)
                || (i > 9 && x.abs() < 7. && z.abs() < 24.)
            {
                continue;
            }
            let scale = 0.31 + 0.42 * r.next();
            let p = Vec3::new(x, q.elevation - 0.35 * scale, z);
            let lod = if i < 5 {
                0
            } else if i <= 9 || x.abs() + z.abs() < 18. {
                1
            } else {
                2
            };
            cover.trees.push(Instance {
                p,
                lod,
                size: [scale; 3],
                yaw: r.next() * TAU,
            });
        }
        for i in 1..=29000_u32 {
            let mut r = Random(i.wrapping_mul(0x7f4a7c15));
            let x = r.signed() * 15.;
            let z = r.signed() * 24.;
            let q = surface.query([x, z]).unwrap();
            if q.river_depth > 0.
                || q.material[2] < 0.022
                || q.slope_rad > 0.9
                || q.material[1] > 0.78
            {
                continue;
            }
            let patch =
                0.6 + 0.22 * (x * 1.41 + z * 0.41).sin() + 0.19 * (z * 1.7 - x * 0.78).cos();
            if r.next() > patch * (q.material[2] * 4.2).min(1.) {
                continue;
            }
            let h = (0.093 + 0.26 * r.next()) * patch;
            cover.grass.push(Tuft {
                p: Vec3::new(x, q.elevation - 0.024, z),
                height: h,
                seed: r.0,
            });
        }
        cover
    }

    pub(in crate::desktop) fn rays(&self, surface: &TerrainSnapshot) -> Rays {
        let mut g = Rays::default();
        g.terrain(surface);
        let first = g.len();
        for &Instance {
            p,
            size: [scale, h, _],
            ..
        } in self.rocks.iter().flatten()
        {
            if scale > 0.4 && p.x().abs() < 44. && p.z().abs() < 44. {
                proxy(
                    &mut g,
                    p,
                    scale * 0.4,
                    h * 0.32,
                    scale * 0.31,
                    [0.21, 0.18, 0.15],
                );
            }
        }
        g.group(ROCK, first);
        let first = g.len();
        for &Instance {
            p,
            size: [size, _, _],
            ..
        } in self.plants.iter().flatten()
        {
            if p.x().abs() < 39. && p.z().abs() < 39. {
                // Alpha-tested cards cannot serve as opaque ray occluders.
                proxy(
                    &mut g,
                    p,
                    size * 0.23,
                    size * 0.68,
                    size * 0.22,
                    [0.056, 0.11, 0.034],
                );
            }
        }
        for &Instance {
            p,
            size: [scale, _, _],
            ..
        } in &self.trees
        {
            if p.x().abs() < 42. && p.z().abs() < 42. {
                proxy(
                    &mut g,
                    p,
                    scale * 0.38,
                    scale * 13.,
                    scale * 0.34,
                    [0.083, 0.054, 0.032],
                );
                proxy(
                    &mut g,
                    p + Vec3::Y * scale * 4.,
                    scale * 1.97,
                    scale * 13.,
                    scale * 1.98,
                    [0.034, 0.082, 0.023],
                );
            }
        }
        g.group(SHRUB, first);
        g
    }
    fn patch(models: &[Model], items: &[Instance]) -> Result<MeshData> {
        let mut page = Buffer::default();
        page.vertices
            .reserve_exact(items.iter().map(|a| models[a.lod].vertices.len()).sum());
        page.indices
            .reserve_exact(items.iter().map(|a| models[a.lod].indices.len()).sum());
        for &Instance { lod, p, size, yaw } in items {
            models[lod].place(&mut page, p, size, yaw)?;
        }
        page.finish()
    }
    pub(super) fn raster(
        &self,
        models: &Models,
        old: Option<&Self>,
        out: &mut Vec<Page>,
    ) -> Result<()> {
        for (j, slot) in [TILES.len() + 1, OBJECTS - 4].into_iter().enumerate() {
            if old.is_none_or(|c| c.rocks[j] != self.rocks[j]) {
                out.push(Page {
                    slot,
                    kind: ROCK,
                    mesh: Self::patch(&models.rocks, &self.rocks[j])?,
                });
            }
            if old.is_none_or(|c| c.plants[j] != self.plants[j]) {
                out.push(Page {
                    slot: slot + 1,
                    kind: SHRUB,
                    mesh: Self::patch(&models.plants, &self.plants[j])?,
                });
            }
        }
        if old.is_none_or(|c| c.trees != self.trees) {
            let mut bark = Buffer::default();
            let mut twigs = Buffer::default();
            for &Instance {
                p,
                lod,
                size: [scale, _, _],
                yaw,
            } in &self.trees
            {
                let (s, c) = yaw.sin_cos();
                let rot = |v: Vec3| Vec3::new(c * v.x() - s * v.z(), v.y(), s * v.x() + c * v.z());
                for (part, out) in models.cedar.parts.iter().zip([&mut bark, &mut twigs]) {
                    let mesh = &part.levels[lod];
                    let base = out.vertices.len() as u32;
                    for v in &mesh.vertices {
                        out.add(p + rot(v.position) * scale, rot(v.normal), v.uv)?;
                    }
                    out.indices.extend(mesh.indices.iter().map(|j| base + j));
                }
            }
            out.push(Page {
                slot: OBJECTS - 2,
                kind: BARK,
                mesh: bark.finish()?,
            });
            out.push(Page {
                slot: OBJECTS - 1,
                kind: TWIGS,
                mesh: twigs.finish()?,
            });
        }
        if old.is_none_or(|c| c.grass != self.grass) {
            let mut grass = Buffer::default();
            grass.vertices.reserve_exact(self.grass.len() * 21);
            grass.indices.reserve_exact(self.grass.len() * 21);
            for &Tuft { p, height: h, seed } in &self.grass {
                let mut r = Random(seed);
                for _ in 0..7 {
                    let root = p + Vec3::new(r.signed() * 0.078, 0., r.signed() * 0.078);
                    let (s, c) = (r.next() * TAU).sin_cos();
                    let upper = root
                        + Vec3::new(s * (0.13 + r.next() * 0.52), 0.5 + r.next(), c * 0.65) * h;
                    let side = Vec3::new(-c, 0., s) * (0.0018 + h * 0.038);
                    // Point each face towards the sky with a slight bend to
                    // avoid flashing when the sun crosses the upright blade.
                    let normal = Vec3::new(s * 0.44, 1., c * 0.44).normalize_or_zero();
                    grass.triangle([root + side, root - side, upper], normal)?;
                }
            }
            out.push(Page {
                slot: TILES.len() + 3,
                kind: GRASS,
                mesh: grass.finish()?,
            });
        }
        Ok(())
    }
}
