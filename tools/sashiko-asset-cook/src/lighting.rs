mod adaptive;
mod audit;
#[cfg(feature = "bake-vulkan")]
pub(crate) mod budget;
#[cfg(feature = "bake-vulkan")]
pub(crate) mod budget_attach;
mod charts;
mod gutters;
mod materials;
mod page_storage;
mod placement_metrics;
mod probe_cache;
mod reflections;
mod seams;
mod sides;
mod tiles;
mod topology;
use crate::{Error, scene::object};
use glam::{Vec2, Vec3};
use sashiko_asset::{
    BlobRef, Digest, MeshBlob, ObjectStore,
    scene::{SceneBake, ScenePackage},
};
use sashiko_lighting_bake::{
    BakeBackend, BakeScene, LightmapVertex, ProbeSettings, ProbeShOrder, ReflectionPlacementMethod,
    ReflectionPlacementSettings, StaticReceiver, SurfaceLayout, Triangle,
};
use sashiko_renderer::{
    material::AlphaMode,
    pbr::{BakedLighting, ReflectionProbeDesc, ReflectionProbes, SurfaceLightmapIndex, Transform},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::time::Instant;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::Path,
    sync::Arc,
};

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    irradiance_probes: IrradianceProbes,
    reflection_probes: Option<ReflectionPlacement>,
    rough_reflection_lightmaps: bool,
    adaptive_surface_density: bool,
    metric_charts: bool,
    volumes: Vec<Volume>,
    texels_per_metre: Option<f32>,
    rays_per_texel: Option<std::num::NonZeroU32>,
    tile_metres: Option<f32>,
    surface_budget_bytes: Option<u64>,
    terrain_primitives: Vec<usize>,
    probe_primitives: Vec<usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            irradiance_probes: IrradianceProbes::default(),
            reflection_probes: None,
            rough_reflection_lightmaps: false,
            adaptive_surface_density: true,
            metric_charts: false,
            volumes: Vec::new(),
            texels_per_metre: None,
            rays_per_texel: None,
            tile_metres: None,
            surface_budget_bytes: None,
            terrain_primitives: Vec::new(),
            probe_primitives: Vec::new(),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct ReflectionPlacement {
    #[serde(with = "RecipePlacementMethod")]
    method: ReflectionPlacementMethod,
    spacing_metres: f32,
    max_probes: usize,
    resident_probes: usize,
    blended_probes: usize,
    capture_height_metres: f32,
    blend_distance_metres: f32,
    repair: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(remote = "ReflectionPlacementMethod", rename_all = "lowercase")]
enum RecipePlacementMethod {
    Floor,
    Remedy,
    Supported,
}

impl Default for ReflectionPlacement {
    fn default() -> Self {
        let defaults = ReflectionPlacementSettings::default();
        Self {
            method: ReflectionPlacementMethod::Remedy,
            spacing_metres: defaults.spacing,
            max_probes: defaults.max_probes,
            resident_probes: ReflectionProbes::MAX_COUNT,
            blended_probes: 4,
            capture_height_metres: defaults.capture_height,
            blend_distance_metres: defaults.blend_distance,
            repair: false,
        }
    }
}

impl ReflectionPlacement {
    fn settings<'a>(&self, observers: &'a [[f32; 3]]) -> ReflectionPlacementSettings<'a> {
        ReflectionPlacementSettings {
            observers,
            method: self.method,
            spacing: self.spacing_metres,
            max_probes: self.max_probes,
            capture_height: self.capture_height_metres,
            blend_distance: self.blend_distance_metres,
            bounds: None,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct IrradianceProbes {
    spacing_metres: f32,
    max_depth: u8,
    #[serde(with = "RecipeShOrder")]
    sh_order: ProbeShOrder,
}

#[derive(Deserialize, Serialize)]
#[serde(remote = "ProbeShOrder", rename_all = "lowercase")]
enum RecipeShOrder {
    L1,
    L2,
}

impl Default for IrradianceProbes {
    fn default() -> Self {
        Self {
            spacing_metres: 0.75,
            max_depth: 5,
            sh_order: ProbeShOrder::L2,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Volume {
    name: String,
    min: [f32; 3],
    max: [f32; 3],
    multiplier: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    metric_charts: bool,
}
impl Volume {
    fn touches(&self, min: Vec3, max: Vec3) -> bool {
        (0..3).all(|i| {
            if min[i] == max[i] {
                self.min[i] <= min[i] && min[i] <= self.max[i]
            } else {
                self.min[i] < max[i] && min[i] < self.max[i]
            }
        })
    }
}
#[derive(Serialize)]
struct Entry {
    placement: usize,
    source_placement: usize,
    back_lightmap: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    terrain_tile: Option<[i32; 2]>,
    min: [f32; 3],
    max: [f32; 3],
    method: &'static str,
    multiplier: f32,
    extent: [u32; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    issue: Option<String>,
}
impl Settings {
    fn surface_density(&self) -> f32 {
        let default = if self.adaptive_surface_density {
            32.
        } else {
            16.
        };
        self.texels_per_metre.unwrap_or(default)
    }

    fn surface_rays(&self) -> u32 {
        self.rays_per_texel.map_or(1024, |rays| rays.get())
    }

    fn validate(&self, primitives: usize) -> Result<(), Error> {
        if let Some(placement) = &self.reflection_probes {
            placement.settings(&[]).validate()?;
            if !(1..=ReflectionProbes::MAX_COUNT).contains(&placement.resident_probes)
                || !(1..=4).contains(&placement.blended_probes)
            {
                return Err("resident_probes must be 1..32 and blended_probes must be 1..4".into());
            }
        }
        let probes = &self.irradiance_probes;
        if !probes.spacing_metres.is_normal() || probes.spacing_metres <= 0. {
            return Err("irradiance_probes.spacing_metres must be a positive normal number".into());
        }
        if usize::from(probes.max_depth) > BakedLighting::MAX_DEPTH {
            return Err(format!(
                "irradiance_probes.max_depth exceeds {}",
                BakedLighting::MAX_DEPTH
            )
            .into());
        }
        let mut names = HashSet::new();
        if !self.surface_density().is_finite()
            || self.surface_density() <= 0.
            || !self.tile_metres.unwrap_or(16.).is_finite()
            || self.tile_metres.unwrap_or(16.) <= 0.
        {
            return Err("lightmap density and tile size must be finite and positive".into());
        }
        for v in &self.volumes {
            if v.name.trim().is_empty()
                || !names.insert(&v.name)
                || !(v.multiplier.is_finite() && v.multiplier >= 1.)
                || !(0..3)
                    .all(|i| v.min[i].is_finite() && v.max[i].is_finite() && v.min[i] < v.max[i])
            {
                return Err(format!("invalid quality volume {:?}", v.name).into());
            }
        }
        if self
            .terrain_primitives
            .iter()
            .chain(&self.probe_primitives)
            .any(|&i| i >= primitives)
        {
            return Err("lighting policy references unknown primitive".into());
        }
        Ok(())
    }
}
pub(crate) fn package(dir: &Path, recipe: &Path, preview: bool) -> Result<(), Error> {
    #[derive(Deserialize)]
    struct Recipe {
        #[serde(flatten)]
        skies: crate::scene::SkyInputs,
        sun_direction: Option<[f32; 3]>,
        sun_color: Option<[f32; 3]>,
        sun_lux: Option<f32>,
        #[serde(default)]
        lighting_bake: Settings,
    }
    let settings: Recipe = serde_json::from_slice(&fs::read(recipe)?)?;
    let manifest = dir.join("scene.json");
    let _lock = (!preview)
        .then(|| crate::store::lock(&dir.join("scene-cook.lock")))
        .transpose()?;
    let published = fs::read(&manifest)?;
    let mut original =
        crate::store::read_if_present(&source_record(dir, &published))?.unwrap_or(published);
    let mut scene: ScenePackage = serde_json::from_slice(&original)?;
    scene.validate()?;
    let scratch;
    let mut preview_sky = None;
    if !preview || settings.lighting_bake.adaptive_surface_density {
        match (settings.sun_direction, settings.sun_color, settings.sun_lux) {
            (Some(direction), Some(color), Some(lux)) => {
                sashiko_renderer::pbr::Sun::from_lux(direction, color, lux)?;
                scene.settings.sun_direction = direction;
                scene.settings.sun_color = color;
                scene.settings.sun_lux = lux;
            }
            (None, None, None) => (),
            _ => return Err("supply sun_direction, sun_color and sun_lux together".into()),
        }
        if preview {
            if let Some(sky) = settings.skies.for_lighting_preview(&scene) {
                scratch = crate::store::Scratch::new(&std::env::temp_dir())?;
                sky.apply(&scratch.0, recipe, &mut scene)?;
                preview_sky = Some(ObjectStore::new(&scratch.0));
            }
        } else {
            settings.skies.apply(dir, recipe, &mut scene)?;
            original = serde_json::to_vec(&scene)?;
        }
    }
    run_with_sky(
        dir,
        &mut scene,
        &settings.lighting_bake,
        preview,
        preview_sky.as_ref(),
    )?;
    if !preview {
        scene.validate()?;
        publish(dir, &scene, &original)?;
    }
    Ok(())
}

fn source_record(dir: &Path, output: &[u8]) -> std::path::PathBuf {
    dir.join("lighting-inputs")
        .join(format!("{}.json", Digest::of(output)))
}
pub(crate) fn publish(dir: &Path, scene: &ScenePackage, original: &[u8]) -> Result<(), Error> {
    scene.validate()?;
    let output = serde_json::to_vec(scene)?;
    crate::store::publish(&source_record(dir, &output), original)?;
    crate::store::publish(&dir.join("scene.json"), &output)?;
    Ok(())
}

type MeshCache = HashMap<Digest, Arc<MeshBlob>>;
fn mesh(
    store: &ObjectStore,
    cache: &mut MeshCache,
    reference: BlobRef,
) -> Result<Arc<MeshBlob>, Error> {
    if let Some(blob) = cache.get(&reference.hash) {
        return Ok(Arc::clone(blob));
    }
    let blob = Arc::new(MeshBlob::decode(&store.load(&reference)?)?);
    cache.insert(reference.hash, Arc::clone(&blob));
    Ok(blob)
}
fn transform(columns: [[f32; 4]; 4]) -> Result<Transform, Error> {
    Ok(Transform::new(std::array::from_fn(|i| {
        columns.map(|c| c[i])
    }))?)
}
fn bounds(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    points.fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(p), hi.max(p)),
    )
}

fn lod_bounds(
    placement: &sashiko_asset::scene::Placement,
    source: &MeshBlob,
) -> Result<[[f32; 3]; 2], Error> {
    if let Some(saved) = placement.lod_world_bounds {
        return Ok(saved);
    }
    let (lo, hi) = bounds(source.vertices.iter().map(|v| v.position.into()));
    let local = sashiko_renderer::pbr::Bounds::new(lo.into(), hi.into())?;
    let world = transform(placement.transform)?
        .bounds(local)
        .ok_or("unrepresentable source LOD bounds")?;
    Ok([world.min(), world.max()])
}

struct TransportGeometry {
    triangles: Vec<Triangle>,
    bounds: (Vec3, Vec3),
    primitive_count: usize,
}

// Changing the receiver atlas may insert new cuts and render vertices. Trace
// the original LODs so those cuts cannot change shadows, probes or the noise
// sequence for an otherwise identical transport scene.
fn transport_geometry(
    scene: &ScenePackage,
    store: &ObjectStore,
    cache: &mut MeshCache,
    probe_only: Option<&[usize]>,
) -> Result<TransportGeometry, Error> {
    let lods: HashMap<_, _> = scene
        .mesh_lods
        .iter()
        .map(|l| (l.source, l.reduced))
        .collect();
    let mut triangles = Vec::new();
    let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    let mut alpha = HashMap::new();
    for p in &scene.placements {
        let primitive = &scene.primitives[p.primitive];
        let t = transform(p.transform)?;
        let source = mesh(store, cache, primitive.mesh)?;
        let (lo, hi) = bounds(
            source
                .vertices
                .iter()
                .map(|v| t.transform_point(v.position).into()),
        );
        min = min.min(lo);
        max = max.max(hi);
        let mode = match alpha.entry(primitive.material) {
            std::collections::hash_map::Entry::Occupied(e) => *e.get(),
            std::collections::hash_map::Entry::Vacant(e) => *e.insert(
                store
                    .load(&primitive.material)?
                    .material()?
                    .factors
                    .alpha_mode,
            ),
        };
        if mode == AlphaMode::Blend {
            continue;
        }
        // A reduced caster can sit outside a detailed receiver, trapping its
        // outgoing rays. Match the actual receiving surface in a budget bake.
        let detail =
            mode == AlphaMode::Opaque && probe_only.is_some_and(|ids| !ids.contains(&p.primitive));
        let low = match lods.get(&primitive.mesh).filter(|_| !detail) {
            Some(&r) => mesh(store, cache, r)?,
            None => source,
        };
        let winding = if t.mirrored() { [0, 2, 1] } else { [0, 1, 2] };
        triangles.extend(low.indices.as_chunks::<3>().0.iter().map(|i| {
            let v = winding.map(|j| low.vertices[i[j] as usize]);
            Triangle {
                positions: v.map(|v| t.transform_point(v.position)),
                uv: v.map(|v| v.uv),
                material: p.primitive,
            }
        }));
    }
    Ok(TransportGeometry {
        triangles,
        bounds: (min, max),
        primitive_count: scene.primitives.len(),
    })
}

fn bake_backend() -> Result<BakeBackend, Error> {
    Ok(match std::env::var("SASHIKO_BAKE_BACKEND").as_deref() {
        Ok("cpu") => BakeBackend::Cpu,
        Ok("auto") => BakeBackend::Auto,
        Ok("vulkan-rt") => BakeBackend::VulkanRayQuery,
        Err(std::env::VarError::NotPresent) if cfg!(feature = "bake-vulkan") => BakeBackend::Auto,
        Err(std::env::VarError::NotPresent) => BakeBackend::Cpu,
        _ => return Err("SASHIKO_BAKE_BACKEND must be cpu, auto, or vulkan-rt".into()),
    })
}

struct BakeInputs {
    world: BakeScene,
    light: sashiko_lighting_bake::Lighting,
    backend: BakeBackend,
    geometry: Digest,
    fallback: (Vec3, Vec3),
    primitive_count: usize,
    triangle_count: usize,
    probe_receivers: Vec<bool>,
}

impl BakeInputs {
    fn new(
        scene: &ScenePackage,
        settings: &Settings,
        store: &ObjectStore,
        sky_store: Option<&ObjectStore>,
        transport: TransportGeometry,
    ) -> Result<Self, Error> {
        let TransportGeometry {
            triangles,
            bounds: fallback,
            primitive_count,
        } = transport;
        let triangle_count = triangles.len();
        let geometry = probe_cache::transport_digest(&triangles);
        let (materials, textures) = materials::materials(scene, store)?;
        let probe_receivers = materials
            .iter()
            .enumerate()
            .map(|(i, m)| m.alpha_cutoff.is_some() || settings.probe_primitives.contains(&i))
            .collect();
        let mut world = BakeScene::new(triangles, materials, textures)?;
        let light = materials::sky(scene, sky_store.unwrap_or(store), &mut world)?;
        Ok(Self {
            world,
            light,
            backend: bake_backend()?,
            geometry,
            fallback,
            primitive_count,
            triangle_count,
            probe_receivers,
        })
    }
}

pub(crate) fn run(
    dir: &Path,
    scene: &mut ScenePackage,
    settings: &Settings,
    preview: bool,
) -> Result<(), Error> {
    run_with_sky(dir, scene, settings, preview, None)
}

fn run_with_sky(
    dir: &Path,
    scene: &mut ScenePackage,
    settings: &Settings,
    preview: bool,
    sky_store: Option<&ObjectStore>,
) -> Result<(), Error> {
    settings.validate(scene.primitives.len())?;
    if scene.streaming.is_some() {
        return Err("bake the source package before generating streaming LODs".into());
    }
    let store = ObjectStore::new(dir);
    let mut meshes = MeshCache::new();
    let original_primitives: Vec<_> = scene.placements.iter().map(|p| p.primitive).collect();
    let mut transport = (!preview || settings.adaptive_surface_density)
        .then(|| transport_geometry(scene, &store, &mut meshes, None))
        .transpose()?;
    // Fixed-density previews only need geometry. For a fixed bake retain the
    // existing primitive IDs used for page batching and raster materials.
    let pilot = if settings.adaptive_surface_density {
        Some(BakeInputs::new(
            scene,
            settings,
            &store,
            sky_store,
            transport.take().unwrap(),
        )?)
    } else {
        None
    };
    let mut surface_sources = sides::prepare(scene, settings, dir, &store, &mut meshes, preview)?;
    let (mut terrain, mut tile_groups) =
        tiles::prepare(scene, settings, dir, &store, &mut meshes, preview)?;
    surface_sources.resize(
        scene.placements.len(),
        sides::Source {
            placement: 0,
            back: false,
        },
    );
    for (&(parent, _, _), &tile) in &tile_groups {
        surface_sources[tile] = surface_sources[parent];
    }
    let mut metrics = placement_metrics::prepare(
        scene,
        &mut terrain,
        settings,
        dir,
        &store,
        &mut meshes,
        preview,
    )?;
    let mut roots: Vec<_> = (0..scene.placements.len()).collect();
    let adaptive = if settings.adaptive_surface_density {
        Some(adaptive::prepare(
            scene,
            pilot.as_ref().unwrap(),
            &mut metrics,
            &mut roots,
            &surface_sources,
            dir,
            &mut meshes,
            preview,
        )?)
    } else {
        None
    };
    let uv_start = Instant::now();
    let (generated, chart_sources) = charts::prepare(
        scene,
        &terrain,
        &settings.probe_primitives,
        &metrics,
        dir,
        &mut meshes,
        preview,
    )?;
    // Cross-tile gutter lookup requires one continuous XZ projection. Folded
    // tiles use the ordinary padded lightmap charts on both sides of that seam.
    tile_groups.retain(|_, placement| {
        let primitive = &scene.primitives[scene.placements[*placement].primitive];
        !generated.contains_key(&primitive.mesh.hash)
            && terrain.contains(&scene.placements[*placement].primitive)
    });
    let tile_cells: HashMap<_, _> = tile_groups
        .iter()
        .map(|(&(_, x, z), &id)| (id, [x, z]))
        .collect();
    let lods: HashMap<_, _> = scene
        .mesh_lods
        .iter()
        .map(|l| (l.source.hash, l.reduced))
        .collect();
    let mut seams = seams::Seams::default();
    let no_cuts = HashSet::new();
    let divided: HashSet<_> = chart_sources
        .iter()
        .enumerate()
        .filter_map(|(id, &source)| (id != roots[source]).then_some(roots[source]))
        .collect();
    let mut entries = Vec::new();
    let mut receivers = Vec::new();
    let mut uv_objects = BTreeMap::new();
    let mut uv_cache = HashMap::new();
    let mut factors = Vec::new();
    for p in &scene.primitives {
        factors.push(store.load(&p.material)?.material()?.factors)
    }
    for (id, p) in scene.placements.iter_mut().enumerate() {
        let prim = &scene.primitives[p.primitive];
        let source = mesh(&store, &mut meshes, prim.mesh)?;
        let reduced = lods.get(&prim.mesh.hash).copied().unwrap_or(prim.mesh);
        let low = mesh(&store, &mut meshes, reduced)?;
        let t = transform(p.transform)?;
        let winding = if t.mirrored() { [0, 2, 1] } else { [0, 1, 2] };
        let (min, max) = bounds(
            source
                .vertices
                .iter()
                .map(|v| Vec3::from(t.transform_point(v.position))),
        );
        let scale = settings
            .volumes
            .iter()
            .filter(|v| v.touches(min, max))
            .map(|v| v.multiplier)
            .fold(1., f32::max);
        let f = factors[p.primitive];
        let surface =
            f.alpha_mode == AlphaMode::Opaque && !settings.probe_primitives.contains(&p.primitive);
        let mut extent = [0, 0];
        let mut issue = None;
        p.lightmap = None;
        if surface {
            let ground = terrain.contains(&p.primitive);
            let span = max - min;
            let mut size = [span.x, span.y, span.z];
            size.sort_by(|a, b| b.total_cmp(a));
            let density = settings.surface_density() * scale;
            extent = if ground {
                [span.x, span.z]
            } else {
                [size[0], size[1]]
            }
            .map(|m| (m * density).ceil().max(4.) as u32);
            if let Some(chart) = generated.get(&prim.mesh.hash) {
                extent = if let Some(reference) = chart.density {
                    let ratio = metrics.placements[chart_sources[id]]
                        .ok_or("missing metric placement density")?
                        / reference;
                    chart.minimum.map(|n| (f64::from(n) * ratio).ceil() as u32)
                } else {
                    std::array::from_fn(|axis| extent[axis].max(chart.minimum[axis]))
                };
            } else if ground && let Some(local_density) = metrics.placements[chart_sources[id]] {
                extent = charts::terrain_extent(
                    &source,
                    (reduced != prim.mesh).then_some(&*low),
                    local_density,
                )
                .ok_or("metric terrain projection exceeds a surface page")?;
            }
            if extent.iter().any(|&n| n > 2046) {
                return Err(format!(
                    "placement {id} needs {extent:?} texels; reduce density or tile the receiver"
                )
                .into());
            }
            let key = (prim.mesh.hash, reduced.hash);
            if let std::collections::hash_map::Entry::Vacant(v) = uv_cache.entry(key) {
                let projection = charts::Projection::new(
                    &source,
                    (reduced != prim.mesh).then_some(&*low),
                    ground,
                );
                let mut coordinates = HashMap::new();
                for (reference, m) in [(reduced, &low), (prim.mesh, &source)] {
                    if coordinates.contains_key(&reference.hash) {
                        continue;
                    }
                    let uv: Vec<_> = if let Some(chart) = generated.get(&reference.hash) {
                        chart.uv.clone()
                    } else {
                        m.vertices.iter().map(|v| projection.uv(v)).collect()
                    };
                    if !preview {
                        let bytes: Vec<_> =
                            uv.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
                        let record = object(dir, &bytes)?;
                        if uv_objects
                            .insert(reference.hash, record)
                            .is_some_and(|old| old != record)
                        {
                            return Err(format!(
                                "inconsistent shared lightmap chart at placement {id}"
                            )
                            .into());
                        }
                    }
                    coordinates.insert(reference.hash, uv);
                }
                v.insert(coordinates);
            }
            let mut vertices = Vec::new();
            let mut indices = Vec::new();
            for (level, (reference, m)) in [(prim.mesh, &source), (reduced, &low)]
                .into_iter()
                .enumerate()
            {
                if level == 1 && reduced == prim.mesh {
                    break;
                }
                let uv = &uv_cache[&key][&reference.hash];
                let offset = u32::try_from(vertices.len())?;
                if !preview && divided.contains(&roots[chart_sources[id]]) {
                    seams.collect(
                        roots[chart_sources[id]],
                        level,
                        receivers.len(),
                        m,
                        offset,
                        winding,
                        adaptive
                            .as_ref()
                            .map(|a| a.planes(roots[chart_sources[id]]).unwrap_or(&no_cuts)),
                    );
                }
                for face in m.indices.as_chunks::<3>().0 {
                    for i in winding {
                        indices.push(
                            face[i]
                                .checked_add(offset)
                                .ok_or("LOD vertex count exceeds u32")?,
                        );
                    }
                }
                vertices.extend(m.vertices.iter().zip(uv).map(|(v, &lightmap_uv)| {
                    LightmapVertex {
                        position: t.transform_point(v.position),
                        normal: Vec3::from(t.transform_normal(v.normal))
                            .normalize_or_zero()
                            .to_array(),
                        material_uv: v.uv,
                        lightmap_uv,
                    }
                }));
                if let Some(face) = m.indices.as_chunks::<3>().0.iter().position(|face| {
                    let v = face.map(|i| &vertices[offset as usize + i as usize]);
                    let [a, b, c] = v.map(|v| Vec2::from(v.lightmap_uv).as_dvec2());
                    if (b - a).perp_dot(c - a) != 0. {
                        return false;
                    }
                    let [a, b, c] = v.map(|v| Vec3::from(v.position));
                    (b - a).cross(c - a).length_squared().is_normal()
                }) {
                    issue = Some(format!(
                        "placement {id}, LOD {level}, face {face} has no lightmap coverage"
                    ));
                    if !preview {
                        return Err(issue.take().unwrap().into());
                    }
                }
            }
            if let Some(target) = metrics.world_density[chart_sources[id]] {
                let area = charts::required_area(
                    &indices,
                    |i| vertices[i as usize].position,
                    |i| vertices[i as usize].lightmap_uv,
                    target,
                );
                extent = charts::fit_extent(extent, area).ok_or_else(|| {
                    format!("metric placement {id} exceeds the page after world-space rounding")
                })?;
            }
            receivers.push(StaticReceiver {
                placement: u32::try_from(id)?,
                vertices,
                indices,
                extent,
                material: if pilot.is_some() {
                    original_primitives[surface_sources[roots[chart_sources[id]]].placement]
                } else {
                    p.primitive
                },
                double_sided: surface_sources[roots[chart_sources[id]]].back,
            });
            p.lightmap = Some(u32::try_from(id)?);
        }
        entries.push(Entry {
            placement: id,
            source_placement: surface_sources[roots[chart_sources[id]]].placement,
            back_lightmap: surface && surface_sources[roots[chart_sources[id]]].back,
            terrain_tile: tile_cells.get(&id).copied(),
            min: min.to_array(),
            max: max.to_array(),
            extent,
            multiplier: if adaptive.is_some() {
                metrics.world_density[chart_sources[id]].map_or(scale, |v| {
                    (v / f64::from(settings.surface_density())) as f32
                })
            } else {
                scale
            },
            method: if issue.is_some() {
                "missing"
            } else if surface {
                "lightmap"
            } else {
                "probe"
            },
            issue,
        });
    }
    seams.fill(&mut receivers)?;
    let layout = SurfaceLayout::new(&receivers, 2048, 1, None)?
        .with_rough_reflection_lightmaps(settings.rough_reflection_lightmaps);
    let [minimum, compact_maximum] = layout.directional_payload_bounds();
    let raw_bytes = layout.resident_bytes();
    if adaptive.is_some() {
        eprintln!(
            "Adaptive UV layout: {:.3}s, {} pages",
            uv_start.elapsed().as_secs_f64(),
            layout.gpu_page_count()
        );
    }
    if preview {
        let report = serde_json::json!({
            "surface_bytes": compact_maximum, "surface_min_bytes": minimum,
            "surface_rgba32f_bytes": raw_bytes, "surface_pages": layout.gpu_page_count(),
            "adaptive_surface_density": adaptive,
            "surface_audit": audit::report(&receivers, &layout, scene, &meshes, &generated, &entries, settings.surface_density()),
            "entries": entries, "volumes": settings.volumes, "budget_bytes": settings.surface_budget_bytes,
            "irradiance_probes": settings.irradiance_probes,
            "reflection_probes": settings.reflection_probes,
            "rough_reflection_lightmaps": settings.rough_reflection_lightmaps,
            "metric_charts": settings.metric_charts,
            "rays_per_texel": settings.surface_rays(),
        });
        println!("{}", serde_json::to_string(&report)?);
        return Ok(());
    }
    drop((meshes, generated, uv_cache));
    if settings.surface_budget_bytes.is_some_and(|b| minimum > b) {
        return Err(format!(
            "lighting needs at least {minimum} bytes; configured surface budget {}",
            settings.surface_budget_bytes.unwrap()
        )
        .into());
    }
    let BakeInputs {
        world,
        light,
        backend,
        geometry,
        fallback,
        primitive_count,
        triangle_count,
        probe_receivers,
    } = match pilot {
        Some(inputs) => inputs,
        None => BakeInputs::new(
            scene,
            settings,
            &store,
            None,
            transport.expect("fixed bake retains source triangles"),
        )?,
    };
    eprintln!(
        "{triangle_count} transport triangles, {} lightmaps, {minimum}..{compact_maximum} bytes with compact pages",
        receivers.len()
    );
    // Ray queries accelerate surface samples. The irradiance octree uses a
    // separate compute transport with a smaller scene-address range.
    let probe_backend = match backend {
        BakeBackend::VulkanRayQuery => BakeBackend::Auto,
        other => other,
    };
    let keys = probe_cache::Keys::new(
        scene,
        settings,
        geometry,
        probe_backend,
        fallback,
        primitive_count,
    )?;
    let diffuse = probe_cache::get_or_bake(
        dir,
        "irradiance",
        keys.irradiance,
        |blob| store.load(blob).is_ok(),
        || {
            let mut data = Vec::new();
            let probes = world.prepare_probe_bake(
                [light],
                ProbeSettings {
                    backend: probe_backend,
                    spacing: settings.irradiance_probes.spacing_metres,
                    max_depth: settings.irradiance_probes.max_depth,
                    rays_per_probe: 256,
                    sh_order: settings.irradiance_probes.sh_order,
                },
            )?;
            eprintln!("Irradiance probe backend: {:?}", probes.execution().method);
            probes
                .bake_with_receiver_materials(&probe_receivers)?
                .write(&mut data)?;
            object(dir, &data)
        },
    )?;
    let reflections = probe_cache::get_or_bake(
        dir,
        "reflection",
        keys.reflection,
        |catalog: &sashiko_asset::scene::ReflectionCatalog| {
            catalog
                .captures
                .iter()
                .all(|p| store.load(&p.radiance_depth).is_ok())
        },
        || reflections::bake(dir, scene, settings, &store, &world, light, fallback),
    )?;
    let surface_start = Instant::now();
    let bake = world.prepare_surface_bake([light], backend, settings.surface_rays())?;
    eprintln!("Surface bake backend: {:?}", bake.execution().method);
    let (records, pages): (Vec<_>, Vec<_>) = gutters::bake_pages(
        dir,
        &layout,
        bake,
        &tile_groups,
        &entries,
        |record, bytes| {
            page_storage::encode(record, bytes)?
                .into_iter()
                .map(|(record, bytes)| Ok((record, object(dir, &bytes)?)))
                .collect::<Result<Vec<_>, Error>>()
        },
    )?
    .into_iter()
    .flatten()
    .unzip();
    let stored_bytes: u64 = pages.iter().map(|p| p.size).sum();
    eprintln!("Surface page objects: {stored_bytes} bytes");
    eprintln!("Stored surface pages: {}", pages.len());
    if let Some(budget) = settings.surface_budget_bytes
        && stored_bytes > budget
    {
        return Err(
            format!("encoded surface pages need {stored_bytes} bytes; budget {budget}").into(),
        );
    }
    let index = object(
        dir,
        &SurfaceLightmapIndex::new(1, records, diffuse.hash.to_bytes())?.to_bytes(),
    )?;
    eprintln!(
        "Surface lightmaps: {:.3}s",
        surface_start.elapsed().as_secs_f64()
    );
    scene.baked = Some(SceneBake {
        index,
        pages,
        diffuse,
        reflections: sashiko_asset::scene::SceneReflections::Catalog(reflections),
        mesh_uvs: uv_objects,
    });
    Ok(())
}
