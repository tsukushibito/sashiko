//! One streamed wildflower set for all visiting patches.
use super::*;
use crate::streaming::FLOWER_LIMIT;
use sashiko::vegetation::{
    cooked::{
        self, TreeMap,
        herb::{self as catalog, Catalog, Entry, FLOWER_START},
    },
    herb::HerbKind,
};
use sashiko_renderer_pbr::core::runtime::TextureUpload;

const PIXELS: usize = TreeMap::Twigs.mip_bytes() + TreeMap::TwigDetail.mip_bytes();
const fn vertices(kind: HerbKind) -> usize {
    let [a, b, c, _] = kind.budgets();
    (a + b + c) * 3 * cooked::VARIANTS
}
// Worst case: no indices are shared. The catalog enforces these limits at import.
const MAX: usize = vertices(HerbKind::YellowFlower) + vertices(HerbKind::BlueFlower);
const FILE_BYTES: u64 =
    (2 * 12 + PIXELS + herbs::FLOWER_MESHES * 8 + MAX * (sashiko::vegetation::cooked::STRIDE + 4))
        as u64;
const MESH: u64 = (MAX * (VERTEX_BYTES + 4)) as u64;
pub(super) const DEVICE: u64 = MESH + (PIXELS + SPECIAL_ARGUMENT_BYTES) as u64;
const LOAD: StreamMemory = StreamMemory::new(FLOWER_LIMIT.cpu_bytes, DEVICE);
const _: () = assert!(DEVICE <= FLOWER_LIMIT.gpu_bytes && FILE_BYTES + MESH < LOAD.cpu_bytes);
pub(super) fn reserve_images(images: &mut Vec<ImageDesc>) {
    images.extend(TreeMap::FOLIAGE.map(TreeMap::description));
}
pub(super) fn reserve_buffers(buffers: &mut Vec<BufferDesc>, catalog: &Catalog) {
    for entry in &catalog.prototypes[FLOWER_START..] {
        for &[v, i] in &entry.sizes[..3] {
            buffers.extend([
                BufferDesc {
                    size: (v * VERTEX_BYTES) as u64,
                },
                BufferDesc {
                    size: (4 * i) as u64,
                },
            ]);
        }
    }
}

struct Source {
    meshes: Vec<MeshData>,
    pixels: [Vec<u8>; 2],
}
impl Source {
    fn read(folder: &Path, entries: &[Entry]) -> Result<Self> {
        Ok(Self {
            meshes: herbs::read(folder, entries)?,
            pixels: [
                herbs::pixels(folder, catalog::WILDFLOWERS[0], TreeMap::Twigs)?,
                herbs::pixels(folder, catalog::WILDFLOWERS[1], TreeMap::TwigDetail)?,
            ],
        })
    }
}
struct Models {
    set: herbs::Set,
    _images: [ManagedImage; 2],
    lease: Lease,
}
impl Models {
    fn pieces(&self) -> [Piece; herbs::FLOWER_MESHES] {
        let mut pieces = self.set.pieces();
        std::array::from_fn(|_| pieces.next().expect("all flower LODs installed"))
    }
    fn release(
        self,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
        cancel: Option<&mut AssetCandidate>,
    ) -> Result<Lease> {
        let pieces = self.pieces();
        let pairs = pieces.map(|p| (p.mesh, p.mat));
        let retire = RetireAssets {
            meshes: &pieces.map(|p| p.mesh),
            materials: &[pieces[0].mat],
            pairs: if cancel.is_some() { &[] } else { &pairs },
        };
        if let Some(candidate) = cancel {
            renderer.cancel_candidate(candidate, &mut lib.meshes, &mut lib.materials, retire)?;
        } else {
            let mut empty = AssetCandidate::new(&lib.meshes, &lib.materials, &[])?;
            renderer.commit_candidate(&mut empty, &mut lib.meshes, &mut lib.materials, retire)?;
        }
        Ok(self.lease)
    }
}

pub(super) enum Lane {
    Free,
    Busy,
    Ready(Request),
}

struct Textures {
    sources: Source,
    images: [Option<ManagedImage>; 2],
    chunk: TextureUpload,
    ticket: Option<FrameId>,
    lease: Lease,
}
impl Textures {
    fn poll(&mut self, renderer: &mut WindowRenderer) -> Result<bool> {
        if let Some(t) = self.ticket {
            if !renderer.poll_texture_upload(t)? {
                return Ok(false);
            }
            self.ticket = None;
        }
        Ok(true)
    }
    fn submit(&mut self, renderer: &mut WindowRenderer, turn: &mut Turn) -> Result<bool> {
        let Some(i) = self.images.iter().position(Option::is_none) else {
            return Ok(true);
        };
        let before = self.chunk.submitted_bytes();
        match renderer.upload_texture_chunk(
            "valley maps",
            &mut self.chunk,
            &self.sources.pixels[i],
            turn.budget.bytes,
        ) {
            Ok((t, owner)) => {
                turn.texture_sent(self.chunk.submitted_bytes() - before);
                self.ticket = Some(t);
                if let Some(image) = owner {
                    self.images[i] = Some(image);
                    if i == 0 {
                        self.chunk = TextureUpload::new(TreeMap::TwigDetail.description());
                    }
                }
            }
            Err(e) if turn.defer(&e) => {}
            Err(e) => return Err(e.into()),
        }
        Ok(false)
    }
    fn stage(self, lib: &mut Library, entries: &[Entry]) -> Result<Models> {
        let images = self.images.map(Option::unwrap);
        let masked = cooked::renderer::foliage_material(
            images.each_ref().map(|i| i.snapshot().clone().into()),
        );
        let paint = lib.materials.insert_pbr(masked.material()?);
        let set = herbs::Set::assemble(lib, entries, self.sources.meshes, paint, None)?;
        let mut lease = self.lease;
        lease.retain(StreamMemory::new(MESH, DEVICE));
        Ok(Models {
            set,
            lease,
            _images: images,
        })
    }
}
type Reply = std::result::Result<Source, String>;
pub(super) struct Flowers {
    entries: Arc<[Entry]>,
    io: RegionLoader<Loaded<Reply>, Lease>,
    slot: Regions<Option<Models>>,
    upload: Option<Textures>,
    stage: Option<(Models, AssetCandidate)>,
    #[cfg(feature = "capture")]
    counts: [u32; 2],
}
impl Flowers {
    pub(super) fn open(folder: &Path, catalog: &Catalog) -> Result<Self> {
        let folder = folder.to_owned();
        let entries: Arc<[Entry]> = Arc::from(&catalog.prototypes[FLOWER_START..]);
        Ok(Self {
            entries: entries.clone(),
            io: RegionLoader::with_payload(1.try_into()?, move |_, lease: Lease| {
                lease.load(|| Source::read(&folder, &entries).map_err(|e| e.to_string()))
            })?,
            slot: Regions::new(1),
            upload: None,
            stage: None,
            #[cfg(feature = "capture")]
            counts: [0; 2],
        })
    }
    pub(super) fn resident(&self) -> Option<&herbs::Set> {
        self.slot.resident().next()?.1.as_ref().map(|m| &m.set)
    }
    pub(super) fn drain(&mut self, renderer: &mut WindowRenderer) -> Result<()> {
        let begin = Instant::now();
        if let Some(u) = &mut self.upload {
            while !u.poll(renderer)? {
                if begin.elapsed() > Duration::from_secs(60) {
                    return Err("flower upload timeout".into());
                }
                std::thread::yield_now()
            }
        }
        Ok(())
    }
    /// The first patch names the request. Any other patch can keep it live.
    pub(super) fn schedule(
        &mut self,
        visitor: Option<RegionId>,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
        retiring: &mut Retirements,
        streams: &Streams,
    ) -> Result<Lane> {
        let ticket = self.slot.requests().next();
        let Some(r) = ticket else {
            if let Some((_, stale)) = self.io.try_finish()? {
                drop(stale)
            }
            if let Some(r) = visitor
                && self.io.is_idle()
                && !retiring.holds_flowers()
                && let Some(lease) =
                    streams.request(Kind::Flowers, LOAD, FILE_BYTES, budget::PREFETCH_MARGIN)?
            {
                let req = self.slot.request(r).unwrap();
                if !self.io.try_start_with(req, lease)? {
                    self.slot.cancel(req);
                }
            }
            return Ok(Lane::Free);
        };
        if let Some(u) = &mut self.upload
            && !u.poll(renderer)?
        {
            return Ok(Lane::Busy);
        }
        if visitor.is_none() {
            if self.slot.cancel(r) {
                self.upload = None;
                if let Some((models, mut candidate)) = self.stage.take() {
                    let lease = models.release(lib, renderer, Some(&mut candidate))?;
                    retiring.flowers(lease, renderer);
                }
            } else if let Some(models) = self.slot.retire(r).unwrap() {
                let lease = models.release(lib, renderer, None)?;
                retiring.flowers(lease, renderer);
                #[cfg(feature = "capture")]
                {
                    self.counts[1] += 1;
                }
            }
            return Ok(if retiring.holds_flowers() {
                Lane::Busy
            } else {
                Lane::Free
            });
        }
        if !self.slot.loading(r) {
            return Ok(Lane::Free);
        }
        if self.stage.is_none() && self.upload.is_none() {
            let Some((request, loaded)) = self.io.try_finish()? else {
                return Ok(Lane::Free);
            };
            let Some((data, lease)) = loaded.accept(&mut self.slot, request) else {
                return Ok(Lane::Free);
            };
            let sources = match data {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("flower assets: {e}");
                    self.slot.publish(r, 0, || Ok::<_, ()>(None)).unwrap();
                    return Ok(Lane::Free);
                }
            };
            for map in TreeMap::FOLIAGE {
                renderer.check_texture_support(map.description(), true)?;
            }
            lease.stage(Stage::Uploading);
            self.upload = Some(Textures {
                lease,
                sources,
                images: [None, None],
                chunk: TextureUpload::new(TreeMap::Twigs.description()),
                ticket: None,
            });
        }
        Ok(Lane::Ready(r))
    }

    pub(super) fn advance(
        &mut self,
        r: Request,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
        turn: &mut Turn,
    ) -> Result<()> {
        if self.stage.is_none() {
            if !self.upload.as_mut().unwrap().submit(renderer, turn)? {
                return Ok(());
            }
            let models = self.upload.take().unwrap().stage(lib, &self.entries)?;
            let candidate = AssetCandidate::new(
                &lib.meshes,
                &lib.materials,
                &models.pieces().map(|p| p.object(Transform::IDENTITY)),
            )?;
            self.stage = Some((models, candidate));
        }
        let (_, candidate) = self.stage.as_mut().unwrap();
        match renderer.poll_candidate(
            candidate,
            &mut lib.meshes,
            &mut lib.materials,
            &mut turn.budget,
        ) {
            Ok(v) if v.is_pending() => return Ok(()),
            Err(e) if turn.defer(&e) => return Ok(()),
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }
        renderer.commit_candidate(
            candidate,
            &mut lib.meshes,
            &mut lib.materials,
            RetireAssets::default(),
        )?;
        let (models, _) = self.stage.take().unwrap();
        models.lease.stage(Stage::Resident);
        self.slot
            .publish(r, 0, || Ok::<_, ()>(Some(models)))
            .unwrap();
        #[cfg(feature = "capture")]
        {
            self.counts[0] += 1;
        }
        Ok(())
    }
    #[cfg(feature = "capture")]
    pub(super) fn report(&self) {
        println!(
            "shared models installed={} retired={}",
            self.counts[0], self.counts[1]
        );
    }
}
