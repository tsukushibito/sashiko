//! Actual conventional image versions and virtual page transfers. The
//! whole-mip scheduler gets the prior view's recorded visibility counts for
//! free. It never creates feedback resources or looks at future requests.
use super::{
    Args, TIMEOUT,
    workload::{Asset, Level, Workload},
};
use sashiko_asset::vt::{Residency, Source, TexturePolicy};
use sashiko_asset_renderer::vt::{TextureChoice, VirtualPlan, VirtualTextures};
use sashiko_renderer::{
    PipelineResult,
    core::{
        capacity::{GraphRequirements, Preparation, ResourceClass, WorkingSet},
        graph::{GraphPool, ImageDesc},
        runtime::{FrameId, ManagedImage, Runtime, TextureUpload},
    },
    material::{MaterialHandle, MaterialTexture, Materials, graph as ir},
    passes::vt::FeedbackTarget,
    pipeline::{ResidentBakedLighting, SurfaceUpload},
};
use std::{num::NonZeroUsize, sync::Arc, time::Duration};

const QUEUE: usize = 32;
pub const FRAMES: NonZeroUsize = NonZeroUsize::new(2).unwrap();

enum Promotion {
    Color {
        upload: TextureUpload,
        data: Arc<[u8]>,
        ready: Option<ManagedImage>,
    },
    Surface(SurfaceUpload),
}
impl Promotion {
    fn new(level: &Level) -> PipelineResult<Self> {
        Ok(match level {
            Level::Surface(page) => Self::Surface(SurfaceUpload::new(page.clone())?),
            Level::Color(desc, bytes) => Self::Color {
                upload: TextureUpload::new(*desc),
                data: bytes.clone(),
                ready: None,
            },
        })
    }
    fn step(
        &mut self,
        rt: &mut Runtime,
        pool: &mut GraphPool,
        budget: u64,
    ) -> PipelineResult<(FrameId, u64)> {
        let result = match self {
            Self::Surface(upload) => {
                let prior = upload.submitted_bytes();
                let frame = upload.submit_next(rt, pool, budget)?;
                (frame, upload.submitted_bytes() - prior)
            }
            Self::Color {
                upload,
                data,
                ready,
            } => {
                let prior = upload.submitted_bytes();
                let (frame, owner) = upload.submit_next(rt, pool, "material mip", data, budget)?;
                *ready = owner;
                (frame, upload.submitted_bytes() - prior)
            }
        };
        Ok((result.0, result.1 as u64))
    }
}

pub struct Bindings {
    pub materials: Materials,
    pub handle: MaterialHandle,
    pub maps: ResidentBakedLighting,
    pub targets: Vec<FeedbackTarget>,
    pub stream: Option<VirtualTextures>,
    pub levels: Vec<u8>,
    pub pool: GraphPool,
    pub images: Vec<ImageDesc>,
    pub bytes: u64,
    pub transferred: u64,
    promotions: Vec<Promotion>,
    current: Option<usize>,
    pending: Option<FrameId>,
    owners: Vec<ManagedImage>,
}

fn reserve(prep: &mut Preparation, images: &[ImageDesc]) -> PipelineResult<()> {
    for &desc in images {
        prep.add_working_set(WorkingSet {
            resources: &[ResourceClass::Image { desc, count: 1 }],
            ..Default::default()
        })?;
    }
    let levels = images
        .iter()
        .map(|d| d.mip_levels as usize)
        .max()
        .unwrap_or(1);
    prep.add_graph_requirements(GraphRequirements {
        resources: 2,
        passes: levels,
        accesses: levels * 2,
        initial_ranges: levels,
        upload_bytes: images
            .iter()
            .map(|d| d.byte_len().unwrap() as usize)
            .max()
            .unwrap_or(0),
        name_bytes: 128 * levels,
        ..Default::default()
    })?;
    Ok(())
}

impl Bindings {
    pub fn load(opts: &Args, scene: &Workload, mode: Residency) -> PipelineResult<(Self, Runtime)> {
        let mut prep = Preparation::new(FRAMES);
        let mut plan = VirtualPlan::new(
            TexturePolicy {
                default: mode,
                resident_bytes: opts.texture_budget()?,
                transfer_bytes: opts.transfer,
                ..Default::default()
            },
            QUEUE,
        );
        let mut choices = Vec::new();
        let mut images = Vec::new();
        if mode == Residency::Virtual && scene.assets[0].flags.is_some() && !opts.separate {
            let sources: Vec<Source> = scene
                .assets
                .iter()
                .map(|a| a.pack.clone() as Source)
                .collect();
            let slots = scene.assets.iter().map(|a| u32::from(a.slots)).sum::<u32>();
            let ids = plan.register_lightmaps(&sources, slots.try_into()?)?;
            choices.extend(ids.into_iter().map(TextureChoice::Virtual));
        } else {
            for asset in &scene.assets {
                let choice = plan.select("asset", asset.slots, || Ok(asset.pack.clone()))?;
                match choice {
                    TextureChoice::Virtual(_) => {}
                    TextureChoice::Resident => images.push(asset.levels()?[1].desc()),
                    TextureChoice::Mip => {
                        images.push(asset.levels()?[0].desc());
                        if asset.first != asset.layout().root().mip {
                            images.push(asset.levels()?[1].desc());
                        }
                    }
                }
                choices.push(choice);
            }
        }
        images.extend(plan.images());
        if plan.is_empty() {
            reserve(&mut prep, &images)?;
        } else {
            plan.prepare(&mut prep)?;
        }
        let bytes = images.iter().map(|d| d.byte_len().unwrap()).sum::<u64>();
        if bytes > opts.budget {
            return Err("texture ceiling exceeded".into());
        }
        let mut config = opts.config()?;
        let staging = if plan.is_empty() {
            images
                .iter()
                .map(|d| {
                    d.byte_len().unwrap()
                        + u64::from(d.height) * 512
                        + u64::from(d.mip_levels) * 512
                })
                .max()
                .unwrap_or(0)
        } else {
            plan.staging_bytes()
        };
        config.fit_preparation(&prep, staging, 1 << 20)?;
        let mut rt = Runtime::new(
            config,
            prep.runtime_limits(Default::default())?,
            prep.working_set(),
        )?;
        let mut pool = GraphPool::new(prep.graph_capacity(Default::default())?, 2)?;
        let stream = plan.load(&mut rt, &mut pool, TIMEOUT)?;
        let mut maps = ResidentBakedLighting::virtual_surfaces();
        let mut levels = Vec::new();
        let mut targets = Vec::new();
        let mut promotions = Vec::new();
        let mut owners = Vec::with_capacity(2);
        let mut color = None;
        for (i, (asset, choice)) in scene.assets.iter().zip(choices).enumerate() {
            if let TextureChoice::Virtual(id) = choice {
                let vt = stream.as_ref().unwrap();
                targets.push(vt.target(id)?);
                if let Some(flags) = asset.flags {
                    vt.bind_lightmap(&mut maps, id, &[i as u32], flags)?;
                } else {
                    color = Some(vt.material_texture(id)?);
                }
                continue;
            }
            let initial = if choice == TextureChoice::Mip {
                promotions.push(Promotion::new(&asset.levels()?[1])?);
                levels.push(asset.layout().root().mip);
                &asset.levels()?[0]
            } else {
                levels.push(asset.first);
                &asset.levels()?[1]
            };
            match initial {
                Level::Color(desc, data) => {
                    let (frame, owner) = rt.upload_texture(&mut pool, "material", *desc, data)?;
                    rt.wait_for_frame(frame, TIMEOUT)?
                        .ok_or("initial texture timeout")?;
                    color = Some(MaterialTexture::from(owner.snapshot().clone()));
                    owners.push(owner);
                }
                Level::Surface(page) => {
                    let mut upload = SurfaceUpload::new(page.clone())?;
                    let id = upload.submit_next(&mut rt, &mut pool, u64::MAX)?;
                    let done = rt
                        .wait_for_frame(id, TIMEOUT)?
                        .ok_or("initial surface timeout")?;
                    if !upload.publish(&done, &mut maps, i as u32)? {
                        return Err("missing surface".into());
                    }
                }
            }
        }
        let mut materials = Materials::default();
        let mut surface = ir::Material::dielectric();
        if color.is_some() {
            surface = surface.base_color(ir::texture("base"));
        }
        let graph = surface.with_coverage(ir::Coverage {
            double_sided: true,
            ..Default::default()
        });
        let binding = color.map(|image| ("base", image));
        let handle = materials.create_pbr(graph, binding.as_slice())?;
        Ok((
            Self {
                materials,
                handle,
                maps,
                targets,
                stream,
                levels,
                pool,
                images,
                bytes,
                transferred: 0,
                promotions,
                current: None,
                pending: None,
                owners,
            },
            rt,
        ))
    }

    /// At most one transfer submission per update, including directory writes.
    pub fn update(
        &mut self,
        rt: &mut Runtime,
        assets: &[Asset],
        visible: &[u32],
        budget: u64,
    ) -> PipelineResult<bool> {
        let mut changed = false;
        if let Some(stream) = &mut self.stream {
            stream.update(rt, &mut self.pool)?;
            self.transferred = stream.stats().transfer_bytes;
            return Ok(false);
        }
        if self.promotions.is_empty() {
            return Ok(false);
        }
        if let Some(id) = self.pending {
            let Some(done) = rt.wait_for_frame(id, Duration::ZERO)? else {
                return Ok(false);
            };
            let i = self.current.unwrap();
            let published = match &mut self.promotions[i] {
                Promotion::Surface(upload) => upload.publish(&done, &mut self.maps, i as u32)?,
                Promotion::Color { ready, .. } => {
                    if let Some(image) = ready.take() {
                        self.materials.rebind_mips(
                            self.handle,
                            0,
                            image.snapshot().clone().into(),
                        )?;
                        self.owners.push(image);
                        changed = true;
                        true
                    } else {
                        false
                    }
                }
            };
            if published {
                self.levels[i] = assets[i].first;
                self.current = None;
            }
            self.pending = None;
        }
        if self.current.is_none() {
            self.current = (0..assets.len())
                .filter(|&i| visible[i] > 0 && self.levels[i] > assets[i].first)
                .max_by_key(|&i| visible[i]);
        }
        if let Some(i) = self.current {
            let (id, size) = self.promotions[i].step(rt, &mut self.pool, budget)?;
            self.pending = Some(id);
            self.transferred += size;
        }
        Ok(changed)
    }

    pub fn drain(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        if let Some(id) = self
            .pending
            .or_else(|| self.stream.as_ref()?.pending_frame())
        {
            rt.wait_for_frame(id, TIMEOUT)?
                .ok_or("stream drain timeout")?;
        }
        Ok(())
    }
}
