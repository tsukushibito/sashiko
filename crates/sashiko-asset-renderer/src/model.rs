//! Shared preparation of imported models and scene material tables.
use crate::{BlobRef, ObjectBytes, ObjectStore, RenderImage};
use sashiko_asset::{Equipment, MeshBlob, SkinBlob};
use sashiko_material::{MaterialLods, MaterialTemplate};
use sashiko_renderer_pbr::{
    PipelineResult,
    core::{graph::ImageDesc, program::SamplerDescriptor, runtime::ManagedImage},
    material::{
        MaterialHandle, MaterialInstance, MaterialTexture, Materials, PbrMaterial, graph_sampler,
    },
    mesh::{ComputeSkinProgram, MeshCapacity, MeshHandle, Meshes},
    model::{Model, ModelLod, ModelPart},
    pbr::Bounds,
    pipeline::AssetPreparation,
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

struct Paint {
    full: MaterialHandle,
    distant: Option<MaterialHandle>,
    levels: MaterialLods,
    images: Vec<BlobRef>,
}

type Handles = (MaterialHandle, Option<MaterialHandle>);
type Descriptors = HashMap<BlobRef, (ImageDesc, Arc<ObjectBytes>)>;

#[derive(Default)]
pub(crate) struct Paints {
    paints: Vec<Paint>,
    handles: HashMap<(BlobRef, Vec<BlobRef>), Handles>,
}

impl Paints {
    pub(crate) fn register(
        &mut self,
        store: &ObjectStore,
        materials: &mut Materials,
        material: BlobRef,
        images: Vec<BlobRef>,
    ) -> PipelineResult<Handles> {
        Ok(match self.handles.entry((material, images.clone())) {
            std::collections::hash_map::Entry::Occupied(e) => *e.get(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let owner = store.load(&material)?;
                let levels = owner.material_lods()?;
                let template = levels.full();
                if template.maps().len() != images.len() {
                    return Err("primitive image count differs from material template".into());
                }
                let id = materials.insert_pbr(PbrMaterial::pending(template)?);
                let far = levels
                    .distant()
                    .map(PbrMaterial::pending)
                    .transpose()?
                    .map(|p| materials.insert_pbr(p));
                self.paints.push(Paint {
                    full: id,
                    distant: far,
                    levels: levels.clone(),
                    images,
                });
                *e.insert((id, far))
            }
        })
    }
    pub(crate) fn templates(&self) -> impl Iterator<Item = &MaterialTemplate> {
        self.paints.iter().flat_map(|p| p.levels.templates())
    }
    pub(crate) fn descriptors(&self, store: &ObjectStore) -> PipelineResult<Descriptors> {
        let mut descriptors = Descriptors::new();
        for paint in &self.paints {
            for (binding, &reference) in paint.levels.full().maps().iter().zip(&paint.images) {
                let object = store.load(&reference)?;
                let desc = object.image()?.map_desc(binding)?;
                descriptors.insert(reference, (desc, object));
            }
        }
        Ok(descriptors)
    }
    pub(crate) fn samplers(&self) -> Vec<SamplerDescriptor> {
        self.paints
            .iter()
            .flat_map(|p| {
                p.levels
                    .full()
                    .maps()
                    .iter()
                    .map(|m| graph_sampler(m.texture.sampler))
            })
            .chain([Default::default()])
            .collect()
    }
    pub(crate) fn publish(
        self,
        materials: &mut Materials,
        owners: &HashMap<BlobRef, ManagedImage>,
        mut register: impl FnMut(MaterialHandle, Vec<MaterialTexture>),
    ) -> PipelineResult<()> {
        for paint in self.paints {
            let images: Vec<_> = paint
                .images
                .into_iter()
                .map(|r| owners[&r].snapshot().clone().into())
                .collect();
            materials.update_lods(paint.full, paint.distant, &paint.levels, &images)?;
            register(paint.full, images);
        }
        Ok(())
    }
}

pub(crate) fn upload_images(
    renderer: &mut impl AssetPreparation,
    descriptors: Descriptors,
) -> PipelineResult<HashMap<BlobRef, ManagedImage>> {
    let mut images = HashMap::new();
    for (reference, (desc, object)) in descriptors {
        let image = object.image()?;
        let owner = upload(renderer, desc, &image.pixels)?;
        images.insert(reference, owner);
    }
    Ok(images)
}

pub(crate) fn upload(
    renderer: &mut impl AssetPreparation,
    desc: ImageDesc,
    bytes: &[u8],
) -> PipelineResult<ManagedImage> {
    renderer.check_texture_support(desc, true)?;
    let (id, owner) =
        renderer.upload_texture_mips("scene texture", desc, 0..desc.mip_levels, bytes)?;
    let start = Instant::now();
    while !renderer.poll_texture_upload(id)? {
        if start.elapsed() > Duration::from_secs(120) {
            return Err("scene texture upload timed out".into());
        }
        std::thread::yield_now();
    }
    Ok(owner)
}

/// One load batch for a renderer. Handles and image owners are shared across
/// models. Keep this batch private until all additions and upload succeed.
/// T is application-side palette data, independent of the renderer.
pub struct ModelLoad<T> {
    store: ObjectStore,
    pub meshes: Meshes,
    pub materials: Materials,
    paints: Paints,
    geometry: HashMap<GeometryKey, (MeshHandle, Option<Arc<T>>)>,
    compute: [Option<ComputeSkinProgram>; 2],
}

#[derive(Hash, PartialEq, Eq)]
struct GeometryKey {
    mesh: BlobRef,
    skin: Option<BlobRef>,
    wide: bool,
}

/// Material slots follow catalog primitive order, even when handles coincide.
pub struct LoadedModel<T> {
    pub model: Arc<Model>,
    pub skins: Vec<(MeshHandle, Arc<T>)>,
    pub distant: Vec<Option<MaterialHandle>>,
}

/// Keep the owners alive until all uses have been submitted.
pub struct ModelAssets {
    pub meshes: Meshes,
    pub materials: Materials,
    images: HashMap<BlobRef, ManagedImage>,
}

impl ModelAssets {
    pub fn image(&self, reference: BlobRef) -> Option<&ManagedImage> {
        self.images.get(&reference)
    }
}

impl<T> ModelLoad<T> {
    pub fn new(store: ObjectStore, capacity: MeshCapacity) -> PipelineResult<Self> {
        Ok(Self {
            store,
            meshes: Meshes::new(capacity)?,
            materials: Materials::default(),
            paints: Paints::default(),
            geometry: HashMap::new(),
            compute: [None, None],
        })
    }

    /// Select kernels before adding models. An absent layout uses CPU posing.
    pub fn with_compute(
        mut self,
        surface: Option<ComputeSkinProgram>,
        uv1: Option<ComputeSkinProgram>,
    ) -> Self {
        self.compute = [surface, uv1];
        self
    }

    /// Register one model. Resolve overrides before choosing the vertex
    /// layout so a character shader can replace a two-chart graph.
    /// Discard this load batch on error.
    pub fn add(
        &mut self,
        source: &Equipment,
        mut replace: impl FnMut(usize) -> Option<MaterialHandle>,
        mut bind: impl FnMut(&MeshBlob, &SkinBlob) -> PipelineResult<T>,
    ) -> PipelineResult<LoadedModel<T>> {
        let mut parts = Vec::new();
        let mut materials = Vec::new();
        let mut distant = Vec::new();
        let mut skins = Vec::new();
        let mut seen = HashSet::new();
        let mut min = glam::Vec3::splat(f32::INFINITY);
        let mut max = -min;
        for (i, part) in source.primitives.iter().enumerate() {
            let (handle, far) = match replace(i) {
                Some(handle) => (handle, None),
                None => self.paints.register(
                    &self.store,
                    &mut self.materials,
                    part.material,
                    part.images.clone(),
                )?,
            };
            let MaterialInstance::Pbr(material) = self.materials.get(handle)? else {
                return Err("expected a PBR surface".into());
            };
            let wide = material
                .template()
                .is_some_and(MaterialTemplate::requires_uv1_layout);
            let key = GeometryKey {
                mesh: part.mesh,
                skin: part.skin,
                wide,
            };
            let (mesh, binding) = match self.geometry.entry(key) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let object = self.store.load(&part.mesh)?;
                    let blob = object.mesh()?;
                    let owner = part.skin.map(|r| self.store.load(&r)).transpose()?;
                    let skin = owner.as_ref().map(|o| o.skin()).transpose()?;
                    let binding = skin.map(|s| bind(blob, s).map(Arc::new)).transpose()?;
                    let mut data = crate::surface(blob, skin, wide)?;
                    if skin.is_some()
                        && let Some(kernel) = &self.compute[usize::from(wide)]
                    {
                        data = data.with_compute_skin(kernel)?;
                    }
                    e.insert((self.meshes.create(data)?, binding))
                }
            };
            let mesh = *mesh;
            if seen.insert(mesh) {
                let bounds = self.meshes.source_bounds(mesh)?;
                min = min.min(bounds.min().into());
                max = max.max(bounds.max().into());
                if let Some(binding) = binding {
                    skins.push((mesh, binding.clone()));
                }
            }
            parts.push(ModelPart {
                mesh,
                indices: None,
                material_slot: i,
            });
            materials.push(handle);
            distant.push(far);
        }
        let model = Model::new(
            Bounds::new(min.into(), max.into())?,
            materials,
            vec![ModelLod {
                min_pixels: 0.,
                parts,
            }],
        )?;
        Ok(LoadedModel {
            model,
            skins,
            distant,
        })
    }

    pub fn material_templates(&self) -> impl Iterator<Item = &MaterialTemplate> {
        self.paints.templates()
    }

    /// On a fresh idle renderer, upload the batch and bind all graph slots.
    /// Finish by calling prepare_assets with the selected instances.
    pub fn upload(mut self, renderer: &mut impl AssetPreparation) -> PipelineResult<ModelAssets> {
        let descriptors = self.paints.descriptors(&self.store)?;
        let images: Vec<_> = descriptors.values().map(|(d, _)| *d).collect();
        if renderer
            .replace_asset_reservations("scene texture", &[], &images, &self.paints.samplers())?
            .is_pending()
        {
            return Err("model upload requires an idle renderer".into());
        }
        let images = upload_images(renderer, descriptors)?;
        self.paints
            .publish(&mut self.materials, &images, |_, _| {})?;
        Ok(ModelAssets {
            meshes: self.meshes,
            materials: self.materials,
            images,
        })
    }
}
