//! Inspect only resident physical tiles. Unowned atlas memory may be undefined.
//! The raw 64 MiB atlas is borrowed for validation and never enters the archive.
use half::f16;
use serde::{Deserialize, Serialize};
const AXIS: usize = 128;
const TILE: usize = 132;
const WIDTH: usize = 4096;
const SLOTS: usize = (WIDTH / TILE) * (WIDTH / TILE);
const PAGES: usize = 8 * AXIS * AXIS;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct VirtualShadow {
    pub requested: u32,
    pub resident: u32,
    pub updated: u32,
    pub written: u32,
    pub invalid_depth: u32,
    pub invalid_mapping: u32,
    pub missing: u32,
    pub capacity: u32,
    #[serde(default)]
    pub border_pairs: u32,
    #[serde(default)]
    pub border_mismatches: u32,
}
impl VirtualShadow {
    /// Packed RGBA16F table, request bits, uint4 owners and D32 atlas.
    pub fn inspect(
        origins: [[i32; 2]; 8],
        table: &[u8],
        requests: &[u8],
        owners: &[u8],
        atlas: &[u8],
    ) -> crate::Result<Self> {
        if table.len() != PAGES * 2
            || requests.len() != PAGES / 8
            || owners.len() != SLOTS * 16
            || atlas.len() != WIDTH * WIDTH * 4
        {
            return Err("unexpected VSM readback layout".into());
        }
        let depth = |slot: usize, x: usize, y: usize| {
            let col = slot % (WIDTH / TILE) * TILE + x;
            let row = slot / (WIDTH / TILE) * TILE + y;
            let i = (row * WIDTH + col) * 4;
            f32::from_le_bytes(atlas[i..i + 4].try_into().unwrap())
        };
        let mut m = Self {
            capacity: SLOTS as u32,
            ..Self::default()
        };
        let mut seen = [false; SLOTS];
        for (page, raw) in table.as_chunks::<2>().0.iter().enumerate() {
            let requested = requests[page / 8] & (1 << (page % 8)) != 0;
            m.requested += u32::from(requested);
            let entry = f16::from_le_bytes(*raw).to_f32();
            if entry == 0. {
                m.missing += u32::from(requested);
                continue;
            }
            if !requested || !(1.0..=SLOTS as f32).contains(&entry) || entry.fract() != 0. {
                m.invalid_mapping += 1;
                continue;
            }
            let slot = entry as usize - 1;
            let level = page / (AXIS * AXIS);
            let [x, y] = origins[level];
            let owner = owners[slot * 16..][..16].as_chunks::<4>().0;
            let [l, u, v, dirty] = std::array::from_fn(|i| u32::from_le_bytes(owner[i]));
            if seen[slot]
                || dirty > 1
                || l != level as u32 + 1
                || u != (x as u32).wrapping_add((page % AXIS) as u32)
                || v != (y as u32).wrapping_add((page / AXIS % AXIS) as u32)
            {
                m.invalid_mapping += 1;
                continue;
            }
            seen[slot] = true;
            m.resident += 1;
            m.updated += dirty;
            // Compare the gutter with the neighbour's first interior texel
            // at the same level. A silhouette can round to different sides
            // of an edge, so report the ratio separately from invalid D32.
            for (stride, in_bounds) in [
                (1, !page.is_multiple_of(AXIS)),
                (AXIS, !(page / AXIS).is_multiple_of(AXIS)),
            ] {
                if !in_bounds {
                    continue;
                }
                let adjacent = f16::from_le_bytes(table.as_chunks::<2>().0[page - stride]).to_f32();
                if !(1.0..=SLOTS as f32).contains(&adjacent) || adjacent.fract() != 0. {
                    continue;
                }
                let other = adjacent as usize - 1;
                for j in 2..130 {
                    let (a, b) = if stride == 1 {
                        (depth(other, 130, j), depth(slot, 2, j))
                    } else {
                        (depth(other, j, 130), depth(slot, j, 2))
                    };
                    m.border_pairs += 1;
                    m.border_mismatches += u32::from((a - b).abs() > 0.001);
                }
            }
            let left = slot % (WIDTH / TILE) * TILE;
            let top = slot / (WIDTH / TILE) * TILE;
            for row in top..top + TILE {
                let offset = (row * WIDTH + left) * 4;
                for bytes in atlas[offset..offset + TILE * 4].as_chunks::<4>().0 {
                    let z = f32::from_le_bytes(*bytes);
                    m.invalid_depth += u32::from(!(0.0..=1.0).contains(&z));
                    m.written += u32::from(z < 1.);
                }
            }
        }
        for (used, owner) in seen.iter().zip(owners.as_chunks::<16>().0) {
            if !used && *owner != [0; 16] {
                m.invalid_mapping += 1;
            }
        }
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_only_resident_tiles_and_their_shared_edge() {
        let mut origins = [[0; 2]; 8];
        origins[7] = [-1, -2];
        let mut table = vec![0; PAGES * 2];
        let start = 7 * AXIS * AXIS;
        let mut mask = vec![0; PAGES / 8];
        mask[start / 8] = 3;
        let mut owners = vec![0; SLOTS * 16];
        for i in 0..2 {
            table[2 * (start + i)..][..2]
                .copy_from_slice(&f16::from_f32((i + 1) as f32).to_le_bytes());
            for (j, v) in [8u32, (i as u32).wrapping_sub(1), (-2i32) as u32, 1]
                .into_iter()
                .enumerate()
            {
                owners[16 * i + 4 * j..][..4].copy_from_slice(&v.to_le_bytes());
            }
        }
        let mut depth = vec![0; WIDTH * WIDTH * 4];
        depth[4 * 2 * TILE..][..4].copy_from_slice(&f32::NAN.to_le_bytes());
        let read =
            |t: &[u8], d: &[u8]| VirtualShadow::inspect(origins, t, &mask, &owners, d).unwrap();
        let m = read(&table, &depth);
        assert_eq!(
            (
                m.requested,
                m.resident,
                m.updated,
                m.invalid_depth,
                m.invalid_mapping
            ),
            (2, 2, 2, 0, 0)
        );
        assert_eq!((m.border_pairs, m.border_mismatches), (128, 0));
        depth[4 * (2 * WIDTH + 130)..][..4].copy_from_slice(&0.3f32.to_le_bytes());
        depth[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        let m = read(&table, &depth);
        assert_eq!((m.invalid_depth, m.border_mismatches), (1, 1));
        table[start * 2..][..2].copy_from_slice(&f16::from_f32(2.).to_le_bytes());
        assert!(read(&table, &depth).invalid_mapping > 0);
        table[start * 2..][..2].fill(0);
        assert_eq!(read(&table, &depth).missing, 1);
        assert!(VirtualShadow::inspect(origins, &table, &mask, &owners, &depth[1..]).is_err());
    }
}
