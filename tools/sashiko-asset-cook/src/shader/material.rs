//! Offline specialization of the typed surface IR, with no user-supplied shader text.
mod emit;
mod native;
mod reflect;
use super::{Error, ModuleMap, ShaderFormat};
use sashiko_material::{AlphaMode, MaterialGraph};
use sashiko_renderer::material::{ArgumentLayout, MaterialProjection};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Deserialize)]
struct Catalog {
    groups: BTreeMap<String, Group>,
    modules: BTreeMap<String, Recipe>,
}
#[derive(Deserialize)]
struct Group {
    includes: Vec<String>,
    spirv_arguments: Vec<String>,
}
#[derive(Deserialize)]
struct Recipe {
    source: String,
    group: String,
    defines: Vec<String>,
    profile: Option<String>,
}

struct Job {
    source: String,
    layout: ArgumentLayout,
    double_sided: bool,
    include: Option<std::sync::Arc<str>>,
}

fn templates(
    files: &[&Path],
    scenes: &[&Path],
) -> Result<Vec<sashiko_material::MaterialTemplate>, Error> {
    use sashiko_asset::{ObjectStore, scene::ScenePackage};
    use sashiko_renderer::material::StandardProjection;
    let mut graph_templates = BTreeMap::new();
    for directory in scenes {
        let scene = ScenePackage::open(directory)?;
        let store = ObjectStore::new(directory);
        let mut seen = std::collections::HashSet::new();
        for part in scene.primitives {
            if !seen.insert(part.material) {
                continue;
            }
            let bytes = store.load(&part.material)?;
            for t in bytes.material_lods()?.templates() {
                if StandardProjection::new(t).is_none() {
                    graph_templates
                        .entry(t.shader_key())
                        .or_insert_with(|| t.clone());
                }
            }
        }
    }
    // Explicit source files request generated stages even for simple surfaces.
    for file in files {
        let data = fs::read(file)?;
        let levels = if file.extension().is_some_and(|e| e == "rmat") {
            sashiko_asset::MaterialBlob::decode(&data)?.into_lods()
        } else {
            MaterialGraph::from_json(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))
                .and_then(|g| g.plan_lods()?.compile())
                .map_err(|e| format!("{}: {e}", file.display()))?
        };
        for t in levels.templates() {
            graph_templates
                .entry(t.shader_key())
                .or_insert_with(|| t.clone());
        }
    }
    Ok(graph_templates.into_values().collect())
}

fn jobs(
    catalog: &Catalog,
    modules: &ModuleMap,
    files: &[&Path],
    scenes: &[&Path],
) -> Result<BTreeMap<String, Job>, Error> {
    let mut jobs = BTreeMap::new();
    let receivers = modules.keys().any(|k| k.starts_with("receiver_"));
    let templates = templates(files, scenes)?;
    if templates.is_empty() {
        return Ok(jobs);
    }
    for t in templates {
        let transparent = t.coverage().mode == AlphaMode::Blend;
        let mut projections = [None, None];
        for name in modules.keys() {
            let Some(recipe) = catalog.modules.get(name) else {
                continue;
            };
            let depth = match recipe.source.as_str() {
                "forward/pbr.frag.hlsl"
                | "forward/pbr.vert.hlsl"
                | "forward/pbr_transformed.vert.hlsl" => false,
                "shadow/shadow.frag.hlsl"
                | "shadow/shadow.vert.hlsl"
                | "shadow/shadow_transformed.vert.hlsl"
                | "shadow/virtual/camera_depth.vert.hlsl"
                | "shadow/virtual/caster.vert.hlsl"
                | "shadow/virtual/caster.frag.hlsl"
                | "post/object_motion.vert.hlsl"
                | "post/object_motion.frag.hlsl"
                    if !transparent =>
                {
                    true
                }
                _ => continue,
            };
            let vertex = name.ends_with(".vert");
            if transparent && name.ends_with(".comp") {
                continue;
            }
            // Generated casters use the fragment tile guard on every Vulkan device.
            if name.ends_with("_clipped.vert")
                || name.starts_with("gbuffer")
                || (transparent && vertex && name.contains("lightmap"))
            {
                continue;
            }
            // Project only stages reachable for this material's blend state.
            if !vertex
                && !depth
                && (name.starts_with("froxel_") && !transparent
                    || transparent
                        && (name.starts_with("ao_")
                            || name.starts_with("reflect_")
                            || name.contains("lightmap")
                            || name.contains("indirect_shadow")))
            {
                continue;
            }
            let projection = if depth {
                MaterialProjection::Coverage
            } else if name.starts_with("receiver_") {
                MaterialProjection::Receiver
            } else {
                MaterialProjection::Surface
            };
            let coverage = projection != MaterialProjection::Surface;
            let layout = ArgumentLayout::for_template(&t, projection)?;
            let dest = if vertex {
                if receivers && name.starts_with("pbr_lightmap") {
                    let pass = ArgumentLayout::for_template(&t, MaterialProjection::Receiver)?;
                    let path = pass
                        .vertex_module(name, t.coverage().double_sided)
                        .expect("receiver removes the tangent and lightmap UV");
                    jobs.entry(path).or_insert_with(|| Job {
                        source: name.clone(),
                        layout: pass,
                        double_sided: t.coverage().double_sided,
                        include: None,
                    });
                }
                let Some(module) = layout.vertex_module(name, t.coverage().double_sided) else {
                    continue;
                };
                module
            } else {
                let key = if coverage {
                    t.coverage_key()
                } else {
                    t.shader_key()
                };
                format!("materials/{key}/{name}")
            };
            if let std::collections::btree_map::Entry::Vacant(slot) = jobs.entry(dest) {
                slot.insert(Job {
                    source: name.clone(),
                    layout,
                    double_sided: t.coverage().double_sided,
                    include: if vertex {
                        None
                    } else {
                        let projected = &mut projections[usize::from(coverage)];
                        if projected.is_none() {
                            *projected = Some(emit::include(&t, coverage)?.into());
                        }
                        projected.clone()
                    },
                });
            }
        }
    }
    if jobs.is_empty() {
        return Err("profile contains no compatible material stages".into());
    }
    Ok(jobs)
}
fn catalog() -> Result<Catalog, Error> {
    let path = super::shader_cooker()?.with_file_name("standard-programs.json");
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
pub(super) fn plan(modules: &ModuleMap, files: &[&Path], scenes: &[&Path]) -> Result<(), Error> {
    let jobs = jobs(&catalog()?, modules, files, scenes)?;
    let names: BTreeMap<_, _> = jobs.iter().map(|(name, job)| (name, &job.source)).collect();
    println!("{}", serde_json::to_string_pretty(&names)?);
    Ok(())
}
pub(super) fn cook(
    modules: &ModuleMap,
    files: &[&Path],
    scenes: &[&Path],
    format: ShaderFormat,
    output: &Path,
    sdk: Option<&Path>,
) -> Result<(), Error> {
    let catalog = catalog()?;
    let jobs = jobs(&catalog, modules, files, scenes)?;
    native::compile(&catalog, jobs, format, output, sdk)
}
