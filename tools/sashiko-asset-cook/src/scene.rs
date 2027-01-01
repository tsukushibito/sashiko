mod conversion;
mod ddgi;
use crate::{Error, gltf::Source, store};
use conversion::{Destination, Timings};
use sashiko_asset::{
    BlobRef, Primitive,
    scene::{Environment, EnvironmentImage, Placement, ScenePackage, SceneSettings},
};
use sashiko_asset_renderer::scene::RenderCamera;
use std::{collections::HashMap, fs, path::Path};
use std::{ffi::OsString, time::Instant};

pub(crate) fn object(directory: &Path, bytes: &[u8]) -> Result<BlobRef, Error> {
    let reference = BlobRef::of(bytes);
    let path = directory.join("objects").join(reference.hash.to_string());
    if store::read_if_present(&path)?.as_deref() != Some(bytes) {
        store::publish(&path, bytes)?;
    }
    Ok(reference)
}

#[derive(serde::Deserialize)]
struct RawSky {
    #[serde(flatten)]
    image: EnvironmentImage<std::path::PathBuf>,
    scale: Option<f32>,
}

impl RawSky {
    fn load(
        self,
        directory: &Path,
        recipe: &Path,
    ) -> Result<sashiko_asset::scene::InfiniteSky, Error> {
        let map = self.image;
        let scale = self.scale.unwrap_or(1.);
        if map.width != map.height || map.mip_levels != 1 || !scale.is_finite() || scale <= 0. {
            return Err("expected square equal-area sky with positive radiance scale".into());
        }
        let data = fs::read(
            recipe
                .parent()
                .ok_or("missing recipe directory")?
                .join(map.data),
        )?;
        let image = EnvironmentImage {
            width: map.width,
            height: map.height,
            mip_levels: map.mip_levels,
            data: object(directory, &data)?,
        };
        image.validate()?;
        Ok(sashiko_asset::scene::InfiniteSky {
            equal_area_radiance: image,
            world_from_light: glam::Mat4::IDENTITY.to_cols_array_2d(),
            scale,
        })
    }
}

#[derive(serde::Deserialize)]
struct SkyInputs {
    backdrop: Option<RawSky>,
    lighting_sky: Option<RawSky>,
}

impl SkyInputs {
    fn apply(self, directory: &Path, recipe: &Path, scene: &mut ScenePackage) -> Result<(), Error> {
        if let Some(map) = self.lighting_sky {
            scene.environment = Some(crate::pbrt::lighting::cook(
                directory,
                &map.load(directory, recipe)?,
            )?);
        }
        if let Some(map) = self.backdrop {
            let sky = map.load(directory, recipe)?;
            if scene.environment.is_none() {
                scene.environment = Some(crate::pbrt::lighting::cook(directory, &sky)?);
            }
            scene.backdrop = Some(sky);
        }
        Ok(())
    }
}

#[derive(serde::Deserialize)]
struct ReducedGltf {
    path: std::path::PathBuf,
    min_pixels: f32,
    #[serde(default)]
    material_min_pixels: HashMap<usize, f32>,
}

pub(super) fn run(
    source: &Path,
    settings: &Path,
    directory: &Path,
    args: &[OsString],
) -> Result<(), Error> {
    let mut workers = std::thread::available_parallelism().map_or(1, usize::from);
    let mut batch = crate::texture::BatchLimits::default();
    let mut cache = None;
    let mut report = None;
    let mut policy = None;
    let mut seen = std::collections::HashSet::new();
    for pair in args.chunks(2) {
        let [flag, value] = pair else {
            return Err("expected a value for scene option".into());
        };
        if !seen.insert(flag) {
            return Err(format!("duplicate scene option {flag:?}").into());
        }
        match flag.to_str() {
            Some("--texture-policy") => policy = Some(serde_json::from_slice(&fs::read(value)?)?),
            Some("--cache") => cache = Some(Path::new(value)),
            Some("--timings") => report = Some(Path::new(value)),
            Some("--gpu-batch-mib") => {
                let mib = value
                    .to_str()
                    .ok_or("invalid GPU batch budget")?
                    .parse::<std::num::NonZeroU64>()?;
                batch.working_bytes = mib
                    .get()
                    .checked_mul(1024 * 1024)
                    .ok_or("GPU batch budget too large")?;
            }
            Some("--gpu-batch-images") => {
                batch.max_images = value
                    .to_str()
                    .ok_or("invalid GPU batch size")?
                    .parse::<std::num::NonZeroUsize>()?
                    .get();
            }
            Some("--image-workers") => {
                workers = value
                    .to_str()
                    .ok_or("invalid image worker count")?
                    .parse()?;
                if workers == 0 {
                    return Err("expected positive --image-workers".into());
                }
            }
            _ => return Err(format!("unknown scene option {flag:?}").into()),
        }
    }
    let mut timings = Timings {
        serial_cache_s: report
            .filter(|_| cache.is_some())
            .map(|_| Default::default()),
        ..Default::default()
    };
    let mut gltf_start = None;
    let start = Instant::now();
    let _lock = store::lock(&directory.join("scene-cook.lock"))?;
    #[derive(serde::Deserialize)]
    struct Recipe {
        #[serde(flatten)]
        settings: SceneSettings,
        environment: Option<Environment<std::path::PathBuf>>,
        attribution: Option<sashiko_asset::scene::Attribution>,
        #[serde(flatten)]
        skies: SkyInputs,
        reduced_gltf: Option<ReducedGltf>,
        #[serde(default)]
        material_overrides: std::collections::BTreeMap<usize, std::path::PathBuf>,
        #[serde(default)]
        texture_policy: crate::texture::TexturePolicy,
        #[serde(default)]
        diffuse_policy: crate::diffuse::Policy,
        lighting_bake: Option<crate::lighting::SurfaceRecipe>,
        ddgi_sdf: Option<ddgi::Settings>,
        #[serde(default)]
        pbrt: crate::pbrt::Options,
    }
    let recipe: Recipe = serde_json::from_slice(&fs::read(settings)?)?;
    if recipe.environment.is_some() && recipe.skies.lighting_sky.is_some() {
        return Err("choose either a prefiltered environment or a lighting sky".into());
    }
    for (name, view) in &recipe.settings.views {
        if name.trim().is_empty() {
            return Err("empty scene view name".into());
        }
        view.camera([1, 1], [0.02, 1500.])?;
    }
    let light = &recipe.settings;
    sashiko_renderer_pbr::pbr::Sun::from_lux(light.sun_direction, light.sun_color, light.sun_lux)?;
    if light.shadow_resolution < 8
        || light.shadow_distance <= 0.
        || light.sky_color.iter().any(|v| *v < 0.)
    {
        return Err("invalid scene lighting settings".into());
    }
    let environment = recipe
        .environment
        .map(|env| -> Result<_, Error> {
            let load = |image: EnvironmentImage<std::path::PathBuf>| -> Result<_, Error> {
                let data = fs::read(
                    settings
                        .parent()
                        .ok_or("missing recipe directory")?
                        .join(image.data),
                )?;
                let image = EnvironmentImage {
                    width: image.width,
                    height: image.height,
                    mip_levels: image.mip_levels,
                    data: object(directory, &data)?,
                };
                image.validate()?;
                Ok(image)
            };
            let [a, b, c] = env.maps;
            Ok(Environment {
                maps: [load(a)?, load(b)?, load(c)?],
                nits_per_unit: env.nits_per_unit,
                yaw_radians: env.yaw_radians,
            })
        })
        .transpose()?;
    let source = source.canonicalize()?;
    let mut scene = ScenePackage {
        version: 2,
        profile: sashiko_asset::scene::SceneProfile::PbrRgba8Rgba16f,
        settings: recipe.settings,
        environment,
        primitives: Vec::new(),
        placements: Vec::new(),
        baked: None,
        ddgi: None,
        physical: None,
        backdrop: None,
        mesh_lods: Vec::new(),
        streaming: None,
        virtual_shadow_meshes: Default::default(),
        attribution: recipe.attribution,
    };
    if source
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pbrt"))
    {
        if !recipe.material_overrides.is_empty() {
            return Err("material overrides require a glTF scene".into());
        }
        crate::pbrt::cook(&source, directory, recipe.pbrt, &mut scene)?;
    } else {
        let mut texture_policy = policy.unwrap_or(recipe.texture_policy);
        texture_policy.diffuse = recipe.diffuse_policy;
        let load_start = Instant::now();
        gltf_start = Some(load_start);
        let root = settings.parent().ok_or("missing recipe directory")?;
        let overrides = recipe
            .material_overrides
            .into_iter()
            .map(|(index, file)| (index, root.join(file)))
            .collect();
        let src = Source::with_materials(
            &source,
            source.parent().ok_or("missing source directory")?,
            &texture_policy,
            &overrides,
        )?;
        let alternate = recipe
            .reduced_gltf
            .map(|lod| -> Result<_, Error> {
                let path = settings
                    .parent()
                    .ok_or("missing recipe directory")?
                    .join(&lod.path)
                    .canonicalize()?;
                if std::iter::once(&lod.min_pixels)
                    .chain(lod.material_min_pixels.values())
                    .any(|size| !size.is_finite() || *size <= 0.)
                {
                    return Err("invalid LOD size".into());
                }
                Ok((
                    Source::with_materials(
                        &path,
                        path.parent().ok_or("missing reduced source directory")?,
                        &texture_policy,
                        &overrides,
                    )?,
                    lod,
                ))
            })
            .transpose()?;
        timings.add("gltf_load", load_start.elapsed().as_secs_f64());
        cook_gltf(
            src,
            alternate,
            Destination::new(directory, cache)?,
            workers,
            batch,
            &mut timings,
            &mut scene,
        )?;
    }
    let env_start = Instant::now();
    recipe.skies.apply(directory, settings, &mut scene)?;
    timings.add("skies", env_start.elapsed().as_secs_f64());
    if let Some(settings) = recipe.ddgi_sdf {
        let start = Instant::now();
        scene.ddgi = Some(ddgi::cook(directory, &scene, settings)?);
        timings.add("ddgi_sdf", start.elapsed().as_secs_f64());
    }
    let bake_input = if let Some(policy) = recipe.lighting_bake {
        let bake_start = Instant::now();
        let original = serde_json::to_vec(&scene)?;
        scene = crate::lighting::bake(directory, &original, policy)?;
        timings.add("lighting_bake", bake_start.elapsed().as_secs_f64());
        Some(original)
    } else {
        None
    };
    let publish_start = Instant::now();
    if let Some(original) = bake_input {
        crate::lighting::publish(directory, &scene, &original)?;
    } else {
        scene.validate()?;
        store::publish(&directory.join("scene.json"), &serde_json::to_vec(&scene)?)?;
    }
    timings.add("publish", publish_start.elapsed().as_secs_f64());
    timings.gltf_to_publish_s = gltf_start.map(|start| start.elapsed().as_secs_f64());
    timings.elapsed_s = start.elapsed().as_secs_f64();
    if let Some(path) = report {
        store::publish(path, &serde_json::to_vec_pretty(&timings)?)?;
    }
    Ok(())
}

fn cook_gltf(
    src: Source,
    alternate: Option<(Source, ReducedGltf)>,
    dest: Destination,
    workers: usize,
    batch: crate::texture::BatchLimits,
    timings: &mut Timings,
    scene: &mut ScenePackage,
) -> Result<(), Error> {
    if alternate
        .as_ref()
        .is_some_and(|(s, _)| s.len() != src.len())
    {
        return Err("LOD source placements differ".into());
    }
    let mut alternates = HashMap::new();
    scene.placements.reserve(src.len());
    let mut primitive_ids = HashMap::new();
    let start = Instant::now();
    let textures = conversion::textures(&src, dest, workers, batch, timings)?;
    timings.image_wall_s = start.elapsed().as_secs_f64();
    if textures
        .keys()
        .any(|(_, recipe)| recipe.codec != crate::texture::Codec::Rgba8)
    {
        scene.profile = sashiko_asset::scene::SceneProfile::PbrBcRgba16f;
    }
    let serial_start = Instant::now();
    let mut worker = dest.worker();
    worker.serial_cache_s = timings.serial_cache_s.take();
    for i in 0..src.len() {
        let key = src.local_primitive(i);
        if alternate
            .as_ref()
            .is_some_and(|(s, _)| s.local_primitive(i) != key || s.placement(i) != src.placement(i))
        {
            return Err("LOD source placement identity differs".into());
        }
        let index = match primitive_ids.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let images: Vec<_> = src.images(i).iter().map(|key| textures[key]).collect();
                let index = scene.primitives.len();
                let mesh = worker.mesh(&src, i)?;
                if let Some((reduced, recipe)) = &alternate {
                    let low = worker.mesh(reduced, i)?;
                    let size = src
                        .material_index(i)
                        .and_then(|id| recipe.material_min_pixels.get(&id))
                        .copied()
                        .unwrap_or(recipe.min_pixels);
                    let (previous, min_pixels) = alternates.entry(mesh).or_insert((low, size));
                    if *previous != low {
                        return Err("conflicting reduced geometry for shared mesh".into());
                    }
                    *min_pixels = min_pixels.min(size);
                }
                scene.primitives.push(Primitive {
                    mesh,
                    material: worker.material(&src, i, &images)?,
                    images,
                    skin: None,
                });
                *entry.insert(index)
            }
        };
        scene.placements.push(Placement {
            lightmap: None,
            lod_world_bounds: None,
            primitive: index,
            transform: src.placement(i),
        });
    }
    if alternate.is_some() {
        // The runtime imports one mesh per adjacent run. Preserve placement order
        // inside each primitive group so repeats share the same graph import.
        scene
            .placements
            .sort_by_key(|placement| placement.primitive);
        scene.mesh_lods = alternates
            .into_iter()
            .filter(|(source, (reduced, _))| source != reduced)
            .map(
                |(source, (reduced, min_pixels))| sashiko_asset::scene::MeshLod {
                    source,
                    reduced,
                    min_pixels,
                },
            )
            .collect();
        scene
            .mesh_lods
            .sort_by_key(|lod| lod.source.hash.to_string());
    }
    worker.finish(timings);
    timings.add(
        "mesh_material_placements_wall",
        serial_start.elapsed().as_secs_f64(),
    );
    Ok(())
}
