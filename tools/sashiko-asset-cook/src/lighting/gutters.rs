use super::{Entry, Error, tiles::TileGroups};
use crate::store::Scratch;
use sashiko_lighting_bake::{SurfaceBake, SurfaceLayout};
use sashiko_renderer::pbr::SurfacePageRecord;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
};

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

// Only pages with adjacent continuous terrain tiles need to outlive the bake
// callback. Stage those on disk and keep their chart addresses in memory.
struct TerrainPages {
    scratch: Option<Scratch>,
    neighbors: HashMap<usize, Vec<(usize, [i32; 2])>>,
    charts: HashMap<usize, Chart>,
}

impl TerrainPages {
    fn new(dir: &Path, tiles: &TileGroups) -> Result<Self, Error> {
        let mut neighbors = HashMap::<_, Vec<_>>::new();
        for (&(group, x, z), &id) in tiles {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if [dx, dz] != [0, 0]
                        && let Some(&source) = tiles.get(&(group, x + dx, z + dz))
                    {
                        neighbors.entry(id).or_default().push((source, [dx, dz]));
                    }
                }
            }
        }
        let scratch = (!neighbors.is_empty())
            .then(|| Scratch::new(dir))
            .transpose()?;
        Ok(Self {
            scratch,
            neighbors,
            charts: HashMap::new(),
        })
    }

    fn stage(
        &mut self,
        page: usize,
        record: &SurfacePageRecord,
        bytes: &[u8],
        entries: &[Entry],
    ) -> Result<bool, Error> {
        let Some(scratch) = &self.scratch else {
            return Ok(false);
        };
        let mut pending = false;
        let header = value(bytes, 8) as usize;
        for (slot, &id) in record.placements().iter().enumerate() {
            let id = id as usize;
            if !self.neighbors.contains_key(&id) {
                continue;
            }
            let row = 16 + 32 * slot;
            let e = &entries[id];
            self.charts.insert(
                id,
                Chart {
                    page,
                    origin: [
                        header + value(bytes, row) as usize,
                        header + value(bytes, row + 8) as usize,
                    ],
                    pitch: [
                        value(bytes, row + 4) as usize,
                        value(bytes, row + 12) as usize,
                    ],
                    size: e.extent.map(|n| n as i32),
                    min: [e.min[0], e.min[2]],
                    max: [e.max[0], e.max[2]],
                },
            );
            pending = true;
        }
        if pending {
            fs::write(scratch.0.join(page.to_string()), bytes)?;
        }
        Ok(pending)
    }

    fn stitch(
        &self,
        page: usize,
        record: SurfacePageRecord,
    ) -> Result<(SurfacePageRecord, Vec<u8>), Error> {
        // A staged page was written only when scratch exists.
        let scratch = &self.scratch.as_ref().unwrap().0;
        let mut bytes = fs::read(scratch.join(page.to_string()))?;
        let mut sources = BTreeMap::<_, Vec<_>>::new();
        for &id in record.placements() {
            let id = id as usize;
            let Some(&dest) = self.charts.get(&id) else {
                continue;
            };
            for &(source, direction) in &self.neighbors[&id] {
                if let Some(&src) = self.charts.get(&source) {
                    sources
                        .entry(src.page)
                        .or_default()
                        .push((dest, src, direction));
                }
            }
        }
        // Read each immutable neighbor page once per destination. Same-page
        // samples always come from the interior; writes only touch the border.
        for (source_page, seams) in sources {
            let source = (source_page != page)
                .then(|| fs::read(scratch.join(source_page.to_string())))
                .transpose()?;
            for (dest, src, direction) in seams {
                let ranges = std::array::from_fn::<_, 2, _>(|axis| match direction[axis] {
                    -1 => -1..=-1,
                    0 => 0..=dest.size[axis] - 1,
                    _ => dest.size[axis]..=dest.size[axis],
                });
                for y in ranges[1].clone() {
                    for x in ranges[0].clone() {
                        let world = std::array::from_fn(|i| {
                            dest.min[i]
                                + ([x, y][i] as f32 + 0.5) * (dest.max[i] - dest.min[i])
                                    / dest.size[i] as f32
                        });
                        for side in 0..2 {
                            let Some(color) =
                                src.sample(side, world, source.as_deref().unwrap_or(&bytes))
                            else {
                                continue;
                            };
                            let at = dest.address(side, x, y);
                            for (i, v) in color.into_iter().enumerate() {
                                bytes[at + i * 4..at + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
                            }
                        }
                    }
                }
            }
        }
        let record = SurfacePageRecord::from_texels(
            1,
            record.extent(),
            record.placements().to_vec(),
            &bytes,
        )?;
        Ok((record, bytes))
    }
}

pub(super) fn bake_pages<T>(
    dir: &Path,
    layout: &SurfaceLayout<'_>,
    bake: SurfaceBake<'_, 1>,
    tiles: &TileGroups,
    entries: &[Entry],
    mut save: impl FnMut(SurfacePageRecord, Vec<u8>) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    enum Page<T> {
        Saved(T),
        Pending(SurfacePageRecord),
    }
    let mut terrain = TerrainPages::new(dir, tiles)?;
    let selected: Vec<_> = (0..layout.gpu_page_count()).collect();
    let mut pages = Vec::with_capacity(selected.len());
    let mut progress = std::time::Instant::now();
    layout.bake_gpu_pages(bake, &selected, |page, record, bytes| {
        pages.push(if terrain.stage(page, &record, &bytes, entries)? {
            Page::Pending(record)
        } else {
            Page::Saved(save(record, bytes)?)
        });
        if progress.elapsed().as_secs() >= 30 {
            eprintln!("Baked surface pages: {}/{}", pages.len(), selected.len());
            progress = std::time::Instant::now();
        }
        Ok(())
    })?;
    pages
        .into_iter()
        .enumerate()
        .map(|(page, state)| match state {
            Page::Saved(result) => Ok(result),
            Page::Pending(record) => {
                let (record, bytes) = terrain.stitch(page, record)?;
                save(record, bytes)
            }
        })
        .collect()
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
        let scratch = Scratch::new(&std::env::temp_dir())?;
        let isolated = TileGroups::from([((0, 0, 0), 0)]);
        let mut terrain = TerrainPages::new(&scratch.0, &isolated)?;
        assert!(!terrain.stage(0, &images[0].0, &images[0].1, &entries)?);
        assert!(!scratch.0.join("scratch").exists());
        let mut terrain = TerrainPages::new(&scratch.0, &tiles)?;
        for (page, (record, bytes)) in images.iter().enumerate() {
            assert!(terrain.stage(page, record, bytes, &entries)?);
        }
        let images = images
            .into_iter()
            .enumerate()
            .map(|(page, (record, _))| terrain.stitch(page, record))
            .collect::<Result<Vec<_>, _>>()?;
        let sample = |x: usize, z: usize| value(&images[0].1, (3 + x + 6 * z) * 16);
        assert_eq!(
            [sample(4, 4), sample(5, 4), sample(4, 5), sample(5, 5)],
            [1., 2., 3., 4.]
        );
        assert_ne!(images[0].0.sha256(), &old);
        Ok(())
    }
}
