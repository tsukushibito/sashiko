//! Rounded cobbles below the free surface and in exposed shingle bars.
//! Sample only contact faces, once, and submit one indexed opaque mesh.
//! These small details do not add rigid bodies or shadow-map instances.
use super::*;
use crate::terrain::StreamReach;

const STEP: f32 = 0.17;
const LIMIT: usize = 32_768;
const GRIT_LIMIT: usize = 16_384;

pub(in crate::landscape::render) fn hash(mut x: u32) -> u32 {
    x = (x ^ (x >> 16)).wrapping_mul(0x7feb_352d);
    x = (x ^ (x >> 15)).wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}
pub(in crate::landscape::render) fn unit(x: u32) -> f32 {
    (hash(x) >> 8) as f32 * (1. / 16777216.)
}

// The water sheet contains only triangles touched by water. For the dry
// shingle, extend the elevation of the closest wet sample a short distance
// inland. Never turn this extension into a ripple, collision or water level.
#[derive(Clone, Copy)]
struct Bank {
    distance2: i32,
    stage: f32,
}

impl Bank {
    const DRY: Self = Self {
        distance2: i32::MAX,
        stage: 0.,
    };
    const RADIUS: i32 = 9;

    fn spread(field: &mut [Self], width: i32, height: i32) {
        let at = |x: i32, z: i32| (x + z * width) as usize;
        for z in 0..height {
            for x in 0..width {
                let source = field[at(x, z)];
                if source.distance2 != 0 {
                    continue;
                }
                if x > 0
                    && z > 0
                    && x + 1 < width
                    && z + 1 < height
                    && [at(x - 1, z), at(x + 1, z), at(x, z - 1), at(x, z + 1)]
                        .iter()
                        .all(|&i| field[i].distance2 == 0)
                {
                    continue;
                }
                for j in (z - Self::RADIUS).max(0)..=(z + Self::RADIUS).min(height - 1) {
                    for i in (x - Self::RADIUS).max(0)..=(x + Self::RADIUS).min(width - 1) {
                        let cell = &mut field[at(i, j)];
                        let d = (x - i).pow(2) + (z - j).pow(2);
                        if d <= Self::RADIUS.pow(2) && d < cell.distance2 {
                            *cell = Self {
                                distance2: d,
                                stage: source.stage,
                            };
                        }
                    }
                }
            }
        }
    }
}

fn jitter(seed: u32) -> f32 {
    0.08 + unit(seed) * 0.84
}

fn cell_seed(seed: u32, i: i64, j: i64) -> u32 {
    hash(seed ^ (i as u32).wrapping_mul(0x237b_f2a5) ^ (j as u32).wrapping_mul(0x8235_db87))
}

fn bank_site(seed: u32, i: i32, j: i32, quadrant: i64) -> (u32, [f32; 2]) {
    // The half-pitch grid can exceed signed 32-bit coordinates at the
    // largest world origin. Only the random seed is reduced modulo 2^32.
    let a = i64::from(i) * 2 + quadrant % 2;
    let b = i64::from(j) * 2 + quadrant / 2;
    let seed = cell_seed(seed ^ 2357, a, b);
    let x = (a as f32 + jitter(seed)) * STEP * 0.5;
    let z = (b as f32 + jitter(seed ^ 13)) * STEP * 0.5;
    (seed, [x, z])
}

// Keep finer gravel out from under the crowns of the larger cobbles.
// The skirt can overlap at the bed, just as it does on a shingle bank.
#[derive(Clone, Copy, Default)]
struct Crown {
    xz: [f32; 2],
    radius2: f32,
}

fn gap(crowns: &[Crown], width: i32, [i, j]: [i32; 2], [x, z]: [f32; 2]) -> bool {
    let h = crowns.len() as i32 / width;
    for row in (j - 1).max(0)..=(j + 1).min(h - 1) {
        for col in (i - 1).max(0)..=(i + 1).min(width - 1) {
            let c = crowns[(row * width + col) as usize];
            if (x - c.xz[0]).powi(2) + (z - c.xz[1]).powi(2) < c.radius2 {
                return false;
            }
        }
    }
    true
}

struct Cobble {
    pitch: f32,
    centre: Vec3,
    seed: u32,
    exposed: f32,
}

pub(in crate::landscape::render) fn bed(
    ground: &Ground,
    area: StreamReach,
) -> Result<Option<MeshData>> {
    let mut sites = Deposit::<LIMIT>::default();
    let [x0, z0] = area.min.map(|v| (v / STEP).floor() as i32);
    let [x1, z1] = area.max.map(|v| (v / STEP).ceil() as i32);
    let river = ground.pools.river();
    let (w, h) = (x1 - x0, z1 - z0);
    let mut banks = vec![Bank::DRY; (w * h) as usize];
    let mut crowns = vec![Crown::default(); banks.len()];
    for j in z0..z1 {
        for i in x0..x1 {
            let seed = cell_seed(area.seed, i.into(), j.into());
            let x = (i as f32 + jitter(seed)) * STEP;
            let z = (j as f32 + jitter(seed ^ 13)) * STEP;
            let p = [x, z];
            let Some(hit) = ground.detail.hit(p) else {
                continue;
            };
            let Some(stage) = river.visible_height(hit, 0.) else {
                continue;
            };
            let index = ((i - x0) + (j - z0) * w) as usize;
            banks[index] = Bank {
                distance2: 0,
                stage,
            };
            let elevation = hit.ground.elevation;
            let above = elevation - stage;
            let bar = textures::noise(x * 0.81, z * 0.82);
            let cover = (1. + bar * 0.25).clamp(0., 1.) * (area.margin(p) * 0.56).clamp(0., 1.);
            if unit(seed ^ 7) >= cover {
                continue;
            }
            let cobble = Cobble {
                centre: Vec3::new(x, elevation, z),
                seed,
                exposed: above,
                pitch: STEP,
            };
            crowns[index] = Crown {
                xz: p,
                radius2: (cobble.width() * 0.78 + 0.006).powi(2),
            };
            sites.push(cobble);
        }
    }
    Bank::spread(&mut banks, w, h);
    let mut grit = Deposit::<GRIT_LIMIT>::default();
    for (index, cell) in banks.into_iter().enumerate() {
        if cell.distance2 == i32::MAX {
            continue;
        }
        let i = index as i32 % w + x0;
        let j = index as i32 / w + z0;
        let distance = (cell.distance2 as f32).sqrt() * STEP;
        let bar = textures::noise(i as f32 * 0.078, j as f32 * 0.084);
        let fade = ((1.33 + 0.4 * bar - distance) * 1.58).clamp(0., 1.);
        if fade <= 0. {
            continue;
        }
        for k in 0..4 {
            let (seed, p) = bank_site(area.seed, i, j, k);
            let [x, z] = p;
            let submerged = cell.distance2 == 0;
            if submerged && !gap(&crowns, w, [i - x0, j - z0], p) {
                continue;
            }
            let Some(hit) = ground.detail.hit(p) else {
                continue;
            };
            if submerged {
                let Some(stage) = river.visible_height(hit, 0.) else {
                    continue;
                };
                let above = hit.ground.elevation - stage;
                if above < -0.008 && unit(seed ^ 7) < area.margin(p) * 0.56 {
                    grit.push(Cobble {
                        centre: Vec3::new(x, hit.ground.elevation, z),
                        seed,
                        exposed: above,
                        pitch: STEP * 0.38,
                    });
                }
                continue;
            }
            let above = hit.ground.elevation - cell.stage;
            let cover =
                fade * (area.margin(p) * 0.56).clamp(0., 1.) * (1. - hit.ground.compaction).max(0.);
            if above < -0.05 || unit(seed ^ 7) >= cover * ((0.51 - above) * 3.44).clamp(0., 1.) {
                continue;
            }
            sites.push(Cobble {
                centre: Vec3::new(x, hit.ground.elevation, z),
                seed,
                exposed: above,
                pitch: STEP * 0.52,
            });
        }
    }
    let sites = sites.finish();
    let grit = grit.finish();
    if sites.is_empty() && grit.is_empty() {
        return Ok(None);
    }
    let count = sites.len() + grit.len();
    let segments: usize = sites.iter().chain(&grit).map(Cobble::segments).sum();
    let mut mesh = Buffer {
        vertices: Vec::with_capacity(count + segments * 2),
        indices: Vec::with_capacity(segments * 9),
    };
    for s in sites.into_iter().chain(grit) {
        s.emit(&mut mesh)?;
    }
    Ok(Some(MeshData::surface(&mesh.vertices, &mesh.indices)?))
}

// Thin each size class independently. Keep at most two batches during
// preparation even when the whole detail window is under water.
#[derive(Default)]
struct Deposit<const CAP: usize>(Vec<Cobble>);

impl<const CAP: usize> Deposit<CAP> {
    fn push(&mut self, s: Cobble) {
        self.0.push(s);
        if self.0.len() == CAP * 2 {
            self.thin();
        }
    }

    fn thin(&mut self) {
        if self.0.len() > CAP {
            self.0
                .select_nth_unstable_by_key(CAP, |s| hash(s.seed ^ 29));
            self.0.truncate(CAP);
        }
    }

    fn finish(mut self) -> Vec<Cobble> {
        self.thin();
        self.0
    }
}

impl Cobble {
    fn radius(&self) -> f32 {
        self.pitch * (0.29 + 0.66 * unit(self.seed ^ 11).powi(2))
    }

    fn width(&self) -> f32 {
        let bar = textures::noise(self.centre.x() * 1.18, self.centre.z() * 1.24);
        self.radius() * (1.04 + 0.44 * bar)
    }

    // Submerged stones are large enough to reveal a polygonal silhouette
    // even through refraction. Reserve the roundest profiles for these.
    fn segments(&self) -> usize {
        let r = self.radius();
        if r >= 0.095 {
            11
        } else if r >= 0.054 {
            8
        } else {
            6
        }
    }

    fn emit(self, mesh: &mut Buffer) -> Result<()> {
        let ring = self.segments();
        let Self {
            centre,
            seed,
            exposed,
            ..
        } = self;
        let r = |salt| unit(seed ^ salt);
        let width = self.width();
        let length = width * (0.60 + 0.53 * r(15));
        let height = width * (0.31 + 0.35 * r(19));
        let (s, c) = (r(4) * TAU).sin_cos();
        let turn = |x: f32, z: f32| Vec3::new(c * x + s * z, 0., c * z - s * x);
        let tile = (hash(seed ^ 16) & 31) + if exposed > 0.05 { 32 } else { 0 };
        let uv = |u: f32, v: f32| {
            [
                (tile % 8) as f32 + 0.5 + u * 0.43,
                (tile / 8) as f32 + 0.5 + v * 0.43,
            ]
            .map(|v| v * 0.125)
        };
        let start = mesh.vertices.len() as u32;
        let centre = centre - Vec3::Y * (0.0015 + height * 0.17 * r(56));
        let tilt = (r(82) - 0.5) * 0.45;
        mesh.add(
            centre + Vec3::Y * height,
            (Vec3::Y + turn(tilt, 0.)).normalize_or_zero(),
            uv(0., 0.),
        )?;
        // Low angular harmonics keep adjacent facets on the same worn
        // curve. A small independent nick breaks the manufactured outline.
        let phase = r(91) * TAU;
        for i in 0..ring {
            let a = (i as f32 + r(117 + i as u32) * 0.28) * (TAU / ring as f32);
            let (v, u) = a.sin_cos();
            let dir = turn(u * length / width, v);
            let shape = 0.97 + 0.071 * (3. * a + phase).sin() + 0.043 * (2. * a - phase).cos();
            let radial = turn(width * u, length * v) * (shape + 0.075 * r(i as u32 + 55));
            let h = 0.55 + 0.15 * r(72 + i as u32) - tilt * u;
            mesh.add(
                centre + radial * 0.82 + Vec3::Y * (h * height),
                (dir * 0.87 + Vec3::Y).normalize_or_zero(),
                uv(0.65 * u, 0.65 * v),
            )?;
            mesh.add(
                centre + radial - Vec3::Y * (0.014 + height * 0.69),
                (dir + Vec3::Y * 0.075).normalize_or_zero(),
                uv(u, v),
            )?;
            let a = start + 1 + 2 * i as u32;
            let b = start + 1 + 2 * ((i + 1) % ring) as u32;
            mesh.indices
                .extend([start, b, a, a, b, b + 1, a, b + 1, a + 1]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flooded_reach_keeps_the_same_stones_as_a_single_global_selection() {
        let mut batch = Deposit::<16>::default();
        for seed in 0..517 {
            batch.push(Cobble {
                seed,
                centre: Vec3::ZERO,
                pitch: STEP,
                exposed: -0.1,
            });
            assert!(batch.0.len() < 32);
        }
        let mut expected: Vec<_> = (0..517).map(|s| hash(s ^ 29)).collect();
        expected.sort_unstable();
        let mut actual: Vec<_> = batch.finish().iter().map(|s| hash(s.seed ^ 29)).collect();
        actual.sort_unstable();
        assert_eq!(actual, &expected[..16]);
    }

    #[test]
    fn fine_gravel_fills_empty_space_across_cell_edges() {
        let mut crowns = [Crown::default(); 9];
        assert!(gap(&crowns, 3, [0, 0], [0., 0.]));
        crowns[4] = Crown {
            xz: [0.18, 0.18],
            radius2: 0.05 * 0.05,
        };
        assert!(!gap(&crowns, 3, [0, 0], [0.16, 0.16]));
        assert!(gap(&crowns, 3, [0, 0], [0.06, 0.16]));
        assert!(gap(&crowns, 3, [2, 2], [0.36, 0.36]));
    }

    #[test]
    fn bank_subcells_keep_their_world_coordinates_far_from_the_origin() {
        let cell = (200_000_000. / STEP) as i32;
        for k in 0..4 {
            let (_, [x, z]) = bank_site(71, cell, -cell, k);
            assert!((x - 200_000_000.).abs() <= 16.);
            assert!((z + 200_000_000.).abs() <= 16.);
        }
    }

    #[test]
    fn cobbles_meet_the_bed_and_keep_the_same_winding_across_the_seam() {
        let mut mesh = Buffer::default();
        for seed in 0..128 {
            let rock = Cobble {
                pitch: if seed < 64 { STEP } else { STEP * 0.52 },
                centre: Vec3::new(100., 0., -30.),
                seed,
                exposed: -0.22,
            };
            mesh.indices.clear();
            mesh.vertices.clear();
            let segments = rock.segments();
            rock.emit(&mut mesh).unwrap();
            let point = |i: u32| Vec3::from(mesh.vertices[i as usize].position());
            assert!(point(0).y() > 0.);
            for i in 0..segments {
                assert!(point(2 + 2 * i as u32).y() < 0.);
            }
            for &[i, j, k] in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [i, j, k].map(point);
                assert!((b - a).cross(c - a).y() > 0.);
            }
        }
    }

    #[test]
    fn a_dry_bar_borrows_the_closest_pool_without_flooding_the_whole_window() {
        let mut cells = [Bank::DRY; 24 * 3];
        cells[0] = Bank {
            distance2: 0,
            stage: 1.6,
        };
        cells[8] = Bank {
            distance2: 0,
            stage: 0.95,
        };
        Bank::spread(&mut cells, 24, 3);
        assert_eq!(cells[1 + 24].distance2, 2);
        assert_eq!(cells[3 + 48].stage, 1.6);
        assert_eq!(cells[5 + 48].stage, 0.95);
        assert_eq!(cells[8].distance2, 0);
        assert_eq!(cells[17].distance2, 81);
        assert_eq!(cells[18].distance2, i32::MAX);
    }
}
