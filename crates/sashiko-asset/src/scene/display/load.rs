//! Read a cooked scene once, then transfer its data to the application's device.
use super::{DisplayScene, PlacementLod, SurfaceLod, reflections, streaming};
use crate::{
    BlobRef, MeshBlob, ObjectStore,
    scene::{
        Environment, EnvironmentImage, FilmCamera, FilmProjection, InfiniteSky, SceneBake,
        ScenePackage, SceneReflections, SceneSettings, spatial,
    },
};
use glam::{Mat4, Vec3};
use sashiko_renderer::{
    PipelineResult,
    core::{graph::ImageDesc, runtime::ManagedImage},
    material::{
        MaterialHandle, Materials, PbrMaterial, StandardProjection,
        graph::{MaterialLods, MaterialTemplate},
        graph_sampler,
    },
    mesh::{MeshCapacity, MeshData, Meshes},
    pbr::{Bounds, ReflectionProbes, SurfaceLightmaps},
    pipeline::{AssetPreparation, EnvironmentMaps, ResidentBakedLighting, SceneAssets},
    scene::RenderObject,
    view::CameraView,
};
use std::{
    collections::HashMap,
    num::NonZeroUsize,
    path::Path,
    time::{Duration, Instant},
};

struct Paint {
    full: MaterialHandle,
    distant: Option<MaterialHandle>,
    levels: MaterialLods,
    images: Vec<BlobRef>,
}

/// The CPU-side selection and one-shot upload inputs for a cooked package.
/// Build the renderer using [Self::assets] before consuming this value in [Self::upload].
pub struct SceneLoad {
    scene: DisplayScene,
    settings: SceneSettings,
    camera: CameraView,
    bake: Option<(SurfaceLightmaps, Option<ReflectionProbes>)>,
    paints: Vec<Paint>,
    environment: Option<Environment<BlobRef>>,
    film: Option<(FilmProjection, InfiniteSky, glam::Mat3)>,
}

impl SceneLoad {
    /// Load all placements for an initial named view, allowing subsequent free movement.
    pub fn open(directory: &Path, view: &str, extent: [u32; 2]) -> PipelineResult<Self> {
        Self::load(directory, view, extent, None)
    }

    /// Restrict the meshes and directional casters to this fixed set of cameras.
    /// The first sample supplies the initial camera.
    pub fn for_views(directory: &Path, view: &str, samples: &[CameraView]) -> PipelineResult<Self> {
        let first = samples
            .first()
            .ok_or("fixed capture needs at least one view")?;
        if samples.iter().any(|c| c.extent != first.extent) {
            return Err("fixed capture views must share an extent".into());
        }
        Self::load(directory, view, first.extent, Some(samples))
    }

    /// Generated shader programs needed by the selected scene. Built-in
    /// standard surfaces require no additional program registration.
    pub fn material_templates(&self) -> impl Iterator<Item = &MaterialTemplate> {
        self.paints
            .iter()
            .flat_map(|p| p.levels.templates())
            .filter(|t| StandardProjection::new(t).is_none())
    }

    pub fn camera(&self) -> CameraView {
        self.camera
    }

    pub fn settings(&self) -> &SceneSettings {
        &self.settings
    }

    pub fn has_film(&self) -> bool {
        self.film.is_some()
    }

    /// One drawing slot plus concurrent texture and reflection transfers.
    /// A host may request additional slots to pipeline its draws.
    pub fn frame_slots(&self) -> NonZeroUsize {
        let texture = usize::from(self.scene.stream.is_some());
        let reflection = usize::from(
            self.scene
                .reflection_stream
                .as_ref()
                .is_some_and(|r| r.image_versions() > 1),
        );
        NonZeroUsize::new(1 + texture + reflection).unwrap()
    }

    /// Borrow the initial geometry, material and streaming capacity for renderer creation.
    pub fn assets(&mut self) -> SceneAssets<'_> {
        self.scene.assets()
    }

    fn load(
        directory: &Path,
        view: &str,
        extent: [u32; 2],
        samples: Option<&[CameraView]>,
    ) -> PipelineResult<Self> {
        let mut scene = ScenePackage::open(directory)?;
        let store = ObjectStore::new(directory);
        let bake = scene
            .baked
            .as_ref()
            .map(|b| b.lighting(&store))
            .transpose()?;
        if let Some((surfaces, _)) = &bake
            && scene
                .placements
                .iter()
                .filter_map(|p| p.lightmap)
                .any(|id| !surfaces.placements().contains_key(&id))
        {
            return Err("placement absent from baked surface index".into());
        }
        let sun = scene.settings.sun()?;
        let all_bounds = if let Some(samples) = samples {
            Some(spatial::select(&mut scene, &store, samples, sun)?)
        } else {
            None
        };
        let pose = *scene.view(view)?;
        let named = pose.camera(extent, [0.02, 1500.])?;
        let camera = samples
            .and_then(|views| views.first())
            .copied()
            .unwrap_or(named);
        let physical_film = scene
            .physical
            .take()
            .and_then(|mut p| p.cameras.remove(view).zip(p.sky));
        let filter_backdrop = physical_film.is_none() && scene.backdrop.is_some();
        let film = physical_film
            .or_else(|| {
                scene.backdrop.take().map(|sky| {
                    (
                        FilmCamera {
                            lens_radius_metres: 0.,
                            focus_metres: 1.,
                            iso: 100.,
                            white_balance_kelvin: None,
                            film_extent: extent,
                            samples_per_pixel: 1,
                        },
                        sky,
                    )
                })
            })
            .map(|(film, sky)| -> PipelineResult<_> {
                let transform =
                    glam::Mat3::from_mat4(Mat4::from_cols_array_2d(&sky.world_from_light))
                        .inverse();
                Ok((FilmProjection::new(&pose, &film, extent)?, sky, transform))
            })
            .transpose()?;
        if film.as_ref().is_some_and(|(_, _, m)| !m.is_finite()) {
            return Err("singular infinite light transform".into());
        }
        let settings = scene.settings;
        let shadow_parts = if settings.virtual_shadows {
            scene.virtual_shadow_meshes
        } else {
            Default::default()
        };
        let mesh_capacity = shadow_parts.values().try_fold(
            scene.primitives.len() + scene.mesh_lods.len(),
            |n, pieces| {
                n.checked_add(pieces.len())
                    .ok_or("shadow piece count overflow")
            },
        )?;
        let mut stream = scene
            .streaming
            .take()
            .map(|config| streaming::Stream::new(config, &scene.primitives, &store))
            .transpose()?;
        let spare = stream.as_ref().map_or(0, streaming::Stream::slots);
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: mesh_capacity
                .checked_add(spare)
                .ok_or("stream capacity overflow")?
                .max(1),
            retired_mesh_versions: spare.max(1),
        })?;
        let mut materials = Materials::default();
        let mut mesh_handles = HashMap::new();
        let mut load_mesh = |reference: BlobRef| -> PipelineResult<_> {
            Ok(match mesh_handles.entry(reference) {
                std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let bytes = store.load(&reference)?;
                    let blob = bytes.mesh()?;
                    let lightmap_uvs = scene
                        .baked
                        .as_ref()
                        .and_then(|b| b.mesh_uvs.get(&reference.hash));
                    let data = mesh_data(&store, blob, lightmap_uvs)?;
                    *e.insert((meshes.create(data)?, blob.local_bounds()?))
                }
            })
        };
        let mut mat_handles = HashMap::new();
        let mut paints = Vec::new();
        let mut parts = Vec::new();
        let mut coarse_meshes = HashMap::new();
        for lod in &scene.mesh_lods {
            let coarse = load_mesh(lod.reduced)?;
            coarse_meshes.insert(lod.source, (coarse.0, lod.min_pixels));
        }
        let mut lod_pairs = Vec::new();
        let mut lods = Vec::new();
        let mut surfaces = Vec::new();
        let mut groups = stream
            .as_mut()
            .map(streaming::Stream::by_primitive)
            .unwrap_or_default();
        for (primitive, part) in scene.primitives.into_iter().enumerate() {
            let mut mesh = load_mesh(part.mesh)?;
            if let Some(group) = groups.get(&primitive) {
                mesh.1 = group.bounds_for(mesh.1)?;
            }
            let (material, distant) = match mat_handles.entry((part.material, part.images.clone()))
            {
                std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let owner = store.load(&part.material)?;
                    let levels = owner.material_lods()?;
                    let template = levels.full();
                    if template.maps().len() != part.images.len() {
                        return Err("primitive image count differs from material template".into());
                    }
                    let id = materials.create_resident_pbr(PbrMaterial::pending(template)?);
                    let far = levels
                        .distant()
                        .map(PbrMaterial::pending)
                        .transpose()?
                        .map(|p| materials.create_resident_pbr(p));
                    paints.push(Paint {
                        full: id,
                        distant: far,
                        levels: levels.clone(),
                        images: part.images,
                    });
                    *e.insert((id, far))
                }
            };
            let coarse = coarse_meshes.get(&part.mesh).copied();
            if let Some((low, _)) = coarse {
                lod_pairs.push((mesh.0, material));
                lod_pairs.push((low, material));
                if let Some(far) = distant {
                    lod_pairs.push((mesh.0, far));
                    lod_pairs.push((low, far));
                }
            }
            let mut shadows = Vec::new();
            if let Some(pieces) = shadow_parts.get(&part.mesh.hash) {
                for &piece in pieces {
                    let (handle, bounds) = load_mesh(piece)?;
                    if (0..3).any(|axis| {
                        bounds.min()[axis] < mesh.1.min()[axis]
                            || bounds.max()[axis] > mesh.1.max()[axis]
                    }) {
                        return Err("shadow geometry extends beyond the source mesh".into());
                    }
                    shadows.push(handle);
                }
            }
            parts.push((mesh, material, distant, coarse, shadows));
        }
        let mut objects = Vec::with_capacity(scene.placements.len());
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for placement in scene.placements {
            let ((mesh, local), material, distant, coarse, ref shadows) =
                parts[placement.primitive];
            let t = placement.transform()?;
            let world = if all_bounds.is_none() {
                let world = t
                    .bounds(local)
                    .ok_or("unrepresentable static placement bounds")?;
                min = min.min(world.min().into());
                max = max.max(world.max().into());
                Some(world)
            } else {
                None
            };
            let group = groups.get_mut(&placement.primitive);
            if coarse.is_some() || group.is_some() || distant.is_some() {
                let bounds = match placement.lod_world_bounds {
                    Some([lo, hi]) => Bounds::new(lo, hi)?,
                    None => world
                        .or_else(|| t.bounds(local))
                        .ok_or("unrepresentable LOD bounds")?,
                };
                if let Some(distant) = distant {
                    surfaces.push(SurfaceLod {
                        object: objects.len(),
                        full: material,
                        distant,
                        bounds,
                        state: Default::default(),
                    });
                }
                let center = bounds.center().into();
                let diameter = (Vec3::from(bounds.max()) - Vec3::from(bounds.min())).length();
                if let Some((coarse, min_pixels)) = coarse {
                    lods.push(PlacementLod {
                        object: objects.len(),
                        full: mesh,
                        coarse,
                        min_pixels,
                        center,
                        diameter,
                    });
                }
                if let Some(group) = group {
                    group.placement(objects.len(), center, diameter, mesh, material);
                }
            }
            let mut object = RenderObject::new(mesh, material).with_transform(t);
            if let Some(id) = placement.lightmap {
                object = object.with_lightmap(id);
            }
            object.casts_shadow = shadows.is_empty();
            objects.push(object);
            for &piece in shadows {
                let mut caster = RenderObject::new(piece, material).with_transform(t);
                caster.camera_visible = false;
                caster.indirect_shadow_source =
                    sashiko_renderer::scene::IndirectShadowSource::Disabled;
                objects.push(caster);
            }
        }
        let reflection_stream = match scene.baked.take().map(|b| b.reflections) {
            Some(SceneReflections::Catalog(c)) => Some(reflections::ReflectionStream::new(c)?),
            _ => None,
        };
        let selected = if surfaces.is_empty() {
            Vec::new()
        } else {
            Vec::with_capacity(
                objects
                    .len()
                    .checked_add(surfaces.len())
                    .ok_or("material LOD capacity overflow")?,
            )
        };
        let display = DisplayScene {
            selected,
            material_mode: Default::default(),
            material_stats: super::MaterialLodStats {
                full: surfaces.len(),
                ..Default::default()
            },
            surfaces,
            reflection_stream,
            lighting: None,
            store,
            stream,
            meshes,
            materials,
            objects,
            lods,
            lod_pairs,
            images: HashMap::new(),
            environment_maps: None,
            environment_images: Vec::new(),
            filter_backdrop,
            film: None,
            named_view: pose,
            sun,
            bounds: match all_bounds {
                Some(bounds) => bounds,
                None => Bounds::new(min.to_array(), max.to_array())?,
            },
        };
        Ok(Self {
            scene: display,
            settings,
            camera,
            bake,
            paints,
            environment: scene.environment,
            film,
        })
    }

    /// Upload once on a fresh renderer. Supply its `load_surface_lighting` method
    /// to register any baked images on that same device. Publish the returned
    /// scene's [DisplayScene::assets] with the renderer before drawing.
    pub fn upload<R: AssetPreparation>(
        self,
        renderer: &mut R,
        load_lighting: impl FnOnce(
            &mut R,
            &SurfaceLightmaps,
            Option<&ReflectionProbes>,
        ) -> PipelineResult<ResidentBakedLighting>,
    ) -> PipelineResult<DisplayScene> {
        let mut scene = self.scene;
        let mut descriptors = HashMap::new();
        for paint in &self.paints {
            for (binding, &reference) in paint.levels.full().maps().iter().zip(&paint.images) {
                let object = scene.store.load(&reference)?;
                let desc = object.image()?.map_desc(binding)?;
                descriptors.insert(reference, (desc, object));
            }
        }
        let env_desc = |image: &EnvironmentImage<BlobRef>| {
            let mut desc = ImageDesc::rgba16_float(image.width, image.height);
            desc.mip_levels = image.mip_levels;
            desc
        };
        let mut descs: Vec<_> = descriptors.values().map(|(desc, _)| *desc).collect();
        if let Some(env) = &self.environment {
            descs.extend(env.maps.iter().map(env_desc));
        }
        if let Some((_, sky, _)) = &self.film {
            descs.push(env_desc(&sky.equal_area_radiance));
        }
        let samplers: Vec<_> = self
            .paints
            .iter()
            .flat_map(|p| {
                p.levels
                    .full()
                    .maps()
                    .iter()
                    .map(|m| graph_sampler(m.texture.sampler))
            })
            .chain([Default::default()])
            .collect();
        if let Some(stream) = &scene.reflection_stream {
            descs.extend(std::iter::repeat_n(stream.desc(), stream.image_versions()));
        }
        let (buffers, initial_images) = if let Some(stream) = &mut scene.stream {
            stream.base_reservations(&descs, &samplers);
            stream.initial_classes()
        } else {
            (&[][..], descs.as_slice())
        };
        if renderer
            .replace_asset_reservations("scene texture", buffers, initial_images, &samplers)?
            .is_pending()
        {
            return Err("scene upload requires an idle renderer".into());
        }
        if let Some(stream) = &mut scene.reflection_stream {
            stream.initialize(self.camera.camera, &scene.store, renderer)?;
        }
        for (reference, (desc, object)) in descriptors {
            let image = object.image()?;
            let owner = upload(renderer, desc, &image.pixels)?;
            scene.images.insert(reference, owner);
        }
        if let Some(env) = &self.environment {
            for map in &env.maps {
                let bytes = scene.store.load(&map.data)?;
                scene
                    .environment_images
                    .push(upload(renderer, env_desc(map), &bytes)?);
            }
            let images = &scene.environment_images;
            scene.environment_maps = Some(EnvironmentMaps {
                irradiance: images[0].snapshot().clone(),
                reflection: images[1].snapshot().clone(),
                brdf_lut: images[2].snapshot().clone(),
                nits_per_unit: env.nits_per_unit,
                yaw_radians: env.yaw_radians,
                max_prefilter_lod: env.maps[1].mip_levels - 1,
            });
        }
        for paint in self.paints {
            let images: Vec<_> = paint
                .images
                .into_iter()
                .map(|r| scene.images[&r].snapshot().clone().into())
                .collect();
            scene
                .materials
                .update_lods(paint.full, paint.distant, &paint.levels, &images)?;
            if let Some(stream) = &mut scene.stream {
                stream.register_material(paint.full, images);
            }
        }
        if let Some((projection, sky, matrix)) = self.film {
            let map = &sky.equal_area_radiance;
            let image = upload(renderer, env_desc(map), &scene.store.load(&map.data)?[..])?;
            scene.film = Some((projection, sky, matrix, image));
        }
        if let Some((surfaces, reflections)) = self.bake {
            scene.lighting = Some(load_lighting(renderer, &surfaces, reflections.as_ref())?);
        }
        Ok(scene)
    }
}

/// Both resident and streamed meshes use one little-endian UV pair per vertex.
pub(super) fn mesh_data(
    store: &ObjectStore,
    blob: &MeshBlob,
    lightmap_uvs: Option<&BlobRef>,
) -> PipelineResult<MeshData> {
    let mesh = blob.mesh_data()?;
    let Some(reference) = lightmap_uvs else {
        return Ok(mesh);
    };
    let bytes = store.load(reference)?;
    let (pairs, tail) = bytes.as_chunks::<8>();
    if !tail.is_empty() || pairs.len() != blob.vertices.len() {
        return Err("invalid lightmap UV stream length".into());
    }
    let uvs: Vec<_> = pairs
        .iter()
        .map(|pair| {
            let components = pair.as_chunks::<4>().0;
            [
                f32::from_le_bytes(components[0]),
                f32::from_le_bytes(components[1]),
            ]
        })
        .collect();
    Ok(mesh.with_lightmap_uvs(&uvs)?)
}

impl SceneBake {
    fn lighting(
        &self,
        store: &ObjectStore,
    ) -> PipelineResult<(SurfaceLightmaps, Option<ReflectionProbes>)> {
        use sashiko_renderer::pbr::SurfaceLightmapIndex;
        let index = SurfaceLightmapIndex::from_bytes(&store.load(&self.index)?[..])?;
        let diffuse = store.load(&self.diffuse)?;
        let pages: HashMap<_, _> = self.pages.iter().map(|p| (p.hash, p)).collect();
        let required: std::collections::HashSet<_> = index
            .pages()
            .iter()
            .map(|page| crate::Digest::from_sha256(*page.sha256()))
            .collect();
        if pages.len() != self.pages.len() || pages.len() != required.len() {
            return Err("surface page references do not match the baked index".into());
        }
        let surfaces = index.load(0..index.page_count(), Some(&diffuse), |hash| {
            let page = pages
                .get(&crate::Digest::from_sha256(*hash))
                .ok_or("missing surface page")?;
            Ok(store.load(page)?.to_vec())
        })?;
        Ok((
            surfaces,
            match &self.reflections {
                SceneReflections::Atlas(blob) => {
                    Some(ReflectionProbes::from_bytes(&store.load(blob)?)?)
                }
                SceneReflections::Catalog(_) => None,
            },
        ))
    }
}

pub(super) fn upload(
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
