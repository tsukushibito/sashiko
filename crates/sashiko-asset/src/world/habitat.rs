//! Immutable lattice shared by gameplay, the streaming producer and review.
use super::*;
use std::collections::BTreeMap;

pub const MAX_BIOMES: usize = 64;
pub const MAX_FIELDS: usize = 32;
pub const MAX_MATERIALS: usize = 8;

/// Return the complete terrain lattice, including the last shared edge.
/// Capacity checks precede all allocations based on external grid sizes.
pub(crate) fn lattice(grid: &Grid) -> io::Result<[usize; 2]> {
    let [lo, hi] = grid.lattice_bounds()?;
    let dims = std::array::from_fn(|i| (i32::from(hi[i]) - i32::from(lo[i]) + 1) as usize);
    if dims[0].saturating_mul(dims[1]) > 16 << 20 {
        return Err(invalid("biome lattice exceeds cook capacity"));
    }
    Ok(dims)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomeInfo {
    pub id: String,
    pub name: String,
    pub color: [u8; 3],
    pub properties: BTreeMap<String, serde_json::Value>,
}

// Numeric properties participate in f32 interpolation. Reject an overflowing
// JSON number even when its current weight is zero (infinity * 0 is NaN).
pub fn valid_properties(properties: &BTreeMap<String, serde_json::Value>) -> bool {
    properties.iter().all(|(key, value)| {
        identifier(key) && value.as_f64().is_none_or(|v| (v as f32).is_finite())
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub rules: Vec<RuleInfo>,
    pub generated: usize,
    pub paging: Option<SurfacePaging>,
    pub source: Digest,
    pub biomes: Vec<BiomeInfo>,
    pub materials: Vec<String>,
    pub fields: Vec<String>,
}

fn valid_ids<'a>(ids: impl Iterator<Item = &'a String>) -> bool {
    let mut seen = BTreeSet::new();
    ids.into_iter()
        .all(|id| identifier(id) && seen.insert(id.to_ascii_lowercase()))
}

#[derive(Clone, Debug, PartialEq)]
pub struct BiomeMap {
    pub(super) scatter: BTreeMap<[u16; 2], Vec<Generated>>,
    pub(super) grid: Grid,
    pub(super) profile: Profile,
    pub(super) size: [usize; 2],
    pub(super) weights: Vec<u8>,
    pub(super) materials: Vec<u8>,
    pub(super) environment: Vec<f32>,
    pub(super) flags: Vec<u8>,
}

impl BiomeMap {
    /// Global lattice points whose baked environment, masks or contributions
    /// differ. Placement changes are compared separately by stable ID.
    #[cfg(feature = "world-encode")]
    pub fn changed_samples<'a>(
        &'a self,
        before: &'a Self,
    ) -> io::Result<impl Iterator<Item = [i16; 2]> + 'a> {
        if self.grid != before.grid
            || self.fields() != before.fields()
            || self.materials() != before.materials()
            || !self
                .biomes()
                .iter()
                .map(|b| &b.id)
                .eq(before.biomes().iter().map(|b| &b.id))
        {
            return Err(invalid("cannot compare unrelated biome lattices"));
        }
        let changed: Vec<_> = self
            .biomes()
            .iter()
            .zip(before.biomes())
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i))
            .collect();
        let step = i32::from(self.grid.step_m);
        let w = self.size[0];
        Ok((0..self.flags.len()).filter_map(move |i| {
            let row = |n| i * n..(i + 1) * n;
            let weights = row(self.biomes().len());
            let fields = row(self.fields().len());
            let surface = row(self.materials().len());
            let differs = self.flags[i] != before.flags[i]
                || self.environment[fields.clone()] != before.environment[fields]
                || self.materials[surface.clone()] != before.materials[surface]
                || self.weights[weights.clone()] != before.weights[weights.clone()]
                || changed
                    .iter()
                    .any(|k| self.weights[weights.start + *k] != 0);
            differs.then(|| {
                [
                    (self.grid.origin[0] / step + (i % w) as i32) as i16,
                    (self.grid.origin[1] / step + (i / w) as i32) as i16,
                ]
            })
        }))
    }

    pub fn allocate(grid: &Grid, p: Profile) -> io::Result<Self> {
        let size = lattice(grid)?;
        if let Some(config) = p.paging {
            config.layout(grid)?;
        }
        let n = size[0] * size[1];
        let (b, m, f) = (p.biomes.len(), p.materials.len(), p.fields.len());
        if !(1..=MAX_BIOMES).contains(&b)
            || p.generated > scatter::MAX_GENERATED
            || p.rules.len() > 256
            || !valid_ids(p.rules.iter().map(|r| &r.id))
            || p.rules.iter().any(|r| !identifier(&r.asset))
            || !(1..=MAX_MATERIALS).contains(&m)
            || !(2..=MAX_FIELDS).contains(&f)
            || p.fields[0] != "elevation"
            || p.fields[1] != "slope"
            || !valid_ids(p.fields.iter())
            || !valid_ids(p.biomes.iter().map(|v| &v.id))
            || !valid_ids(p.materials.iter())
            || p.biomes
                .iter()
                .any(|info| info.name.trim().is_empty() || !valid_properties(&info.properties))
            || n.saturating_mul(b + m + f * 4 + 1) > 256 << 20
        {
            return Err(invalid("invalid biome profile or world capacity exceeded"));
        }
        Ok(Self {
            scatter: BTreeMap::new(),
            grid: grid.clone(),
            profile: p,
            size,
            weights: vec![0; n * b],
            materials: vec![0; n * m],
            environment: vec![0.; n * f],
            flags: vec![0; n],
        })
    }
    pub fn grid(&self) -> &Grid {
        &self.grid
    }
    pub fn size(&self) -> [usize; 2] {
        self.size
    }
    pub fn biomes(&self) -> &[BiomeInfo] {
        &self.profile.biomes
    }
    pub fn materials(&self) -> &[String] {
        &self.profile.materials
    }
    pub fn fields(&self) -> &[String] {
        &self.profile.fields
    }
    /// Compute the display range once at the start of a diagnostic view.
    pub fn environment_range(&self, name: &str) -> Option<[f32; 2]> {
        let column = self.fields().iter().position(|key| key == name)?;
        Some(
            self.environment
                .chunks_exact(self.fields().len())
                .fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], row| {
                    [lo.min(row[column]), hi.max(row[column])]
                }),
        )
    }
    pub fn source_digest(&self) -> Digest {
        self.profile.source
    }
    pub fn material_weights(&self) -> &[u8] {
        &self.materials
    }
    pub fn biome_weights(&self) -> &[u8] {
        &self.weights
    }

    /// Sample in metres, including both outer edges. No allocation or
    /// procedural rule evaluation takes place on the game thread.
    pub fn sample(&self, xz: [f32; 2]) -> Option<BiomeSample<'_>> {
        let [w, h] = self.size;
        let [x, z] = std::array::from_fn(|i| {
            (xz[i] - self.grid.origin[i] as f32) / f32::from(self.grid.step_m)
        });
        if !(0.0..=(w - 1) as f32).contains(&x) || !(0.0..=(h - 1) as f32).contains(&z) {
            return None;
        }
        let (ix, iz) = ((x as usize).min(w - 2), (z as usize).min(h - 2));
        let (s, t) = (x - ix as f32, z - iz as f32);
        let i = iz * w + ix;
        Some(BiomeSample {
            map: self,
            indices: [i, i + 1, i + w, i + w + 1],
            mix: [(1. - s) * (1. - t), s * (1. - t), (1. - s) * t, s * t],
        })
    }

    fn points(&self, [x, z]: [u16; 2]) -> io::Result<impl Iterator<Item = usize> + use<>> {
        let [nx, nz] = self.grid.dimensions;
        if x >= nx || z >= nz {
            return Err(invalid("invalid biome cell"));
        }
        let stride = usize::from(self.grid.region_m / self.grid.step_m);
        let (x0, z0) = (usize::from(x) * stride, usize::from(z) * stride);
        let width = self.size[0];
        let cols = stride + usize::from(x + 1 == nx);
        let rows = stride + usize::from(z + 1 == nz);
        Ok((z0..z0 + rows).flat_map(move |row| (row * width + x0)..(row * width + x0 + cols)))
    }
    fn stride(&self) -> usize {
        self.biomes().len() + self.materials().len() + self.fields().len() * 4 + 1
    }
    pub(super) fn bytes(&self, cell: [u16; 2]) -> io::Result<usize> {
        Ok(self.points(cell)?.count() * self.stride())
    }

    #[cfg(feature = "world-encode")]
    pub fn encode(&self, cell: [u16; 2]) -> io::Result<Vec<u8>> {
        let mut out = Vec::with_capacity(self.bytes(cell)?);
        let (b, m, f) = (
            self.biomes().len(),
            self.materials().len(),
            self.fields().len(),
        );
        for i in self.points(cell)? {
            out.extend(&self.weights[i * b..(i + 1) * b]);
            out.extend(&self.materials[i * m..(i + 1) * m]);
            out.push(self.flags[i]);
            for value in &self.environment[i * f..(i + 1) * f] {
                out.extend(value.to_le_bytes());
            }
        }
        Ok(out)
    }
    pub(super) fn decode(&mut self, cell: [u16; 2], data: &[u8]) -> io::Result<()> {
        if data.len() != self.bytes(cell)? {
            return Err(invalid("invalid biome cell length"));
        }
        let (b, m, f) = (
            self.biomes().len(),
            self.materials().len(),
            self.fields().len(),
        );
        for (i, row) in self.points(cell)?.zip(data.chunks_exact(self.stride())) {
            let (weights, row) = row.split_at(b);
            let (surface, row) = row.split_at(m);
            let total = |slice: &[u8]| slice.iter().map(|v| u32::from(*v)).sum::<u32>();
            if total(weights) != 255 || total(surface) != 255 || row[0] & !15 != 0 {
                return Err(invalid("invalid biome sample"));
            }
            self.weights[i * b..(i + 1) * b].copy_from_slice(weights);
            self.materials[i * m..(i + 1) * m].copy_from_slice(surface);
            self.flags[i] = row[0];
            for (dest, bytes) in self.environment[i * f..(i + 1) * f]
                .iter_mut()
                .zip(row[1..].as_chunks::<4>().0)
            {
                *dest = f32::from_le_bytes(*bytes);
                if !dest.is_finite() {
                    return Err(invalid("invalid environment value"));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct BiomeSample<'a> {
    map: &'a BiomeMap,
    pub(super) indices: [usize; 4],
    pub(super) mix: [f32; 4],
}
impl<'a> BiomeSample<'a> {
    fn interpolate(&self, at: impl Fn(usize) -> f32) -> f32 {
        self.indices
            .into_iter()
            .zip(self.mix)
            .map(|(i, m)| m * at(i))
            .sum()
    }
    pub fn weight(&self, slot: usize) -> Option<f32> {
        let count = self.map.biomes().len();
        (slot < count)
            .then(|| self.interpolate(|i| f32::from(self.map.weights[i * count + slot])) / 255.)
    }
    pub fn material(&self, slot: usize) -> Option<f32> {
        let count = self.map.materials().len();
        (slot < count)
            .then(|| self.interpolate(|i| f32::from(self.map.materials[i * count + slot])) / 255.)
    }
    pub fn dominant(&self) -> &'a BiomeInfo {
        let mut best = 0;
        let mut high = 0.;
        for i in 0..self.map.biomes().len() {
            let w = self.weight(i).unwrap();
            if w > high {
                high = w;
                best = i;
            }
        }
        &self.map.biomes()[best]
    }
    /// Bilinear lattice indices and coefficients for associated per-point data.
    pub fn interpolation(&self) -> impl Iterator<Item = (usize, f32)> {
        self.indices.into_iter().zip(self.mix)
    }
    pub fn environment(&self, name: &str) -> Option<f32> {
        let slot = self.map.fields().iter().position(|k| k == name)?;
        Some(self.environment_at(slot))
    }
    pub fn field(&self, slot: usize) -> Option<f32> {
        (slot < self.map.fields().len()).then(|| self.environment_at(slot))
    }
    fn environment_at(&self, slot: usize) -> f32 {
        self.interpolate(|i| self.map.environment[i * self.map.fields().len() + slot])
    }
    pub fn property(&self, key: &str) -> f32 {
        self.map
            .biomes()
            .iter()
            .enumerate()
            .filter_map(|(i, b)| Some(b.properties.get(key)?.as_f64()? as f32 * self.weight(i)?))
            .sum()
    }
    /// Environment, biome paint and scatter multiplier bits at the nearest node.
    pub fn overrides(&self) -> u8 {
        let closest = (0..4)
            .max_by(|&a, &b| self.mix[a].total_cmp(&self.mix[b]))
            .unwrap();
        self.map.flags[self.indices[closest]]
    }
}

/// Size-preserving access to the cells allocated for a validated profile.
#[cfg(feature = "world-encode")]
pub struct BiomeChannels<'a> {
    pub weights: &'a mut [u8],
    pub materials: &'a mut [u8],
    pub environment: &'a mut [f32],
    pub flags: &'a mut [u8],
}

#[cfg(feature = "world-encode")]
impl BiomeMap {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn channels_mut(&mut self) -> BiomeChannels<'_> {
        BiomeChannels {
            weights: &mut self.weights,
            materials: &mut self.materials,
            environment: &mut self.environment,
            flags: &mut self.flags,
        }
    }
}
