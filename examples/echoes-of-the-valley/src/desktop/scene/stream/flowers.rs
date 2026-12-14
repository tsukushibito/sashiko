//! Many patches can reference the same pair of authored flower models. Keep
//! exactly one copy from first approach until the last visitor leaves.
use super::*;
use echoes_of_the_valley::streaming::FLOWER_LIMIT;
use sashiko_renderer::core::runtime::TextureUpload;

// Vertex/index counts of the two pinned meshes, checked at decode.
const MODELS: [(&str, usize, usize); 2] = [("daisy", 3914, 10620), ("blue", 10241, 52779)];
const MIPS: usize = 5_592_404;
const VERTICES: usize = MODELS[0].1 + MODELS[1].1;
const INDICES: usize = MODELS[0].2 + MODELS[1].2;
const FILE_BYTES: u64 = (2 * (12 + MIPS + 8) + VERTICES * 32 + INDICES * 4) as u64;
const MESH: u64 = (VERTICES * VERTEX_BYTES + INDICES * 4) as u64;
const DEVICE: u64 = MESH + 2 * (MIPS + MATERIAL_BYTES) as u64;
const LOAD: StreamMemory = StreamMemory::new(FLOWER_LIMIT.cpu_bytes, DEVICE);
const _: () = assert!(DEVICE <= FLOWER_LIMIT.gpu_bytes && FILE_BYTES < LOAD.cpu_bytes);
fn desc() -> ImageDesc {
    let mut d = ImageDesc::rgba8_srgb(1024, 1024);
    d.mip_levels = 11;
    d
}
pub(super) fn reserve_images(images: &mut Vec<ImageDesc>) {
    images.extend([desc(); 2]);
}
pub(super) fn reserve_buffers(buffers: &mut Vec<BufferDesc>) {
    for (_, v, i) in MODELS {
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

struct Source {
    mesh: MeshData,
    pixels: Vec<u8>,
}
impl Source {
    fn read(folder: &Path, (name, v, i): (&str, usize, usize)) -> Result<Self> {
        use std::io::Read;
        let mut file = std::fs::File::open(folder.join(format!("{name}.rgba")))?;
        let mut header = [0u8; 12];
        file.read_exact(&mut header)?;
        let d = desc();
        if header
            != [d.width, d.height, d.mip_levels]
                .map(u32::to_le_bytes)
                .as_flattened()[..]
            || file.metadata()?.len() != 12 + MIPS as u64
        {
            return Err(format!("invalid {name} mip chain").into());
        }
        let mut pixels = vec![0; MIPS];
        file.read_exact(&mut pixels)?;
        let mesh = bounded_model(folder, name, v, i)?;
        Ok(Self { mesh, pixels })
    }
}

struct Models {
    pieces: [Piece; 2],
    _images: [ManagedImage; 2],
    lease: Lease,
}
impl Models {
    fn objects(&self) -> [RenderObject; 2] {
        self.pieces.map(|p| p.object(Transform::IDENTITY))
    }
    fn release(
        self,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
        cancel: Option<&mut AssetCandidate>,
    ) -> Result<Lease> {
        let pairs = self.pieces.map(|p| (p.mesh, p.mat));
        let retire = RetireAssets {
            meshes: &self.pieces.map(|p| p.mesh),
            materials: &self.pieces.map(|p| p.mat),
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
    sources: [Source; 2],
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
            &self.sources[i].pixels,
            turn.budget.bytes,
        ) {
            Ok((t, owner)) => {
                turn.texture_sent(self.chunk.submitted_bytes() - before);
                self.ticket = Some(t);
                if let Some(image) = owner {
                    self.images[i] = Some(image);
                    self.chunk = TextureUpload::new(desc());
                }
            }
            Err(e) if turn.defer(&e) => {}
            Err(e) => return Err(e.into()),
        }
        Ok(false)
    }
    fn stage(self, lib: &mut Library) -> Result<Models> {
        let images = self.images.map(Option::unwrap);
        let [a, b] = self.sources;
        let mut piece = |source: Source, image: &ManagedImage| -> Result<Piece> {
            let mut p = PbrParams::color([1.; 4]);
            p.factors.alpha_mode = AlphaMode::Mask;
            p.factors.alpha_cutoff = 0.33;
            p.factors.roughness = 0.84;
            p.factors.double_sided = true;
            p.textures.base_color = Some(image.snapshot().clone().into());
            let paint = lib.materials.create_pbr(p)?;
            lib.shape(source.mesh, paint)
        };
        let pieces = [piece(a, &images[0])?, piece(b, &images[1])?];
        let mut lease = self.lease;
        lease.retain(StreamMemory::new(MESH, DEVICE));
        Ok(Models {
            pieces,
            lease,
            _images: images,
        })
    }
}
type Reply = std::result::Result<[Source; 2], String>;
pub(super) struct Flowers {
    io: RegionLoader<Loaded<Reply>, Lease>,
    slot: Regions<Option<Models>>,
    upload: Option<Textures>,
    stage: Option<(Models, AssetCandidate)>,
    #[cfg(feature = "capture")]
    counts: [u32; 2],
}
impl Flowers {
    pub(super) fn open(folder: &Path) -> Result<Self> {
        let folder = folder.to_owned();
        Ok(Self {
            io: RegionLoader::with_payload(1.try_into()?, move |_, lease: Lease| {
                let load = |m| Source::read(&folder, m).map_err(|e| e.to_string());
                lease.load(|| Ok([load(MODELS[0])?, load(MODELS[1])?]))
            })?,
            slot: Regions::new(1),
            upload: None,
            stage: None,
            #[cfg(feature = "capture")]
            counts: [0; 2],
        })
    }
    pub(super) fn pieces(&self) -> Option<[Piece; 2]> {
        self.slot.resident().next()?.1.as_ref().map(|m| m.pieces)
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
            renderer.check_texture_support(desc(), true)?;
            lease.stage(Stage::Uploading);
            self.upload = Some(Textures {
                lease,
                sources,
                images: [None, None],
                chunk: TextureUpload::new(desc()),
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
            let models = self.upload.take().unwrap().stage(lib)?;
            let candidate = AssetCandidate::new(&lib.meshes, &lib.materials, &models.objects())?;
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
