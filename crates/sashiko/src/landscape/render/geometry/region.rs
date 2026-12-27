//! Stream detailed terrain through a fixed set of mesh handles. Publication
//! means that all four streams are usable on the same queue. In particular,
//! finishing a file read does not make a sector or its rocks drawable.
use super::*;
use crate::asset::terrain::atlas::{Arrival, AtlasStream, Sector, StreamStats, TerrainAtlas};
use crate::terrain::atlas::{AtlasLayout, SECTOR_METRES};
#[cfg(feature = "frame-profiling")]
use sashiko_renderer_pbr::core::profiling::trace;
use sashiko_renderer_pbr::{
    core::{capacity::Preparation, runtime::FrameId},
    pipeline::TransferQueue,
    scene::IndirectShadowSource,
};
use std::io;
mod light;
mod mesh;
pub(super) use mesh::Shell;
#[cfg(test)]
mod tests;

const METRES: f32 = SECTOR_METRES as f32;
const WIDTH: u16 = crate::landscape::atlas::NEAR_SIDE;
const SLOTS: usize = (WIDTH * WIDTH) as usize;
// Two contiguous ranges per row. Every near replacement can split one
// bed and one rock run and add a faded proxy, two material ranges and
// one complete meshlet caster.
pub(super) const MAX_DRAWS: usize = 2 * 64 + 6 * SLOTS;
const UPLOAD: u64 = 3 * 1024 * 1024;
const STEP: u8 = 17;

pub(super) fn supports(hull: &crate::terrain::RockMesh) -> [Vec3; 14] {
    mesh::Shell::new(hull).vertices.map(|(p, _)| p)
}

// Seat a proxy on a footprint, even if a single uphill corner already
// intersects the coarse bed. Use only in-bounds samples at map edges.
pub(super) fn seat(points: [Vec3; 14], base: &crate::terrain::TerrainSnapshot, height: f32) -> f32 {
    let gaps = points.map(|p| base.height([p.x(), p.z()]).map(|y| y - p.y()));
    support_level(gaps) - (height * 0.08).min(0.18)
}

fn support_level(gaps: [Option<f32>; 14]) -> f32 {
    let mut heights = gaps.map(|g| g.unwrap_or(f32::NEG_INFINITY));
    heights.sort_unstable_by(|a, b| b.total_cmp(a));
    heights[..4]
        .iter()
        .copied()
        .rev()
        .find(|s| s.is_finite())
        .unwrap_or(0.)
}

#[derive(Default, Clone, Copy, Debug)]
pub struct AtlasStats {
    pub reads: StreamStats,
    pub resident_bytes: usize,
    pub visible_patches: usize,
    pub coarse_patches: usize,
    pub aggregates: usize,
    pub peak_instances: usize,
    pub dropped: u64,
    pub meshes: u64,
    pub ray_bytes: u64,
    pub ray_triangles: usize,
    pub ray_updates: u64,
    pub ray_uploads: u64,
    pub submitted_bytes: u64,
    pub submissions: u64,
    pub deferred: u64,
    pub gpu_samples: u64,
    pub gpu_time: Duration,
    pub max_gpu_time: Duration,
    pub complete: bool,
}

struct Prepared {
    mesh: Option<MeshData>,
    soil: u32,
    light: Option<light::Payload>,
    sites: outcrops::Sites,
    forest: woodland::Page,
}

struct Slot {
    template: RenderObject,
    outcrop: Option<RenderObject>,
    soil: u32,
    light: Option<light::Pair>,
    id: Option<TileId>,
    fine: u8,
    rocks: ClusterFade,
}

/// A fractional morph of terrain heights is meaningful at rest. A
/// fractional coverage of a rock leaves holes in its silhouette. Use
/// a short, finite transition for whole clusters with a dead band.
#[derive(Clone, Copy, Default)]
struct ClusterFade {
    near: bool,
    coverage: u8,
}
impl ClusterFade {
    fn distance(layout: AtlasLayout, id: TileId, eye: Vec3) -> f32 {
        if layout.side() <= WIDTH {
            return 0.;
        }
        let [lo, _] = layout.grid().bounds();
        let [x, z] = [0, 1].map(|i| lo[i] + (f32::from(id[i]) + 0.5) * METRES);
        (x - eye.x()).abs().max((z - eye.z()).abs())
    }
    fn initial(distance: f32) -> Self {
        let near = distance <= 112.;
        Self {
            near,
            coverage: if near { 255 } else { 0 },
        }
    }
    fn advance(&mut self, distance: f32) {
        self.near = distance <= if self.near { 120. } else { 108. };
        self.coverage = if self.near {
            self.coverage.saturating_add(STEP)
        } else {
            self.coverage.saturating_sub(STEP)
        };
    }
}

pub(in crate::landscape::render) struct Region {
    stream: AtlasStream<Prepared>,
    layout: AtlasLayout,
    slots: Vec<Slot>,
    width: u16,
    quality: bool,
    rows: Vec<mesh::Strip>,
    manager: Option<sashiko_renderer_pbr::acceleration::AccelerationStructureManager>,
    relighting: bool,
    uploading: Option<TileId>,
    pending: Option<FrameId>,
    cooldown: bool,
    stats: AtlasStats,
    #[cfg(feature = "frame-profiling")]
    issued: Option<trace::FrameCounters>,
}

fn address([x, z]: TileId, width: u16) -> usize {
    usize::from(z % width * width + x % width)
}

fn focus(layout: AtlasLayout, eye: Vec3) -> [f32; 2] {
    let [lo, hi] = layout.grid().bounds();
    [eye.x().clamp(lo[0], hi[0]), eye.z().clamp(lo[1], hi[1])]
}

pub(super) fn blend(weights: [u8; 4], [x, z]: [f32; 2]) -> f32 {
    // The same corner order and interpolation as transform_patch in
    // geometry/raster_abi.hlsli. Dequantise once, after both lerps.
    let [a, b, c, d] = weights.map(f32::from);
    let top = a + (b - a) * x;
    let bottom = c + (d - c) * x;
    ((top + (bottom - top) * z) * (1. / 31.)).clamp(0., 1.)
}
pub(in crate::landscape::render) struct RegionOptions {
    pub(in crate::landscape::render) quality: bool,
    pub(in crate::landscape::render) gi: bool,
    pub(in crate::landscape::render) forest: woodland::Index,
}

fn prepare(
    atlas: &TerrainAtlas,
    page: &Sector,
    library: &outcrops::Library,
    light: Option<&light::Library>,
    forest: &woodland::Index,
) -> Result<Prepared> {
    let (mesh, bed, soil) = mesh::patch(atlas, page.id(), Some(page))?;
    let sites = library.prepare(page.rocks(), atlas.overview(), &bed)?;
    Ok(Prepared {
        mesh: Some(mesh),
        soil,
        light: light
            .map(|l| light::geometry(&bed, page.rocks(), l))
            .transpose()?,
        sites,
        forest: forest.prepare(page.id(), &bed)?,
    })
}

impl Region {
    pub(in crate::landscape::render) fn capacity(atlas: &TerrainAtlas) -> usize {
        2 * atlas.index().layout().side() as usize + 3 * SLOTS
    }

    pub(in crate::landscape::render) fn new(
        ground: &Ground,
        atlas: &TerrainAtlas,
        lens: Lens,
        meshes: &mut Meshes,
        material: [MaterialHandle; 2],
        options: RegionOptions,
    ) -> Result<Self> {
        let RegionOptions {
            quality,
            gi,
            forest,
        } = options;
        let layout = atlas.index().layout();
        let width = layout.side().min(WIDTH);
        let catalog = outcrops::Library::new(ground.rocks.clone(), quality);
        let light = gi.then(|| light::Library::new(ground.rocks.as_deref()));
        let worker = atlas.clone();
        let mut stream = AtlasStream::with_preparation(
            atlas.clone(),
            focus(layout, lens.eye),
            width,
            2,
            move |page| {
                prepare(&worker, page, &catalog, light.as_ref(), &forest)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))
            },
        )?;
        // The only blocking load is the initial scene preparation. Read
        // ahead while assembling the fixed horizon on the caller thread.
        stream.poll()?;
        let rows = mesh::horizon(atlas, ground.rocks.as_deref(), meshes, material)?;
        while stream.pending() != 0 {
            if stream.poll()?.is_none() {
                std::thread::yield_now();
            }
        }
        let mut slots: Vec<_> = stream.window().sectors().map(|_| None).collect();
        for id in stream.window().sectors() {
            let data = stream.prepared_mut(id).and_then(|p| p.mesh.take());
            let visible = data.is_some();
            let (data, lighting, soil) = if let Some(m) = data {
                let p = stream.prepared_mut(id).unwrap();
                (m, p.light.take(), p.soil)
            } else {
                let (m, b, soil) = mesh::patch(atlas, id, None)?;
                (
                    m,
                    gi.then(|| light::geometry(&b, &[], &light::Library::new(None)))
                        .transpose()?,
                    soil,
                )
            };
            let mut template = RenderObject::new(meshes.create(data)?, material[0]);
            template.surface.indirect_shadow_source = IndirectShadowSource::Disabled;

            slots[address(id, width)] = Some(Slot {
                template,
                soil,
                outcrop: atlas
                    .index()
                    .rocks()
                    .filter(|r| r.mineral_surface)
                    .map(|_| RenderObject {
                        material: material[1],
                        ..template
                    }),
                light: lighting
                    .map(|p| light::Pair::create(p, meshes))
                    .transpose()?,
                id: visible.then_some(id),
                fine: if visible { 255 } else { 0 },
                rocks: ClusterFade::initial(ClusterFade::distance(layout, id, lens.eye)),
            });
        }
        stream.advance(255);
        Ok(Self {
            stream,
            layout,
            width,
            quality,
            rows,
            manager: None,
            relighting: false,
            slots: slots.into_iter().map(Option::unwrap).collect(),
            uploading: None,
            pending: None,
            cooldown: false,
            stats: AtlasStats::default(),
            #[cfg(feature = "frame-profiling")]
            issued: None,
        })
    }

    pub(in crate::landscape::render) fn register(&self, scene: &mut SceneAssets<'_>) {
        let mut count = 0;
        for p in &self.slots {
            scene.add_object(p.template);
            if let Some(stone) = p.outcrop {
                scene.add_object(stone);
                count += 1;
            }
            if let Some(pair) = &p.light {
                for mesh in pair.handles {
                    scene.preload_mesh(mesh);
                }
            }
            count += 1;
        }
        for r in &self.rows {
            scene.add_object(r.bed);
            count += 1;
            if let Some(rock) = r.rocks {
                scene.add_object(rock);
                count += 1;
            }
        }
        // Subranges need independent draws. Whole-mesh rock instances
        // have a separate, shared transform-page reservation.
        for _ in count..MAX_DRAWS {
            scene.add_object(self.rows[0].bed);
        }
    }

    pub(in crate::landscape::render) fn reserve(
        &self,
        meshes: &Meshes,
        prep: &mut Preparation,
    ) -> Result<()> {
        // One in progress and at most two previous frames in flight.
        if self.slots[0].light.is_some() {
            prep.reserve_buffer(
                sashiko_renderer_pbr::core::graph::BufferDesc {
                    size: self.slots.len() as u64 * 2 * 64,
                },
                1,
            )?;
        }
        for _ in 0..3 {
            meshes.reserve_replacement(self.slots[0].template.mesh, prep)?;
            if let Some(pair) = &self.slots[0].light {
                for mesh in pair.handles {
                    meshes.reserve_replacement(mesh, prep)?;
                }
            }
        }
        Ok(())
    }

    pub(in crate::landscape::render) fn stats(&self) -> AtlasStats {
        let w = self.stream.window();
        AtlasStats {
            reads: w.stats(),
            resident_bytes: w.resident_bytes(),
            complete: w.ready()
                && self.uploading.is_none()
                && self.pending.is_none()
                && w.sectors().all(|id| self.weight(id) == 255),
            ..self.stats
        }
    }

    pub(in crate::landscape::render) fn retry(&mut self, id: TileId) -> bool {
        self.stream.retry(id)
    }

    fn collect(
        &mut self,
        queue: &mut TransferQueue<'_>,
        meshes: &mut Meshes,
        timeout: Duration,
    ) -> Result<bool> {
        let Some(id) = self.pending else {
            return Ok(true);
        };
        let Some(mut done) = queue.wait(id, timeout)? else {
            if timeout.is_zero() {
                return Ok(false);
            }
            return Err("terrain patch transfer timed out".into());
        };
        self.pending = None;
        if let Some(manager) = &mut self.manager {
            manager.retire(&mut done)?;
        }
        #[cfg(feature = "frame-profiling")]
        let issued = self.issued.take();
        if let Some(sashiko_renderer_pbr::core::GpuTiming::Available { elapsed, .. }) =
            done.metrics().map(|m| m.gpu)
        {
            self.stats.gpu_time += elapsed;
            self.stats.max_gpu_time = self.stats.max_gpu_time.max(elapsed);
            self.stats.gpu_samples += 1;
            #[cfg(feature = "frame-profiling")]
            if let Some(row) = issued {
                row.count("terrain_stream.gpu_ns", elapsed.as_nanos() as u64);
            }
        }
        queue.collect_meshes(meshes)?;
        Ok(true)
    }

    pub(in crate::landscape::render) fn drain(
        &mut self,
        renderer: &mut WindowRenderer,
        meshes: &mut Meshes,
    ) -> Result<()> {
        self.collect(&mut renderer.transfer_queue()?, meshes, WAIT)?;
        Ok(())
    }

    /// Shares the one reserved transfer slot with VT. Give every second
    /// free opportunity to texture uploads while a new window fills.
    pub(in crate::landscape::render) fn advance(
        &mut self,
        renderer: &mut WindowRenderer,
        meshes: &mut Meshes,
        materials: &Materials,
        pages: &mut super::super::ground_pages::Pages,
        lens: Lens,
        probes: Option<&mut WindowProbes>,
    ) -> Result<bool> {
        #[cfg(feature = "frame-profiling")]
        let _timer = trace::zone("terrain_stream");
        self.stream.move_to(focus(self.layout, lens.eye));
        for s in &mut self.slots {
            s.fine = s.fine.saturating_add(STEP);
            if let Some(id) = s.id {
                s.rocks
                    .advance(ClusterFade::distance(self.layout, id, lens.eye));
            }
        }
        self.stream.advance(STEP);
        if self.uploading.is_none()
            && let Some(event) = self.stream.poll()?
            && event.status == Arrival::Published
        {
            let id = event.id;
            let slot = &mut self.slots[address(id, self.width)];
            let prepared = self.stream.prepared_mut(id).expect("published sector");
            slot.soil = prepared.soil;
            if let Some(p) = &mut slot.light {
                p.stage(prepared.light.take().expect("sector ray data"), meshes)?;
            }
            meshes.update(
                slot.template.mesh,
                prepared.mesh.take().expect("new sector mesh"),
            )?;
            slot.id = None;
            self.uploading = Some(id);
        }
        if self.pending.is_some()
            && !self.collect(&mut renderer.transfer_queue()?, meshes, Duration::ZERO)?
        {
            return Ok(true);
        }
        if std::mem::take(&mut self.cooldown) {
            return Ok(false);
        }
        let Some(id) = self.uploading else {
            return Ok(false);
        };
        let mut queue = renderer.transfer_queue()?;
        if !pages.collect(&mut queue, Duration::ZERO)? {
            return Ok(true);
        }
        if !queue.is_idle() {
            self.stats.deferred += 1;
            return Ok(true);
        }
        let i = address(id, self.width);
        let mut publish = false;
        let bytes;
        if self.relighting {
            let before = self.stats.ray_uploads;
            let frame = self.relight(
                renderer,
                meshes,
                probes.ok_or("missing dynamic probes")?,
                lens.eye,
                i,
            )?;
            self.pending = Some(frame);
            self.relighting = false;
            bytes = self.stats.ray_uploads - before;
            publish = true;
        } else {
            let slot = &self.slots[i];
            let mesh = slot.template.mesh;
            let progress = if let Some(p) = &slot.light {
                queue.stream_meshes(meshes, &[mesh, p.handles[0], p.handles[1]], UPLOAD)?
            } else {
                queue.stream_meshes(meshes, &[mesh], UPLOAD)?
            };
            bytes = progress.submitted_bytes;
            self.pending = progress.submission;
            if progress.remaining_bytes == 0 {
                let pairs = [slot.template, slot.outcrop.unwrap_or(slot.template)];
                renderer.register_streamed_pairs(SceneInput::new(
                    meshes,
                    materials,
                    &pairs[..1 + usize::from(slot.outcrop.is_some())],
                ))?;
                self.relighting = slot.light.is_some();
                publish = !self.relighting;
            }
        }
        self.cooldown = self.pending.is_some() && !self.relighting;
        if self.pending.is_some() {
            self.stats.submissions += 1;
            self.stats.submitted_bytes += bytes;
            #[cfg(feature = "frame-profiling")]
            if let Some(row) = trace::FrameCounters::current() {
                row.count("terrain_stream.submissions", 1);
                row.count("terrain_stream.transfer_bytes", bytes);
                self.issued = Some(row);
            }
        }
        if publish {
            self.slots[i].id = Some(id);
            self.slots[i].fine = 0;
            self.slots[i].rocks = ClusterFade::default();
            self.uploading = None;
            self.stats.meshes += 1;
        }
        Ok(self.pending.is_some())
    }

    pub(super) fn count(&mut self, draws: RockDraws) {
        self.stats.peak_instances = self.stats.peak_instances.max(draws.instances);
        self.stats.dropped = self.stats.dropped.saturating_add(draws.dropped as u64);
    }

    fn weight(&self, id: TileId) -> u8 {
        let s = &self.slots[address(id, self.width)];
        if s.id == Some(id) && self.stream.window().get(id).is_some() {
            s.fine
        } else {
            0
        }
    }

    /// A shared corner depends on exactly the sectors touching it. A
    /// missing neighbour collapses both ends of its edge to the horizon.
    fn corners(&self, eye: Vec3, id: TileId) -> [u8; 4] {
        let side = self.layout.side();
        let [lo, _] = self.layout.grid().bounds();
        std::array::from_fn(|k| {
            let [x, z] = [id[0] + k as u16 % 2, id[1] + k as u16 / 2];
            let mut fine = 255;
            for i in x.saturating_sub(1)..=x.min(side - 1) {
                for j in z.saturating_sub(1)..=z.min(side - 1) {
                    fine = fine.min(self.weight([i, j]));
                }
            }
            if side > self.width {
                let dx = (lo[0] + METRES * f32::from(x) - eye.x()).abs();
                let dz = (lo[1] + METRES * f32::from(z) - eye.z()).abs();
                let t = ((128. - dx.max(dz)) / 56.).clamp(0., 1.);
                fine = fine.min((255. * t * t * (3. - 2. * t)).round() as u8);
            }
            fine
        })
    }

    /// Only start a terrain occlusion test if the whole near plane is
    /// in air. At a missing or straddled sector, prefer an extra draw.
    pub(super) fn occluder(&self, eye: Vec3) -> Option<(crate::terrain::TerrainGrid, &[f32])> {
        let window = self.stream.window();
        let point = [eye.x(), eye.z()];
        let id = self.layout.sector(point)?;
        let grid = self.layout.window(id, [1, 1]).ok()?;
        let tile = window.get(id)?.tile();
        let atlas = window.atlas();
        let [x, z] = grid.lattice(point);
        let n = grid.cells();
        // ±0.25 m is half a fine cell. Check the endpoints of every
        // intersected triangle on the parent and on the fine lattice.
        if [x, z].iter().any(|&i| i < 1. || i >= (n - 1) as f32) {
            return None;
        }
        for j in (z - 0.5).floor() as usize..=(z + 0.5).ceil() as usize {
            for i in (x - 0.5).floor() as usize..=(x + 0.5).ceil() as usize {
                let parent = atlas.overview().height(grid.world([i, j]))?;
                let detail = tile.samples()[j * (n + 1) + i].elevation;
                if eye.y() < parent.max(detail) + 0.25 {
                    return None;
                }
            }
        }
        Some((self.layout.grid(), atlas.pond_floor()))
    }

    pub(super) fn forest(&self, eye: Vec3, mut visit: impl FnMut(&woodland::Page, [u8; 4])) {
        for id in self.stream.window().sectors() {
            if self.weight(id) == 0 {
                continue;
            }
            if let Some(p) = self.stream.prepared(id) {
                visit(&p.forest, Self::packed(self.corners(eye, id)));
            }
        }
    }

    fn packed(weights: [u8; 4]) -> [u8; 4] {
        weights.map(|w| ((u16::from(w) * 31 + 127) / 255) as u8)
    }

    pub(super) fn render(
        &mut self,
        camera: outcrops::Camera,
        draws: &mut Vec<RenderObject>,
        mut rocks: impl FnMut(&mut outcrops::Sites, [u8; 4], u8),
    ) -> Result<()> {
        let start = draws.len();
        let eye = camera.eye;
        let mut patches = [([0, 0], [0u8; 4], 0u8, f32::MAX); SLOTS];
        let mut n = 0;
        let [lo, _] = self.layout.grid().bounds();
        let side = self.layout.side();
        self.stats.coarse_patches = 0;
        self.stats.aggregates = 0;
        for (z, row) in self.rows.iter().enumerate() {
            let z0 = lo[1] + z as f32 * METRES;
            let mut first = usize::from(side);
            let mut last = 0;
            for (i, &(p, r)) in row.bounds.iter().enumerate() {
                if camera.depth(p, r).is_some() || camera.casts(p, r) {
                    first = first.min(i);
                    last = i + 1;
                }
            }
            // Draw the smallest contiguous row interval covering the
            // frustum and the swept receiver volume. Each change to the
            // residency mask splits at most one interval per channel.
            if first >= last {
                continue;
            }
            let mut from = [first; 2];
            let mut previous = [None; 2];
            for x in first..=last {
                let mut current = [None; 2];
                if x < last {
                    let id = [x as u16, z as u16];
                    let weights = if self.weight(id) == 0 {
                        [0; 4]
                    } else {
                        self.corners(eye, id)
                    };
                    let packed = Self::packed(weights);
                    let fade = if packed == [0; 4] {
                        current[0] = Some(0);
                        self.stats.coarse_patches += 1;
                        0
                    } else {
                        let x0 = lo[0] + x as f32 * METRES;
                        let slot = &self.slots[address(id, self.width)];
                        let mut transform = Transform::new([
                            [METRES, 0., 0., x0],
                            [0., 1., 0., 0.],
                            [0., 0., METRES, z0],
                        ])?
                        .with_patch_weights(weights);
                        if self.quality {
                            transform = transform.with_capture_token(1)?;
                        }
                        if slot.soil == mesh::INDICES {
                            draws.push(slot.template.with_transform(transform));
                        } else {
                            let mut stone = slot
                                .outcrop
                                .expect("prepared mineral surface")
                                .with_transform(transform.with_patch_controls(weights));
                            if slot.soil == 0 {
                                draws.push(stone);
                            } else {
                                let mut soil = slot.template.with_transform(transform);
                                stone.casts_shadow = false;
                                soil.casts_shadow = false;
                                draws.push(soil.with_index_range(0..slot.soil)?);
                                draws.push(stone.with_index_range(slot.soil..mesh::INDICES)?);
                                // Share the meshlet ordering across both material
                                // ranges. No face is submitted to VSM twice.
                                let mut caster = slot.template.with_transform(transform);
                                caster.camera_visible = false;
                                draws.push(caster);
                            }
                        }
                        let coverage = slot.rocks.coverage;
                        let distance = (x0 + 32. - eye.x()).powi(2) + (z0 + 32. - eye.z()).powi(2);
                        patches[n] = (id, packed, coverage, distance);
                        n += 1;
                        coverage
                    };
                    if fade < 255 {
                        current[1] = Some(fade);
                    }
                }
                for i in 0..2 {
                    if current[i] == previous[i] {
                        continue;
                    }
                    let a = row.offsets[from[i]][i];
                    let b = row.offsets[x][i];
                    if a < b
                        && let Some(fade) = previous[i]
                    {
                        let mut draw = if i == 0 {
                            row.bed
                        } else {
                            row.rocks.expect("nonempty range")
                        };
                        if i == 1 {
                            draw.transform = draw.transform.with_lod_coverage(fade, true);
                            self.stats.aggregates += (b - a) as usize / 72;
                        }
                        // Distant clusters never cast over a coming live
                        // cluster. Use the coarser bed until the slot exists.
                        draw.casts_shadow = (i == 0 || fade < 128)
                            && row.bounds[from[i]..x]
                                .iter()
                                .any(|&(p, r)| camera.casts(p, r));
                        draw.surface.indirect_shadow_source = IndirectShadowSource::Disabled;
                        draws.push(draw.with_index_range(a..b)?);
                    }
                    previous[i] = current[i];
                    from[i] = x;
                }
            }
        }
        self.stats.visible_patches = n;
        debug_assert!(draws.len() - start <= MAX_DRAWS);
        patches[..n].sort_unstable_by(|a, b| a.3.total_cmp(&b.3));
        for &(id, weights, fade, _) in &patches[..n] {
            if fade == 0 {
                continue;
            }
            let payload = self
                .stream
                .prepared_mut(id)
                .expect("selected resident sector");
            rocks(&mut payload.sites, weights, fade);
        }
        #[cfg(feature = "frame-profiling")]
        if let Some(row) = trace::FrameCounters::current() {
            row.count("terrain_stream.patches", n as u64);
            row.count("terrain_stream.coarse", self.stats.coarse_patches as u64);
            row.count("terrain_stream.aggregates", self.stats.aggregates as u64);
            row.count(
                "terrain_stream.resident_bytes",
                self.stream.window().resident_bytes() as u64,
            );
            row.count("terrain_stream.pending", self.stream.pending() as u64);
        }
        Ok(())
    }
}
