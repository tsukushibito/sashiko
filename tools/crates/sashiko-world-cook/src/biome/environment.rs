use super::super::{BiomeInfo, BiomeMap, Profile};
use super::*;
use crate::Digest;

/// Project hooks run only during cooking, including candidate previews.
/// Inputs are world metres. Names come from data, never executable paths.
pub trait EnvironmentProvider {
    fn elevation(&self, xz: [f32; 2]) -> f32;

    /// Cooked centre lines modify material weights and scatter at the same coordinates.
    fn routes(&self) -> Option<&super::super::route::Routes> {
        None
    }

    /// Project-owned clearances, gameplay paths and reserved landmarks.
    fn allows(&self, _rule: &ScatterRule, _xz: [f32; 2], _scale: f32) -> bool {
        true
    }

    fn field(&self, key: &str, _xz: [f32; 2]) -> io::Result<f32> {
        Err(invalid(format!("unregistered environment field {key}")))
    }
}

pub(super) fn seed_for(mut seed: u64, key: &str) -> u64 {
    for byte in key.bytes() {
        seed = (seed ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    seed
}

pub(super) fn mix(mut n: u64) -> u64 {
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d049bb133111eb);
    n ^ (n >> 31)
}

pub(super) fn unit(n: u64) -> f32 {
    (mix(n) >> 40) as f32 / 16777216.0
}

pub(super) fn noise(seed: u64, [x, z]: [f32; 2], wavelength: f32) -> f32 {
    let [x, z] = [x, z].map(|v| v / wavelength);
    let smooth = |v: f32| {
        let t = v - v.floor();
        t * t * (3. - 2. * t)
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let row = |j: i32| {
        let sample = |i: i32| unit(seed ^ ((i as u32 as u64) << 32) ^ u64::from(j as u32));
        let i = x.floor() as i32;
        lerp(sample(i), sample(i.saturating_add(1)), smooth(x))
    };
    let j = z.floor() as i32;
    lerp(row(j), row(j.saturating_add(1)), smooth(z)) * 2. - 1.
}

impl BiomeSource {
    pub fn bake(&self, grid: &Grid, provider: &impl EnvironmentProvider) -> io::Result<BiomeMap> {
        let defs = self.resolve()?;
        self.edits.validate(self, grid)?;
        let catalog = &self.catalog;
        if let Some(network) = provider.routes() {
            for r in network.lines() {
                if !catalog.materials.iter().any(|s| s == r.material()) {
                    return Err(invalid(format!(
                        "unknown material {} for route {}",
                        r.material(),
                        r.id()
                    )));
                }
            }
        }
        // Include edits even when a change currently has no visible effect.
        let source = Digest::of(&serde_json::to_vec(&(
            catalog,
            &self.definitions,
            self.edits.biomes.iter().collect::<Vec<_>>(),
            self.edits.environment.iter().collect::<Vec<_>>(),
            self.edits.density.iter().collect::<Vec<_>>(),
            &self.edits.instances,
        ))?);
        let source = if self.edits.materials.is_empty() {
            source
        } else {
            Digest::of(&serde_json::to_vec(&(
                source,
                self.edits.materials.iter().collect::<Vec<_>>(),
            ))?)
        };
        let profile = Profile {
            rules: catalog
                .rules
                .iter()
                .map(|(id, rule)| super::super::RuleInfo {
                    id: id.clone(),
                    asset: rule.asset.clone(),
                    ground_cover: rule.ground_cover,
                })
                .collect(),
            generated: 0,
            source,
            paging: catalog.paging,
            biomes: defs
                .iter()
                .map(|(id, d)| BiomeInfo {
                    id: id.clone(),
                    name: d.name.clone(),
                    color: d.color.unwrap(),
                    properties: d.properties.clone(),
                })
                .collect(),
            fields: ["elevation".into(), "slope".into()]
                .into_iter()
                .chain(catalog.fields.keys().cloned())
                .collect(),
            materials: catalog.materials.clone(),
        };
        let mut map = BiomeMap::allocate(grid, profile)?;
        let [w, h] = map.size();
        let step = f32::from(grid.step_m);
        let count = map.fields().len();
        let fields: Vec<_> = catalog
            .fields
            .iter()
            .map(|(id, f)| (id, f, seed_for(catalog.seed, id)))
            .collect();
        // Elevation is evaluated exactly once per shared node. Slopes are
        // central differences except at the physical edge of the world.
        let data = map.channels_mut();
        for (i, row) in data.environment.chunks_exact_mut(count).enumerate() {
            let p = blend::point(grid, w, i);
            let xz = p.map(|v| f32::from(v) * step);
            let y = provider.elevation(xz);
            row[0] = y;
            let edits = self.edits.environment.get(&p);
            data.flags[i] = u8::from(edits.is_some())
                | u8::from(self.edits.biomes.contains_key(&p)) << 1
                | u8::from(self.edits.density.contains_key(&p)) << 2
                | u8::from(self.edits.materials.contains_key(&p)) << 3;
            for ((id, f, seed), dst) in fields.iter().zip(&mut row[2..]) {
                let mut v =
                    f.base + f.gradient[0] * xz[0] + f.gradient[1] * xz[1] + f.per_height * y;
                if f.noise != 0. {
                    v += f.noise * noise(*seed, xz, f.wavelength_m);
                }
                if let Some(name) = &f.provider {
                    v += provider.field(name, xz)?;
                }
                *dst = edits.and_then(|e| e.get(*id)).copied().unwrap_or(v);
            }
            if row.iter().any(|v| !v.is_finite()) {
                return Err(invalid(format!("invalid environment at {p:?}")));
            }
        }
        for i in 0..w * h {
            let derivative = |k: usize, n: usize, stride: usize| {
                let before = usize::from(k > 0);
                let after = usize::from(k + 1 < n);
                (data.environment[(i + after * stride) * count]
                    - data.environment[(i - before * stride) * count])
                    / ((before + after) as f32 * step)
            };
            let (dx, dz) = (derivative(i % w, w, 1), derivative(i / w, h, w));
            data.environment[i * count + 1] = (dx * dx + dz * dz).sqrt().atan().to_degrees();
        }
        self.blend(&defs, &mut map)?;
        let materials: Vec<_> = defs
            .values()
            .map(|d| {
                let total: f32 = d.surface.values().sum();
                catalog
                    .materials
                    .iter()
                    .map(|id| d.surface.get(id).copied().unwrap_or_default() / total)
                    .collect::<Vec<_>>()
            })
            .collect();
        let data = map.channels_mut();
        for (i, (weights, row)) in data
            .weights
            .chunks_exact(defs.len())
            .zip(data.materials.chunks_exact_mut(catalog.materials.len()))
            .enumerate()
        {
            let mut contributions = [0.; MAX_MATERIALS];
            for (&weight, base) in weights.iter().zip(&materials) {
                for (out, fraction) in contributions.iter_mut().zip(base) {
                    *out += f32::from(weight) * fraction;
                }
            }
            let point = blend::point(grid, w, i);
            let mut paint = |material: &str, strength: f32| {
                for (v, name) in contributions.iter_mut().zip(&catalog.materials) {
                    *v *= 1. - strength;
                    if name == material {
                        *v += 255. * strength;
                    }
                }
            };
            if let Some(p) = self.edits.materials.get(&point) {
                paint(&p.material, p.strength);
            }
            if let Some((r, hit)) = provider
                .routes()
                .and_then(|routes| routes.at(point.map(|x| f32::from(x) * step)))
            {
                paint(r.material(), hit.weight);
            }
            blend::quantize(&contributions[..row.len()], row);
        }
        self.scatter(&defs, &mut map, provider)?;
        Ok(map)
    }
}
