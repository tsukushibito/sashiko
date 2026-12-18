use super::*;

use super::super::BiomeMap;

pub(super) fn point(grid: &Grid, width: usize, i: usize) -> [i16; 2] {
    let start = grid.origin.map(|n| n / i32::from(grid.step_m));
    [
        (start[0] + (i % width) as i32) as i16,
        (start[1] + (i / width) as i32) as i16,
    ]
}

/// Filter support crosses cells. The clipped kernel is normalized at world
/// edges. Running sums make even broad transitions linear in the map area.
fn smooth(values: &mut [f32], scratch: &mut [f32], [w, h]: [usize; 2], radius: usize) {
    fn line(src: &[f32], dst: &mut [f32], len: usize, stride: usize, r: usize) {
        let mut sum = 0.0_f64;
        for j in 0..len.min(r) {
            sum += f64::from(src[j * stride]);
        }
        for j in 0..len {
            if j + r < len {
                sum += f64::from(src[(j + r) * stride]);
            }
            if j > r {
                sum -= f64::from(src[(j - r - 1) * stride]);
            }
            let count = (j + r + 1).min(len) - j.saturating_sub(r);
            dst[j * stride] = (sum / count as f64) as f32;
        }
    }
    for (src, dst) in values.chunks_exact(w).zip(scratch.chunks_exact_mut(w)) {
        line(src, dst, w, 1, radius)
    }
    for x in 0..w {
        line(&scratch[x..], &mut values[x..], h, w, radius);
    }
}

/// Largest remainders in canonical slot order. Store exact UNORM partitions
/// so materials, the review map and scatter agree at the same address.
pub(crate) fn quantize(weights: &[f32], result: &mut [u8]) {
    let mut fractions = [0.; MAX_BIOMES];
    let scale = 255.0 / weights.iter().sum::<f32>();
    let mut left = 255;
    for (i, (&w, out)) in weights.iter().zip(result.iter_mut()).enumerate() {
        let x = w * scale;
        *out = (x as u8).min(left);
        left -= *out;
        fractions[i] = x - f32::from(*out);
    }
    for _ in 0..left {
        let mut best = 0;
        for i in 1..weights.len() {
            if fractions[i] > fractions[best] {
                best = i;
            }
        }
        result[best] += 1;
        fractions[best] = -1.;
    }
}

impl BiomeSource {
    /// Row-major weights in catalog ID order (X changes fastest). Highest
    /// priority covers lower levels; equal priority shares by suitability.
    /// The fallback fills all unclaimed weight. Paint is the final local pass.
    pub(super) fn blend(
        &self,
        defs: &BTreeMap<String, BiomeDefinition>,
        map: &mut BiomeMap,
    ) -> io::Result<()> {
        let grid = &map.grid().clone();
        let dims = map.size();
        let n = dims[0] * dims[1];
        let count = defs.len();
        if n * count > 64 << 20 {
            return Err(invalid("biome distribution exceeds cook capacity"));
        }
        let ids: Vec<_> = defs.keys().collect();
        let fallback = ids
            .iter()
            .position(|k| **k == self.catalog.fallback)
            .unwrap();
        let mut scores = vec![0.; n * count];
        let mut tmp = vec![0.; n];
        let mut order = Vec::new();
        for (j, (id, def)) in defs.iter().enumerate() {
            if j == fallback {
                continue;
            }
            order.push((std::cmp::Reverse(def.priority.unwrap_or_default()), j));
            let values = &mut scores[j * n..(j + 1) * n];
            values.fill(1.);
            // Input rows are already finite. Resolve each column once per
            // condition and stream over the same rows as the environment pass.
            for (key, c) in &def.conditions {
                let field_count = map.fields().len();
                let slot = map
                    .fields()
                    .iter()
                    .position(|k| k == key)
                    .ok_or_else(|| invalid(format!("unknown field {key} for {id}")))?;
                for (v, row) in values
                    .iter_mut()
                    .zip(map.channels_mut().environment.chunks_exact(field_count))
                {
                    *v *= c.weight(row[slot]);
                }
            }
            let radius =
                (def.blend_m.unwrap_or_default() / (2. * f32::from(grid.step_m))).round() as usize;
            if radius > 0 {
                smooth(values, &mut tmp, dims, radius);
            }
        }
        order.sort_unstable();
        let mut weights = [0.; MAX_BIOMES];
        for (i, row) in map
            .channels_mut()
            .weights
            .chunks_exact_mut(count)
            .enumerate()
        {
            let mut remaining = 1.;
            for group in order.chunk_by(|a, b| a.0 == b.0) {
                let sum: f32 = group.iter().map(|&(_, j)| scores[j * n + i]).sum();
                let factor = remaining / sum.max(1.);
                for &(_, j) in group {
                    weights[j] = factor * scores[j * n + i];
                }
                remaining *= 1. - sum.min(1.);
            }
            weights[fallback] = remaining;
            if let Some(paint) = self.edits.biomes.get(&point(grid, dims[0], i)) {
                for w in &mut weights[..count] {
                    *w *= 1. - paint.strength;
                }
                weights[ids.binary_search(&&paint.biome).unwrap()] += paint.strength;
            }
            quantize(&weights[..count], row);
        }
        Ok(())
    }
}
