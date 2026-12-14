//! A region owns its terrain, scatter, placements, material and lighting as a
//! single publication. Shared models, the distant proxy and sky remain visible
//! independently of the I/O and device queues.
use super::*;
use sashiko::regions::{RegionId, RegionLoader, Regions, Request, StreamBudget, StreamCost};
use sashiko_renderer::{
    AssetPrepareError, CapacityRecovery,
    core::{graph::BufferDesc, runtime::FrameId},
    passes::pbr::{MATERIAL_BYTES, VERTEX_BYTES},
    pipeline::{AssetCandidate, RetireAssets, UploadBudget},
};

mod budget;
mod flowers;
use budget::{Admission, Turn, Work};
#[cfg(feature = "capture")]
use budget::{IO, TILE};

const IO_SLOTS: usize = 2;
const CELLS: usize = 9;
const PARTS: usize = 5;
pub(super) const SLOTS: usize = (CELLS + 1) * PARTS + 2;
const DIFFUSE: usize = 16384;
const SPECULAR: usize = 349184;
const ALBEDO: usize = 349524;
fn textures() -> [ImageDesc; 3] {
    let mut color = ImageDesc::rgba8_srgb(256, 256);
    color.mip_levels = 9;
    let mut reflection = ImageDesc::rgba16_float(256, 128);
    reflection.mip_levels = 5;
    [color, ImageDesc::rgba16_float(64, 32), reflection]
}
pub(super) fn reserve_images(descs: &mut Vec<ImageDesc>) {
    flowers::reserve_images(descs);
    for _ in 0..=CELLS {
        descs.extend(textures());
    }
}

pub(super) fn buffers() -> Vec<BufferDesc> {
    let mut buffers = vec![
        BufferDesc {
            size: MATERIAL_BYTES as u64
        };
        CELLS + 7
    ];
    for _ in 0..=CELLS {
        for (v, i) in [
            (2601, 15000),
            (2601, 15000),
            (TUFTS * 18, TUFTS * 18),
            (CLUSTERS * 42, CLUSTERS * 108),
            (CLUSTERS * 36, CLUSTERS * 36),
        ] {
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
    land: [MeshData; 2],
    plants: Option<[MeshData; 3]>,
    placements: Vec<Placement>,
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
        palette: landscape::Palette,
    ) -> Result<Self> {
        let i = (r.z * 5 + r.x) as usize;
        let fallback = |kind: &str, e: &dyn std::fmt::Display| eprintln!("{kind}-{i:02}.tile: {e}");
        let plants = vegetation(folder, i, &surface.layout)
            .inspect_err(|e| fallback("meadow", e))
            .ok();
        let material = tile_bytes(folder, "material", i, *b"VMT1", ALBEDO + 4)
            .inspect_err(|e| fallback("material", e))
            .ok();
        let light = lighting(folder, i)
            .inspect_err(|e| fallback("light", e))
            .ok();
        let (placements, flowers) = palette.placements(r, &surface);
        Ok(Self {
            land: plane(&surface)?,
            placements,
            flowers,
            surface,
            plants,
            material,
            light,
        })
    }
    fn bytes(&self, i: usize) -> Option<&[u8]> {
        match i {
            0 if self.plants.is_some() => self.material.as_ref().map(|m| &m[4..]),
            1 => self.light.as_ref().map(|l| &l[..DIFFUSE]),
            2 => self.light.as_ref().map(|l| &l[DIFFUSE..]),
            _ => None,
        }
    }
}

struct Upload {
    request: Request,
    data: Decoded,
    next: usize,
    ticket: Option<FrameId>,
    images: [Option<ManagedImage>; 3],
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
        let [color, diffuse, specular] = self.images;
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
        let [a, b] = self.data.land;
        let mut parts = Vec::with_capacity(PARTS);
        parts.extend([object(a, soil)?, object(b, stone)?]);
        if let Some([a, b, c]) = self.data.plants {
            let grass = material.unwrap_or(grass);
            parts.extend([object(a, grass)?, object(b, petals)?, object(c, grass)?]);
        }
        let candidate = AssetCandidate::new(&lib.meshes, &lib.materials, &parts)?;
        Ok(Transfer {
            request: self.request,
            candidate,
            patch: Patch {
                surface: self.data.surface,
                morph: 255,
                parts,
                placements: self.data.placements,
                flowers: self.data.flowers,
                material,
                environment,
                _owners: [color, diffuse, specular],
            },
        })
    }
}
struct Patch {
    morph: u8,
    surface: Arc<Surface>,
    parts: Vec<RenderObject>,
    placements: Vec<Placement>,
    flowers: Vec<landscape::Flower>,
    material: Option<MaterialHandle>,
    environment: Option<EnvironmentMaps>,
    _owners: [Option<ManagedImage>; 3],
}

impl Patch {
    fn draw_terrain(&mut self, visible: &mut Vec<RenderObject>) {
        for mut terrain in self.parts[..2].iter().copied() {
            terrain.transform = terrain.transform.with_terrain_morph(self.morph);
            visible.push(terrain);
        }
        self.morph = self.morph.saturating_sub(17);
    }

    fn draw_meadow(&self, cell: RegionId, view: &LodView<'_>, visible: &mut Vec<RenderObject>) {
        if self.parts.len() != PARTS {
            return;
        }
        let center = at([(cell.x - 2) as f32 * 100., (cell.z - 2) as f32 * 100.]);
        let distance = (view.focus - center).length();
        for (mut part, range) in self.parts[2..].iter().copied().zip([115., 105., 105.]) {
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
    ) -> Result<()> {
        let meshes: [_; PARTS] =
            std::array::from_fn(|i| self.parts[i.min(self.parts.len() - 1)].mesh);
        let pairs: [_; PARTS] =
            std::array::from_fn(|i| (meshes[i], self.parts[i.min(self.parts.len() - 1)].material));
        let mut retire = RetireAssets {
            meshes: &meshes[..self.parts.len()],
            materials: self.material.as_slice(),
            pairs: &[],
        };
        if let Some(candidate) = cancel {
            renderer.cancel_candidate(candidate, &mut lib.meshes, &mut lib.materials, retire)?;
        } else {
            retire.pairs = &pairs[..self.parts.len()];
            let mut empty = AssetCandidate::new(&lib.meshes, &lib.materials, &[])?;
            renderer.commit_candidate(&mut empty, &mut lib.meshes, &mut lib.materials, retire)?;
        }
        Ok(())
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
    io: RegionLoader<Reply, Arc<Surface>>,
    cells: Regions<Patch>,
    upload: Option<Upload>,
    transfer: Option<Transfer>,
    paints: [MaterialHandle; 4],
    collect: bool,
    retiring: usize,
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
        palette: landscape::Palette,
    ) -> Result<Self> {
        let root = folder.to_owned();
        let grass = lib.paint("", [0.26, 0.32, 0.074], 0.)?;
        let petals = lib.paint("", [0.98, 0.32, 0.018], 1500.)?;
        Ok(Self {
            models: flowers::Flowers::open(folder)?,
            io: RegionLoader::with_payload(IO_SLOTS.try_into()?, move |r, s| {
                Decoded::read(&root, r, s, palette).map_err(|e| e.to_string())
            })?,
            cells: Regions::new(CELLS),
            paints: [palette.soil, palette.cliff, grass, petals],
            collect: false,
            retiring: 0,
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
                t.patch.retire(lib, renderer, Some(&mut t.candidate))?;
                self.retiring += 1;
                self.collect = true;
            }
            #[cfg(feature = "capture")]
            {
                self.counts[2] += 1;
            }
        } else {
            self.cells
                .retire(request)
                .unwrap()
                .retire(lib, renderer, None)?;
            self.retiring += 1;
            self.collect = true;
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
            self.retiring,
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
            if !admission.request(region == here) {
                #[cfg(feature = "capture")]
                {
                    self.deferred += 1;
                }
                break;
            }
            let request = self.cells.request(region).expect("at most nine neighbors");
            if !self.io.try_start_with(request, surface.clone())? {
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

    fn collect_retired(
        &mut self,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<bool> {
        if self.collect {
            if renderer.collect_assets(&mut lib.meshes, &mut lib.materials)? != 0 {
                return Ok(false);
            }
            // Native pools still enforce last use by draws after transfers finish.
            self.collect = false;
            self.retiring = 0;
        }
        Ok(true)
    }

    fn schedule(
        &mut self,
        focus: Vec3,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<Option<Work>> {
        if self.upload.is_some() || self.transfer.is_some() {
            return Ok(Some(Work::Terrain));
        }
        let visitor = self.cells.resident().find_map(|(r, p)| {
            p.flowers
                .iter()
                .any(|f| (f.pos - focus).length() < 85.)
                .then_some(r.region())
        });
        match self
            .models
            .schedule(visitor, lib, renderer, &mut self.collect)?
        {
            flowers::Lane::Ready(r) => return Ok(Some(Work::Flowers(r))),
            flowers::Lane::Busy => return Ok(None),
            flowers::Lane::Free => {}
        }
        let Some((request, result)) = self.io.try_finish()? else {
            return Ok(None);
        };
        if !self.cells.loading(request) {
            return Ok(None);
        }
        let data = result?;
        #[cfg(feature = "capture")]
        if data.plants.is_none() || data.light.is_none() || data.material.is_none() {
            self.counts[4] += 1;
        }
        self.upload = Some(Upload {
            request,
            data,
            next: 0,
            ticket: None,
            images: [None, None, None],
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
        if let Some(old) = self.obsolete(g, here) {
            return self.unload(old, lib, renderer);
        }
        let budget = self.admit(g, focus, here)?;
        if self.collect_retired(lib, renderer)?
            && let Some(work) = self.schedule(focus, lib, renderer)?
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
        match turn.work {
            Work::Terrain => self.advance_terrain(&mut turn, g, lib, renderer)?,
            Work::Flowers(r) => self.models.advance(r, lib, renderer, &mut turn)?,
        }
        self.retry = turn.retry();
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
            turn.budget,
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
    pub(super) fn draw_placements(&mut self, view: &LodView<'_>, visible: &mut Vec<RenderObject>) {
        let pieces = self.models.pieces();
        for (r, patch) in self.cells.resident_mut() {
            if !current(view.game, r.region(), &patch.surface) {
                continue;
            }
            for item in &mut patch.placements {
                view.append(item, visible);
            }
            if let Some(models) = pieces {
                for flower in &patch.flowers {
                    view.append(&mut flower.place(models), visible);
                }
            }
        }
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
    pub(super) fn draw_terrain(&mut self, view: &LodView<'_>, visible: &mut Vec<RenderObject>) {
        for (r, patch) in self.cells.resident_mut() {
            if current(view.game, r.region(), &patch.surface) {
                patch.draw_terrain(visible);
                patch.draw_meadow(r.region(), view, visible);
            }
        }
    }

    #[cfg(feature = "capture")]
    pub(super) fn complete(&self, g: &Game, focus: Vec3) -> bool {
        id(focus)
            .neighborhood()
            .filter(|&r| in_bounds(r))
            .all(|r| self.ready(g, r))
            && self.counts[4] == 0
            && self.models.pieces().is_some()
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
