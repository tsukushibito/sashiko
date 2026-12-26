//! Fixed-size physical pool for the two site maps and the UV1 chart.
//! Tile indices follow UV0 (+X, -Z). Rows inside a chart still follow +Z.
use super::{
    Result, TerrainDetail, View,
    chart::Chart,
    textures::{Baked, Texture},
};
use sashiko_asset::vt::PageKey;
use sashiko_renderer_pbr::core::graph::ImageDesc;
use std::path::Path;

mod archive;
mod compact;
pub(in crate::landscape::render) use compact::apron_width;
mod upload;
use archive::{Archive, Tile, Worker};
#[cfg(test)]
mod tests;

const COLS: usize = 6;
const ROWS: usize = 4;
const SLOTS: usize = COLS * ROWS;
const WINDOW: usize = 4;
const DIRECTORY: usize = 64;
const MIP: u8 = 9; // At 960 texels/m a mip 9 page covers exactly 64 m.
pub(super) const TRANSFER: usize = 3 << 20;
type Key = [usize; 2];

#[derive(Clone, Copy, Debug)]
struct Layout {
    n: usize,
    cells: usize,
    small: usize,
    height: usize,
}

impl Layout {
    fn new(detail: &TerrainDetail) -> Result<Self> {
        let g = detail.base().grid();
        let mm = g.spec().spacing_mm as usize;
        let [w, h] = g.dimensions().map(|s| s - 1);
        let cells = 64000 / mm;
        if w != h
            || !(8..=128).contains(&cells)
            || !cells.is_power_of_two()
            || cells * mm != 64000
            || !w.is_multiple_of(cells)
        {
            return Err("streamed ground requires a square 0.5, 1, 2, 4 or 8 m lattice".into());
        }
        let n = w / cells;
        if !(WINDOW..=DIRECTORY).contains(&n) {
            return Err("streamed ground requires 4 to 64 tiles per axis".into());
        }
        // Count local fan blocks before allocating. Never allocate an
        // unbounded chart for the entire terrain to split it afterwards.
        let mut counts = vec![0usize; n * n];
        for j in 0..h {
            for i in 0..w {
                if detail.cell([i, j]).unwrap().1.len() > 2 {
                    counts[i / cells + j / cells * n] += 1;
                }
            }
        }
        let blocks = counts.into_iter().max().unwrap();
        let height = cells + 1 + 9 * blocks.div_ceil((cells + 1) / 9);
        let layout = Self {
            n,
            cells,
            small: cells * (1..=4).rev().find(|k| n.is_multiple_of(4 * k)).unwrap_or(1),
            height,
        };
        let [x, y] = layout.chart_size();
        if y > 16384 || x * y * 16 > 128 << 20 {
            return Err("streamed ground chart pool exceeds its budget".into());
        }
        Ok(layout)
    }
    fn pitch(self) -> usize {
        self.cells * 4 + 2
    }
    fn size(self) -> Key {
        [
            COLS * self.pitch(),
            ROWS * self.pitch() + 4 * self.small + DIRECTORY + 1,
        ]
    }
    fn chart_size(self) -> Key {
        [COLS * (self.cells + 1), ROWS * self.height + self.small + 1]
    }
    fn mask_bytes(self) -> usize {
        4 * self.pitch().pow(2)
    }
    fn max_bytes(self) -> usize {
        2 * self.mask_bytes() + 16 * (self.cells + 1) * self.height
    }
    fn coord(self, slot: usize) -> Key {
        [slot % COLS, slot / COLS]
    }
    fn dir(self, [x, y]: Key) -> Key {
        [x, self.size()[1] - 1 - DIRECTORY + y]
    }
    fn window(self, view: View, moving: bool) -> Window {
        // The camera's tile and all eight neighbours cover at least
        // 64 m in every direction (up to the terrain edge). Keep spare
        // slots for the return trip. At rest allow a wider halo.
        let side = if moving { WINDOW - 1 } else { WINDOW };
        let origin = view.uv.map(|v| {
            let t = v * self.n as f32;
            let center = if moving { t.floor() } else { t.round() };
            (center as usize)
                .saturating_sub(side / 2)
                .min(self.n - side)
        });
        Window { origin, side }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Window {
    origin: Key,
    side: usize,
}

impl Window {
    fn keys(self) -> impl Iterator<Item = Key> {
        let [x, y] = self.origin;
        (y..y + self.side).flat_map(move |j| (x..x + self.side).map(move |i| [i, j]))
    }

    fn contains(self, [x, y]: Key) -> bool {
        let [a, b] = self.origin;
        (a..a + self.side).contains(&x) && (b..b + self.side).contains(&y)
    }
}

// One bit per virtual tile, including the largest supported world.
struct TileSet([u64; DIRECTORY]);

impl TileSet {
    fn contains(&self, [x, y]: Key) -> bool {
        self.0[y] & (1 << x) != 0
    }

    fn insert(&mut self, [x, y]: Key) {
        self.0[y] |= 1 << x;
    }

    fn remove(&mut self, [x, y]: Key) {
        self.0[y] &= !(1 << x);
    }
}

fn blit(dst: &mut [u8], stride: usize, [x, y]: Key, bytes: usize, src: &[u8], pitch: usize) {
    let at = (x + y * stride) * bytes;
    for (i, row) in src.chunks_exact(pitch * bytes).enumerate() {
        let start = at + i * stride * bytes;
        dst[start..start + row.len()].copy_from_slice(row);
    }
}

// Preserve the low-frequency cover *weights*, not the winning material.
fn overview(input: &[u8], side: usize, step: usize) -> Vec<u8> {
    let low = side / step;
    let mut result = vec![0; 4 * low * low];
    for y in 0..low {
        for x in 0..low {
            let mut sum = [0usize; 4];
            for j in y * step..(y + 1) * step {
                let at = 4 * (j * side + x * step);
                for pixel in input[at..at + 4 * step].as_chunks::<4>().0 {
                    for (a, b) in sum.iter_mut().zip(pixel) {
                        *a += usize::from(*b)
                    }
                }
            }
            let at = 4 * (x + y * low);
            result[at..at + 4]
                .copy_from_slice(&sum.map(|a| ((a + step * step / 2) / (step * step)) as u8));
        }
    }
    result
}

#[derive(Debug, Default, Clone, Copy)]
pub struct GroundSourceStats {
    /// Published tiles, including the initial window.
    pub resident: usize,
    /// Both GPU masks, including padding, overview and directory. UV1 is
    /// accounted for by GroundPageStats::chart_bytes.
    pub site_bytes: usize,
    /// Capacity of the one reusable CPU read buffer.
    pub staging_bytes: usize,
    /// Successful publications after warmup.
    pub loaded: u64,
    pub evicted: u64,
    /// Reads whose tiles were no longer needed before publication.
    pub discarded: u64,
    /// Bytes submitted after warmup, including changes to the directory.
    pub transferred: u64,
    /// Fine page requests skipped because at least one source tile was missing.
    pub blocked_requests: u64,
    /// Source submissions deferred due to queue capacity.
    pub deferred: u64,
    pub failed: u64,
}

pub(super) struct Sources {
    layout: Layout,
    slots: [Option<Key>; SLOTS],
    cursor: usize,
    settled: Option<Window>,
    // Mirror only accepted directory writes, including split charts.
    resident: TileSet,
    // Accumulate missing inputs across the complete prediction. Keep
    // this set while the camera is still and the file worker catches up.
    missing: TileSet,
    worker: Worker,
    job: Option<Tile>,
    reading: bool,
    pub last_bytes: u64,
    failed: Vec<bool>,
    pub stats: GroundSourceStats,
}

impl Sources {
    pub(super) fn resolution(&self) -> u32 {
        (self.layout.cells * self.layout.n) as u32
    }
    pub fn prepare(
        path: &Path,
        detail: &TerrainDetail,
        baked: &mut Baked,
        view: View,
        atlas: Option<(
            &crate::landscape::TerrainRuntime,
            &crate::landscape::TerrainAtlas,
        )>,
    ) -> Result<(Self, [Texture; 2], Chart)> {
        let (l, mut archive) = if let Some((ground, atlas)) = atlas {
            compact::archive(path, ground, atlas)?
        } else {
            let l = Layout::new(detail)?;
            (l, Archive::cook(path, detail, baked, l)?)
        };
        if !archive.apron.is_empty() {
            baked.apply_apron(&archive.apron)?;
            archive.apron = Vec::new();
        }
        let [w, h] = l.size();
        let base_cells = detail.base().grid().dimensions()[0] - 1;
        let step = base_cells / l.small;
        let images = [&mut baked.habitat, &mut baked.extra];
        let mut sites = images.map(|input| {
            if step > 1 {
                *input = overview(input, base_cells * 4, step);
            }
            let mut data = vec![0; 4 * w * h];
            blit(&mut data, w, [0, ROWS * l.pitch()], 4, input, l.small * 4);
            data[4 * w * (h - 1)] = l.n as u8;
            Texture {
                desc: ImageDesc::rgba8(w as u32, h as u32),
                data,
            }
        });
        let [cw, ch] = l.chart_size();
        let mut chart = Chart {
            desc: ImageDesc::rgba32_float(cw as u32, ch as u32),
            data: vec![0; 16 * cw * ch],
        };
        let grid = detail.base().grid();
        for j in 0..=l.small {
            for i in 0..=l.small {
                let uv = super::super::geometry::grain_chart(grid.world([i * step, j * step]));
                let at = 16 * (i + (ROWS * l.height + j) * cw);
                chart.data[at..at + 8].copy_from_slice(uv.map(f32::to_le_bytes).as_flattened());
            }
        }
        let mut job = Tile::new(l);
        let mut slots = [None; SLOTS];
        let mut resident = TileSet([0; DIRECTORY]);
        let window = l.window(view, false);
        for (slot, key) in window.keys().enumerate() {
            job.key = key;
            archive.read(&mut job)?;
            let [x, y] = l.coord(slot);
            for (image, src) in sites.iter_mut().zip(job.masks(l)) {
                blit(
                    &mut image.data,
                    w,
                    [x * l.pitch(), y * l.pitch()],
                    4,
                    src,
                    l.pitch(),
                );
            }
            blit(
                &mut chart.data,
                cw,
                [x * (l.cells + 1), y * l.height],
                16,
                job.chart(l),
                l.cells + 1,
            );
            let [a, b] = l.dir(key);
            sites[0].data[4 * (a + b * w)] = (slot + 1) as u8;
            slots[slot] = Some(key);
            resident.insert(key);
        }
        job.len = 0;
        let stats = GroundSourceStats {
            resident: WINDOW * WINDOW,
            site_bytes: 8 * w * h,
            staging_bytes: l.max_bytes() + archive.decode_bytes(),
            ..Default::default()
        };
        Ok((
            Self {
                layout: l,
                slots,
                cursor: WINDOW * WINDOW,
                settled: Some(window),
                resident,
                missing: TileSet([0; DIRECTORY]),
                worker: Worker::start(archive)?,
                job: Some(job),
                reading: false,
                last_bytes: 0,
                failed: vec![false; l.n * l.n],
                stats,
            },
            sites,
            chart,
        ))
    }

    pub fn begin_requests(&mut self) {
        self.missing.0.fill(0);
        // A turn in place can expose new inputs inside the same window.
        // Moving windows are always prefetched in full.
        if self.settled.is_some_and(|w| w.side == WINDOW) {
            self.settled = None;
        }
    }

    // Below mip 9 all page edges align with or lie inside one tile. The
    // four-texel gutters can touch one neighbour on either axis.
    // Record all missing tiles, returning true only if the entire page
    // can be generated from the currently published inputs.
    pub fn request(&mut self, key: PageKey) -> bool {
        if key.mip >= MIP {
            return true;
        }
        let span = 1usize << (MIP - key.mip);
        let ranges = key.xy.map(|i| {
            let p = i as usize;
            p.saturating_sub(1) / span..=((p + 1) / span).min(self.layout.n - 1)
        });
        let [xs, ys] = ranges;
        let mut ready = true;
        for y in ys {
            for x in xs.clone() {
                if !self.resident.contains([x, y]) {
                    self.missing.insert([x, y]);
                    ready = false;
                }
            }
        }
        ready
    }
}
