use super::*;
use crate::terrain::{GrassOverride, Meadow, TerrainGrid};

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Site {
    pub kind: u8,
    pub fill: u8,
    pub height: u8,
}
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Cell {
    pub center: Vec3,
    pub gradient: [f32; 2],
    pub sites: [Site; 16],
    pub turn: usize,
    pub main: Site,
}
#[derive(Clone, Default)]
pub(in crate::landscape::render) struct Field {
    pub(super) cells: Vec<Cell>,
    pub(super) origin: [f32; 2],
    pub(super) gpu: Option<std::sync::Arc<ManagedImage>>,
    pub(super) dim: [usize; 2],
    layout: Option<Meadow>,
    placement_start: usize,
    pub(in crate::landscape::render) far: Vec<u8>,
}
fn random(x: i32, z: i32, seed: u32) -> u32 {
    let k = (x as u32).wrapping_mul(0xa24baed5) ^ (z as u32).wrapping_mul(0xb543d39d) ^ seed;
    let k = (k ^ (k >> 16)).wrapping_mul(0x7feb352d);
    let k = (k ^ (k >> 15)).wrapping_mul(0x846ca68b);
    k ^ (k >> 16)
}
// Inverse of the quarter turn applied to the mesh, including the
// footprint and adjacent parts of the same authored stand.
pub(super) fn rotate(x: usize, z: usize, n: usize, turn: usize) -> [usize; 2] {
    let (x, z) = (x % n, z % n);
    match turn {
        0 => [x, z],
        1 => [n - 1 - z, x],
        2 => [n - 1 - x, n - 1 - z],
        _ => [z, n - 1 - x],
    }
}
// Keep clumps fixed to the world. Reusing the same scalar for every
// sub-site in a metre avoids isolated tall shoots among the short grass.
fn patch(p: [f32; 2], size: f32, seed: u32) -> f32 {
    let sample = |frequency: f32, stream| {
        let q = p.map(|v| v / size * frequency);
        let [x, z] = q.map(|v| v.floor() as i32);
        let [u, v] = q.map(|v| {
            let t = v - v.floor();
            t * t * (3. - 2. * t)
        });
        let value = |x, z| (random(x, z, seed ^ stream) >> 8) as f32 / 16777216.;
        let row = |z| value(x, z) * (1. - u) + value(x.saturating_add(1), z) * u;
        row(z) * (1. - v) + row(z.saturating_add(1)) * v
    };
    sample(1., 0x5151) * 0.72 + sample(2.7, 0xa343) * 0.28
}
fn habitat(h: [f32; 5], brush: GrassOverride, noise: u32, patch: Option<f32>) -> (usize, u8, f32) {
    let [wild, green, dry, moss, woods] = h;
    let total = wild + green + dry + moss + woods;
    let natural = (wild + green * 1.25 + dry * 0.66 + moss * 0.24 + woods * 0.15) * 1.62;
    let density = brush.density.map_or(natural.min(1.), |d| d as f32 * 0.01);
    let height = (1. + green * 0.14 - dry * 0.29 - woods * 0.38)
        * (0.84 + 0.32 * ((noise >> 8) & 255) as f32 / 255.);
    if brush.excluded || density <= 0. || density * 1.08 <= (noise & 255) as f32 / 256. {
        return (0, 0, 0.);
    }
    let kind = if let Some(ratio) = brush.cogon {
        if (noise >> 16) % 100 < u32::from(ratio) {
            2
        } else {
            1
        }
    } else if let Some(p) = patch {
        let choice = (noise >> 16) as f32 / 65536.;
        let shelter = (moss + woods + 0.4 * green) / total.max(0.001);
        if p + 0.09 * (choice - 0.5) > 0.41 + 0.35 * shelter {
            0
        } else if choice * total < green * 0.84 + moss + woods + wild * 0.37 {
            1
        } else {
            2
        }
    } else {
        let pick = (noise >> 16) as f32 / 65536. * total;
        if pick < green * 0.74 + woods * 0.65 + moss * 0.5 {
            1
        } else if pick > total - dry * 0.47 - wild * 0.09 {
            2
        } else {
            0
        }
    };
    (kind, (density.sqrt() * 255.).round() as u8, height)
}
pub(in crate::landscape::render) enum PlacementUpdate<'a> {
    Full,
    Cover(&'a Ground),
    Cells(&'a [bool]),
}
impl Field {
    pub(in crate::landscape::render) fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
    pub(in crate::landscape::render) fn upload(
        &mut self,
        r: &mut WindowRenderer,
        ground: TerrainSurface<'_>,
        other: &[ImageDesc],
    ) -> Result<()> {
        if self.cells.is_empty() {
            self.gpu = None;
            return Ok(());
        }
        self.upload_table(r, Self::bed_table(ground)?, other)
    }

    pub(in crate::landscape::render) fn upload_table(
        &mut self,
        r: &mut WindowRenderer,
        mut table: Table,
        other: &[ImageDesc],
    ) -> Result<()> {
        self.placement_start = table.begin_field();
        for c in &self.cells {
            table.placement(
                c.center,
                (c.main.fill > 0).then_some(c.main.kind as usize),
                c.turn,
                c.sites.map(|s| [s.kind, s.fill, s.height]),
            );
        }
        self.gpu = Some(std::sync::Arc::new(super::upload(
            r,
            table.finish()?,
            "meadow placement",
            other,
        )?));
        Ok(())
    }
    // Expand a changed cell range to complete texture rows. A row may
    // begin in the middle of a placement. Never overwrite bed records.
    fn placement_rows(&self, range: std::ops::Range<usize>) -> Option<(usize, Vec<u8>)> {
        let base = self.placement_start;
        let first = (base + 5 * range.start) / PITCH;
        let end = (base + 5 * range.end).div_ceil(PITCH);
        let start = (first * PITCH).checked_sub(base)?;
        let limit = end * PITCH - base;
        let cells = &self.cells[start / 5..limit.div_ceil(5).min(self.cells.len())];
        let mut bytes = Vec::with_capacity((limit - start) * 16);
        for texel in cells
            .iter()
            .flat_map(|c| {
                Table::placement_texels(
                    c.center,
                    (c.main.fill > 0).then_some(c.main.kind as usize),
                    c.turn,
                    c.sites.map(|s| [s.kind, s.fill, s.height]),
                )
            })
            .skip(start % 5)
            .take(limit - start)
        {
            bytes.extend_from_slice(texel.map(f32::to_le_bytes).as_flattened());
        }
        bytes.resize((limit - start) * 16, 0);
        Some((first, bytes))
    }
    pub(in crate::landscape::render) fn repaint(
        &mut self,
        r: &mut WindowRenderer,
        ground: &Ground,
        old: &Self,
        other: &[ImageDesc],
    ) -> Result<()> {
        if let Some(image) = old.gpu.as_ref()
            && old.dim == self.dim
        {
            let Some(range) = textures::changed_rows(&old.cells, &self.cells, 1) else {
                return Ok(());
            };
            if let Some((row, bytes)) = self.placement_rows(range) {
                let region = sashiko_renderer::core::graph::ImageRegion {
                    mip_level: 0,
                    origin: [0, row as u32],
                    extent: [PITCH as u32, (bytes.len() / (16 * PITCH)) as u32],
                };
                let next = textures::transfer(r, |r| {
                    r.patch_texture("meadow placement", image, &[(region, &bytes)])
                })?;
                self.gpu = Some(std::sync::Arc::new(next));
                return Ok(());
            }
        }
        self.upload(r, ground.surface(), other)
    }
    pub(in crate::landscape::render) fn bed_table(ground: TerrainSurface<'_>) -> Result<Table> {
        let grid = ground.detail.base().grid();
        let [w, h] = grid.dimensions().map(|n| n - 1);
        let mut table = Table::ground(grid.bounds()[0], grid.spacing(), [w, h]);
        for z in 0..h {
            for x in 0..w {
                let (tile, faces) = ground.detail.cell([x, z]).ok_or("terrain face missing")?;
                table.triangles(
                    z * w + x,
                    faces.iter().map(|f| f.map(|i| tile.vertices()[i as usize])),
                );
            }
        }
        Ok(table)
    }
    pub(in crate::landscape::render) fn compare(&self, other: &Self) -> Result<()> {
        if self.dim != other.dim
            || self.far != other.far
            || self.cells.len() != other.cells.len()
            || self.cells.iter().zip(&other.cells).any(|(a, b)| {
                a.sites != b.sites
                    || a.center != b.center
                    || a.gradient != b.gradient
                    || a.turn != b.turn
                    || a.main != b.main
            })
        {
            return Err("incremental grass placement differs from fresh build".into());
        }
        Ok(())
    }
    pub(super) fn index(&self, p: [f32; 2]) -> [i32; 2] {
        std::array::from_fn(|i| (p[i] - self.origin[i]).floor() as i32)
    }
    pub(in crate::landscape::render) fn update(
        &mut self,
        ground: TerrainSurface<'_>,
        baked: &textures::Baked,
        grass: &Grass,
        update: PlacementUpdate<'_>,
    ) -> Result<()> {
        let Some(spec) = ground
            .scene
            .meadow
            .as_ref()
            .filter(|_| !grass.stands.is_empty())
        else {
            *self = Self::default();
            return Ok(());
        };
        let grid = ground.detail.base().grid();
        let [min, max] = grid.bounds();
        let dim: [usize; 2] = std::array::from_fn(|i| (max[i] - min[i]).ceil() as usize);
        if dim[0].saturating_mul(dim[1]) > 1_048_576 {
            return Err("meadow exceeds resident area".into());
        }
        let full = matches!(update, PlacementUpdate::Full)
            || self.origin != min
            || self.dim != dim
            || self.layout.as_ref().is_none_or(|old| {
                old.stands != spec.stands
                    || old.seed != spec.seed
                    || old.patch_size_m != spec.patch_size_m
            });
        self.dim = dim;
        self.origin = min;
        self.cells.resize(dim[0] * dim[1], Cell::default());
        self.far.resize(baked.extra.len(), 0);
        let mut dirty = vec![full; self.cells.len()];
        if !full {
            let mut mark = |bounds: [[f32; 2]; 2]| {
                let [a, b] = bounds.map(|p| self.index(p));
                for j in (a[1] - 1).max(0)..(b[1] + 2).min(dim[1] as i32) {
                    for i in (a[0] - 1).max(0)..(b[0] + 2).min(dim[0] as i32) {
                        dirty[j as usize * dim[0] + i as usize] = true;
                    }
                }
            };
            let old = &self.layout.as_ref().unwrap().strokes;
            let same = old
                .iter()
                .zip(&spec.strokes)
                .take_while(|(a, b)| a == b)
                .count();
            for s in old[same..].iter().chain(&spec.strokes[same..]) {
                mark(s.bounds());
            }
            if let PlacementUpdate::Cover(prior) = update {
                // A cover-only change affects the four cells sharing a
                // lattice point. Include the bilinear footprint before
                // snapping to meadow metres (the two grids need not align).
                let [width, depth] = grid.dimensions();
                for (k, (a, b)) in prior
                    .habitat
                    .sites
                    .iter()
                    .zip(&ground.habitat.sites)
                    .enumerate()
                {
                    if a != b {
                        let [x, z] = [k % width, k / width];
                        mark([
                            grid.world([x.saturating_sub(1), z.saturating_sub(1)]),
                            grid.world([(x + 1).min(width - 1), (z + 1).min(depth - 1)]),
                        ]);
                    }
                }
            } else if let PlacementUpdate::Cells(cells) = update {
                // Reuse the chart's exact dependency mask (including changed
                // banks and distant runoff), expanded to whole meadow cells.
                let width = grid.dimensions()[0] - 1;
                for (k, _) in cells.iter().enumerate().filter(|(_, v)| **v) {
                    let a = [k % width, k / width];
                    mark([grid.world(a), grid.world(a.map(|x| x + 1))]);
                }
            }
        }
        let [w, h] = texture_size(grid);
        let step = grid.spacing() / textures::COVER_RATE as f32;
        // Project only dirty square metres onto the existing habitat chart.
        // The source already incorporates the road, ruts and capillary band.
        for (i, _) in dirty.iter().enumerate().filter(|(_, v)| **v) {
            let (x, z) = (i % dim[0], i / dim[0]);
            let p = [min[0] + x as f32 + 0.5, min[1] + z as f32 + 0.5];
            let turn = random((x / 4) as i32, (z / 4) as i32, spec.seed ^ 0x352a) as usize % 4;
            let mut cell = Cell::default();
            if let Some(q) = ground.query(p).filter(|q| q.slope_rad < 1.05) {
                let n = q.normal;
                let cluster = spec.patch_size_m.map(|size| patch(p, size, spec.seed));
                let sites = std::array::from_fn(|j| {
                    let px = x * 4 + j % 4;
                    let pz = z * 4 + j / 4;
                    let point = [
                        min[0] + (px as f32 + 0.5) * 0.25,
                        min[1] + (pz as f32 + 0.5) * 0.25,
                    ];
                    let ix = ((px as f32 + 0.5) * 0.25 / step) as usize;
                    let iz = ((pz as f32 + 0.5) * 0.25 / step) as usize;
                    let k = 4 * ((h - 1 - iz.min(h - 1)) * w + ix.min(w - 1));
                    let weights = std::array::from_fn(|c| {
                        let v = if c < 4 {
                            baked.habitat[k + c]
                        } else {
                            baked.extra[k]
                        };
                        f32::from(v) / 255.
                    });
                    let rand = random(
                        (point[0] * 4.).floor() as i32,
                        (point[1] * 4.).floor() as i32,
                        spec.seed,
                    );
                    let (kind, fill, height) = habitat(weights, spec.at(point), rand, cluster);
                    if fill == 0 || baked.cover[k + 1] > 210 || baked.cover[k] > 180 {
                        return Site::default();
                    }
                    let Some(hit) = ground.detail.hit(point) else {
                        return Site::default();
                    };
                    if ground
                        .river
                        .visible_height(hit, 0.)
                        .is_some_and(|y| y > hit.ground.elevation)
                    {
                        return Site::default();
                    }
                    Site {
                        kind: kind as u8,
                        fill,
                        height: (height * 150.).round() as u8,
                    }
                });
                let main = sites.iter().copied().max_by_key(|s| s.fill).unwrap();
                cell = Cell {
                    center: Vec3::new(p[0], q.elevation, p[1]),
                    gradient: [-n.x() / n.y().max(0.4), -n.z() / n.y().max(0.4)],
                    turn,
                    sites,
                    main,
                };
            }
            self.cells[i] = cell;
            for j in pixels(z, step, h) {
                for k in pixels(x, step, w) {
                    let at = 4 * ((h - 1 - j) * w + k);
                    let u = ((k as f32 + 0.5) * step * FAR as f32) as usize;
                    let v = ((j as f32 + 0.5) * step * FAR as f32) as usize;
                    let site = cell.sites[(u % FAR) * 4 / FAR + 4 * ((v % FAR) * 4 / FAR)];
                    let source = &grass.stands[site.kind as usize];
                    let side = source.profile.side;
                    let [col, row] = rotate(u, v, side * FAR, turn);
                    let mut texel = source.footprint[row / side * FAR + col / side];
                    texel[3] = (texel[3] as u16 * site.fill as u16 / 255) as u8;
                    self.far[at..at + 4].copy_from_slice(&texel);
                }
            }
        }
        self.layout = Some(spec.clone());
        Ok(())
    }
}
fn texture_size(grid: TerrainGrid) -> [usize; 2] {
    grid.dimensions().map(|n| (n - 1) * textures::COVER_RATE)
}
fn pixels(x: usize, step: f32, n: usize) -> std::ops::Range<usize> {
    let edge = |v: usize| ((v as f32 / step - 0.5).ceil() as usize).min(n);
    edge(x)..edge(x + 1)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn placement_strips_match_full_table_including_split_cells_and_padding() {
        let mut table = Table::ground([0.; 2], 1., [1, 1]);
        let mut field = Field {
            placement_start: table.begin_field(),
            ..Field::default()
        };
        for i in 0..1500 {
            let site = Site {
                kind: 1,
                fill: (i % 255 + 1) as u8,
                height: 88,
            };
            let cell = Cell {
                center: Vec3::new(i as f32, 1., 0.),
                sites: [site; 16],
                main: site,
                turn: i % 4,
                ..Cell::default()
            };
            table.placement(cell.center, Some(1), cell.turn, [[1, site.fill, 88]; 16]);
            field.cells.push(cell);
        }
        let full = table.finish().unwrap();
        assert!(field.placement_rows(0..1).is_none());
        for range in [500..501, 819..821, 900..1500] {
            let (row, bytes) = field.placement_rows(range).unwrap();
            let offset = row * PITCH * 16;
            assert_eq!(bytes, &full.bytes[offset..offset + bytes.len()]);
        }
    }
    #[test]
    fn changed_rows_cover_both_endpoints_and_skip_identical_values() {
        let changed = |b: &[u8]| textures::changed_rows(&[0; 6], b, 2);
        assert_eq!(changed(&[0; 6]), None);
        assert_eq!(changed(&[0, 0, 1, 0, 0, 0]), Some(1..2));
        assert_eq!(changed(&[0, 0, 0, 1, 0, 1]), Some(1..3));
        assert_eq!(changed(&[1, 0, 0, 0, 0, 1]), Some(0..3));
    }
    #[test]
    fn rotations_preserve_the_authored_patches_across_cell_boundaries() {
        for n in [1, 2, 4, 8, 16] {
            for turn in 0..4 {
                let mut seen = vec![false; n * n];
                for x in 0..n {
                    for z in 0..n {
                        let [u, v] = rotate(x, z, n, turn);
                        assert_eq!(rotate(u, v, n, (4 - turn) % 4), [x, z]);
                        assert!(!std::mem::replace(&mut seen[u + v * n], true));
                    }
                }
            }
        }
    }
    #[test]
    fn clusters_retain_brush_precedence_and_world_coordinates() {
        let wild = [1., 0., 0., 0., 0.];
        let auto = GrassOverride::default();
        let mut primary = 0;
        for z in -32..32 {
            for x in -32..32 {
                let p = [x as f32 + 0.5, z as f32 + 0.5];
                let w = patch(p, 6., 42);
                assert!((0.0..=1.).contains(&w));
                assert_eq!(w, patch(p, 6., 42));
                if habitat(wild, auto, random(x, z, 42), Some(w)).0 == 0 {
                    primary += 1;
                }
                for (ratio, expected) in [(0, 1), (100, 2)] {
                    let brush = GrassOverride {
                        cogon: Some(ratio),
                        ..auto
                    };
                    assert_eq!(habitat(wild, brush, random(x, z, 42), Some(w)).0, expected);
                }
            }
        }
        assert!((512..3584).contains(&primary));
        assert_eq!(habitat([0.; 5], auto, 0, Some(1.)).1, 0);
        assert_eq!(
            habitat(
                wild,
                GrassOverride {
                    excluded: true,
                    ..auto
                },
                0,
                Some(1.)
            )
            .1,
            0
        );
    }
    #[test]
    fn channel_precedence() {
        let wild = [1., 0., 0., 0., 0.];
        let mut v = GrassOverride {
            density: Some(100),
            cogon: Some(0),
            excluded: false,
        };
        for i in 0..256 {
            assert_eq!(habitat(wild, v, i, None).0, 1);
        }
        v.cogon = Some(100);
        assert_eq!(habitat(wild, v, 0, None).0, 2);
        v.excluded = true;
        assert_eq!(habitat(wild, v, 0, None).1, 0);
    }
}
