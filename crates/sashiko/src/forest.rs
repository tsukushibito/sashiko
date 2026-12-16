//! Screen-space forest selection over immutable, shared tree prototypes.
//!
//! Register the meshes and materials once. Prepare one [Forest] per view,
//! then pass the camera to [Forest::update] once per accepted draw update.
//! Pages contain transforms only. No page owns a GPU handle or a descriptor:
//! draws copy transforms into the renderer's normal frame-retired instance
//! storage and may outlive the CPU slot that supplied them.
mod draw;
mod stream;

pub use draw::{Draw, Level, Model, Visibility};
pub use sashiko_asset::forest::{Archive, Domain, Instance, Prototype};
pub use sashiko_vegetation::cook::{Canopy, CookedTree, TreeSource, cook_tree};

use crate::{
    capacity::Capacity,
    math::Vec3,
    regions::{StreamCost, StreamMemory, StreamPool, StreamReservation},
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
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            pages: Capacity {
                initial: 1,
                limit: 192,
                peak_limit: 384,
            },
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
    pub requests: u64,
    pub bytes_read: u64,
    pub failures: u64,
    pub cancelled: u64,
    pub deferred: u64,
}

#[derive(Default, Clone)]
struct History {
    lod: [ScreenLod; 4],
    angle: Option<u8>,
    previous: u8,
    blend: u8,
}

struct Page {
    trees: Vec<Instance>,
    history: Vec<History>,
}

impl Page {
    fn new(n: usize) -> Self {
        Self {
            trees: Vec::with_capacity(n),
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
    states: Vec<State>,
    free: Vec<Page>,
    priority: BinaryHeap<(u32, usize)>,
    order: Vec<usize>,
    active: Vec<Active>,
    per_frame: StreamCost,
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

    pub fn with_budget(mut archive: Archive, budget: Budget) -> io::Result<Self> {
        let root = archive.root();
        let n = root + 1;
        let records = archive.max_count();
        let mut slots = n.min(budget.pages.limit).min(budget.pages.peak_limit);
        // The directory is shared by the control thread and the reader.
        // GPU bytes are the logical 96-byte transform stream, including
        // two parts at both adjacent levels plus one optional shadow owner.
        let fixed = n * (2 * size_of::<Node>() + size_of::<State>())
            + 2 * size_of_val(archive.prototypes())
            + records * STRIDE;
        let cpu = records * (size_of::<Instance>() + size_of::<History>())
            + size_of::<Page>()
            + size_of::<Active>()
            + size_of::<usize>()
            + size_of::<(u32, usize)>();
        let gpu = records * 96 * 5;
        let usage = budget.pool.usage();
        let available = usage.limit.cpu_bytes - usage.reserved.cpu_bytes;
        slots = slots.min((available.saturating_sub(fixed as u64) / cpu as u64) as usize);
        if gpu > 0 {
            slots = slots
                .min(((usage.limit.gpu_bytes - usage.reserved.gpu_bytes) / gpu as u64) as usize);
        }
        if slots == 0 || slots < budget.pages.initial.min(n) {
            return Err(invalid("forest budget cannot hold the root"));
        }
        let memory = budget
            .pool
            .try_reserve(StreamMemory::new(
                (fixed + slots * cpu) as u64,
                (slots * gpu) as u64,
            ))
            .map_err(io::Error::other)?;
        let mut free = Vec::new();
        Capacity {
            initial: slots,
            ..budget.pages
        }
        .prepare(0, slots, |k| {
            free.try_reserve_exact(k)?;
            free.extend((0..k).map(|_| Page::new(records)));
            Ok::<_, std::collections::TryReserveError>(())
        })
        .map_err(io::Error::other)?;
        let mut states: Vec<_> = (0..n).map(|_| State::default()).collect();
        let mut bytes = Vec::with_capacity(records * STRIDE);
        let mut stats = Stats {
            slots,
            ..Stats::default()
        };
        let mut load = |id: usize| -> io::Result<()> {
            let mut page = free.pop().unwrap();
            if let Err(err) = archive.load(id, &mut bytes, &mut page.trees) {
                free.push(page);
                return Err(err);
            }
            stats.resident += 1;
            stats.bytes_read += bytes.len() as u64;
            states[id].page = Some(page);
            Ok(())
        };
        load(root)?;
        if slots == n {
            for id in 0..root {
                // A damaged optional page can still fall back to its parent.
                if load(id).is_err() {
                    stats.failures += 1;
                }
            }
        }
        let nodes = archive.nodes().to_vec();
        let prototypes = archive.prototypes().to_vec();
        let worker = if stats.resident == n {
            None
        } else {
            Some(Worker::new(archive, bytes, slots.min(8))?)
        };
        Ok(Self {
            worker,
            nodes,
            prototypes,
            states,
            free,
            priority: BinaryHeap::with_capacity(slots),
            order: Vec::with_capacity(slots),
            active: Vec::with_capacity(slots),
            per_frame: budget.per_frame,
            stats,
            _memory: memory,
            previous: None,
        })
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

    /// Maximum number of input instances (before LOD and part expansion).
    /// Parent and child both count during a transition.
    pub fn instance_capacity(&self) -> usize {
        (self.population() * 2)
            .min(self.stats.slots * self.nodes.iter().map(Node::count).max().unwrap())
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
        let depth = (offset - prediction).length() - node.radius;
        let error = node.error * view.focal_pixels / (depth.max(0.01) * view.tolerance);
        // Never let a camera inside the group's conservative bounds see
        // only its proxy when there is room for the next complete level.
        if depth <= 0. || error > if state.phase > 0 { 0.88 } else { 1.12 } {
            let visible = offset.dot(view.forward) + node.radius > 0.;
            let priority = error * if visible { 1. } else { 0.125 };
            self.priority.push((priority.to_bits(), i));
        }
    }

    fn plan(&mut self, view: View) {
        let movement = view.eye - self.previous.unwrap_or(view.eye);
        let prediction = if movement.length() < 2. {
            movement * 6.
        } else {
            Vec3::ZERO
        };
        for state in &mut self.states {
            state.wanted = false;
            state.split = false;
            state.visible = false;
        }
        self.order.clear();
        self.priority.clear();
        self.consider(self.nodes.len() - 1, view, prediction);
        while let Some((_, i)) = self.priority.pop() {
            let children = self.nodes[i].children;
            if self.order.len() + children.iter().flatten().count() > self.stats.slots {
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
}

#[cfg(test)]
mod tests;
