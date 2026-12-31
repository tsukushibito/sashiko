use super::*;

impl Atlas {
    /// Tiles are equally sized, row-major squares (power of two). The grid
    /// covers the union of the boxes on XZ. Choose a cell width near the
    /// typical mark size. Overfull bins are errors, never silent truncation.
    pub fn pack(
        edge: usize,
        tiles: &[Vec<Texel>],
        projectors: &[Projector],
        cell: f32,
    ) -> Result<Self> {
        if !(16..=1024).contains(&edge)
            || !edge.is_power_of_two()
            || !(1..=256).contains(&tiles.len())
            || tiles.iter().any(|tile| tile.len() != edge * edge)
            || !(0.001..=1e6).contains(&cell)
            || !(1..=65535).contains(&projectors.len())
        {
            return reject("invalid decal atlas extent, cell width or population");
        }
        let mut words = directory(projectors, cell.recip(), tiles.len())?;
        // Each slot is a colour tile beside its normal/roughness/metal tile.
        // Tile-aligned padding keeps hardware mip filtering independent of
        // the level-zero directory. The last level is a 4x4 tile.
        let Some([w, h, rows]) = layout(edge, tiles.len(), words.len()) else {
            return reject("decal atlas exceeds texture limit");
        };
        let columns = w / (edge * 2);
        words[4] = edge as u32 | ((edge * rows) as u32) << 16;
        let levels = edge.ilog2() - 1;
        let bytes: usize = (0..levels).map(|i| (w >> i) * (h >> i) * 4).sum();
        let mut pixels = vec![0; bytes];
        for (p, word) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *p = word.to_le_bytes();
        }
        for (tile, texels) in tiles.iter().enumerate() {
            let mut offset = 0;
            let mut source = std::borrow::Cow::Borrowed(texels.as_slice());
            for level in 0..levels {
                let n = edge >> level;
                let pitch = w >> level;
                let start = (rows + tile / columns) * n * pitch + (tile % columns) * 2 * n;
                for (y, row) in source.chunks_exact(n).enumerate() {
                    for (x, t) in row.iter().enumerate() {
                        let i = offset + 4 * (start + y * pitch + x);
                        pixels[i..i + 4].copy_from_slice(&t.color);
                        pixels[i + 4 * n..i + 4 * n + 4].copy_from_slice(&t.surface);
                    }
                }
                if level + 1 < levels {
                    let mut next = Vec::with_capacity(n * n / 4);
                    for pair in source.chunks_exact(2 * n) {
                        for x in (0..n).step_by(2) {
                            next.push(Texel::reduce([
                                pair[x],
                                pair[x + 1],
                                pair[x + n],
                                pair[x + n + 1],
                            ]));
                        }
                    }
                    source = std::borrow::Cow::Owned(next);
                }
                offset += 4 * pitch * (h >> level);
            }
        }
        Ok(Self {
            extent: [w as u32, h as u32],
            levels,
            pixels,
        })
    }
}

// Minimise padding first, then the largest dimension. A square guess can
// reject valid large tiles when the directory needs an extra row.
pub(super) fn layout(edge: usize, count: usize, words: usize) -> Option<[usize; 3]> {
    (1..=LIMIT / (2 * edge))
        .map(|columns| {
            let w = columns * edge * 2;
            let rows = words.div_ceil(w * edge);
            [w, (rows + count.div_ceil(columns)) * edge, rows]
        })
        .filter(|&[w, h, _]| w >= 256 && h <= LIMIT)
        .min_by_key(|&[w, h, _]| (w * h, w.max(h)))
}

pub(super) fn directory(projectors: &[Projector], inv: f32, tiles: usize) -> Result<Vec<u32>> {
    let mut records = Vec::with_capacity(projectors.len());
    let mut lo = [i32::MAX; 2];
    let mut hi = [i32::MIN; 2];
    for &p in projectors {
        let r = p.record(inv, tiles)?;
        for k in 0..2 {
            lo[k] = lo[k].min(r.lo[k]);
            hi[k] = hi[k].max(r.hi[k]);
        }
        records.push(r);
    }
    let [nx, nz] = std::array::from_fn(|k| (hi[k] as i64 - lo[k] as i64 + 1) as usize);
    if nx > 65535 || nz > 65535 || nx * nz > MAX_CELLS {
        return reject("decal spatial index is too large");
    }
    let cells = |r: &Record| {
        let [x, z] = lo;
        let (a, b) = (r.lo[0], r.hi[0]);
        (r.lo[1]..=r.hi[1]).flat_map(move |j| {
            (a..=b).map(move |i| HEADER + (j - z) as usize * nx + (i - x) as usize)
        })
    };
    let start = HEADER + nx * nz;
    let mut words = vec![0u32; start];
    words[..4].copy_from_slice(&[
        lo[0] as u32,
        lo[1] as u32,
        inv.to_bits(),
        nx as u32 | (nz as u32) << 16,
    ]);
    words[5] = u32::from_le_bytes(*b"DCL1");
    // Count, prefix sum, scatter. The stable order is independent of
    // projection overlap and of which side of a cell a pixel falls on.
    for r in &records {
        for index in cells(r) {
            words[index] += 1;
            if words[index] > MAX_PER_CELL as u32 {
                return reject("too many decals in a cell");
            }
        }
    }
    let mut end = start;
    for count in &mut words[HEADER..] {
        let n = *count as usize;
        *count = end as u32;
        end += n;
    }
    if end >= 1 << 24 {
        return reject("decal index exceeds 24-bit offsets");
    }
    words.resize(end, 0);
    words.reserve_exact(records.len() * WORDS);
    for r in &records {
        let address = words.len() as u32;
        words.extend_from_slice(&r.words);
        for index in cells(r) {
            let slot = words[index];
            let i = (slot & 0xffffff) + (slot >> 24);
            words[i as usize] = address;
            words[index] += 1 << 24;
        }
    }
    Ok(words)
}
