use super::*;
use edit::{Path, mix};

pub use sashiko_terrain::Geology;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum StampKind {
    Ridge { height: f32 },
    Valley { floor: f32, roughness: f32 },
    Plateau { elevation: f32 },
    Cliff { height: f32 },
    Deposit { geology: Geology },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stamp {
    pub area: BrushPath,
    pub kind: StampKind,
}

/// Datum and stamp elevations refer to the origin, before applying grade.
/// All noise frequencies are in metres, independent of the current tiling.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Landform {
    pub geology: Geology,
    pub datum: f32,
    pub grade: [f32; 2],
    pub relief: f32,
    pub wavelength: f32,
    pub detail: f32,
    pub stamps: Vec<Stamp>,
}

impl Landform {
    pub(crate) fn validate(&self, g: TerrainGrid) -> io::Result<()> {
        if !(self.datum.abs() <= 50_000.
            && self.grade.iter().all(|v| v.abs() <= 10.)
            && (0. ..=20_000.).contains(&self.relief)
            && (0.1..=100_000.).contains(&self.wavelength)
            && (0. ..=1000.).contains(&self.detail))
            || self.stamps.len() > 256
        {
            return Err(invalid("invalid geological generation parameters"));
        }
        for stamp in &self.stamps {
            stamp.area.validate(g)?;
            if !match stamp.kind {
                StampKind::Ridge { height } | StampKind::Cliff { height } => {
                    (0. ..=20_000.).contains(&height)
                }
                StampKind::Plateau { elevation } => elevation.abs() <= 50_000.,
                StampKind::Valley { floor, roughness } => {
                    floor.abs() <= 50_000. && (0. ..=1000.).contains(&roughness)
                }
                StampKind::Deposit { .. } => true,
            } {
                return Err(invalid("invalid terrain stamp"));
            }
        }
        Ok(())
    }

    pub(crate) fn generate(
        &self,
        g: TerrainGrid,
        seed: u64,
        mut history: Option<&mut [bedrock::Transport]>,
    ) -> Vec<TerrainSample> {
        let [w, d] = g.dimensions();
        let mut data = Vec::with_capacity(w * d);
        let stamps: Vec<_> = self
            .stamps
            .iter()
            .map(|s| (Path::new(&s.area), &s.kind))
            .collect();
        for j in 0..d {
            for i in 0..w {
                let [x, z] = g.world([i, j]);
                let u = x / self.wavelength;
                let v = z / self.wavelength;
                let p = u + noise(seed ^ 11, u * 2., v * 2.) * 0.26;
                let q = v + noise(seed ^ 12, u * 2., v * 2.) * 0.26;
                let broad = noise(seed, p, q);
                let ridge = 1. - noise(seed ^ 13, p * 2., q * 2.).abs();
                let rock = fractal(seed ^ 22, p * 5., q * 5., 5);
                let fine = fractal(seed ^ 19, x * 0.38, z * 0.38, 3);
                let height =
                    self.datum + self.relief * (0.46 * broad + 0.58 * ridge * ridge + 0.32 * rock);
                let mut s = self.geology.sample(height + self.detail * fine);
                let mut lithology = self.geology;
                if self.geology == Geology::Sandstone {
                    // Bedding follows an inclined plane rather than grid rows.
                    let phase = s.elevation * 0.52 + x * 0.061 + z * 0.028;
                    let t = phase - phase.floor();
                    s.elevation += (t * t * (3. - 2. * t) - t) * self.relief.min(3.);
                }
                s.soil_depth *= (0.92 + 0.75 * rock + 0.3 * fine).max(0.08);
                for (path, shape) in &stamps {
                    if x < path.lo[0] || z < path.lo[1] || x > path.hi[0] || z > path.hi[1] {
                        continue;
                    }
                    let Some(h) = path.hit([x, z]) else {
                        continue;
                    };
                    let t = h.weight;
                    match **shape {
                        StampKind::Ridge { height } => s.elevation += height * t,
                        StampKind::Valley { floor, roughness } => {
                            let target = floor + roughness * (fine + rock);
                            s.elevation = mix(s.elevation, target.min(s.elevation), t);
                        }
                        StampKind::Plateau { elevation } => {
                            s.elevation = mix(s.elevation, elevation, t)
                        }
                        StampKind::Cliff { height } => {
                            let wall = ((t - 0.44 + 0.09 * rock) * 9.).clamp(0., 1.);
                            s.elevation += height * wall * wall * (3. - 2. * wall);
                            s.soil_depth *= 1. - 0.88 * wall;
                        }
                        StampKind::Deposit { geology } => {
                            if t >= 0.5 {
                                lithology = geology;
                            }
                            let b = geology.sample(0.);
                            s.hardness = mix(s.hardness, b.hardness, t);
                            s.permeability = mix(s.permeability, b.permeability, t);
                            s.soil_depth = mix(s.soil_depth, b.soil_depth * (1. + 0.18 * fine), t);
                        }
                    }
                }
                s.elevation += x * self.grade[0] + z * self.grade[1];
                if let Some(sites) = &mut history {
                    sites[j * w + i].rock = Some(lithology);
                }
                data.push(s);
            }
        }
        data
    }
}

fn hash(seed: u64, x: i64, z: i64) -> f32 {
    let mut n = seed
        ^ (x as u64).wrapping_mul(0x9e3779b185ebca87)
        ^ (z as u64).wrapping_mul(0xd6e8feb86659fd93);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((n ^ (n >> 31)) >> 40) as f32 * (2. / 16_777_216.) - 1.
}

/// Sculpt only the exposed granite shoulders before rainfall. At a given
/// point both the strike and the faults are defined in metres, independent
/// of the number and order of tiles. A one-sample halo covers the stencil.
pub(crate) fn exfoliate(
    grid: TerrainGrid,
    seed: u64,
    terrain: &mut [TerrainSample],
    sites: &[bedrock::Transport],
    [amount, azimuth, period]: [f32; 3],
) {
    let [w, h] = grid.dimensions();
    let heights: Vec<_> = terrain.iter().map(|s| s.elevation).collect();
    let spacing = grid.spacing();
    let period = period.max(2. * spacing);
    let (s, c) = azimuth.to_radians().sin_cos();
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            if sites[k].rock != Some(Geology::Granite) {
                continue;
            }
            let [a, b, l, r] = [
                heights[j * w + i.saturating_sub(1)],
                heights[j * w + (i + 1).min(w - 1)],
                heights[j.saturating_sub(1) * w + i],
                heights[(j + 1).min(h - 1) * w + i],
            ];
            let y = heights[k];
            let grade = (b - a).hypot(r - l) / (2. * spacing);
            let ridge = (y - (a + b + l + r) * 0.25).max(0.);
            let active = ((grade + ridge / spacing - 0.34) * 1.8).clamp(0., 1.);
            if active <= 0. {
                continue;
            }
            let [x, z] = grid.world([i, j]);
            let across = (c * x + s * z) / period;
            let along = (-s * x + c * z) / period;
            let offset = noise(seed ^ 0x2eaf, x / 13., z / 13.);
            let flake = noise(seed ^ 0x4552, across * 0.61 + 0.38 * offset, along * 0.26);
            let scar = noise(seed ^ 0x6f14, along * 0.85, across * 0.37);
            let phase = y / (period * 1.26) + 0.055 * along + 0.31 * offset;
            let t = phase - phase.floor();
            let shelf = ((t - 0.27) * 2.18).clamp(0., 1.);
            let lip = shelf * shelf * (3. - 2. * shelf) - t;
            let split = (1. - scar.abs() * 5.).max(0.).powi(2);
            let m = active * amount;
            let shift = lip * 1.85 + 0.31 * flake - 0.27 * split;
            terrain[k].elevation += m * (shift - 0.47 * ridge.min(1.));
            // More friable material reaches the existing downhill transport
            // on flake edges. No extra mass is added to the erosion ledger.
            terrain[k].hardness *= 1. - (0.28 * m * split).min(0.42);
        }
    }
}

pub(crate) fn noise(seed: u64, x: f32, z: f32) -> f32 {
    let (i, j) = (x.floor() as i64, z.floor() as i64);
    let smooth = |t: f32| t * t * t * (t * (t * 6. - 15.) + 10.);
    let (u, v) = (smooth(x - i as f32), smooth(z - j as f32));
    let row = |r| mix(hash(seed, i, r), hash(seed, i + 1, r), u);
    mix(row(j), row(j + 1), v)
}

fn fractal(seed: u64, mut x: f32, mut z: f32, octaves: u64) -> f32 {
    let mut sum = 0.;
    let mut amp = 0.54;
    for o in 0..octaves {
        sum += amp * noise(seed.wrapping_add(o), x, z);
        (x, z) = (1.64 * x - 1.23 * z, 1.23 * x + 1.64 * z);
        amp *= 0.49;
    }
    sum
}

pub(crate) fn classify(g: TerrainGrid, data: &mut [TerrainSample]) {
    let [w, d] = g.dimensions();
    for z in 0..d {
        for x in 0..w {
            let i = z * w + x;
            let dx =
                data[i + usize::from(x + 1 < w)].elevation - data[i - usize::from(x > 0)].elevation;
            let dz = data[i + usize::from(z + 1 < d) * w].elevation
                - data[i - usize::from(z > 0) * w].elevation;
            let slope = (dx * dx + dz * dz).sqrt() / (2. * g.spacing());
            let p = &mut data[i];
            let rock =
                ((slope - 0.36) * 1.42 + 0.64 * (1. - p.soil_depth * 3.).max(0.)).clamp(0., 1.);
            let cover =
                (p.soil_depth * 1.8 * (1. - slope).max(0.) * p.permeability * 2.4).clamp(0., 1.);
            let gravel = (0.14 + slope * 0.36).min(0.65);
            let soil = 1. - rock;
            p.material = weights([
                rock,
                soil * (1. - cover) * (1. - gravel),
                soil * cover,
                soil * (1. - cover) * gravel,
            ]);
        }
    }
}
