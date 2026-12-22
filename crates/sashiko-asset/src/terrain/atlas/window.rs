//! Fixed-capacity handoff between a reader and the view. A ticket is consumed
//! exactly once. Move returned sectors to the reader for reclamation.
use super::*;
use sashiko_terrain::{BedrockMap, RockField};

pub struct Sector {
    pub(super) index: Arc<AtlasIndex>,
    pub(super) id: TileId,
    pub(super) tile: Arc<TerrainTile>,
    pub(super) sites: Option<Arc<[BedrockSample]>>,
    pub(super) rocks: Vec<RockInstance>,
    pub(super) bytes: u64,
}
impl Sector {
    pub fn id(&self) -> TileId {
        self.id
    }
    pub fn tile(&self) -> &Arc<TerrainTile> {
        &self.tile
    }
    pub fn sites(&self) -> Option<&Arc<[BedrockSample]>> {
        self.sites.as_ref()
    }
    pub fn rocks(&self) -> &[RockInstance] {
        &self.rocks
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn memory(&self) -> usize {
        std::mem::size_of_val(self.tile.samples())
            + self.sites.as_deref().map_or(0, std::mem::size_of_val)
            + self.rocks.capacity() * std::mem::size_of::<RockInstance>()
    }

    fn seam(&self, other: &Self, axis: usize) -> bool {
        let n = usize::from(DETAIL_CELLS);
        let positive = self.id[axis] < other.id[axis];
        (0..=n).all(|i| {
            let first = if axis == 0 { i * (n + 1) } else { i };
            let last = if axis == 0 {
                first + n
            } else {
                first + (n + 1) * n
            };
            let (a, b) = if positive {
                (last, first)
            } else {
                (first, last)
            };
            self.tile.samples()[a] == other.tile.samples()[b]
                && self.sites.as_ref().map(|s| s[a]) == other.sites.as_ref().map(|s| s[b])
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    id: TileId,
    sequence: u64,
}
impl Ticket {
    pub fn id(self) -> TileId {
        self.id
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct StreamStats {
    pub requested: u64,
    pub published: u64,
    pub failed: u64,
    pub discarded: u64,
    pub bytes: u64,
    pub peak_bytes: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Arrival {
    Published,
    Stale,
    Invalid,
}

#[derive(Default)]
struct Slot {
    active: Option<Sector>,
    pending: Option<Ticket>,
    failed: Option<TileId>,
    blend: u8,
}

/// The resident sector count is width squared, regardless of world size.
/// Evicted payloads stay in their slots until the worker replaces them.
/// No change of view allocates, frees a page or blocks for I/O.
pub struct AtlasWindow {
    atlas: TerrainAtlas,
    width: u16,
    origin: TileId,
    centre: TileId,
    slots: Box<[Slot]>,
    stats: StreamStats,
}

impl AtlasWindow {
    pub fn new(atlas: TerrainAtlas, point: [f32; 2], width: u16) -> io::Result<Self> {
        // Cap prepared beds to the resident triangle budget with headroom
        // for authored refinement. The atlas itself may cover 4096 sectors.
        if !(1..=6).contains(&width) {
            return Err(invalid("terrain window capacity"));
        }
        let origin = atlas
            .index
            .layout
            .focus(point, width)
            .ok_or_else(|| invalid("invalid focus"))?;
        let centre = atlas.index.layout.sector(point).unwrap();
        let slots = (0..width * width).map(|_| Slot::default()).collect();
        Ok(Self {
            atlas,
            width,
            origin,
            centre,
            slots,
            stats: Default::default(),
        })
    }
    pub fn atlas(&self) -> &TerrainAtlas {
        &self.atlas
    }
    pub fn stats(&self) -> StreamStats {
        self.stats
    }
    pub fn resident_bytes(&self) -> usize {
        self.slots
            .iter()
            .filter_map(|s| s.active.as_ref())
            .map(Sector::memory)
            .sum()
    }
    pub fn grid(&self) -> TerrainGrid {
        self.atlas
            .index
            .layout
            .window(self.origin, [self.width; 2])
            .unwrap()
    }
    pub fn origin(&self) -> TileId {
        self.origin
    }
    pub fn sectors(&self) -> impl ExactSizeIterator<Item = TileId> + use<> {
        let w = self.width;
        let [x, z] = self.origin;
        (0..w * w).map(move |i| [x + i % w, z + i / w])
    }
    pub(super) fn address(&self, [x, z]: TileId) -> usize {
        usize::from((z % self.width) * self.width + x % self.width)
    }
    fn wanted(&self, id: TileId) -> bool {
        (0..2).all(|k| id[k] >= self.origin[k] && id[k] < self.origin[k] + self.width)
    }
    fn active(&self, id: TileId) -> Option<&Slot> {
        if !self.wanted(id) {
            return None;
        }
        let s = &self.slots[self.address(id)];
        s.active.as_ref().filter(|p| p.id == id).map(|_| s)
    }
    pub fn get(&self, id: TileId) -> Option<&Sector> {
        self.active(id)?.active.as_ref()
    }
    pub fn ready(&self) -> bool {
        self.sectors().all(|id| self.active(id).is_some())
    }
    pub fn move_to(&mut self, point: [f32; 2]) -> bool {
        let layout = self.atlas.index.layout;
        let Some(next) = layout.focus(point, self.width) else {
            return false;
        };
        self.centre = layout.sector(point).unwrap();
        if self.origin != next {
            self.origin = next;
            for s in &mut self.slots {
                let outside =
                    |id: TileId| (0..2).any(|k| id[k] < next[k] || id[k] >= next[k] + self.width);
                if s.pending.is_some_and(|t| outside(t.id)) {
                    s.pending = None;
                }
                if s.failed.is_some_and(outside) {
                    s.failed = None;
                }
                if s.active.as_ref().is_some_and(|p| outside(p.id)) {
                    s.blend = 0;
                }
            }
        }
        true
    }
    pub fn request(&mut self) -> Option<Ticket> {
        let id = self
            .sectors()
            .filter(|&id| {
                let s = &self.slots[self.address(id)];
                self.active(id).is_none() && s.pending.is_none() && s.failed != Some(id)
            })
            .min_by_key(|&[x, z]| {
                x.abs_diff(self.centre[0]).pow(2) + z.abs_diff(self.centre[1]).pow(2)
            })?;
        self.stats.requested = self.stats.requested.checked_add(1)?;
        let t = Ticket {
            id,
            sequence: self.stats.requested,
        };
        let i = self.address(id);
        self.slots[i].pending = Some(t);
        Some(t)
    }
    pub fn cancel(&mut self, t: Ticket) -> bool {
        let i = self.address(t.id);
        if self.slots[i].pending != Some(t) {
            return false;
        }
        self.slots[i].pending = None;
        true
    }
    /// Failed sectors are not automatically retried each frame.
    pub fn retry(&mut self, id: TileId) -> bool {
        let i = self.address(id);
        if self.slots[i].failed != Some(id) {
            return false;
        }
        self.slots[i].failed = None;
        true
    }
    pub fn fail(&mut self, t: Ticket) -> bool {
        if !self.cancel(t) {
            return false;
        }
        let i = self.address(t.id);
        self.slots[i].failed = Some(t.id);
        self.stats.failed += 1;
        true
    }

    fn compatible(&self, t: Ticket, page: &Sector) -> bool {
        if page.id != t.id || !Arc::ptr_eq(&page.index, &self.atlas.index) {
            return false;
        }
        for axis in 0..2 {
            for offset in [-1, 1] {
                let mut id = t.id;
                let Some(cell) = id[axis].checked_add_signed(offset) else {
                    continue;
                };
                id[axis] = cell;
                if let Some(other) = self.get(id)
                    && !page.seam(other, axis)
                {
                    return false;
                }
            }
        }
        true
    }

    pub fn complete(&mut self, t: Ticket, page: Sector) -> (Arrival, Option<Sector>) {
        let i = self.address(t.id);
        if self.slots[i].pending != Some(t) {
            self.stats.discarded += 1;
            return (Arrival::Stale, Some(page));
        }
        if !self.compatible(t, &page) {
            self.fail(t);
            return (Arrival::Invalid, Some(page));
        }
        self.stats.bytes = self.stats.bytes.saturating_add(page.bytes);
        self.stats.peak_bytes = self
            .stats
            .peak_bytes
            .max(self.resident_bytes() + page.memory());
        self.stats.published += 1;
        let slot = &mut self.slots[i];
        slot.pending = None;
        slot.blend = 0;
        (Arrival::Published, slot.active.replace(page))
    }
    pub fn advance(&mut self, step: u8) {
        let [x, z] = self.origin;
        for k in 0..self.width * self.width {
            let id = [x + k % self.width, z + k / self.width];
            let i = self.address(id);
            if self.active(id).is_some() {
                self.slots[i].blend = self.slots[i].blend.saturating_add(step);
            }
        }
    }

    /// Row-major resident ground. Preparation of physics, vegetation and
    /// shading runs on a worker and only publishes complete, validated beds.
    pub fn snapshot(&self) -> io::Result<TerrainSnapshot> {
        let tiles = self
            .sectors()
            .map(|id| {
                self.get(id)
                    .map(|s| s.tile.clone())
                    .ok_or_else(|| invalid("terrain sector not ready"))
            })
            .collect::<io::Result<_>>()?;
        TerrainSnapshot::from_tiles(self.grid(), self.stats.published, tiles).map_err(invalid)
    }
    pub fn geology(&self) -> io::Result<Option<BedrockMap>> {
        if self.atlas.index.sites.is_none() {
            return Ok(None);
        }
        let tiles = self
            .sectors()
            .map(|id| {
                self.get(id)
                    .and_then(|s| s.sites.clone())
                    .ok_or_else(|| invalid("geology sector not ready"))
            })
            .collect::<io::Result<_>>()?;
        BedrockMap::from_tiles(self.grid(), tiles)
            .map(Some)
            .map_err(invalid)
    }

    /// Rebase complete owner sectors into a bounded simulation window.
    /// The outside ring is a guard band. Cross-seam children beyond it
    /// remain in their owner sector and reappear when their bed is resident.
    pub fn rocks(&self, library: &AtlasLibrary) -> io::Result<RockField> {
        let catalog = self
            .atlas
            .index
            .rocks
            .as_ref()
            .ok_or_else(|| invalid("atlas without rocks"))?;
        if !Arc::ptr_eq(&library.index, &self.atlas.index) {
            return Err(invalid("rock library mismatch"));
        }
        let mut instances = Vec::new();
        let grid = self.grid();
        for id in self.sectors() {
            let sector = self
                .get(id)
                .ok_or_else(|| invalid("rock sector not ready"))?;
            for mut p in sector.rocks.iter().copied() {
                let c = p.pose.center;
                if !grid.contains([c.x(), c.z()]) {
                    continue;
                }
                p.owner = std::array::from_fn(|k| id[k] - self.origin[k]);
                instances.push(p);
            }
        }
        let field = RockField {
            instances,
            library: library.library.clone(),
            mineral_surface: catalog.mineral_surface,
        };
        field.validate_placements(grid).map_err(invalid)?;
        Ok(field)
    }

    /// Height of a render vertex on the near lattice. Both sides of a seam
    /// adopt the lesser weight, including diagonals at a four-tile corner.
    /// A missing sector always exposes the originally published parent.
    pub fn vertex(&self, id: TileId, at: [u16; 2]) -> Option<f32> {
        if at.into_iter().any(|v| v > DETAIL_CELLS) {
            return None;
        }
        let layout = self.atlas.index.layout;
        let g = layout.window(id, [1; 2]).ok()?;
        let [x, z] = at.map(usize::from);
        let local = self.active(id);
        let mut blend = local.map_or(0, |s| s.blend);
        let n = usize::from(DETAIL_CELLS);
        let side = |v| {
            if v == 0 {
                -1
            } else if v == n {
                1
            } else {
                0
            }
        };
        for dx in [0, side(x)] {
            for dz in [0, side(z)] {
                if dx == 0 && dz == 0 {
                    continue;
                }
                let (Some(a), Some(b)) =
                    (id[0].checked_add_signed(dx), id[1].checked_add_signed(dz))
                else {
                    continue;
                };
                if a < layout.side() && b < layout.side() {
                    blend = blend.min(self.active([a, b]).map_or(0, |s| s.blend));
                }
            }
        }
        if blend == 0 {
            return self.atlas.fallback.height(g.world([x, z]));
        }
        let y = local?.active.as_ref()?.tile.samples()[z * (n + 1) + x].elevation;
        if blend == 255 {
            return Some(y);
        }
        let base = self.atlas.fallback.height(g.world([x, z]))?;
        Some(base + (y - base) * (f32::from(blend) / 255.))
    }
}
