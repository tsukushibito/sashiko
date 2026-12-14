#[cfg(feature = "bake-vulkan")]
pub(crate) mod budget;
#[cfg(feature = "bake-vulkan")]
pub(crate) mod budget_attach;
mod materials;
mod probe_cache;
pub(crate) mod probe_plan;
mod reflections;
use crate::{Error, scene::object};
use glam::Vec3;
use sashiko_asset::{BlobRef, Digest, MeshBlob, ObjectStore, scene::ScenePackage};
use sashiko_lighting::{
    BakeBackend, BakeScene, ProbeSettings, ProbeShOrder, ReflectionPlacementMethod,
    ReflectionPlacementSettings, Triangle,
};
use sashiko_renderer::{
    material::AlphaMode,
    pbr::{BakedLighting, ReflectionProbeDesc, ReflectionProbes, SurfaceLightmapIndex, Transform},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::time::Instant;
use std::{collections::HashMap, fs, path::Path, sync::Arc};
#[cfg(feature = "bake-vulkan")]
use {
    glam::Vec2,
    sashiko_asset::scene::SceneBake,
    std::collections::{BTreeMap, HashSet},
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    probe_budget: probe_plan::Budget,
    irradiance_probes: Option<IrradianceProbes>,
    reflection_probes: Option<ReflectionPlacement>,
    probe_primitives: Vec<usize>,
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

#[derive(Clone, Copy, Deserialize, Serialize)]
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

impl Settings {
    fn validate(&self, primitives: usize) -> Result<(), Error> {
        if let Some(placement) = &self.reflection_probes {
            placement.settings(&[]).validate()?;
            if !(1..=ReflectionProbes::MAX_COUNT).contains(&placement.resident_probes)
                || !(1..=4).contains(&placement.blended_probes)
            {
                return Err("resident_probes must be 1..32 and blended_probes must be 1..4".into());
            }
        }
        let probes = self.irradiance_probes.unwrap_or_default();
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
        if self.probe_primitives.iter().any(|&id| id >= primitives) {
            return Err("lighting policy references unknown primitive".into());
        }
        Ok(())
    }
}

#[cfg(feature = "bake-vulkan")]
pub(crate) use budget::Recipe as SurfaceRecipe;
#[cfg(not(feature = "bake-vulkan"))]
pub(crate) type SurfaceRecipe = serde_json::Value;

#[cfg(feature = "bake-vulkan")]
fn source(dir: &Path) -> Result<Vec<u8>, Error> {
    let manifest = fs::read(dir.join("scene.json"))?;
    if let Some(original) = crate::store::read_if_present(&source_record(dir, &manifest))? {
        return Ok(original);
    }
    let scene: ScenePackage = serde_json::from_slice(&manifest)?;
    if scene.baked.is_some() {
        return Err("missing original lighting inputs, recook the source scene".into());
    }
    Ok(manifest)
}

/// The caller owns the scene-cook lock. Never publish the unlit intermediate
/// manifest, even if the scene has never been cooked before.
#[cfg(feature = "bake-vulkan")]
pub(crate) fn bake(
    dir: &Path,
    original: &[u8],
    recipe: SurfaceRecipe,
) -> Result<ScenePackage, Error> {
    let scratch = crate::store::Scratch::new(dir)?;
    let atlas = scratch.0.join("atlas");
    budget::generate(dir, original, recipe, &atlas)?;
    budget_attach::from_source(dir, original, &atlas)
}

#[cfg(not(feature = "bake-vulkan"))]
pub(crate) fn bake(_: &Path, _: &[u8], _: SurfaceRecipe) -> Result<ScenePackage, Error> {
    Err(SURFACE_REQUIREMENTS.into())
}

#[cfg(not(feature = "bake-vulkan"))]
pub(crate) const SURFACE_REQUIREMENTS: &str = "lightmaps require sashiko-asset-cook --features bake-vulkan and Vulkan Ray Query. CPU surface baking is unsupported";

#[cfg(feature = "bake-vulkan")]
pub(crate) fn package(dir: &Path, recipe: &Path) -> Result<(), Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Wrapped {
        lighting_bake: SurfaceRecipe,
    }
    let bytes = fs::read(recipe)?;
    let policy = if serde_json::from_slice::<serde_json::Value>(&bytes)?
        .get("lighting_bake")
        .is_some()
    {
        serde_json::from_slice::<Wrapped>(&bytes)?.lighting_bake
    } else {
        serde_json::from_slice(&bytes)?
    };
    let _lock = crate::store::lock(&dir.join("scene-cook.lock"))?;
    let original = source(dir)?;
    let scene = bake(dir, &original, policy)?;
    publish(dir, &scene, &original)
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
pub(crate) fn transform(columns: [[f32; 4]; 4]) -> Result<Transform, Error> {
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
        Ok("vulkan-rt") if cfg!(feature = "bake-vulkan") => BakeBackend::VulkanRayQuery,
        Ok("vulkan-rt") => return Err("vulkan-rt requires the bake-vulkan feature".into()),
        Err(std::env::VarError::NotPresent) if cfg!(feature = "bake-vulkan") => BakeBackend::Auto,
        Err(std::env::VarError::NotPresent) => BakeBackend::Cpu,
        _ => return Err("SASHIKO_BAKE_BACKEND must be cpu, auto, or vulkan-rt".into()),
    })
}

struct BakeInputs {
    world: BakeScene,
    light: sashiko_lighting::Lighting,
    backend: BakeBackend,
    geometry: Digest,
    fallback: (Vec3, Vec3),
    primitive_count: usize,
    probe_receivers: Vec<bool>,
}

impl BakeInputs {
    fn new(
        scene: &ScenePackage,
        settings: &Settings,
        store: &ObjectStore,
        transport: TransportGeometry,
    ) -> Result<Self, Error> {
        let TransportGeometry {
            triangles,
            bounds: fallback,
            primitive_count,
        } = transport;
        let geometry = probe_cache::transport_digest(&triangles);
        let (materials, textures) = materials::materials(scene, store)?;
        let probe_receivers = materials
            .iter()
            .enumerate()
            .map(|(i, m)| m.alpha_cutoff.is_some() || settings.probe_primitives.contains(&i))
            .collect();
        let mut world = BakeScene::new(triangles, materials, textures)?;
        let light = materials::sky(scene, store, &mut world)?;
        Ok(Self {
            world,
            light,
            backend: bake_backend()?,
            geometry,
            fallback,
            primitive_count,
            probe_receivers,
        })
    }
}
