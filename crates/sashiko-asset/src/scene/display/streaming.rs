use super::{DisplayScene, PerspectiveView, load::mesh_data};
use crate::{
    ImageBlob, ObjectStore,
    scene::{SceneStreaming, StreamDetail},
};
use glam::Vec3;
use sashiko_renderer::{
    PipelineResult,
    core::{
        graph::{BufferDesc, ImageDesc},
        program::SamplerDescriptor,
        runtime::{FrameId, ManagedImage, TextureUpload},
    },
    material::{
        ArgumentLayout, MaterialHandle, MaterialProjection, MaterialTexture, PbrMaterial,
        StandardProjection, graph::MaterialTemplate,
    },
    mesh::{MeshData, MeshHandle},
    pbr::Bounds,
    pipeline::{AssetCandidate, AssetPreparation, RetireAssets, SceneAssets, UploadBudget},
    scene::RenderObject,
};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
    task::Poll,
    thread::JoinHandle,
    time::{Duration, Instant},
};

type Pair = (MeshHandle, MaterialHandle);
// Called only when admitting a new immutable version. Counts matter when several
// simultaneously live images or buffers use the same native resource class.
fn covers<T: PartialEq>(prepared: &[T], requested: &[T]) -> bool {
    let mut available = prepared.iter().collect::<Vec<_>>();
    requested.iter().all(|desc| {
        if let Some(index) = available.iter().position(|&item| item == desc) {
            available.swap_remove(index);
            true
        } else {
            false
        }
    })
}
struct Member {
    object: usize,
    center: Vec3,
    diameter: f32,
    near: bool,
}
struct Section {
    members: std::ops::Range<usize>,
    center: Vec3,
    radius: f32,
}
pub(super) struct Group {
    detail: StreamDetail,
    members: Vec<Member>,
    sections: Vec<Section>,
    base: Option<Pair>,
    live: Option<Resident>,
    weight: f32,
    wanted: bool,
    geometry_cost: u64,
    textures: Vec<Option<usize>>,
    template: MaterialTemplate,
    owns_mesh: bool,
    retry: Option<Instant>,
}

impl Group {
    pub(super) fn bounds_for(&self, fallback: Bounds) -> PipelineResult<Bounds> {
        self.detail.bounds_for(fallback)
    }

    pub(super) fn placement(
        &mut self,
        object: usize,
        center: Vec3,
        diameter: f32,
        mesh: MeshHandle,
        material: MaterialHandle,
    ) {
        self.base = Some((mesh, material));
        self.members.push(Member {
            object,
            center,
            diameter,
            near: false,
        });
    }
}

struct Resident {
    pair: Pair,
    buffers: Vec<BufferDesc>,
    _images: Vec<Option<Arc<ManagedImage>>>,
}
struct Decoded {
    mesh: Option<MeshData>,
    buffers: Vec<BufferDesc>,
    maps: Vec<Option<(ImageBlob, ImageDesc)>>,
    reserved: bool,
    uploaded: Vec<Option<Arc<ManagedImage>>>,
    pending: Option<FrameId>,
    upload: Option<TextureUpload>,
}
enum Change {
    Read(usize, JoinHandle<Result<Decoded, String>>),
    Upload(usize, Box<Decoded>),
    Register(usize, Resident, Box<AssetCandidate>),
}
struct SharedTexture {
    owner: Weak<ManagedImage>,
    selected: bool,
    cost: u64,
}
pub(super) struct Stream {
    // Immutable fallback materials used to create streamed revisions.
    materials: HashMap<MaterialHandle, Vec<MaterialTexture>>,
    textures: Vec<SharedTexture>,
    groups: Vec<Group>,
    order: Vec<usize>,
    assets: usize,
    bytes: u64,
    transfer: u64,
    images: Vec<ImageDesc>,
    prepared_buffers: Vec<BufferDesc>,
    prepared_images: Vec<ImageDesc>,
    samplers: Vec<SamplerDescriptor>,
    change: Option<Change>,
    selection: Option<Selection>,
    idle: bool,
    next_retry: Option<Instant>,
    #[cfg(feature = "metrics")]
    metrics: crate::scene::StreamingMetrics,
}

#[derive(PartialEq)]
struct Selection {
    eye: [f32; 3],
    forward: [f32; 3],
    fov: f32,
    height: u32,
    full: bool,
}

pub(super) fn retryable(err: &sashiko_renderer::AssetPrepareError) -> bool {
    use sashiko_renderer::CapacityRecovery::{Poll, ReleaseOwners, ReleaseResults};
    err.capacity()
        .is_some_and(|c| matches!(c.recovery(), Poll | ReleaseOwners | ReleaseResults))
}

fn decode(
    store: &ObjectStore,
    detail: &StreamDetail,
    changed: Vec<bool>,
    template: &MaterialTemplate,
    owns_mesh: bool,
    uploaded: Vec<Option<Arc<ManagedImage>>>,
) -> PipelineResult<Decoded> {
    let (mesh, buffers) = if owns_mesh {
        let src = store.load(&detail.mesh)?;
        let blob = src.mesh()?;
        if blob.vertices[0].uv1.is_some() != template.uses_uv1() {
            return Err("detail mesh UV layout differs from material".into());
        }
        let actual = blob.local_bounds()?;
        if (0..3).any(|axis| {
            actual.min()[axis] < detail.bounds[0][axis]
                || actual.max()[axis] > detail.bounds[1][axis]
        }) {
            return Err("stream mesh exceeds its registered bounds".into());
        }
        let mesh = mesh_data(store, blob, detail.lightmap_uvs.as_ref())?;
        let mut buffers = vec![
            BufferDesc {
                size: blob.vertices.len() as u64
                    * u64::from(if template.uses_uv1() {
                        sashiko_renderer::pbr::PbrVertex::UV1_STRIDE
                    } else {
                        sashiko_renderer::pbr::PbrVertex::STRIDE
                    }),
            },
            BufferDesc {
                size: blob.indices.len() as u64 * 4,
            },
        ];
        if let Some(uv) = &detail.lightmap_uvs {
            // ObjectStore::load checked the exact byte length before decoding.
            buffers.push(BufferDesc { size: uv.size });
        }
        (Some(mesh), buffers)
    } else {
        (None, Vec::new())
    };
    let mut maps = Vec::with_capacity(detail.images.len());
    for (i, &reference) in detail.images.iter().enumerate() {
        maps.push(if uploaded[i].is_none() && changed[i] {
            let owner = store.load(&reference)?;
            let image = owner.image()?;
            let desc = image.map_desc(template.maps()[i].kind)?;
            Some((image.clone(), desc))
        } else {
            None
        });
    }
    Ok(Decoded {
        mesh,
        buffers,
        maps,
        reserved: false,
        uploaded,
        pending: None,
        upload: None,
    })
}

impl Stream {
    pub(super) fn new(
        config: SceneStreaming,
        primitives: &[crate::Primitive],
        store: &ObjectStore,
    ) -> PipelineResult<Self> {
        let mut groups = Vec::with_capacity(config.details.len());
        let mut texture_ids = HashMap::new();
        let mut textures = Vec::new();
        for detail in config.details {
            let base = &primitives[detail.primitive];
            let template = store.load(&base.material)?.material()?.clone();
            if base.images.len() != template.maps().len()
                || detail.images.len() != base.images.len()
            {
                return Err("stream detail image count differs from material".into());
            }
            let owns_mesh = base.mesh != detail.mesh;
            let geometry = if owns_mesh {
                detail
                    .mesh
                    .size
                    .checked_add(detail.lightmap_uvs.map_or(0, |uv| uv.size))
                    .ok_or("stream geometry size overflow")?
            } else {
                0
            };
            let args = if StandardProjection::new(&template).is_some() {
                64
            } else {
                ArgumentLayout::for_template(&template, MaterialProjection::Surface)?.bytes as u64
            };
            let geometry_cost = geometry
                .checked_add(args)
                .ok_or("stream material size overflow")?;
            let indices = detail
                .images
                .iter()
                .enumerate()
                .map(|(slot, &image)| {
                    if image == base.images[slot] {
                        return None;
                    }
                    Some(
                        *texture_ids
                            .entry((
                                image,
                                base.images[slot],
                                slot,
                                template.maps()[slot].kind as u8,
                            ))
                            .or_insert_with(|| {
                                textures.push(SharedTexture {
                                    owner: Weak::new(),
                                    selected: false,
                                    cost: image.size.saturating_sub(24),
                                });
                                textures.len() - 1
                            }),
                    )
                })
                .collect();
            groups.push(Group {
                detail,
                template,
                members: Vec::new(),
                sections: Vec::new(),
                base: None,
                live: None,
                weight: 0.,
                wanted: false,
                geometry_cost,
                textures: indices,
                owns_mesh,
                retry: None,
            });
        }
        Ok(Self {
            materials: HashMap::new(),
            textures,
            order: (0..groups.len()).collect(),
            assets: config.max_resident.min(groups.len()),
            groups,
            bytes: config.resident_bytes,
            transfer: config.transfer_bytes,
            images: Vec::new(),
            prepared_buffers: config
                .reservation
                .buffers
                .into_iter()
                .map(|size| BufferDesc { size })
                .collect(),
            prepared_images: config
                .reservation
                .images
                .into_iter()
                .map(|img| img.format.descriptor(img.width, img.height, img.levels))
                .collect(),
            samplers: Vec::new(),
            change: None,
            selection: None,
            idle: false,
            next_retry: None,
            #[cfg(feature = "metrics")]
            metrics: Default::default(),
        })
    }
    /// A temporary index for the package's primitive and placement loops.
    pub(super) fn by_primitive(&mut self) -> HashMap<usize, &mut Group> {
        self.groups
            .iter_mut()
            .map(|g| (g.detail.primitive, g))
            .collect()
    }
    pub(super) fn slots(&self) -> usize {
        self.assets
    }
    pub(super) fn settled(&self) -> bool {
        self.change.is_none() && self.groups.iter().all(|g| g.wanted == g.live.is_some())
    }
    #[cfg(feature = "metrics")]
    pub(super) fn metrics(&self) -> crate::scene::StreamingMetrics {
        let mut metrics = self.metrics;
        for group in self.groups.iter().filter(|g| g.live.is_some()) {
            metrics.resident_groups += 1;
            metrics.charged_bytes += group.geometry_cost;
        }
        metrics.charged_bytes += self
            .textures
            .iter()
            .filter(|t| t.owner.strong_count() > 0)
            .map(|t| t.cost)
            .sum::<u64>();
        metrics
    }
    pub(super) fn finish(
        &mut self,
        runtime: &mut sashiko_renderer::core::runtime::Runtime,
    ) -> PipelineResult<()> {
        match self.change.take() {
            Some(Change::Read(_, reader)) => {
                let _ = reader.join().map_err(|_| "scene detail reader panicked")?;
            }
            Some(Change::Upload(_, data)) => {
                if let Some(frame) = data.pending {
                    runtime
                        .wait_for_frame(frame, Duration::from_secs(120))?
                        .ok_or("timed out releasing stream upload")?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn register_material(
        &mut self,
        handle: MaterialHandle,
        images: Vec<MaterialTexture>,
    ) {
        self.materials.insert(handle, images);
    }

    pub(super) fn base_reservations(
        &mut self,
        images: &[ImageDesc],
        samplers: &[SamplerDescriptor],
    ) {
        self.images = images.to_vec();
        self.prepared_images.extend_from_slice(images);
        self.samplers = samplers.to_vec();
        for group in &mut self.groups {
            let cell = |p: &Member| (p.center / 8.).floor().as_ivec3().to_array();
            group.members.sort_unstable_by_key(cell);
            let mut first = 0;
            for members in group.members.chunk_by(|a, b| cell(a) == cell(b)) {
                let mut lo = Vec3::splat(f32::INFINITY);
                let mut hi = Vec3::splat(f32::NEG_INFINITY);
                for m in members {
                    let radius = Vec3::splat(m.diameter * 0.5);
                    lo = lo.min(m.center - radius);
                    hi = hi.max(m.center + radius);
                }
                let end = first + members.len();
                group.sections.push(Section {
                    members: first..end,
                    center: (lo + hi) * 0.5,
                    radius: (hi - lo).length() * 0.5,
                });
                first = end;
            }
        }
    }
    pub(super) fn initial_classes(&self) -> (&[BufferDesc], &[ImageDesc]) {
        (&self.prepared_buffers, &self.prepared_images)
    }
    pub(super) fn preload_live(&self, assets: &mut SceneAssets<'_>) {
        for group in &self.groups {
            if let Some((mesh, material)) = group.base {
                assets.preload_pair(mesh, material);
            }
            if let Some(r) = &group.live {
                assets.preload_pair(r.pair.0, r.pair.1);
            }
        }
    }
    fn select(
        &mut self,
        objects: &mut [RenderObject],
        view: &PerspectiveView,
        height: u32,
        full: bool,
    ) -> bool {
        let key = Selection {
            eye: view.position,
            forward: view.forward,
            fov: view.vertical_fov_degrees,
            height,
            full,
        };
        let now = Instant::now();
        if self.selection.as_ref() == Some(&key) && self.next_retry.is_none_or(|t| now < t) {
            return false;
        }
        self.selection = Some(key);
        self.idle = false;
        self.next_retry = None;
        let eye = Vec3::from(view.position);
        let forward = Vec3::from(view.forward).normalize_or_zero();
        let focal = 0.5 * height as f32 / (0.5 * view.vertical_fov_degrees.to_radians()).tan();
        for g in &mut self.groups {
            if let Some(time) = g.retry.filter(|&t| now < t) {
                self.next_retry = Some(self.next_retry.map_or(time, |t| t.min(time)));
            }
            g.weight = 0.;
            g.wanted = false;
            let Some(base) = g.base else { continue };
            for section in &g.sections {
                let ahead = full || (section.center - eye).dot(forward) >= -section.radius;
                for m in &mut g.members[section.members.clone()] {
                    let offset = m.center - eye;
                    let pixels = focal * m.diameter / offset.length().max(0.02);
                    let near =
                        full || pixels >= g.detail.min_pixels * if m.near { 0.95 } else { 1.05 };
                    if near != m.near {
                        m.near = near;
                        if let Some(r) = &g.live {
                            let pair = if near { r.pair } else { base };
                            objects[m.object].mesh = pair.0;
                            objects[m.object].material = pair.1;
                        }
                    }
                    if ahead && (full || offset.dot(forward) > -m.diameter) {
                        g.weight = g.weight.max(pixels / g.detail.min_pixels);
                    }
                }
            }
            if g.live.is_some() {
                g.weight *= 1.1;
            }
        }
        let groups = &self.groups;
        self.order.sort_unstable_by(|&a, &b| {
            groups[b]
                .weight
                .total_cmp(&groups[a].weight)
                .then(a.cmp(&b))
        });
        let mut room = self.bytes;
        let mut slots = self.assets;
        let loading = self.change.as_ref().map(|change| match change {
            Change::Read(i, _) | Change::Upload(i, _) | Change::Register(i, _, _) => *i,
        });
        for texture in &mut self.textures {
            texture.selected = false;
        }
        // Admit visible and approaching detail first. Retain cached groups in
        // spare capacity so a turn away and back does not force another upload.
        for retain_cached in [false, true] {
            for &index in &self.order {
                let g = &mut self.groups[index];
                if slots == 0 {
                    break;
                }
                let eligible = if retain_cached {
                    g.live.is_some() || loading == Some(index)
                } else {
                    full || g.weight >= 0.8
                };
                if g.wanted || !eligible || g.base.is_none() || g.retry.is_some_and(|t| now < t) {
                    continue;
                }
                let cost = g
                    .textures
                    .iter()
                    .flatten()
                    .filter(|&&t| !self.textures[t].selected)
                    .try_fold(g.geometry_cost, |n, &t| {
                        n.checked_add(self.textures[t].cost)
                    });
                if let Some(cost) = cost.filter(|&cost| cost <= room) {
                    g.wanted = true;
                    slots -= 1;
                    room -= cost;
                    for &t in g.textures.iter().flatten() {
                        self.textures[t].selected = true;
                    }
                }
            }
        }
        true
    }
    pub(super) fn tick(
        &mut self,
        scene: &mut DisplayScene,
        renderer: &mut impl AssetPreparation,
        view: &PerspectiveView,
        height: u32,
        full: bool,
    ) -> PipelineResult<()> {
        if !self.select(&mut scene.objects, view, height, full) && self.idle {
            return Ok(());
        }
        if let Some(change) = self.change.take() {
            self.change = self.advance(change, scene, renderer)?;
            if self.change.is_none() {
                self.selection = None;
            }
            return Ok(());
        }
        if let Some(g) = self
            .groups
            .iter_mut()
            .find(|g| g.live.is_some() && !g.wanted)
        {
            let r = g.live.as_ref().unwrap();
            let pair = r.pair;
            let mut empty = AssetCandidate::new(&scene.meshes, &scene.materials, &[])?;
            renderer.commit_candidate(
                &mut empty,
                &mut scene.meshes,
                &mut scene.materials,
                RetireAssets {
                    pairs: &[pair],
                    meshes: if g.owns_mesh {
                        std::slice::from_ref(&pair.0)
                    } else {
                        &[]
                    },
                    materials: &[pair.1],
                },
            )?;
            let base = g.base.unwrap();
            for m in &g.members {
                scene.objects[m.object].mesh = base.0;
                scene.objects[m.object].material = base.1;
            }
            g.live = None;
            self.selection = None;
            #[cfg(feature = "metrics")]
            {
                self.metrics.evictions += 1;
            }
            renderer.collect_assets(&mut scene.meshes, &mut scene.materials)?;
            return Ok(());
        }
        if let Some(&i) = self
            .order
            .iter()
            .find(|&&i| self.groups[i].wanted && self.groups[i].live.is_none())
        {
            let g = &self.groups[i];
            // Stream::new classified the immutable slots against the fallback.
            let changed = g.textures.iter().map(Option::is_some).collect();
            let template = g.template.clone();
            let store = scene.store.clone();
            let detail = g.detail.clone();
            let owns_mesh = g.owns_mesh;
            let shared = g
                .textures
                .iter()
                .map(|t| t.and_then(|index| self.textures[index].owner.upgrade()))
                .collect();
            self.change = Some(Change::Read(
                i,
                std::thread::Builder::new().spawn(move || {
                    decode(&store, &detail, changed, &template, owns_mesh, shared)
                        .map_err(|e| e.to_string())
                })?,
            ));
        } else {
            self.idle = true;
        }
        Ok(())
    }
    fn advance(
        &mut self,
        change: Change,
        scene: &mut DisplayScene,
        renderer: &mut impl AssetPreparation,
    ) -> PipelineResult<Option<Change>> {
        match change {
            Change::Read(i, job) => {
                if !job.is_finished() {
                    return Ok(Some(Change::Read(i, job)));
                }
                match job.join().map_err(|_| "scene detail reader panicked")? {
                    Ok(data) if self.groups[i].wanted => {
                        Ok(Some(Change::Upload(i, Box::new(data))))
                    }
                    Ok(_) => {
                        #[cfg(feature = "metrics")]
                        {
                            self.metrics.cancellations += 1;
                        }
                        Ok(None)
                    }
                    Err(e) => {
                        #[cfg(feature = "metrics")]
                        {
                            self.metrics.read_errors += 1;
                        }
                        eprintln!(
                            "Scene detail {} unavailable: {e}",
                            self.groups[i].detail.primitive
                        );
                        self.groups[i].retry = Some(Instant::now() + Duration::from_secs(3));
                        Ok(None)
                    }
                }
            }
            Change::Upload(i, mut d) => {
                if let Some(id) = d.pending {
                    if !renderer.poll_texture_upload(id)? {
                        return Ok(Some(Change::Upload(i, d)));
                    }
                    d.pending = None;
                }
                if !self.groups[i].wanted {
                    #[cfg(feature = "metrics")]
                    {
                        self.metrics.cancellations += 1;
                    }
                    return Ok(None);
                }
                if !d.reserved {
                    if renderer.collect_assets(&mut scene.meshes, &mut scene.materials)? != 0 {
                        return Ok(Some(Change::Upload(i, d)));
                    }
                    let mut buffers = d.buffers.clone();
                    let mut images = self.images.clone();
                    for r in self.groups.iter().filter_map(|g| g.live.as_ref()) {
                        buffers.extend_from_slice(&r.buffers);

                        buffers.push(BufferDesc {
                            size: sashiko_renderer::material::MATERIAL_BYTES as u64,
                        });
                    }
                    buffers.push(BufferDesc {
                        size: sashiko_renderer::material::MATERIAL_BYTES as u64,
                    });
                    images.extend(
                        self.textures
                            .iter()
                            .filter_map(|t| t.owner.upgrade().map(|img| img.snapshot().desc())),
                    );
                    images.extend(d.maps.iter().flatten().map(|(_, desc)| *desc));
                    if !covers(&self.prepared_buffers, &buffers)
                        || !covers(&self.prepared_images, &images)
                    {
                        match renderer.replace_asset_reservations(
                            "scene texture",
                            &buffers,
                            &images,
                            &self.samplers,
                        ) {
                            Ok(Poll::Ready(())) => {}
                            Ok(Poll::Pending) => return Ok(Some(Change::Upload(i, d))),
                            Err(e) if retryable(&e) => return Ok(Some(Change::Upload(i, d))),
                            Err(e) => return Err(e.into()),
                        }
                        self.prepared_buffers = buffers;
                        self.prepared_images = images;
                    }
                    d.reserved = true;
                }
                for (k, map) in d.maps.iter().enumerate() {
                    if let Some((img, desc)) = map
                        && d.uploaded[k].is_none()
                    {
                        let desc = *desc;
                        if d.upload.is_none() {
                            renderer.check_texture_support(desc, true)?;
                        }
                        let size = img.pixels.len() as u64;
                        #[cfg(feature = "metrics")]
                        let prior = d.upload.as_ref().map_or(0, TextureUpload::submitted_bytes);
                        let result = if size <= self.transfer {
                            renderer
                                .upload_texture_mips(
                                    "scene texture",
                                    desc,
                                    0..desc.mip_levels,
                                    &img.pixels,
                                )
                                .map(|(frame, owner)| (frame, Some(owner)))
                        } else {
                            renderer.upload_texture_chunk(
                                "scene texture",
                                d.upload.get_or_insert_with(|| TextureUpload::new(desc)),
                                &img.pixels,
                                self.transfer,
                            )
                        };
                        let (frame, owner) = match result {
                            Ok(v) => v,
                            Err(e) if retryable(&e) => return Ok(Some(Change::Upload(i, d))),
                            Err(e) => return Err(e.into()),
                        };
                        d.pending = Some(frame);
                        #[cfg(feature = "metrics")]
                        {
                            self.metrics.submitted_texture_bytes +=
                                (d.upload
                                    .as_ref()
                                    .map_or(img.pixels.len(), TextureUpload::submitted_bytes)
                                    - prior) as u64;
                        }
                        if let Some(owner) = owner {
                            d.uploaded[k] = Some(Arc::new(owner));
                            d.upload = None;
                        }
                        return Ok(Some(Change::Upload(i, d)));
                    }
                }
                let base = self.groups[i].base.unwrap();
                let mut images = self.materials[&base.1].clone();
                for (texture, owner) in images.iter_mut().zip(&d.uploaded) {
                    if let Some(owner) = owner {
                        *texture = owner.snapshot().clone().into();
                    }
                }
                let material = PbrMaterial::from_template(&self.groups[i].template, &images)?;
                let mesh = match d.mesh.take() {
                    Some(data) => scene.meshes.create(data)?,
                    None => base.0,
                };
                let mat = scene.materials.create_resident_pbr(material);
                let obj = RenderObject::new(mesh, mat);
                let candidate = match AssetCandidate::new(&scene.meshes, &scene.materials, &[obj]) {
                    Ok(candidate) => candidate,
                    Err(e) => {
                        scene.materials.remove(mat)?;
                        if self.groups[i].owns_mesh {
                            scene.meshes.remove(mesh)?;
                        }
                        return Err(e);
                    }
                };
                for (index, owner) in self.groups[i].textures.iter().zip(&d.uploaded) {
                    if let (Some(index), Some(owner)) = (index, owner) {
                        self.textures[*index].owner = Arc::downgrade(owner);
                    }
                }
                Ok(Some(Change::Register(
                    i,
                    Resident {
                        pair: (mesh, mat),
                        _images: d.uploaded,
                        buffers: d.buffers,
                    },
                    Box::new(candidate),
                )))
            }
            Change::Register(i, r, mut c) => {
                let pair = r.pair;
                if !self.groups[i].wanted {
                    #[cfg(feature = "metrics")]
                    {
                        self.metrics.cancellations += 1;
                    }
                    renderer.cancel_candidate(
                        &mut c,
                        &mut scene.meshes,
                        &mut scene.materials,
                        RetireAssets {
                            pairs: &[pair],
                            meshes: if self.groups[i].owns_mesh {
                                std::slice::from_ref(&pair.0)
                            } else {
                                &[]
                            },
                            materials: &[pair.1],
                        },
                    )?;
                    renderer.collect_assets(&mut scene.meshes, &mut scene.materials)?;
                    return Ok(None);
                }
                let result = renderer.poll_candidate(
                    &mut c,
                    &mut scene.meshes,
                    &mut scene.materials,
                    &mut UploadBudget {
                        bytes: self.transfer,
                        submissions: 1,
                    },
                );
                match result {
                    Ok(Poll::Pending) => return Ok(Some(Change::Register(i, r, c))),
                    Err(e) if retryable(&e) => return Ok(Some(Change::Register(i, r, c))),
                    Err(e) => return Err(e.into()),
                    Ok(Poll::Ready(())) => {}
                }
                renderer.commit_candidate(
                    &mut c,
                    &mut scene.meshes,
                    &mut scene.materials,
                    RetireAssets::default(),
                )?;
                let group = &mut self.groups[i];
                for member in group.members.iter().filter(|m| m.near) {
                    scene.objects[member.object].mesh = pair.0;
                    scene.objects[member.object].material = pair.1;
                }
                group.live = Some(r);
                #[cfg(feature = "metrics")]
                {
                    self.metrics.promotions += 1;
                }
                Ok(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stationary_selection_is_reused_until_inputs_change_or_a_retry_is_due() {
        let mut stream = Stream::new(
            SceneStreaming {
                resident_bytes: 1024,
                transfer_bytes: 64,
                max_resident: 1,
                details: vec![],
                reservation: Default::default(),
            },
            &[],
            &ObjectStore::new("."),
        )
        .unwrap();
        let mut view = PerspectiveView {
            position: [0.; 3],
            forward: [0., 0., 1.],
            up: [0., 1., 0.],
            vertical_fov_degrees: 60.,
            mirror_x: false,
        };
        assert!(stream.select(&mut [], &view, 720, false));
        assert!(!stream.select(&mut [], &view, 720, false));
        view.position[0] = 1.;
        assert!(stream.select(&mut [], &view, 720, false));
        assert!(stream.select(&mut [], &view, 1080, false));
        assert!(stream.select(&mut [], &view, 1080, true));
        stream.next_retry = Some(Instant::now());
        assert!(stream.select(&mut [], &view, 1080, true));
        assert!(!stream.select(&mut [], &view, 1080, true));
    }

    #[test]
    fn class_reservation_counts_overlapping_native_objects() {
        assert!(covers(&[3, 7, 3], &[3, 3, 7]));
        assert!(!covers(&[3, 7, 3], &[7, 7]));
        let mut plan = crate::scene::StreamReservation {
            buffers: vec![64],
            images: vec![crate::scene::StreamImage {
                width: 8,
                height: 2,
                levels: 4,
                format: crate::ImageBlobFormat::Rgba8Srgb,
            }],
        };
        assert!(plan.fits(156, 1));
        assert!(!plan.fits(155, 1));
        plan.images[0].width = u32::MAX;
        plan.images[0].height = u32::MAX;
        assert!(!plan.fits(u64::MAX, 1));
    }
}
