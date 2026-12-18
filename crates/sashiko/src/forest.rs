//! Screen-space forest selection over immutable, shared tree prototypes.
//!
//! Register the meshes and materials once. Prepare one [Forest] per view,
//! then pass the camera to [Forest::update] once per accepted draw update.
//! Pages contain transforms only. No page owns a GPU handle or a descriptor:
//! draws copy transforms into the renderer's normal frame-retired instance
//! storage and may outlive the CPU slot that supplied them.
mod atlas;
mod draw;
mod register;
mod stream;

pub use atlas::Atlas;
pub use draw::{Detail, Draw, Level, Model, Placement, Visibility};
pub use register::{Cards, Registered, decode_tree};
pub use sashiko_asset::forest::{Archive, Domain, Instance, Prototype};
pub use sashiko_vegetation::cook::{
    Canopy, CookedTree, Part, Surface, TreeSource, ViewLayout, cook_tree,
};

use crate::{
    math::Vec3,
    streaming::capacity::Capacity,
    streaming::{StreamCost, StreamMemory, StreamPool, StreamReservation},
};
use sashiko_asset::forest::{Node, STRIDE};
use sashiko_renderer::model::ScreenLod;
use std::{collections::BinaryHeap, io};
use stream::Worker;

const STEPS: u8 = 15;

#[derive(Clone, Copy, Debug)]
pub struct View {
    pub eye: Vec3,
    pub forward: Vec3,
    pub focal_pixels: f32,
    pub tolerance: f32,
}

impl View {
    pub fn new(eye: Vec3, forward: Vec3, height: u32, vertical_fov_radians: f32) -> Self {
        Self {
            eye,
            forward: forward.normalize_or_zero(),
            focal_pixels: height as f32 * 0.5 / (vertical_fov_radians * 0.5).tan(),
            tolerance: 2.,
        }
    }
}

/// Limits cover the root, queued reads, cancellation, both sides of a
/// transition, and retained parent fallbacks. Unlike the page request budget,
/// the shared pool is charged once for the lifetime of the prepared table.
#[derive(Debug, Clone)]
pub struct Budget {
    pub pages: Capacity,
    pub pool: StreamPool,
    pub per_frame: StreamCost,
    /// Two adjacent levels plus a possible shadow-only object.
    pub max_parts: usize,
    /// Live copies in the renderer, including the next submission.
    pub frame_copies: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            pages: Capacity {
                initial: 1,
                limit: 256,
                peak_limit: 512,
            },
            max_parts: 2,
            frame_copies: 3,
            pool: StreamPool::new(StreamMemory::new(64 << 20, 32 << 20)),
            per_frame: StreamCost {
                cpu_bytes: 512 << 10,
                gpu_bytes: 512 << 10,
                io_bytes: 256 << 10,
                upload_bytes: 512 << 10,
                cpu_micros: 1500,
            },
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Stats {
    pub slots: usize,
    pub resident: usize,
    pub pending: usize,
    pub visible_pages: usize,
    pub transitions: usize,
    /// Asynchronous requests, including retries.
    pub requests: u64,
    /// Page payloads requested, including startup, cancelled and pending I/O.
    pub bytes_requested: u64,
    /// Verified page payloads received, including unused replies.
    pub bytes_read: u64,
    pub failures: u64,
    pub cancelled: u64,
    pub deferred: u64,
}

#[derive(Default, Clone)]
pub struct History {
    lod: [ScreenLod; 4],
    angle: Option<u8>,
    previous: u8,
    blend: u8,
}

struct Page {
    trees: Vec<Instance>,
    prepared: Vec<Placement>,
    history: Vec<History>,
}

impl Page {
    fn load(&mut self, archive: &mut Archive, id: usize, bytes: &mut Vec<u8>) -> io::Result<()> {
        archive.load(id, bytes, &mut self.trees)?;
        self.prepared.clear();
        for &tree in &self.trees {
            self.prepared.push(Placement::new(
                tree,
                archive.prototypes()[tree.prototype as usize],
            )?);
        }
        self.history.fill(History::default());
        Ok(())
    }
    fn new(n: usize) -> Self {
        Self {
            trees: Vec::with_capacity(n),
            prepared: Vec::with_capacity(n),
            history: vec![History::default(); n],
        }
    }
}

#[derive(Default)]
struct State {
    page: Option<Page>,
    pending: bool,
    failures: u8,
    wanted: bool,
    split: bool,
    phase: u8,
    visible: bool,
}

#[derive(Clone, Copy)]
struct Active {
    index: usize,
    /// (threshold, coarse). Never nest transitions on adjacent edges.
    mix: Option<(u8, bool)>,
}

pub struct Forest {
    worker: Option<Worker>,
    nodes: Vec<Node>,
    prototypes: Vec<Prototype>,
    required: Vec<bool>,
    states: Vec<State>,
    free: Vec<Page>,
    resident: Vec<usize>,
    priority: BinaryHeap<(u32, usize)>,
    order: Vec<usize>,
    active: Vec<Active>,
    budget: Budget,
    draw_limit: usize,
    stats: Stats,
    _memory: StreamReservation,
    previous: Option<Vec3>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

impl Forest {
    pub fn prepare(archive: Archive) -> io::Result<Self> {
        Self::with_budget(archive, Budget::default())
    }

    pub fn with_budget(archive: Archive, budget: Budget) -> io::Result<Self> {
        Self::prepare_at(archive, budget, None)
    }

    /// Supply the first camera at a loading boundary to synchronously warm
    /// its chosen frontier. Without a camera, warm complete coarse levels
    /// within one third of the slots. Small worlds always load in full.
    pub fn prepare_at(archive: Archive, budget: Budget, first: Option<View>) -> io::Result<Self> {
        Self::prepare_table(archive, budget, first, None)
    }

    /// Stage an edited archive at a loading boundary. Keep the previous
    /// table, including all in-flight requests, charged until the new one
    /// passes the caller's model and capacity checks. Failure leaves the
    /// old frontier, worker, and history untouched.
    pub fn replace(
        &mut self,
        archive: Archive,
        first: Option<View>,
        check: impl FnOnce(&Self) -> io::Result<()>,
    ) -> io::Result<()> {
        let next = Self::prepare_table(archive, self.budget.clone(), first, Some(self))?;
        check(&next)?;
        *self = next;
        Ok(())
    }

    fn prepare_table(
        mut archive: Archive,
        budget: Budget,
        first: Option<View>,
        live: Option<&Self>,
    ) -> io::Result<Self> {
        let root = archive.root();
        let n = root + 1;
        let records = archive.max_count();
        // Tables own distinct slots even when both have equal capacity.
        let live_slots = live.map_or(0, |old| old.stats.slots);
        let available_slots = budget.pages.peak_limit.saturating_sub(live_slots);
        let mut slots = n.min(budget.pages.limit).min(available_slots);
        // The directory is shared by the control thread and the reader.
        // GPU bytes are the logical 96-byte transform stream, including
        // all parts at adjacent levels and one optional shadow owner per
        // in-flight frame. An importer may have many more than two parts.
        if budget.max_parts == 0 || budget.frame_copies == 0 {
            return Err(invalid("empty forest draw budget"));
        }
        let draw_limit = budget
            .max_parts
            .checked_mul(2)
            .and_then(|n| n.checked_add(1))
            .ok_or_else(|| invalid("forest draw limit"))?;
        let fixed = n * (2 * size_of::<Node>() + size_of::<State>())
            + 2 * (size_of_val(archive.prototypes()) + size_of_val(archive.required()))
            + records * STRIDE;
        let cpu = records * (size_of::<Instance>() + size_of::<Placement>() + size_of::<History>())
            + size_of::<Page>()
            + size_of::<Active>()
            + 2 * size_of::<usize>()
            + size_of::<(u32, usize)>();
        let gpu = 96usize
            .checked_mul(draw_limit)
            .and_then(|n| n.checked_mul(budget.frame_copies))
            .ok_or_else(|| invalid("forest frame reservation"))?;
        let usage = budget.pool.usage();
        // A shared pool may describe more memory than a 32-bit host can
        // address. Bound the page arrays and draw counts before narrowing.
        let available = (usage.limit.cpu_bytes - usage.reserved.cpu_bytes).min(usize::MAX as u64);
        slots = slots.min((available.saturating_sub(fixed as u64) / cpu as u64) as usize);
        // Parent pages and their descendants cannot all be drawn together.
        // The per-tree limit already covers both sides of one transition.
        // Reserve the object_capacity() bound across all in-flight frames.
        let population = archive.nodes()[root].population as usize;
        let trees = ((usage.limit.gpu_bytes - usage.reserved.gpu_bytes) / gpu as u64)
            .min((usize::MAX / draw_limit) as u64);
        if trees < population as u64 {
            slots = slots.min(trees as usize / records);
        }
        if slots == 0 || slots < budget.pages.initial.min(n) {
            return Err(invalid("forest budget cannot hold the root"));
        }
        // A smaller edit leaves the renderer's prepared capacity intact.
        // Retain its high-water mark even after the old CPU pages retire:
        // accepted frames can still reference their copied transforms.
        let high_water = live.map_or(0, |old| old.memory().gpu_bytes);
        let transforms = population.min(slots * records) as u64 * gpu as u64;
        let memory = budget
            .pool
            .try_reserve(StreamMemory::new(
                (fixed + slots * cpu) as u64,
                transforms.max(high_water),
            ))
            .map_err(io::Error::other)?;
        let mut free = Vec::new();
        Capacity {
            initial: slots,
            peak_limit: available_slots,
            ..budget.pages
        }
        .prepare(0, slots, |k| {
            free.try_reserve_exact(k)?;
            free.extend((0..k).map(|_| Page::new(records)));
            Ok::<_, std::collections::TryReserveError>(())
        })
        .map_err(io::Error::other)?;
        let mut result = Self {
            worker: None,
            nodes: archive.nodes().to_vec(),
            prototypes: archive.prototypes().to_vec(),
            required: archive.required().to_vec(),
            states: (0..n).map(|_| State::default()).collect(),
            free,
            resident: Vec::with_capacity(slots),
            stats: Stats {
                slots,
                ..Stats::default()
            },
            priority: BinaryHeap::with_capacity(slots),
            order: Vec::with_capacity(slots),
            active: Vec::with_capacity(slots),
            budget,
            draw_limit,
            _memory: memory,
            previous: None,
        };
        if slots == n {
            result.order.push(root);
            result.order.extend(0..root);
        } else if let Some(first) = first {
            result.plan(first);
        } else {
            result.order.push(root);
            // A camera cut into a root spanning kilometres should start
            // with multiple stands across the view. Only prepare whole
            // levels, leaving room for new work and retiring parents.
            let mut start = 0;
            while start < result.order.len() {
                let end = result.order.len();
                let next = result.order[start..end]
                    .iter()
                    .map(|&i| result.nodes[i].children.iter().flatten().count())
                    .sum::<usize>();
                if end + next > slots / 3 {
                    break;
                }
                for k in start..end {
                    let children = result.nodes[result.order[k]].children;
                    result
                        .order
                        .extend(children.into_iter().flatten().map(|i| i as usize));
                }
                start = end;
            }
        }
        let mut bytes = Vec::with_capacity(records * STRIDE);
        for &id in &result.order {
            let mut page = result.free.pop().unwrap();
            result.stats.bytes_requested += (result.nodes[id].count() * STRIDE) as u64;
            if let Err(err) = page.load(&mut archive, id, &mut bytes) {
                if id == root {
                    return Err(err);
                }
                // A damaged optional page can still fall back to its parent.
                result.free.push(page);
                result.stats.failures += 1;
                continue;
            }
            result.resident.push(id);
            result.stats.resident += 1;
            result.stats.bytes_read += bytes.len() as u64;
            result.states[id].page = Some(page);
        }
        if result.stats.resident != n {
            result.worker = Some(Worker::new(archive, bytes, slots.min(8))?);
        }
        Ok(result)
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }
    pub fn memory(&self) -> StreamMemory {
        self._memory.memory()
    }
    pub fn population(&self) -> usize {
        self.nodes.last().unwrap().population as usize
    }
    pub fn prototypes(&self) -> &[Prototype] {
        &self.prototypes
    }

    /// Check the full forest, including non-resident pages, at registration
    /// or publication. A missing or stale model must fail before the first
    /// update can replace a parent with an undrawable child.
    pub fn check_models<'a>(
        &self,
        mut get: impl FnMut(usize) -> Option<(Prototype, &'a Model)>,
    ) -> io::Result<()> {
        for (index, &required) in self.required.iter().enumerate() {
            if required {
                let (prototype, model) =
                    get(index).ok_or_else(|| invalid("missing forest model"))?;
                if prototype != self.prototypes[index] {
                    return Err(invalid("stale forest prototype, re-cook the world"));
                }
                if model
                    .levels
                    .iter()
                    .any(|p| p.is_empty() || p.len() > self.draw_limit / 2)
                {
                    return Err(invalid(
                        "invalid forest model or insufficient part capacity",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Maximum number of input instances (before LOD and part expansion).
    /// Parent and child both count during a transition.
    pub fn instance_capacity(&self) -> usize {
        self.population()
            .saturating_mul(2)
            .min(self.stats.slots * self.nodes.iter().map(Node::count).max().unwrap())
    }

    /// Upper bound for the standard Model emitter. At a hierarchy edge one
    /// side is always a single card. Only one side may add a shadow object.
    pub fn object_capacity(&self) -> usize {
        self.population().min(self.instance_capacity()) * self.draw_limit
    }

    /// Inspect the active hierarchy before camera and light clipping.
    /// Return coverage in 255ths of a tree and the population assigned
    /// to shadow owners. This diagnostic is independent of the draw path.
    pub fn coverage(&self) -> (u64, u64) {
        let mut coverage = 0;
        let mut owners = 0;
        for entry in &self.active {
            let n = u64::from(self.nodes[entry.index].population);
            let amount = match entry.mix {
                Some((fine, true)) => 255 - fine,
                Some((fine, false)) => fine,
                None => 255,
            };
            coverage += u64::from(amount) * n;
            if amount >= 128 {
                owners += n;
            }
        }
        (coverage, owners)
    }

    fn consider(&mut self, i: usize, view: View, prediction: Vec3) {
        let node = &self.nodes[i];
        let state = &mut self.states[i];
        state.wanted = true;
        self.order.push(i);
        if node.is_leaf() {
            return;
        }
        let offset = Vec3::from(node.center) - view.eye;
        // Project against the whole swept segment. A fast camera still
        // needs detail at its current location as well as ahead.
        let along = (offset.dot(prediction) / prediction.dot(prediction).max(1e-6)).clamp(0., 1.);
        let depth = (offset - prediction * along).length() - node.radius;
        let error = node.error * view.focal_pixels / (depth.max(0.01) * view.tolerance);
        // Never let a camera inside the group's conservative bounds see
        // only its proxy when there is room for the next complete level.
        if depth <= 0. || error > if state.phase > 0 { 0.88 } else { 1.12 } {
            let facing = offset.dot(view.forward) / offset.length().max(0.01);
            let priority =
                error * (facing + 0.4).clamp(0.125, 1.) * if state.phase > 0 { 1.15 } else { 1. };
            self.priority.push((priority.to_bits(), i));
        }
    }

    fn plan(&mut self, view: View) {
        let movement = view.eye - self.previous.unwrap_or(view.eye);
        // A full transition plus the worker latency. Ignore discontinuities.
        let prediction = if movement.length() < 8. {
            movement * (f32::from(STEPS) + 6.)
        } else {
            Vec3::ZERO
        };
        for &i in &self.order {
            self.states[i].wanted = false;
            self.states[i].split = false;
        }
        for a in &self.active {
            self.states[a.index].visible = false;
        }
        self.order.clear();
        self.priority.clear();
        self.consider(self.nodes.len() - 1, view, prediction);
        // Retiring pages continue occupying slots through the last dither
        // step. Keep spare slots for arrivals rather than serialising I/O
        // behind eviction. Small budgets still fit one whole sibling set.
        let target = if self.stats.slots < self.nodes.len() {
            self.stats.slots - self.stats.slots.saturating_sub(5) / 4
        } else {
            self.stats.slots
        };
        while let Some((_, i)) = self.priority.pop() {
            let children = self.nodes[i].children;
            if self.order.len() + children.iter().flatten().count() > target {
                continue;
            }
            self.states[i].split = true;
            for child in children.into_iter().flatten() {
                self.consider(child as usize, view, prediction);
            }
        }
    }

    fn show(&mut self, i: usize, mix: Option<(u8, bool)>) {
        self.states[i].visible = true;
        self.active.push(Active { index: i, mix });
    }

    fn advance(&mut self, i: usize) {
        let ids = self.nodes[i].children;
        let children = || ids.into_iter().flatten().map(|k| k as usize);
        let ready = self.states[i].split && children().all(|k| self.states[k].page.is_some());
        let nested = children().any(|k| self.states[k].phase > 0);
        let state = &mut self.states[i];
        if ready {
            state.phase = if self.previous.is_none() {
                STEPS
            } else {
                (state.phase + 1).min(STEPS)
            };
        } else if !nested {
            state.phase = state.phase.saturating_sub(1);
        }
        match state.phase {
            0 => self.show(i, None),
            STEPS => {
                for k in children() {
                    self.advance(k);
                }
            }
            phase => {
                self.stats.transitions += 1;
                let threshold = phase * 17;
                self.show(i, Some((threshold, true)));
                for k in children() {
                    self.show(k, Some((threshold, false)));
                }
            }
        }
    }

    /// Resolve a complete cut of the tree. A failure or a throttled read
    /// cannot expose a partly prepared sibling set.
    pub fn update(&mut self, view: View) {
        self.plan(view);
        self.service();
        self.active.clear();
        self.stats.transitions = 0;
        self.advance(self.nodes.len() - 1);
        self.stats.visible_pages = self.active.len();
        self.previous = Some(view.eye);
        self.reclaim();
    }

    /// Independent, pickable still for authoring. Do not carry hysteresis,
    /// a view-angle blend or predicted motion over from another camera.
    /// Resolve all individual IDs in a fully resident world. A streaming
    /// world keeps the ordinary complete-parent fallback for missing pages.
    pub fn snapshot(&mut self, view: View) {
        self.previous = None;
        for &i in &self.resident {
            let state = &mut self.states[i];
            state.phase = 0;
            state
                .page
                .as_mut()
                .unwrap()
                .history
                .fill(History::default());
        }
        self.update(view);
        if self.worker.is_none() {
            for a in self.active.drain(..) {
                self.states[a.index].visible = false;
            }
            for i in 0..self.nodes.len() {
                if self.nodes[i].is_leaf() {
                    self.show(i, None);
                }
            }
            self.stats.visible_pages = self.active.len();
        }
    }
}

#[cfg(test)]
mod tests;
