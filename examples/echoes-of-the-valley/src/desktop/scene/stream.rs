//! A region owns its terrain, scatter, placements, material and lighting as a
//! single publication. Shared models, the distant proxy and sky remain visible
//! independently of the I/O and device queues.
use super::*;
use crate::streaming::{
    CELLS, DRAW_IO as IO_SLOTS, FLOOR, Kind, Lease, Loaded, Stage, Streams, tile_bytes,
};
use sashiko::regions::{
    RegionId, RegionLoader, Regions, Request, StreamBudget, StreamCost, StreamMemory,
};
use sashiko_renderer::{
    AssetPrepareError, CapacityRecovery,
    core::{graph::BufferDesc, runtime::FrameId},
    passes::pbr::{MATERIAL_BYTES, VERTEX_BYTES},
    pipeline::{AssetCandidate, RetireAssets, UploadBudget},
};

mod budget;
mod flowers;
mod retirement;
pub(super) use budget::PLACEMENT_BYTES;
#[cfg(feature = "capture")]
use budget::TILE;
use budget::{Admission, IO, Turn, Work};
use retirement::Retirements;

const PARTS: usize = 5;
pub(super) const SLOTS: usize = (CELLS + 1) * PARTS + 2;
const DIFFUSE: usize = 16384;
const SPECULAR: usize = 349184;
const ALBEDO: usize = 349524;
const PAGE_SIDE: u32 = world::SURFACE_SIDE as u32;
fn textures() -> [ImageDesc; 4] {
    let mut color = ImageDesc::rgba8_srgb(256, 256);
    color.mip_levels = 9;
    let mut reflection = ImageDesc::rgba16_float(256, 128);
    reflection.mip_levels = 5;
    [
        color,
        ImageDesc::rgba16_float(64, 32),
        reflection,
        ImageDesc::rgba8(PAGE_SIDE, PAGE_SIDE * 2),
    ]
}
pub(super) fn reserve_images(descs: &mut Vec<ImageDesc>, virtual_terrain: bool) {
    flowers::reserve_images(descs);
    for _ in 0..=CELLS {
        descs.extend(
            textures()
                .into_iter()
                .take(if virtual_terrain { 4 } else { 3 }),
        );
    }
}

pub(super) fn buffers(plan: &WorldAssets<'_>, virtual_terrain: bool) -> Vec<BufferDesc> {
    let mut buffers = vec![
        BufferDesc {
            size: MATERIAL_BYTES as u64
        };
        2 * CELLS + 8
    ];
    for _ in 0..=CELLS {
        let size = if plan.terrain_meshlets {
            SHADOW_GRID_SIZE
        } else {
            [2601, 15000]
        };
        let ground = std::iter::repeat_n(size, if virtual_terrain { 1 } else { 2 });
        for [v, i] in ground.chain(plant_sizes(plan.peak)).filter(|s| s[0] != 0) {
            buffers.push(BufferDesc {
                size: (v * VERTEX_BYTES) as u64,
            });
            buffers.push(BufferDesc {
                size: (i * 4) as u64,
            });
        }
    }
    flowers::reserve_buffers(&mut buffers);
    buffers
}

struct Decoded {
    surface: Arc<Surface>,
    land: (MeshData, Option<MeshData>),
    page: Option<Vec<u8>>,
    plants: Vegetation,
    instances: Vec<lod::Instance>,
    flowers: Vec<landscape::Flower>,
    material: Option<Vec<u8>>,
    light: Option<Vec<u8>>,
}
fn lighting(folder: &Path, i: usize) -> Result<Vec<u8>> {
    let bytes = tile_bytes(folder, "light", i, *b"VLI1", DIFFUSE + SPECULAR)?;
    if bytes
        .as_chunks::<2>()
        .0
        .iter()
        .any(|b| u16::from_le_bytes(*b) & 0x7c00 == 0x7c00)
    {
        return Err("non-finite regional lighting".into());
    }
    Ok(bytes)
}
impl Decoded {
    fn read(
        folder: &Path,
        r: RegionId,
        surface: Arc<Surface>,
        peak: world::Population,
        terrain_meshlets: bool,
    ) -> Result<Self> {
        let i = (r.z * 5 + r.x) as usize;
        let fallback = |kind: &str, e: &dyn std::fmt::Display| eprintln!("{kind}-{i:02}.tile: {e}");
        let plants = vegetation(i, &surface.layout, peak)?;
        let material = plants
            .iter()
            .any(Option::is_some)
            .then(|| {
                tile_bytes(folder, "material", i, *b"VMT1", ALBEDO + 4)
                    .inspect_err(|e| fallback("material", e))
                    .ok()
            })
            .flatten();
        let light = lighting(folder, i)
            .inspect_err(|e| fallback("light", e))
            .ok();
        let instances = surface.props.iter().map(lod::Instance::new).collect();
        let flowers = landscape::flowers(r, &surface);
        let page = surface.layout.landscape.as_ref().and_then(|scene| {
            let key = sashiko::asset::vt::PageKey::leaf([r.x as u16, r.z as u16]);
            scene
                .surface_page(key)
                .inspect_err(|e| eprintln!("VT {key:?}: {e}; using resident root"))
                .ok()
        });
        Ok(Self {
            land: plane(&surface, terrain_meshlets)?,
            page,
            instances,
            flowers,
            surface,
            plants,
            material,
            light,
        })
    }
    fn bytes(&self, i: usize) -> Option<&[u8]> {
        match i {
            0 => self.material.as_ref().map(|m| &m[4..]),
            1 => self.light.as_ref().map(|l| &l[..DIFFUSE]),
            2 => self.light.as_ref().map(|l| &l[DIFFUSE..]),
            3 => self.page.as_deref(),
            _ => None,
        }
    }
}

struct Upload {
    request: Request,
    data: Decoded,
    next: usize,
    ticket: Option<FrameId>,
    images: [Option<ManagedImage>; 4],
    lease: Lease,
}

impl Upload {
    fn poll(&mut self, renderer: &mut WindowRenderer) -> Result<bool> {
        if let Some(t) = self.ticket {
            if !renderer.poll_texture_upload(t)? {
                return Ok(false);
            }
            self.ticket = None;
        }
        Ok(true)
    }
    fn advance(&mut self, renderer: &mut WindowRenderer, turn: &mut Turn) -> Result<bool> {
        for (i, desc) in textures().into_iter().enumerate().skip(self.next) {
            let Some(bytes) = self.data.bytes(i) else {
                continue;
            };
            if bytes.len() as u64 > turn.budget.bytes {
                return Err("terrain image exceeds one transfer".into());
            }
            match renderer.upload_texture_mips("valley maps", desc, 0..desc.mip_levels, bytes) {
                Ok((ticket, image)) => {
                    turn.texture_sent(bytes.len());
                    self.ticket = Some(ticket);
                    self.images[i] = Some(image);
                    self.next = i + 1;
                }
                Err(e) if turn.defer(&e) => {}
                Err(e) => return Err(e.into()),
            }
            return Ok(false);
        }
        Ok(true)
    }
    fn stage(self, lib: &mut Library, paints: [MaterialHandle; 4]) -> Result<Transfer> {
        let [soil, stone, grass, petals] = paints;
        let [color, diffuse, specular, page] = self.images;
        let r = self.request.region();
        let key = PageKey::leaf([r.x as u16, r.z as u16]);
        let mut detail = None;
        let ground = if let Some(scene) = &self.data.surface.layout.landscape {
            // Upload::poll has observed the last accepted image completion.
            if let Some(image) = page {
                lib.maps.pages(scene.revision)?.attach(key, image)?;
                detail = Some((scene.revision, key));
            }
            Some(lib.terrain(scene, Some(key))?)
        } else {
            None
        };
        let environment = diffuse.as_ref().zip(specular.as_ref()).map(|(d, s)| {
            let sky = &lib.maps.environment;
            EnvironmentMaps {
                irradiance: d.snapshot().clone(),
                reflection: s.snapshot().clone(),
                brdf_lut: sky.brdf_lut.clone(),
                nits_per_unit: sky.nits_per_unit,
                yaw_radians: sky.yaw_radians,
                max_prefilter_lod: sky.max_prefilter_lod,
            }
        });
        let material = if let (Some(image), Some(bytes)) = (&color, &self.data.material) {
            let component = |i: usize| f32::from(bytes[i]) / 255.;
            let mut p = PbrParams::color([component(1), component(2), component(3), 1.]);
            p.textures.base_color = Some(image.snapshot().clone().into());
            p.factors.roughness = component(0);
            p.factors.double_sided = true;
            Some(lib.materials.create_pbr(p)?)
        } else {
            None
        };
        let mut object = |data, mat| -> Result<RenderObject> {
            Ok(lib.shape(data, mat)?.object(Transform::IDENTITY))
        };
        let (a, b) = self.data.land;
        let mut parts = Vec::with_capacity(PARTS);
        parts.push(object(a, ground.unwrap_or(soil))?);
        if let Some(b) = b {
            parts.push(object(b, stone)?);
        }
        let terrain_count = parts.len();
        let grass = material.unwrap_or(grass);
        let has_grass = self.data.plants[0].is_some();
        for (mesh, paint) in self.data.plants.into_iter().zip([grass, petals, grass]) {
            if let Some(plant) = mesh {
                parts.push(object(plant.mesh, paint)?.with_index_range(0..plant.indices)?);
            }
        }
        let candidate = AssetCandidate::new(&lib.meshes, &lib.materials, &parts)?;
        Ok(Transfer {
            request: self.request,
            candidate,
            patch: Patch {
                lease: self.lease,
                surface: self.data.surface,
                morph: 255,
                parts,
                instances: self.data.instances,
                flowers: self.data.flowers,
                terrain_count,
                has_grass,
                materials: [ground, material],
                environment,
                detail,
                _owners: [color, diffuse, specular],
            },
        })
    }
}
struct Patch {
    morph: u8,
    surface: Arc<Surface>,
    parts: Vec<RenderObject>,
    instances: Vec<lod::Instance>,
    flowers: Vec<landscape::Flower>,
    terrain_count: usize,
    has_grass: bool,
    materials: [Option<MaterialHandle>; 2],
    environment: Option<EnvironmentMaps>,
    detail: Option<(Digest, PageKey)>,
    _owners: [Option<ManagedImage>; 3],
    lease: Lease,
}

impl Patch {
    fn needs_flowers(&self, focus: Vec3) -> bool {
        self.flowers.iter().any(|f| (f.pos - focus).length() < 85.)
    }
    fn draw_terrain(&mut self, visible: &mut Vec<RenderObject>) {
        for mut terrain in self.parts[..self.terrain_count].iter().copied() {
            terrain.transform = terrain.transform.with_terrain_morph(self.morph);
            visible.push(terrain);
        }
        self.morph = self.morph.saturating_sub(17);
    }

    fn draw_meadow(&self, cell: RegionId, view: &LodView<'_>, visible: &mut Vec<RenderObject>) {
        if self.parts.len() == self.terrain_count {
            return;
        }
        let center = at([(cell.x - 2) as f32 * 100., (cell.z - 2) as f32 * 100.]);
        let distance = (view.focus - center).length();
        for (mut part, range) in self.parts[self.terrain_count..].iter().copied().zip([
            if self.has_grass { 115. } else { 105. },
            105.,
            105.,
        ]) {
            let coverage = fade(distance, range * view.scale);
            if coverage > 0 {
                part.transform = part.transform.with_lod_coverage(coverage, false);
                part.casts_shadow &= distance < 65. * view.scale;
                visible.push(part);
            }
        }
    }

    fn retire(
        self,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
        cancel: Option<&mut AssetCandidate>,
    ) -> Result<Lease> {
        let meshes: [_; PARTS] =
            std::array::from_fn(|i| self.parts[i.min(self.parts.len() - 1)].mesh);
        let pairs: [_; PARTS] =
            std::array::from_fn(|i| (meshes[i], self.parts[i.min(self.parts.len() - 1)].material));
        let materials: &[MaterialHandle] = match self.materials {
            [Some(a), Some(b)] => &[a, b],
            [Some(a), None] | [None, Some(a)] => &[a],
            [None, None] => &[],
        };
        let mut retire = RetireAssets {
            meshes: &meshes[..self.parts.len()],
            materials,
            pairs: &[],
        };
        if let Some(candidate) = cancel {
            renderer.cancel_candidate(candidate, &mut lib.meshes, &mut lib.materials, retire)?;
        } else {
            retire.pairs = &pairs[..self.parts.len()];
            let mut empty = AssetCandidate::new(&lib.meshes, &lib.materials, &[])?;
            renderer.commit_candidate(&mut empty, &mut lib.meshes, &mut lib.materials, retire)?;
        }
        if let Some((generation, page)) = self.detail {
            lib.maps
                .pages(generation)?
                .detach(page)
                .ok_or("untracked terrain image")?;
        }
        Ok(self.lease)
    }
}

struct Transfer {
    request: Request,
    patch: Patch,
    candidate: AssetCandidate,
}
type Reply = std::result::Result<Decoded, String>;
pub(super) struct Cover {
    models: flowers::Flowers,
    io: RegionLoader<Loaded<Reply>, (Arc<Surface>, Lease)>,
    cells: Regions<Patch>,
    upload: Option<Upload>,
    transfer: Option<Transfer>,
    paints: [MaterialHandle; 4],
    retiring: Retirements,
    retry: Option<Turn>,
    pressure: u8,
    #[cfg(feature = "capture")]
    admitted: u64,
    #[cfg(feature = "capture")]
    deferred: u64,
    #[cfg(feature = "capture")]
    counts: [usize; 5],
}

fn current(g: &Game, r: RegionId, surface: &Arc<Surface>) -> bool {
    g.world.surface(r).is_some_and(|p| Arc::ptr_eq(p, surface))
}
impl Cover {
    pub(super) fn open(
        lib: &mut Library,
        folder: &Path,
        palette: &landscape::Palette,
        plan: &WorldAssets<'_>,
    ) -> Result<Self> {
        let peak = plan.peak;
        let terrain_meshlets = plan.terrain_meshlets;
        let root = folder.to_owned();
        let grass = lib.paint("", [0.26, 0.32, 0.074], 0.)?;
        let petals = lib.paint("", [0.98, 0.32, 0.018], 1500.)?;
        let paints = [palette.soil, palette.cliff, grass, petals];
        Ok(Self {
            models: flowers::Flowers::open(folder)?,
            io: RegionLoader::with_payload(
                IO_SLOTS.try_into()?,
                move |r, (s, lease): (Arc<Surface>, Lease)| {
                    lease.load(|| {
                        Decoded::read(&root, r, s, peak, terrain_meshlets)
                            .map_err(|e| e.to_string())
                    })
                },
            )?,
            cells: Regions::new(CELLS),
            paints,
            retiring: Retirements::new(),
            retry: None,
            pressure: 0,
            #[cfg(feature = "capture")]
            admitted: 0,
            #[cfg(feature = "capture")]
            deferred: 0,
            transfer: None,
            upload: None,
            #[cfg(feature = "capture")]
            counts: [0; 5],
        })
    }
    pub(super) fn prepare(&self, assets: &mut SceneAssets<'_>) {
        assets.reserve_streaming_slots(SLOTS + (MAX_PLACEMENTS + 1) * 3);
        if let Some(pieces) = self.models.pieces() {
            for piece in pieces {
                assets.add_object(piece.object(Transform::IDENTITY));
            }
        }
        for (_, patch) in self.cells.resident() {
            for &object in &patch.parts {
                assets.add_object(object)
            }
        }
    }
    // Explicit resize/shutdown only. A cancelled image still owns its ticket.
    pub(super) fn drain(&mut self, renderer: &mut WindowRenderer) -> Result<()> {
        self.models.drain(renderer)?;
        if let Some(u) = &mut self.upload {
            let begin = Instant::now();
            while !u.poll(renderer)? {
                if begin.elapsed() > Duration::from_secs(60) {
                    return Err("stream upload timed out".into());
                }
                std::thread::yield_now();
            }
        }
        Ok(())
    }
    fn unload(
        &mut self,
        request: Request,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        if self.cells.cancel(request) {
            if self.transfer.as_ref().is_some_and(|t| t.request == request) {
                let mut t = self.transfer.take().unwrap();
                let lease = t.patch.retire(lib, renderer, Some(&mut t.candidate))?;
                self.retiring.patch(lease, renderer);
            }
            #[cfg(feature = "capture")]
            {
                self.counts[2] += 1;
            }
        } else {
            let lease = self
                .cells
                .retire(request)
                .unwrap()
                .retire(lib, renderer, None)?;
            self.retiring.patch(lease, renderer);
            #[cfg(feature = "capture")]
            {
                self.counts[1] += 1;
            }
        }
        Ok(())
    }

    // A long frame reduces speculative work for the next twelve frames.
    pub(super) fn pace(&mut self, interval: Duration) {
        self.pressure = if interval > Duration::from_millis(25) && self.pressure == 0 {
            12
        } else {
            self.pressure.saturating_sub(1)
        };
    }

    fn obsolete(&self, g: &Game, here: RegionId) -> Option<Request> {
        self.cells.requests().find(|&r| {
            let cell = r.region();
            !here.neighbors_or_same(cell)
                || !g.world.active(cell)
                || self
                    .cells
                    .active(cell)
                    .is_some_and(|(p, _)| !current(g, cell, &p.surface))
                || self
                    .transfer
                    .as_ref()
                    .is_some_and(|t| t.request == r && !current(g, cell, &t.patch.surface))
        })
    }

    fn admit(&mut self, g: &Game, focus: Vec3, here: RegionId) -> Result<UploadBudget> {
        let needs_current = !self.cells.requests().any(|r| r.region() == here);
        let mut admission = Admission::new(
            self.cells.resident().count(),
            self.io.available(),
            self.upload.is_some() || self.transfer.is_some(),
            self.retiring.patch_count(),
            needs_current,
            self.pressure,
        )?;
        for region in g
            .world
            .priority(focus)
            .ordered(here)
            .filter(|&r| in_bounds(r))
        {
            if self.io.available() == 0 {
                break;
            }
            let Some(surface) = g.world.surface(region) else {
                continue;
            };
            if self.cells.requests().any(|r| r.region() == region) {
                continue;
            }
            let current = region == here;
            let margin = if current {
                FLOOR
            } else {
                budget::PREFETCH_MARGIN
            };
            let lease = if admission.request(current) {
                g.world
                    .streams()
                    .request(Kind::Patch, budget::PATCH, IO, margin)?
            } else {
                None
            };
            let Some(lease) = lease else {
                #[cfg(feature = "capture")]
                {
                    self.deferred += 1;
                    if !current {
                        g.world.streams().diagnostics.wait_for_prefetch();
                    }
                }
                break;
            };
            let request = self.cells.request(region).expect("at most nine neighbors");
            if !self.io.try_start_with(request, (surface.clone(), lease))? {
                self.cells.cancel(request);
                break;
            }
            #[cfg(feature = "capture")]
            {
                self.admitted += IO;
            }
        }
        Ok(admission.into_upload_budget())
    }

    fn schedule(
        &mut self,
        streams: &Streams,
        focus: Vec3,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<Option<Work>> {
        if self.upload.is_some() || self.transfer.is_some() {
            return Ok(Some(Work::Terrain));
        }
        let visitor = {
            let mut visitors = self
                .cells
                .resident()
                .filter_map(|(r, p)| p.needs_flowers(focus).then_some(r.region()));
            let visitor = visitors.next();
            #[cfg(feature = "capture")]
            streams
                .diagnostics
                .flowers(usize::from(visitor.is_some()) + visitors.count());
            visitor
        };
        match self
            .models
            .schedule(visitor, lib, renderer, &mut self.retiring, streams)?
        {
            flowers::Lane::Ready(r) => return Ok(Some(Work::Flowers(r))),
            flowers::Lane::Busy => return Ok(None),
            flowers::Lane::Free => {}
        }
        let Some((request, loaded)) = self.io.try_finish()? else {
            return Ok(None);
        };
        let Some((result, lease)) = loaded.accept(&mut self.cells, request) else {
            return Ok(None);
        };
        let data = result?;
        lease.stage(Stage::Uploading);
        #[cfg(feature = "capture")]
        if data.light.is_none()
            || data.material.is_none() && data.plants.iter().any(Option::is_some)
            || data.surface.layout.landscape.is_some() && data.page.is_none()
        {
            self.counts[4] += 1;
        }
        self.upload = Some(Upload {
            lease,
            request,
            data,
            next: 0,
            ticket: None,
            images: [None, None, None, None],
        });
        Ok(Some(Work::Terrain))
    }

    pub(super) fn update(
        &mut self,
        g: &Game,
        focus: Vec3,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        self.retry = None;
        let here = id(focus);
        let transfer_ready = self.retiring.collect(lib, renderer)?;
        if let Some(old) = self.obsolete(g, here) {
            return self.unload(old, lib, renderer);
        }
        let budget = self.admit(g, focus, here)?;
        if transfer_ready
            && let Some(work) = self.schedule(g.world.streams(), focus, lib, renderer)?
        {
            self.transfer_once(Turn::new(work, budget), g, lib, renderer)?;
        }
        Ok(())
    }

    pub(super) fn retry_transfer(
        &mut self,
        g: &Game,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        if let Some(turn) = self.retry.take() {
            self.transfer_once(turn, g, lib, renderer)?;
        }
        Ok(())
    }

    fn transfer_once(
        &mut self,
        mut turn: Turn,
        g: &Game,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        #[cfg(feature = "capture")]
        let before = turn.budget.bytes;
        match turn.work {
            Work::Terrain => self.advance_terrain(&mut turn, g, lib, renderer)?,
            Work::Flowers(r) => self.models.advance(r, lib, renderer, &mut turn)?,
        }
        #[cfg(feature = "capture")]
        let stats = (
            match turn.work {
                Work::Terrain => Kind::Patch,
                Work::Flowers(_) => Kind::Flowers,
            },
            before - turn.budget.bytes,
        );
        self.retry = turn.retry();
        #[cfg(feature = "capture")]
        g.world
            .streams()
            .diagnostics
            .transfer(stats.0, stats.1, self.retry.is_some());
        Ok(())
    }

    fn advance_terrain(
        &mut self,
        turn: &mut Turn,
        g: &Game,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        if self.transfer.is_none() {
            let u = self.upload.as_mut().unwrap();
            if !u.poll(renderer)? {
                return Ok(());
            }
            if !self.cells.loading(u.request) || !current(g, u.request.region(), &u.data.surface) {
                self.cells.cancel(u.request);
                self.upload = None;
                return Ok(());
            }
            if !u.advance(renderer, turn)? {
                return Ok(());
            }
            self.transfer = Some(self.upload.take().unwrap().stage(lib, self.paints)?);
        }
        self.publish_terrain(turn, g, lib, renderer)
    }

    fn publish_terrain(
        &mut self,
        turn: &mut Turn,
        g: &Game,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        let t = self.transfer.as_mut().unwrap();
        match renderer.poll_candidate(
            &mut t.candidate,
            &mut lib.meshes,
            &mut lib.materials,
            &mut turn.budget,
        ) {
            Ok(poll) if poll.is_pending() => return Ok(()),
            Err(e) if turn.defer(&e) => return Ok(()),
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }
        renderer.commit_candidate(
            &mut t.candidate,
            &mut lib.meshes,
            &mut lib.materials,
            RetireAssets::default(),
        )?;
        let t = self.transfer.take().unwrap();
        t.patch.lease.stage(Stage::Resident);
        self.cells
            .publish(t.request, g.clock, || Ok::<_, ()>(t.patch))
            .unwrap();
        #[cfg(feature = "capture")]
        {
            self.counts[0] += 1;
            self.counts[3] = self.counts[3].max(self.cells.resident().count());
        }
        Ok(())
    }
    pub(super) fn ready(&self, g: &Game, r: RegionId) -> bool {
        self.cells
            .active(r)
            .is_some_and(|(p, _)| current(g, r, &p.surface))
    }
    pub(super) fn lighting(&self, g: &Game, r: RegionId) -> Option<&EnvironmentMaps> {
        let (p, _) = self.cells.active(r)?;
        if current(g, r, &p.surface) {
            p.environment.as_ref()
        } else {
            None
        }
    }
    fn patches(&mut self, view: &LodView<'_>, mut visit: impl FnMut(RegionId, &mut Patch)) {
        #[cfg(feature = "review")]
        if view.review {
            // The order of resident slots depends on the camera's approach.
            let mut patches = [const { None }; 25];
            for (r, patch) in self.cells.resident_mut() {
                let id = r.region();
                if current(view.game, id, &patch.surface) {
                    patches[(id.x + id.z * 5) as usize] = Some((id, patch));
                }
            }
            for (id, patch) in patches.into_iter().flatten() {
                visit(id, patch);
            }
            return;
        }
        for (r, patch) in self.cells.resident_mut() {
            if current(view.game, r.region(), &patch.surface) {
                visit(r.region(), patch);
            }
        }
    }
    pub(super) fn draw_placements(
        &mut self,
        view: &LodView<'_>,
        palette: &landscape::Palette,
        visible: &mut Vec<RenderObject>,
        #[cfg(feature = "review")] mut review: Option<&mut Review>,
    ) {
        #[cfg(feature = "review")]
        if let Some(s) = &mut review {
            s.picks.clear()
        }
        let pieces = self.models.pieces();
        self.patches(view, |_, patch| {
            // The patch retains the same immutable surface used to build the instances.
            for (prop, item) in patch.surface.props.iter().zip(&mut patch.instances) {
                #[cfg(feature = "review")]
                let start = visible.len();
                item.append(prop, palette, view, visible);
                #[cfg(feature = "review")]
                if let Some(s) = &mut review {
                    s.picks.extend(
                        (start..visible.len())
                            .filter(|&i| visible[i].camera_visible)
                            .map(|i| (prop.id, i)),
                    );
                }
            }
            if let Some(models) = pieces {
                for flower in &patch.flowers {
                    flower.draw(view, models, visible);
                }
            }
        });
    }

    #[cfg(feature = "editor")]
    pub(super) fn inspect(&self, g: &Game, e: &mut super::super::editor::Editor) {
        e.ready = std::array::from_fn(|i| self.ready(g, cell(i)));
        e.loading = self
            .cells
            .requests()
            .filter(|&r| self.cells.loading(r))
            .count();
    }
    pub(super) fn draw_terrain(
        &mut self,
        view: &LodView<'_>,
        visible: &mut Vec<RenderObject>,
        terrain_only: bool,
    ) {
        self.patches(view, |r, patch| {
            patch.draw_terrain(visible);
            if !terrain_only {
                patch.draw_meadow(r, view, visible);
            }
        });
    }

    #[cfg(feature = "review")]
    pub(super) fn settled(&self) -> bool {
        self.cells.resident().all(|(_, p)| p.morph == 0)
    }

    #[cfg(feature = "capture")]
    pub(super) fn complete(
        &self,
        g: &Game,
        focus: Vec3,
        include: impl Fn(RegionId) -> bool,
    ) -> bool {
        id(focus)
            .neighborhood()
            .filter(|&r| in_bounds(r) && include(r))
            .all(|r| self.ready(g, r))
            && self.counts[4] == 0
            && (self.models.pieces().is_some()
                || !self.cells.resident().any(|(_, p)| p.needs_flowers(focus)))
    }

    #[cfg(feature = "capture")]
    pub(super) fn report(&self) {
        self.models.report();
        println!(
            "terrain requests {} bytes, deferred {} times, payload per cell CPU {} GPU {}",
            self.admitted, self.deferred, TILE.cpu_bytes, TILE.gpu_bytes
        );
        let [installed, retired, cancelled, peak, errors] = self.counts;
        println!(
            "regions installed={installed} retired={retired} cancelled={cancelled} peak={peak} errors={errors}"
        );
    }
}
