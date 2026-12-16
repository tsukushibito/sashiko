use super::{
    Environment, EnvironmentImage, FilmProjection, InfiniteSky, PerspectiveView, ScenePackage,
    SceneSettings,
};
use crate::{BlobRef, MaterialSlot, ObjectStore};
use glam::{Mat4, Vec3};
use sashiko_renderer::{core::graph::ImageDesc, pipeline::EnvironmentMaps};
use sashiko_renderer::{
    core::runtime::{ManagedImage, Runtime},
    material::{MaterialHandle, Materials, PbrParams},
    mesh::{MeshCapacity, Meshes},
    pbr::{Bounds, Projection, Sun, Transform, ViewInput},
    pipeline::{
        AssetPreparation, CameraView, PipelineResult, RenderObject, SceneAssets, SceneInput, ViewId,
    },
};
use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};

mod reflections;
mod streaming;
use sashiko_renderer::passes::output::{CameraDisplay, ExposureMode, ToneCurve};

/// Project display recipe. An absent fixed EV enables histogram metering.
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct DisplayRecipe {
    curve: Option<String>,
    fixed_ev: Option<f32>,
    #[serde(rename = "capture")]
    _capture: Option<serde::de::IgnoredAny>,
    compensation_ev: f32,
}

/// External standard stages published for one backend of a cooked scene.
pub struct SceneShaders {
    directory: std::path::PathBuf,
    format: sashiko_renderer::shader_assets::ShaderFormat,
    manifest: std::collections::BTreeMap<String, String>,
}

impl SceneShaders {
    pub fn open(
        root: &Path,
        format: sashiko_renderer::shader_assets::ShaderFormat,
    ) -> PipelineResult<Self> {
        let directory = root.join(format.asset_directory());
        let file = directory.join("manifest.json");
        let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let manifest =
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(Self {
            directory,
            format,
            manifest,
        })
    }

    pub fn read(&self, module: &str) -> PipelineResult<Vec<u8>> {
        let relative =
            sashiko_renderer::shader_assets::asset_path(&self.manifest, self.format, module)
                .map_err(|e| format!("{}: {e}", self.directory.display()))?;
        let path = self.directory.join(relative);
        Ok(std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?)
    }
}

impl PerspectiveView {
    pub fn camera(&self, extent: [u32; 2], clip: [f32; 2]) -> PipelineResult<CameraView> {
        let eye = Vec3::from(self.position);
        let direction = Vec3::from(self.forward)
            .try_normalize()
            .ok_or("zero camera direction")?;
        let up = Vec3::from(self.up)
            .try_normalize()
            .ok_or("zero camera up")?;
        if direction.cross(up).length_squared() < f32::EPSILON
            || extent.contains(&0)
            || !(0. < self.vertical_fov_degrees && self.vertical_fov_degrees < 180.)
            || !(0. < clip[0] && clip[0] < clip[1])
        {
            return Err("invalid scene camera".into());
        }
        let aspect = extent[0] as f32 / extent[1] as f32;
        let mut projection = Mat4::perspective_rh(
            self.vertical_fov_degrees.to_radians(),
            aspect,
            clip[0],
            clip[1],
        );
        projection.y_axis.y *= -1.;
        if self.mirror_x {
            projection.x_axis.x *= -1.;
        }
        let matrix = projection * Mat4::look_to_rh(eye, direction, up);
        Ok(CameraView {
            id: ViewId(0),
            extent,
            camera: ViewInput::new(
                matrix.to_cols_array_2d(),
                self.position,
                direction.as_dvec3().to_array(),
                clip,
                Projection::SymmetricPerspective {
                    vertical_fov_degrees: self.vertical_fov_degrees,
                    aspect,
                },
            )?,
        })
    }
}

/// CPU-side draw registrations and device image owners for a cooked scene.
pub struct DisplayScene {
    pub display: Option<CameraDisplay>,
    agx_lut: Option<Vec<u8>>,
    bake: Option<(
        sashiko_renderer::pbr::SurfaceLightmaps,
        Option<sashiko_renderer::pbr::ReflectionProbes>,
    )>,
    lighting: Option<sashiko_renderer::pipeline::ResidentBakedLighting>,
    store: ObjectStore,
    stream: Option<streaming::Stream>,
    reflection_stream: Option<reflections::ReflectionStream>,
    meshes: Meshes,
    materials: Materials,
    objects: Vec<RenderObject>,
    lods: Vec<PlacementLod>,
    lod_pairs: Vec<(sashiko_renderer::mesh::MeshHandle, MaterialHandle)>,
    paints: Vec<(MaterialHandle, PbrParams, [Option<BlobRef>; 4])>,
    images: HashMap<BlobRef, ManagedImage>,
    environment: Option<Environment<BlobRef>>,
    environment_maps: Option<EnvironmentMaps>,
    environment_images: Vec<ManagedImage>,
    filter_backdrop: bool,
    film: Option<(FilmProjection, InfiniteSky, glam::Mat3)>,
    sky_image: Option<ManagedImage>,
    pub settings: SceneSettings,
    pub camera: CameraView,
    sun: Sun,
    bounds: Bounds,
}

struct PlacementLod {
    object: usize,
    full: sashiko_renderer::mesh::MeshHandle,
    coarse: sashiko_renderer::mesh::MeshHandle,
    center: Vec3,
    diameter: f32,
    min_pixels: f32,
}

impl DisplayScene {
    /// Actual surface-lighting images selected for the current rendering device.
    pub fn surface_lightmap_images(&self) -> impl Iterator<Item = ImageDesc> + '_ {
        self.lighting
            .iter()
            .flat_map(|light| light.surface_images())
    }

    /// Select the original camera meshes for a full-detail comparison.
    pub fn select_full_detail(&mut self) {
        for lod in &self.lods {
            self.objects[lod.object].mesh = lod.full;
        }
    }

    /// Choose from the geometry prepared at scene load. The same draw is used for
    /// the visible surface and its directional shadow in this frame.
    pub fn select_lods(&mut self, view: &PerspectiveView, height: u32) {
        let eye = Vec3::from(view.position);
        let focal = 0.5 * height as f32 / (0.5 * view.vertical_fov_degrees.to_radians()).tan();
        for lod in &self.lods {
            // Keep the current level inside a 10% distance band to prevent
            // subpixel camera jitter repeatedly changing silhouettes.
            let mesh = &mut self.objects[lod.object].mesh;
            let margin = if *mesh == lod.full { 1.05 } else { 0.95 };
            let cutoff = focal * lod.diameter / lod.min_pixels * margin;
            *mesh = if lod.center.distance_squared(eye) <= cutoff * cutoff {
                lod.full
            } else {
                lod.coarse
            };
        }
    }
    /// Poll one bounded streaming change before recording the next frame.
    /// The fallback stays visible during reads, transfer backpressure and retries.
    pub fn advance_streaming(
        &mut self,
        renderer: &mut impl AssetPreparation,
        view: &PerspectiveView,
        extent: [u32; 2],
        full_detail: bool,
    ) -> PipelineResult<()> {
        if let Some(stream) = &mut self.reflection_stream {
            stream.advance(renderer, view, extent, &self.store)?;
        }
        if let Some(mut stream) = self.stream.take() {
            let result = stream.tick(self, renderer, view, extent[1], full_detail);
            self.stream = Some(stream);
            result?;
        }
        Ok(())
    }

    /// Whether the previous view selection has finished loading or reached its fallback.
    pub fn streaming_settled(&self) -> bool {
        self.stream.as_ref().is_none_or(streaming::Stream::settled)
            && self
                .reflection_stream
                .as_ref()
                .is_none_or(reflections::ReflectionStream::settled)
    }
    #[cfg(feature = "metrics")]
    pub fn streaming_metrics(&self) -> Option<crate::scene::StreamingMetrics> {
        self.stream.as_ref().map(streaming::Stream::metrics)
    }

    fn config(&self) -> sashiko_renderer::pipeline::StandardConfig {
        let mut config = sashiko_renderer::pipeline::StandardConfig::new(self.camera.extent);
        let [r, g, b] = self.settings.sky_color;
        config.display = self.display;
        config.fxaa = self.settings.fxaa;
        config.clear_color = if self.film.is_some() {
            [0.; 4]
        } else {
            [r, g, b, 1.]
        };
        config.shadows = self.settings.direct_shadows();
        config
    }

    fn configure_display(&mut self, directory: &Path, recipe: Option<&Path>) -> PipelineResult<()> {
        let default_path = directory.join("display.json");
        let path = recipe.unwrap_or(&default_path);
        let recipe: DisplayRecipe = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && recipe.is_none() => {
                DisplayRecipe::default()
            }
            Err(e) => return Err(e.into()),
        };
        let curve = match recipe.curve.as_deref().unwrap_or("neutral") {
            "neutral" => ToneCurve::Neutral,
            "agx" => ToneCurve::AgX,
            _ => return Err("expected neutral or agx display curve".into()),
        };
        let settings = CameraDisplay {
            curve,
            mode: recipe
                .fixed_ev
                .map_or(ExposureMode::Auto, ExposureMode::Fixed),
            compensation_ev: recipe.compensation_ev,
        };
        settings.validate()?;
        if curve == ToneCurve::AgX {
            let lut_path = path.with_file_name("agx-base.rgba16f");
            self.agx_lut = Some(match std::fs::read(lut_path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    std::fs::read(directory.join("agx-base.rgba16f"))?
                }
                result => result?,
            });
        }
        self.display = Some(settings);
        Ok(())
    }
    /// Headless capture of the game display, with the same project recipe as the window.
    pub fn headless_display(
        directory: &Path,
        view: &str,
        extent: [u32; 2],
        backend: sashiko_renderer::core::runtime::RuntimeConfig,
        programs: sashiko_renderer::pipeline::GeometryPrograms,
        recipe: Option<&Path>,
    ) -> PipelineResult<(Self, sashiko_renderer::Renderer)> {
        let mut scene = Self::open(directory, view, extent, None)?;
        scene.configure_display(directory, recipe)?;
        scene.prepare_headless(directory, backend, programs)
    }

    pub fn headless(
        directory: &Path,
        view: &str,
        extent: [u32; 2],
        backend: sashiko_renderer::core::runtime::RuntimeConfig,
    ) -> PipelineResult<(Self, sashiko_renderer::Renderer)> {
        Self::headless_with_programs(directory, view, extent, backend, Default::default())
    }

    pub fn headless_with_programs(
        directory: &Path,
        view: &str,
        extent: [u32; 2],
        backend: sashiko_renderer::core::runtime::RuntimeConfig,
        programs: sashiko_renderer::pipeline::GeometryPrograms,
    ) -> PipelineResult<(Self, sashiko_renderer::Renderer)> {
        Self::open(directory, view, extent, None)?.prepare_headless(directory, backend, programs)
    }

    /// Prepare a fixed set of camera samples. The selected meshes and casters
    /// cover all supplied views, including offscreen directional casters.
    pub fn headless_views(
        directory: &Path,
        view: &str,
        samples: &[CameraView],
        backend: sashiko_renderer::core::runtime::RuntimeConfig,
    ) -> PipelineResult<(Self, sashiko_renderer::Renderer)> {
        let first = samples
            .first()
            .ok_or("fixed capture needs at least one view")?;
        if samples.iter().any(|c| c.extent != first.extent) {
            return Err("fixed capture views must share an extent".into());
        }
        let mut scene = Self::open(directory, view, first.extent, Some(samples))?;
        scene.camera = *first;
        scene.prepare_headless(directory, backend, Default::default())
    }

    fn frame_slots(&self, pipelined: bool) -> std::num::NonZeroUsize {
        let texture_transfer = usize::from(self.stream.is_some());
        let reflection_transfer = usize::from(
            self.reflection_stream
                .as_ref()
                .is_some_and(|r| r.image_versions() > 1),
        );
        std::num::NonZeroUsize::new(
            (1 + texture_transfer + reflection_transfer).max(1 + usize::from(pipelined)),
        )
        .unwrap()
    }

    fn prepare_headless(
        mut self,
        directory: &Path,
        backend: sashiko_renderer::core::runtime::RuntimeConfig,
        programs: sashiko_renderer::pipeline::GeometryPrograms,
    ) -> PipelineResult<(Self, sashiko_renderer::Renderer)> {
        let frames = self.frame_slots(false);
        let camera = self.camera;
        let fxaa = self.settings.fxaa;
        let (config, assets) = self.frame_assets(
            directory,
            backend,
            sashiko_renderer::passes::output::SdrOutput::capture(fxaa),
        )?;
        let mut renderer = sashiko_renderer::Renderer::headless_with_programs(
            backend,
            camera,
            config,
            programs,
            assets,
            frames,
            |_| Ok(()),
        )?;
        self.agx_lut = None;
        self.upload_materials(&mut renderer)?;
        if let Some((surfaces, reflections)) = self.bake.take() {
            self.lighting = Some(renderer.load_surface_lighting(&surfaces, reflections.as_ref())?);
        }
        renderer.prepare_scene(self.assets())?;
        Ok((self, renderer))
    }

    #[cfg(all(windows, feature = "vulkan-presentation"))]
    pub fn window(
        directory: &Path,
        view: &str,
        extent: [u32; 2],
        window: impl raw_window_handle::HasWindowHandle + 'static,
        backend: sashiko_renderer::core::runtime::RuntimeConfig,
    ) -> PipelineResult<(Self, sashiko_renderer::WindowRenderer)> {
        let mut scene = Self::open(directory, view, extent, None)?;
        scene.configure_display(directory, None)?;
        let frames = scene.frame_slots(scene.settings.virtual_shadows);
        let camera = scene.camera;
        let fxaa = scene.settings.fxaa;
        let (config, assets) = scene.frame_assets(
            directory,
            backend,
            sashiko_renderer::passes::output::SdrOutput::display(fxaa),
        )?;
        let mut renderer = sashiko_renderer::WindowRenderer::new_configured(
            window,
            backend,
            camera,
            config,
            assets,
            sashiko_renderer::WindowRendererConfig::new(frames),
            |_| Ok(()),
        )?;
        scene.agx_lut = None;
        scene.upload_materials(&mut renderer)?;
        if let Some((surfaces, reflections)) = scene.bake.take() {
            scene.lighting = Some(renderer.load_surface_lighting(&surfaces, reflections.as_ref())?);
        }
        renderer.prepare_scene(scene.assets())?;
        Ok((scene, renderer))
    }
    fn open(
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
        let all_bounds = if let Some(samples) = samples {
            Some(super::spatial::select(&mut scene, &store, samples)?)
        } else {
            None
        };
        let pose = *scene.view(view)?;
        let camera = pose.camera(extent, [0.02, 1500.])?;
        let physical_film = scene
            .physical
            .take()
            .and_then(|mut p| p.cameras.remove(view).zip(p.sky));
        let filter_backdrop = physical_film.is_none() && scene.backdrop.is_some();
        let film = physical_film
            .or_else(|| {
                scene.backdrop.take().map(|sky| {
                    (
                        super::FilmCamera {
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
        let sun = Sun::from_lux(settings.sun_direction, settings.sun_color, settings.sun_lux)?;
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
            .map(|config| streaming::Stream::new(config, &scene.primitives))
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
                    let mut data = blob.mesh_data()?;
                    if let Some(uv) = scene
                        .baked
                        .as_ref()
                        .and_then(|b| b.mesh_uvs.get(&reference.hash))
                    {
                        let bytes = store.load(uv)?;
                        let (pairs, remainder) = bytes.as_chunks::<8>();
                        if !remainder.is_empty() || pairs.len() != blob.vertices.len() {
                            return Err("invalid baked mesh UV stream length".into());
                        }
                        let uvs: Vec<_> = pairs
                            .iter()
                            .map(|p| {
                                [
                                    f32::from_le_bytes(p[..4].try_into().unwrap()),
                                    f32::from_le_bytes(p[4..].try_into().unwrap()),
                                ]
                            })
                            .collect();
                        data = data.with_lightmap_uvs(&uvs)?;
                    }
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
        for (primitive, part) in scene.primitives.into_iter().enumerate() {
            let mut mesh = load_mesh(part.mesh)?;
            if let Some(bounds) = stream.as_ref().and_then(|s| s.bounds(primitive)) {
                if (0..3).any(|axis| {
                    bounds[0][axis] > mesh.1.min()[axis] || bounds[1][axis] < mesh.1.max()[axis]
                }) {
                    return Err("fallback mesh exceeds streaming bounds".into());
                }
                mesh.1 = Bounds::new(bounds[0], bounds[1])?;
            }
            let material = match mat_handles.entry((part.material, part.images)) {
                std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let params = store.load(&part.material)?.material()?.parameters()?;
                    let id = materials.create_pbr(params.clone())?;
                    paints.push((id, params, part.images));
                    *e.insert(id)
                }
            };
            let coarse = coarse_meshes.get(&part.mesh).copied();
            if let Some((low, _)) = coarse {
                lod_pairs.push((mesh.0, material));
                lod_pairs.push((low, material));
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
            parts.push((mesh, material, coarse, shadows));
        }
        let mut objects = Vec::with_capacity(scene.placements.len());
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for placement in scene.placements {
            let ((mesh, local), material, coarse, ref shadows) = parts[placement.primitive];
            let t = Transform::new(std::array::from_fn(|r| {
                placement.transform.map(|col| col[r])
            }))?;
            if all_bounds.is_none() {
                let world = t
                    .bounds(local)
                    .ok_or("unrepresentable static placement bounds")?;
                min = min.min(world.min().into());
                max = max.max(world.max().into());
            }
            let lod_bounds = || -> PipelineResult<Bounds> {
                if let Some([lo, hi]) = placement.lod_world_bounds {
                    return Ok(Bounds::new(lo, hi)?);
                }
                t.bounds(local)
                    .ok_or_else(|| "unrepresentable LOD bounds".into())
            };
            if let Some((coarse, min_pixels)) = coarse {
                let world = lod_bounds()?;
                let lo = Vec3::from(world.min());
                let hi = Vec3::from(world.max());
                lods.push(PlacementLod {
                    object: objects.len(),
                    full: mesh,
                    coarse,
                    min_pixels,
                    center: (hi + lo) * 0.5,
                    diameter: (hi - lo).length(),
                });
            }
            if let Some(stream) = &mut stream {
                let world = lod_bounds()?;
                stream.placement(placement.primitive, objects.len(), world, mesh, material);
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
                    sashiko_renderer::pipeline::IndirectShadowSource::Disabled;
                objects.push(caster);
            }
        }
        let reflection_stream = match scene.baked.take().map(|b| b.reflections) {
            Some(super::SceneReflections::Catalog(c)) => {
                Some(reflections::ReflectionStream::new(c)?)
            }
            _ => None,
        };
        Ok(Self {
            reflection_stream,
            bake,
            lighting: None,
            display: None,
            agx_lut: None,
            store,
            stream,
            meshes,
            materials,
            objects,
            lods,
            lod_pairs,
            paints,
            images: HashMap::new(),
            environment: scene.environment,
            environment_maps: None,
            environment_images: Vec::new(),
            filter_backdrop,
            film,
            sky_image: None,
            settings,
            camera,
            sun,
            bounds: match all_bounds {
                Some(bounds) => bounds,
                None => Bounds::new(min.to_array(), max.to_array())?,
            },
        })
    }

    fn frame_assets(
        &mut self,
        directory: &Path,
        backend: sashiko_renderer::core::runtime::RuntimeConfig,
        output: sashiko_renderer::passes::output::SdrOutput,
    ) -> PipelineResult<(sashiko_renderer::pipeline::StandardConfig, SceneAssets<'_>)> {
        use sashiko_renderer::passes::output::{
            DisplayPrograms, FilmProgram, OutputFragment, OutputPrograms,
        };
        let format = backend.shader_format();
        let shaders = super::SceneShaders::open(&directory.join("shaders"), format)?;
        let programs = OutputPrograms::import(
            format,
            output,
            &shaders.read(OutputFragment::ToneNeutral.module())?,
            &shaders.read(OutputFragment::Sdr(output).module())?,
        )?;
        let mut config = self.config();
        if self.settings.virtual_shadows && config.shadows.is_some() {
            config.virtual_shadows = Some(
                sashiko_renderer::passes::virtual_shadow::VirtualShadowPrograms::import(
                    format,
                    false,
                    None,
                    |name| shaders.read(name),
                )?,
            );
        }
        let film = self.film.is_some();
        let display = self.display;
        let mut assets = self.assets().with_output_programs(programs);
        if film {
            assets = assets.with_film_program(FilmProgram::import(
                format,
                &shaders.read(FilmProgram::MODULE)?,
            )?);
        }
        if let Some(settings) = display {
            assets = assets.with_display_programs(DisplayPrograms::import(
                settings.curve,
                format,
                |name| shaders.read(name),
            )?);
        }
        config.shader_assets =
            sashiko_renderer::passes::pbr::PbrShaderAssets::new(format, move |name| {
                shaders.read(name).map_err(|e| e.to_string())
            });
        Ok((config, assets))
    }

    pub fn assets(&mut self) -> SceneAssets<'_> {
        let mut assets = SceneAssets::new(&mut self.meshes, &mut self.materials, &self.objects);
        assets.agx_lut = self.agx_lut.as_deref();
        if let Some(stream) = &self.stream {
            assets.reserve_streaming_slots(stream.slots());
            stream.preload_live(&mut assets);
        }
        for &(mesh, material) in &self.lod_pairs {
            assets.preload_pair(mesh, material);
        }
        assets
    }

    pub fn input(&self) -> SceneInput<'_> {
        let mut input = SceneInput::new(&self.meshes, &self.materials, &self.objects)
            .with_sun(self.sun)
            .with_bounds(self.bounds);
        input.environment = self.environment_maps.as_ref();
        if let Some(lighting) = &self.lighting {
            input = input.with_baked_lighting(lighting, 0.);
        }
        if let Some(stream) = &self.reflection_stream {
            input.reflection_probes = stream.input();
        }
        input
    }

    /// Initial preparation on a fresh renderer at a scene change boundary.
    fn upload_materials(&mut self, renderer: &mut impl AssetPreparation) -> PipelineResult<()> {
        let mut descriptors = HashMap::new();
        for (_, _, references) in &self.paints {
            for slot in MaterialSlot::ALL {
                if let Some(reference) = references[slot.index()] {
                    let object = self.store.load(&reference)?;
                    let desc = object.image()?.texture_desc(slot)?;
                    descriptors.insert(reference, (desc, object));
                }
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
            .flat_map(|(_, p, _)| MaterialSlot::ALL.map(|s| *s.texture(&p.samplers)))
            .collect();
        if let Some(stream) = &self.reflection_stream {
            descs.extend(std::iter::repeat_n(stream.desc(), stream.image_versions()));
        }
        let (buffers, initial_images) = if let Some(stream) = &mut self.stream {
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
        if let Some(stream) = &mut self.reflection_stream {
            stream.initialize(self.camera.camera, &self.store, renderer)?;
        }
        for (reference, (desc, object)) in descriptors {
            let image = object.image()?;
            let owner = upload(renderer, desc, &image.pixels)?;
            self.images.insert(reference, owner);
        }
        if let Some(env) = &self.environment {
            for map in &env.maps {
                let bytes = self.store.load(&map.data)?;
                self.environment_images
                    .push(upload(renderer, env_desc(map), &bytes)?);
            }
            let images = &self.environment_images;
            self.environment_maps = Some(EnvironmentMaps {
                irradiance: images[0].snapshot().clone(),
                reflection: images[1].snapshot().clone(),
                brdf_lut: images[2].snapshot().clone(),
                nits_per_unit: env.nits_per_unit,
                yaw_radians: env.yaw_radians,
                max_prefilter_lod: env.maps[1].mip_levels - 1,
            });
        }
        for (handle, params, refs) in &mut self.paints {
            let [color, normal, orm, emissive] =
                refs.map(|r| r.map(|r| self.images[&r].snapshot().clone().into()));
            params.textures = sashiko_renderer::material::MaterialTextures {
                base_color: color,
                normal,
                orm,
                emissive,
            };
            self.materials.update_pbr(*handle, params.clone())?;
        }
        if let Some((_, sky, _)) = &self.film {
            let map = &sky.equal_area_radiance;
            self.sky_image = Some(upload(
                renderer,
                env_desc(map),
                &self.store.load(&map.data)?[..],
            )?);
        }
        Ok(())
    }

    /// Draw at the frame's actual scene resolution, including after window or
    /// dynamic-resolution changes. The selected film follows the moving view.
    pub fn draw(&self, frame: &mut sashiko_renderer::Frame<'_>) -> PipelineResult<()> {
        if let (Some((projection, sky, matrix)), Some(image)) = (&self.film, &self.sky_image) {
            frame.draw_film(
                self.input(),
                projection.output(
                    image.snapshot(),
                    *matrix,
                    sky.scale,
                    self.filter_backdrop,
                    frame.scene_view(),
                ),
            )?;
        } else {
            frame.draw_scene(self.input(), 1.)?;
        }
        Ok(())
    }

    pub fn release(mut self, runtime: &mut Runtime) -> PipelineResult<()> {
        if let Some(stream) = &mut self.reflection_stream {
            stream.finish(runtime)?;
        }
        if let Some(stream) = &mut self.stream {
            stream.finish(runtime)?;
        }
        self.meshes.release_gpu(runtime)?;
        self.materials.clear(runtime)?;
        Ok(())
    }
}

impl super::SceneBake {
    fn lighting(
        &self,
        store: &ObjectStore,
    ) -> PipelineResult<(
        sashiko_renderer::pbr::SurfaceLightmaps,
        Option<sashiko_renderer::pbr::ReflectionProbes>,
    )> {
        use sashiko_renderer::pbr::{ReflectionProbes, SurfaceLightmapIndex};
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
                super::SceneReflections::Atlas(blob) => {
                    Some(ReflectionProbes::from_bytes(&store.load(blob)?)?)
                }
                super::SceneReflections::Catalog(_) => None,
            },
        ))
    }
}

fn upload(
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

#[cfg(all(test, feature = "vulkan-presentation"))]
mod visibility_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perspective_projects_to_pixel_centres_with_optional_horizontal_mirror() -> PipelineResult<()>
    {
        for (mirror_x, expected_x) in [(false, 4.5), (true, 3.5)] {
            let view = PerspectiveView {
                position: [1., 2., 3.],
                forward: [0., 0., -1.],
                up: [0., 1., 0.],
                vertical_fov_degrees: 90.,
                mirror_x,
            };
            let camera = view.camera([8, 4], [0.1, 100.])?;
            let matrix = Mat4::from_cols_array_2d(&camera.camera.clip_from_world());
            // Half a unit right and up, two units in front of the eye.
            let ndc = matrix.project_point3(Vec3::new(1.5, 2.5, 1.));
            assert!((4. * (1. + ndc.x) - expected_x).abs() < 0.001);
            assert!((2. * (1. + ndc.y) - 1.5).abs() < 0.001);
        }
        Ok(())
    }
}
