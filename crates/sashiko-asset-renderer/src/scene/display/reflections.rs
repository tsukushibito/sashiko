use super::{PerspectiveView, load::upload};
use crate::scene::RenderCamera;
use crate::{
    ObjectBytes, ObjectStore,
    scene::{ReflectionCapture, ReflectionCatalog},
};
mod index;
use sashiko_renderer_pbr::{
    PipelineResult,
    core::{
        graph::ImageDesc,
        runtime::{FrameId, ManagedImage, Runtime, TextureUpload},
    },
    pbr::{ReflectionProbeDesc, ReflectionProbes, ViewInput},
    pipeline::{AssetPreparation, ReflectionProbeInput},
};
use std::{
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

fn descriptor(c: &ReflectionCapture) -> ReflectionProbeDesc {
    ReflectionProbeDesc {
        position: c.position,
        min: c.min,
        max: c.max,
        blend_distance: c.blend_distance,
    }
}

struct CapturePixels {
    atlas: Vec<u8>,
    // Keep shared object-store leases so rebuilding overlapping slots does no I/O.
    objects: Vec<Arc<ObjectBytes>>,
}

struct Transfer {
    ids: Vec<usize>,
    pixels: CapturePixels,
    upload: TextureUpload,
    pending: Option<FrameId>,
    complete: Option<ManagedImage>,
}

enum Change {
    Read(Vec<usize>, JoinHandle<Result<CapturePixels, String>>),
    Upload(Box<Transfer>),
}

pub(super) struct ReflectionStream {
    catalog: Arc<ReflectionCatalog>,
    wanted: Vec<usize>,
    index: index::Index,
    current: Vec<usize>,
    last_view: Option<[[f32; 4]; 4]>,
    image: Option<ManagedImage>,
    change: Option<Change>,
    leases: Vec<Arc<ObjectBytes>>,
    retry: Option<(Vec<usize>, Instant)>,
}

impl ReflectionStream {
    pub(super) fn new(catalog: ReflectionCatalog) -> PipelineResult<Self> {
        if catalog.captures.is_empty()
            || !(1..=ReflectionProbes::MAX_COUNT).contains(&catalog.resident_probes)
            || !(1..=4).contains(&catalog.blended_probes)
        {
            return Err("invalid reflection catalog or budgets".into());
        }
        for c in &catalog.captures {
            descriptor(c).validate()?;
            if c.receivers.len() > 8
                || c.receivers
                    .iter()
                    .any(|p| (0..3).any(|k| !(c.min[k]..=c.max[k]).contains(&p[k])))
            {
                return Err("invalid reflection receiver samples".into());
            }
            if c.radiance_depth.size != ReflectionProbes::CAPTURE_BYTES as u64 {
                return Err("invalid reflection capture payload size".into());
            }
        }
        let capacity = catalog.resident_probes.min(catalog.captures.len());
        let index = index::Index::new(&catalog.captures, capacity);
        Ok(Self {
            catalog: Arc::new(catalog),
            wanted: Vec::with_capacity(capacity),
            index,
            current: Vec::new(),
            last_view: None,
            image: None,
            change: None,
            leases: vec![],
            retry: None,
        })
    }

    pub(super) fn image_versions(&self) -> usize {
        if self.catalog.captures.len() <= self.catalog.resident_probes {
            1
        } else {
            2
        }
    }

    pub(super) fn desc(&self) -> ImageDesc {
        let count = self
            .catalog
            .resident_probes
            .min(self.catalog.captures.len());
        ImageDesc::rgba32_float(
            ReflectionProbes::WIDTH as u32,
            (2 + ReflectionProbes::SCENARIO_ROWS * count) as u32,
        )
    }

    fn select(&mut self, view: ViewInput) {
        let limit = self
            .catalog
            .resident_probes
            .min(self.catalog.captures.len());
        if self.last_view.is_some_and(|old| {
            self.catalog.captures.len() == limit || old == view.clip_from_world()
        }) {
            return;
        }
        self.last_view = Some(view.clip_from_world());
        self.index
            .select(view, &self.catalog.captures, limit, &mut self.wanted);
    }

    fn read(
        catalog: &ReflectionCatalog,
        ids: &[usize],
        store: &ObjectStore,
    ) -> PipelineResult<CapturePixels> {
        let probes: Vec<_> = ids
            .iter()
            .map(|&i| descriptor(&catalog.captures[i]))
            .collect();
        let mut bytes = ReflectionProbes::streaming_header(&probes, catalog.blended_probes)?;
        bytes.reserve_exact(ids.len() * ReflectionProbes::RAW_CAPTURE_BYTES);
        let mut objects = Vec::with_capacity(ids.len());
        for &id in ids {
            let object = store.load(&catalog.captures[id].radiance_depth)?;
            bytes.extend_from_slice(object.reflection_pixels(|bytes| {
                ReflectionProbes::decode_capture(bytes).map_err(|e| crate::invalid(e.to_string()))
            })?);
            objects.push(object);
        }
        Ok(CapturePixels {
            atlas: bytes,
            objects,
        })
    }

    pub(super) fn initialize(
        &mut self,
        view: ViewInput,
        store: &ObjectStore,
        renderer: &mut impl AssetPreparation,
    ) -> PipelineResult<()> {
        self.select(view);
        let bytes = Self::read(&self.catalog, &self.wanted, store)?;
        self.image = Some(upload(renderer, self.desc(), &bytes.atlas)?);
        self.leases = bytes.objects;
        self.current.clone_from(&self.wanted);
        Ok(())
    }

    pub(super) fn advance(
        &mut self,
        renderer: &mut impl AssetPreparation,
        view: &PerspectiveView,
        extent: [u32; 2],
        store: &ObjectStore,
    ) -> PipelineResult<()> {
        self.select(view.camera(extent, [0.02, 1500.])?.camera);
        self.change = match self.change.take() {
            Some(Change::Read(ids, job)) if job.is_finished() => {
                match job.join().map_err(|_| "reflection reader panicked")? {
                    Ok(pixels) => Some(Change::Upload(Box::new(Transfer {
                        ids,
                        pixels,
                        upload: TextureUpload::new(self.desc()),
                        pending: None,
                        complete: None,
                    }))),
                    Err(e) => {
                        eprintln!("Reflection captures unavailable: {e}");
                        self.retry = Some((ids, Instant::now() + Duration::from_secs(3)));
                        None
                    }
                }
            }
            Some(Change::Upload(mut t)) => {
                if let Some(id) = t.pending {
                    if !renderer.poll_texture_upload(id)? {
                        self.change = Some(Change::Upload(t));
                        return Ok(());
                    }
                    t.pending = None;
                }
                if let Some(image) = t.complete.take() {
                    self.image = Some(image);
                    self.current = t.ids;
                    self.leases = t.pixels.objects;
                    None
                } else {
                    match renderer.upload_texture_chunk(
                        "scene texture",
                        &mut t.upload,
                        &t.pixels.atlas,
                        1024 * 1024,
                    ) {
                        Ok((id, image)) => {
                            t.pending = Some(id);
                            t.complete = image;
                        }
                        Err(e) if super::streaming::retryable(&e) => {}
                        Err(e) => return Err(e.into()),
                    }
                    Some(Change::Upload(t))
                }
            }
            None if self.current != self.wanted && !self.backing_off() => {
                let ids = self.wanted.clone();
                let catalog = self.catalog.clone();
                let store = store.clone();
                let job_ids = ids.clone();
                let job = std::thread::Builder::new()
                    .name("reflection capture reader".into())
                    .spawn(move || {
                        Self::read(&catalog, &job_ids, &store).map_err(|e| e.to_string())
                    })?;
                Some(Change::Read(ids, job))
            }
            other => other,
        };
        Ok(())
    }

    fn backing_off(&self) -> bool {
        self.retry
            .as_ref()
            .is_some_and(|(ids, time)| *ids == self.wanted && Instant::now() < *time)
    }

    pub(super) fn settled(&self) -> bool {
        self.change.is_none() && (self.current == self.wanted || self.backing_off())
    }
    pub(super) fn input(&self) -> Option<ReflectionProbeInput<'_>> {
        Some(ReflectionProbeInput {
            atlas: self.image.as_ref()?.snapshot(),
            metadata: None,
            blend: 0.,
            view: Default::default(),
        })
    }
    pub(super) fn finish(&mut self, runtime: &mut Runtime) -> PipelineResult<()> {
        match self.change.take() {
            Some(Change::Read(_, job)) => {
                job.join().map_err(|_| "reflection reader panicked")??;
            }
            Some(Change::Upload(t)) if t.pending.is_some() => {
                runtime
                    .wait_for_frame(t.pending.unwrap(), Duration::from_secs(120))?
                    .ok_or("reflection upload timeout")?;
            }
            _ => {}
        }
        Ok(())
    }
}
