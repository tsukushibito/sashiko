use super::{Entry, Error};
use sashiko_renderer::pbr::SurfacePageRecord;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy)]
struct Chart {
    page: usize,
    origin: [usize; 2],
    pitch: [usize; 2],
    size: [i32; 2],
    min: [f32; 2],
    max: [f32; 2],
}
impl Chart {
    fn address(self, side: usize, x: i32, y: i32) -> usize {
        (self.origin[side] as i64 + i64::from(x) + i64::from(y) * self.pitch[side] as i64) as usize
            * 16
    }
    fn sample(self, side: usize, world: [f32; 2], image: &[u8]) -> Option<[f32; 4]> {
        if !(0..2).all(|i| {
            world[i] >= self.min[i] && world[i] <= self.max[i] && self.max[i] > self.min[i]
        }) {
            return None;
        }
        let xy: [f32; 2] = std::array::from_fn(|i| {
            (((world[i] - self.min[i]) / (self.max[i] - self.min[i])) * self.size[i] as f32 - 0.5)
                .clamp(0., (self.size[i] - 1) as f32)
        });
        let mut color = [0.; 3];
        for j in 0..2 {
            for i in 0..2 {
                let at = self.address(
                    side,
                    (xy[0] as i32 + i).min(self.size[0] - 1),
                    (xy[1] as i32 + j).min(self.size[1] - 1),
                );
                let weight = (1. - (xy[0].fract() - i as f32).abs())
                    * (1. - (xy[1].fract() - j as f32).abs());
                for (c, v) in color.iter_mut().enumerate() {
                    *v += weight * value(image, at + 4 * c);
                }
            }
        }
        // Keep a coherent set of direction bits from the nearest interior sample.
        let nearest = self.address(side, xy[0].round() as i32, xy[1].round() as i32);
        Some([color[0], color[1], color[2], value(image, nearest + 12)])
    }
}
fn value(data: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

/// The shader samples the one-texel border on both sides of a tile edge.
/// Read only interior texels so the result is independent of page order.
pub(super) fn stitch(
    images: &mut [(SurfacePageRecord, Vec<u8>)],
    tiles: &BTreeMap<(usize, i32, i32), usize>,
    entries: &[Entry],
) -> Result<(), Error> {
    if tiles.is_empty() {
        return Ok(());
    }
    let tile_ids: HashSet<_> = tiles.values().copied().collect();
    let mut charts = HashMap::new();
    for (page, (record, data)) in images.iter().enumerate() {
        let header = value(data, 8) as usize;
        for (n, &id) in record.placements().iter().enumerate() {
            let id = id as usize;
            if !tile_ids.contains(&id) {
                continue;
            }
            let row = 16 + 32 * n;
            let e = &entries[id];
            charts.insert(
                id,
                Chart {
                    page,
                    origin: [
                        header + value(data, row) as usize,
                        header + value(data, row + 8) as usize,
                    ],
                    pitch: [
                        value(data, row + 4) as usize,
                        value(data, row + 12) as usize,
                    ],
                    size: e.extent.map(|n| n as i32),
                    min: [e.min[0], e.min[2]],
                    max: [e.max[0], e.max[2]],
                },
            );
        }
    }
    let mut changed = HashSet::new();
    for (&(group, tx, tz), id) in tiles {
        let Some(&dest) = charts.get(id) else {
            continue;
        };
        let [w, h] = dest.size;
        let border = (-1..=w)
            .flat_map(|x| [(x, -1), (x, h)])
            .chain((0..h).flat_map(|y| [(-1, y), (w, y)]));
        for (x, y) in border {
            let dx = i32::from(x == w) - i32::from(x < 0);
            let dz = i32::from(y == h) - i32::from(y < 0);
            let Some(&src) = tiles
                .get(&(group, tx + dx, tz + dz))
                .and_then(|id| charts.get(id))
            else {
                continue;
            };
            let world = std::array::from_fn(|i| {
                dest.min[i]
                    + ([x, y][i] as f32 + 0.5) * (dest.max[i] - dest.min[i]) / dest.size[i] as f32
            });
            for side in 0..2 {
                let Some(color) = src.sample(side, world, &images[src.page].1) else {
                    continue;
                };
                let at = dest.address(side, x, y);
                for (i, v) in color.into_iter().enumerate() {
                    images[dest.page].1[at + i * 4..at + i * 4 + 4]
                        .copy_from_slice(&v.to_le_bytes());
                }
                changed.insert(dest.page);
            }
        }
    }
    for i in changed {
        let (record, data) = &mut images[i];
        *record =
            SurfacePageRecord::from_texels(1, record.extent(), record.placements().to_vec(), data)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_and_corner_texels_follow_neighbours_across_pages_and_densities() -> Result<(), Error> {
        let mut images = Vec::new();
        let mut entries = Vec::new();
        let mut tiles = BTreeMap::new();
        for (id, (x, z, size)) in [(0, 0, 4), (1, 0, 8), (0, 1, 4), (1, 1, 8)]
            .into_iter()
            .enumerate()
        {
            let pitch = size + 2;
            let start = pitch + 1;
            let mut words = vec![[0.; 4]; 3 + pitch * pitch];
            words[0] = [1., 1., 3., 0.];
            words[1] = [start as f32, pitch as f32, start as f32, pitch as f32];
            words[2] = [size as f32, size as f32, 0., 0.];
            for row in 0..size {
                for col in 0..size {
                    words[3 + start + row * pitch + col] = [(id + 1) as f32; 4];
                }
            }
            let bytes: Vec<_> = words
                .iter()
                .flatten()
                .flat_map(|n| n.to_le_bytes())
                .collect();
            let record = SurfacePageRecord::from_texels(
                1,
                [words.len() as u32, 1],
                vec![id as u32],
                &bytes,
            )?;
            images.push((record, bytes));
            tiles.insert((0, x, z), id);
            entries.push(Entry {
                placement: id,
                source_placement: 0,
                back_lightmap: false,
                terrain_tile: Some([x, z]),
                min: [x as f32, 0., z as f32],
                max: [(x + 1) as f32, 0., (z + 1) as f32],
                method: "lightmap",
                multiplier: 1.,
                extent: [size as u32; 2],
                issue: None,
            });
        }
        let old = *images[0].0.sha256();
        stitch(&mut images, &tiles, &entries)?;
        let sample = |x: usize, z: usize| value(&images[0].1, (3 + x + 6 * z) * 16);
        assert_eq!(
            [sample(4, 4), sample(5, 4), sample(4, 5), sample(5, 5)],
            [1., 2., 3., 4.]
        );
        assert_ne!(images[0].0.sha256(), &old);
        Ok(())
    }
}
