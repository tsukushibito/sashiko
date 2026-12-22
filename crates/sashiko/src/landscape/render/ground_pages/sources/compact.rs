//! Paged terrain stores only the grid controls. A one-site halo supports
//! bilinear borders on the GPU masks. The worker expands a single page
//! without re-running geology, rock contact or cover rules.
use super::{Archive, Layout, Path, Result, Tile};
use crate::landscape::{atlas::NEAR_SIDE, render::geometry::mineral};
use crate::{
    asset::{Digest, terrain::atlas::Sector},
    landscape::{TerrainAtlas, TerrainRuntime, render::geometry::grain_chart},
    terrain::{
        GroundCover, RockField, RockKind, TerrainSnapshot, TileId,
        atlas::{AtlasLayout, DETAIL_CELLS, OVERVIEW_CELLS},
    },
};
use std::{collections::BTreeMap, io};
#[cfg(test)]
mod tests;

const N: usize = DETAIL_CELLS as usize;
const W: usize = N + 3;
const STRIDE: usize = 8;
const PACKED: usize = W * W * STRIDE;
const PITCH: usize = 4 * N + 2;

fn layout(n: usize) -> Layout {
    Layout {
        n,
        cells: N,
        small: n * OVERVIEW_CELLS as usize,
        height: N + 1,
    }
}

fn revision(ground: &TerrainRuntime, atlas: &TerrainAtlas) -> Result<Digest> {
    let mut key = b"sashiko/terrain/atlas-ground/4".to_vec();
    key.extend(atlas.index().revision().to_bytes());
    key.extend(serde_json::to_vec(&ground.habitat.palette)?);
    Ok(Digest::of(&key))
}

fn plan(atlas: &TerrainAtlas) -> (Layout, Decoder) {
    let grid = atlas.index().layout();
    let l = layout(usize::from(grid.side()));
    let decoder = Decoder {
        grid,
        width: apron_width(atlas),
        input: vec![0; PACKED].into_boxed_slice(),
    };
    (l, decoder)
}

impl TerrainRuntime {
    /// Offline cook for the published revision and the active palette.
    /// Distribute the returned file in the ground source directory. A
    /// game opening it reads only the index and the initial view.
    pub fn bake_ground_sources(&self, path: &Path) -> Result<std::path::PathBuf> {
        let atlas = self
            .atlas
            .as_ref()
            .ok_or("ground source bake requires a terrain atlas")?
            .source();
        let (l, decoder) = plan(atlas);
        let id = revision(self, atlas)?;
        let mut baker = Baker {
            ground: self,
            atlas,
            ring: BTreeMap::new(),
        };
        Archive::publish(path, id, l, Some(decoder), |[x, y], data, apron| {
            baker.pack([x as u16, (l.n - 1 - y) as u16], data, apron)
        })?;
        Ok(path.join(format!("{id}.ground")))
    }
}

pub(super) fn archive(
    path: &Path,
    ground: &TerrainRuntime,
    atlas: &TerrainAtlas,
) -> Result<(Layout, Archive)> {
    let (l, decoder) = plan(atlas);
    let cache = Archive::open(path, revision(ground, atlas)?, l, Some(decoder))?;
    Ok((l, cache))
}

/// Read each sector at most once during a complete cache bake. Call in
/// mask order (+X, -Z). Cached opens never populate the rolling rows.
struct Baker<'a> {
    ground: &'a TerrainRuntime,
    atlas: &'a TerrainAtlas,
    ring: BTreeMap<TileId, Sector>,
}

impl Baker<'_> {
    fn pack(&mut self, id: TileId, data: &mut Vec<u8>, apron: &mut [u8]) -> Result<()> {
        let layout = self.atlas.index().layout();
        let first = id.map(|i| i.saturating_sub(1));
        let size = std::array::from_fn(|k| (id[k] + 2).min(layout.side()) - first[k]);
        let grid = layout.window(first, size)?;
        let base = [0, 1].map(|k| usize::from(id[k] - first[k]) * N);
        let [x0, z0] = grid.world(base);
        if id[0] == 0 {
            self.ring.retain(|p, _| p[1] <= id[1] + 1);
        }
        let mut blocks = Vec::new();
        let mut rocks = Vec::new();
        for [x, z] in grid.tiles() {
            let at = [x + first[0], z + first[1]];
            if let std::collections::btree_map::Entry::Vacant(e) = self.ring.entry(at) {
                e.insert(self.atlas.read(at)?);
            }
            let p = &self.ring[&at];
            blocks.push(p.tile().clone());
            rocks.extend(
                p.rocks()
                    .iter()
                    .filter(|r| {
                        if r.kind == RockKind::Scree {
                            return false;
                        }
                        let p = r.pose.center;
                        let limit = r.pose.size.length() + 34.;
                        (p.x() - x0 - 32.).abs().max((p.z() - z0 - 32.).abs()) <= limit
                    })
                    .copied(),
            );
        }
        let bed = TerrainSnapshot::from_tiles(grid, 1, blocks)?;
        let contact = self.ground.rocks.as_ref().map(|field| {
            RockField {
                library: field.library.clone(),
                instances: rocks,
                mineral_surface: field.mineral_surface,
            }
            .contacts(&bed)
        });
        let [w, h] = grid.dimensions();
        let sample = |[a, b]: [usize; 2]| {
            let k = [
                (a / N).min(usize::from(size[0]) - 1),
                (b / N).min(usize::from(size[1]) - 1),
            ];
            let page = &self.ring[&[k[0] as u16 + first[0], k[1] as u16 + first[1]]];
            page.sites()
                .map(|s| s[(b - k[1] * N) * (N + 1) + a - k[0] * N])
        };
        // Twelve sites cover the maximum run of the debris field, the
        // halo of the filtered masks and the centred coarse filter.
        let start = base.map(|p| p.saturating_sub(12));
        let span = [0, 1].map(|k| (base[k] + N + 13).min([w, h][k]) - start[k]);
        let contacts = contact.as_deref().unwrap_or_default();
        let deposits = if self
            .ground
            .rocks
            .as_ref()
            .is_some_and(|r| r.mineral_surface)
            && sample(base).is_some()
        {
            mineral::apron_region(
                grid,
                start,
                span,
                |p| sample(p).expect("atlas has a complete geology layer"),
                |[x, z]| contacts[z * w + x] == 255,
            )
        } else {
            Vec::new()
        };
        let talus = |a: usize, b: usize| {
            let k = (b - start[1]) * span[0] + a - start[0];
            deposits
                .get(k)
                .copied()
                .unwrap_or_else(|| contacts.get(b * w + a).copied().unwrap_or_default())
        };
        if !apron.is_empty() {
            let width = apron_width(self.atlas);
            let n = width / usize::from(layout.side());
            let step = N / n;
            for j in 0..n {
                for i in 0..n {
                    let [x, z] = [base[0] + i * step, base[1] + j * step];
                    let u = usize::from(id[0]) * n + i;
                    let v = width - 1 - (usize::from(id[1]) * n + j);
                    // Conservative coverage. Each bilinear tap at the
                    // material boundary sees the same crushed granite.
                    let mut value = 0;
                    for row in z..=z + step {
                        for column in x..=x + step {
                            value = value.max(talus(column, row));
                        }
                    }
                    apron[v * width + u] = value;
                }
            }
        }
        let map = self.ground.pools.map();
        let palette = &self.ground.habitat.palette;
        for j in 0..W {
            for i in 0..W {
                let a = (base[0] + i).saturating_sub(1).min(w - 1);
                let b = (base[1] + j).saturating_sub(1).min(h - 1);
                let at = [a, b];
                let [x, z] = grid.world(at);
                let site = sample(at);
                let sample = bed.vertex(at);
                let apron = f32::from(talus(a, b)) / 255.;
                let (bank, compact) = site.map_or((0., 0.), |s| (s.bank, s.road));
                let cover = GroundCover::at(&bed, map, at, bank, palette);
                let amount = (1. - apron) * (1. - compact);
                data.extend(cover.0.map(|v| (v * amount * 255. + 0.5) as u8));
                // Keep the chart phase in world coordinates across all
                // owners, including the duplicate row on the far side.
                let phase = crate::landscape::cover_phase(x, z);
                let variation = super::super::textures::surface_patch(
                    ((usize::from(first[0]) * N + a) * 4) as f32,
                    ((usize::from(layout.side() - first[1]) * N - b) * 4) as f32,
                );
                let water = if sample.river_depth > 0. {
                    1.
                } else {
                    bank * 0.38
                };
                data.extend([
                    (140. + variation as f32 * (70. / 127.)) as u8,
                    (128. + phase * 116.) as u8,
                    (water * 255. + 0.5) as u8,
                ]);
            }
        }
        debug_assert_eq!(data.len(), PACKED);
        Ok(())
    }
}

/// One scalar per half-metre cell, or one per metre beyond 2048 m.
/// Small maps already have the full mask in their resident substrate.
pub(in crate::landscape::render) fn apron_width(atlas: &TerrainAtlas) -> usize {
    let n = atlas.index().layout().side();
    if n <= NEAR_SIDE || !atlas.index().rocks().is_some_and(|r| r.mineral_surface) {
        return 0;
    }
    usize::from(n) * if n <= 32 { N } else { N / 2 }
}

pub(super) struct Decoder {
    width: usize,
    pub(super) input: Box<[u8]>,
    grid: AtlasLayout,
}

impl Decoder {
    pub(super) fn apron_len(&self) -> usize {
        self.width * self.width
    }

    pub(super) fn unpack(&self, tile: &mut Tile) -> io::Result<()> {
        let [x, y] = tile.key;
        let n = usize::from(self.grid.side());
        let id = [x as u16, (n - 1 - y) as u16];
        let grid = self.grid.window(id, [1, 1]).map_err(io::Error::other)?;
        let l = layout(n);
        let (masks, chart) = tile.bytes.split_at_mut(2 * l.mask_bytes());
        let (a, b) = masks.split_at_mut(l.mask_bytes());
        let samples = self.input.as_chunks::<STRIDE>().0;
        // Texel centres at -1/8, 1/8, 3/8 ... 128+1/8 in cell units.
        let step = |i: usize| ((2 * i).div_ceil(8), ((2 * i + 7) % 8) as u16);
        for y in 0..PITCH {
            let (j, v) = step(PITCH - 1 - y);
            for x in 0..PITCH {
                let (i, u) = step(x);
                let s = i + j * W;
                let pixel = 4 * (x + y * PITCH);
                let mut channel = [0u8; 8];
                for (k, out) in channel.iter_mut().enumerate() {
                    let row = |p: usize| {
                        u16::from(samples[p][k]) * (8 - u) + u16::from(samples[p + 1][k]) * u
                    };
                    *out = ((row(s) * (8 - v) + row(s + W) * v + 32) / 64) as u8;
                }
                a[pixel..pixel + 4].copy_from_slice(&channel[..4]);
                b[pixel..pixel + 4].copy_from_slice(&channel[4..]);
            }
        }
        for j in 0..=N {
            for i in 0..=N {
                let uv = grain_chart(grid.world([i, j]));
                let at = 16 * (i + j * (N + 1));
                chart[at..at + 8].copy_from_slice(uv.map(f32::to_le_bytes).as_flattened());
                chart[at + 8..at + 16].fill(0);
            }
        }
        tile.len = tile.bytes.len();
        Ok(())
    }
}
