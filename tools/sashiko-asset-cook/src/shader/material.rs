//! Offline specialization of the typed surface IR, with no user-supplied shader text.
mod compiler;
mod emit;
mod reflect;
use super::{Error, ShaderFormat};
use sashiko_material::{AlphaMode, MaterialGraph};
use sashiko_material_cook::PlanLods;
use sashiko_material_cook::shader_plan::ShaderPlan;
use sashiko_renderer_pbr::material::{MaterialPass, MaterialVariant};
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Vertex,
    Fragment,
    Compute,
}

#[derive(Clone, Copy)]
struct Entry {
    stage: Stage,
    pass: MaterialPass,
    lightmap_vertex: bool,
    usage: Usage,
}

#[derive(Clone, Copy)]
enum Usage {
    Both,
    Opaque,
    Blend,
}

impl Recipe {
    fn defines(&self, key: &str) -> bool {
        self.defines.iter().any(|d| {
            d.split_once('=')
                .is_some_and(|(name, value)| name == key && value != "0")
        })
    }

    /// Interpret the trusted source and compiler defines once per catalog
    /// entry. Logical filenames do not determine shader semantics.
    fn material_entry(&self, clip_distance: bool) -> Option<Entry> {
        use MaterialPass::*;
        use Stage::*;
        let flag = |key| self.defines(key);
        // The batched VSM camera path consumes only the standard coverage
        // program. Compiled graphs always bind the individual receiver.
        if flag("SASHIKO_RECEIVER_INSTANCES") || (flag("VSM_CLIP_TILE") && !clip_distance) {
            return None;
        }
        let (stage, pass) = match self.source.as_str() {
            "forward/pbr.vert.hlsl" | "forward/pbr_transformed.vert.hlsl" => (Vertex, Surface),
            "forward/pbr.frag.hlsl" if flag("SASHIKO_COMPUTE_MATERIAL") => (Compute, Surface),
            "forward/pbr.frag.hlsl" if flag("SHADOW_RECEIVER") => (Fragment, Receiver),
            "forward/pbr.frag.hlsl" => (Fragment, Surface),
            "shadow/shadow.vert.hlsl" => (Vertex, Coverage),
            "shadow/shadow_transformed.vert.hlsl" if flag("RENDERER_CAMERA_DEPTH") => {
                (Vertex, Coverage)
            }
            "shadow/virtual/camera_depth.vert.hlsl" => (Vertex, CameraPlacement),
            "shadow/shadow_transformed.vert.hlsl" | "shadow/virtual/caster.vert.hlsl" => {
                (Vertex, Caster)
            }
            "shadow/shadow.frag.hlsl"
                if flag("BISTRO_TRANSFORMED_DIRECTIONS") && !flag("RENDERER_CAMERA_DEPTH") =>
            {
                (Fragment, Caster)
            }
            "shadow/shadow.frag.hlsl" => (Fragment, Coverage),
            "shadow/virtual/caster.frag.hlsl" => (Fragment, Caster),
            "post/object_motion.vert.hlsl" => (Vertex, Motion),
            "post/object_motion.frag.hlsl" => (Fragment, Motion),
            _ => return None,
        };
        let lightmap_vertex = stage == Vertex && flag("RENDERER_LIGHTMAP");
        let usage = if flag("FROXEL_BLEND") {
            Usage::Blend
        } else if pass != Surface
            || stage == Compute
            || lightmap_vertex
            || flag("POST_SURFACE")
            || flag("INDIRECT_SHADOW")
            || flag("COMPACT_LIGHTMAP")
        {
            Usage::Opaque
        } else {
            Usage::Both
        };
        Some(Entry {
            stage,
            pass,
            lightmap_vertex,
            usage,
        })
    }
}

/// Offline-only substitutions. No source text comes from the command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Diagnostic {
    Flat,
    NoCover,
    NoNormal,
    Unlit,
    NoDdgi,
    NoDirectional,
    NoShadow,
    Minimal,
}
impl Diagnostic {
    pub(super) fn parse(name: &str) -> Result<Self, Error> {
        Ok(match name {
            "flat" => Self::Flat,
            "no-cover" => Self::NoCover,
            "no-normal" => Self::NoNormal,
            "unlit" => Self::Unlit,
            "no-ddgi" => Self::NoDdgi,
            "no-directional" => Self::NoDirectional,
            "no-shadow" => Self::NoShadow,
            "minimal" => Self::Minimal,
            _ => return Err(
                "expected flat|no-cover|no-normal|unlit|no-ddgi|no-directional|no-shadow|minimal"
                    .into(),
            ),
        })
    }
}

struct Job {
    source: String,
    stage: Stage,
    variant: MaterialVariant,
    include: Option<std::sync::Arc<str>>,
}

fn templates(
    files: &[&Path],
    scenes: &[&Path],
) -> Result<Vec<(String, sashiko_material::MaterialTemplate)>, Error> {
    use sashiko_asset::{ObjectStore, scene::ScenePackage};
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
            for (level, t) in bytes.material_lods()?.templates().enumerate() {
                graph_templates.entry(t.shader_key()).or_insert_with(|| {
                    (
                        format!("{} {:?} LOD {level}", directory.display(), part.material),
                        t.clone(),
                    )
                });
            }
        }
    }
    for file in files {
        let data = fs::read(file)?;
        let levels = if file.extension().is_some_and(|e| e == "rmat") {
            sashiko_asset::MaterialBlob::decode(&data)?.into_lods()
        } else {
            MaterialGraph::from_json(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))
                .and_then(|g| g.plan_lods()?.compile())
                .map_err(|e| format!("{}: {e}", file.display()))?
        };
        for (level, t) in levels.templates().enumerate() {
            graph_templates
                .entry(t.shader_key())
                .or_insert_with(|| (format!("{} LOD {level}", file.display()), t.clone()));
        }
    }
    Ok(graph_templates.into_values().collect())
}

fn append(
    catalog: &Catalog,
    modules: &ShaderPlan,
    clip_distance: bool,
    templates: impl IntoIterator<Item = (String, sashiko_material::MaterialTemplate)>,
    jobs: &mut BTreeMap<String, Job>,
    diagnostic: Option<Diagnostic>,
) -> Result<(), Error> {
    let entries: Vec<_> = modules
        .modules
        .keys()
        .filter_map(|name| {
            Some((
                name,
                catalog.modules.get(name)?.material_entry(clip_distance)?,
            ))
        })
        .collect();
    let receivers = entries
        .iter()
        .any(|(_, e)| e.pass == MaterialPass::Receiver);
    for (label, t) in templates {
        let transparent = t.coverage().mode == AlphaMode::Blend;
        let mut projections = [None, None, None];
        for &(name, entry) in &entries {
            if matches!(
                (transparent, entry.usage),
                (true, Usage::Opaque) | (false, Usage::Blend)
            ) {
                continue;
            }
            let receiver = (receivers && entry.lightmap_vertex).then_some(MaterialPass::Receiver);
            for pass in std::iter::once(entry.pass).chain(receiver) {
                let variant = pass
                    .variant(&t)
                    .map_err(|e| format!("material {label}: {e}"))?;
                let dest = match entry.stage {
                    Stage::Vertex => {
                        let Some(path) = variant.vertex_module(name) else {
                            continue;
                        };
                        path
                    }
                    _ => {
                        modules
                            .check_material(name, variant)
                            .map_err(|e| format!("material {label}: {e}"))?;
                        variant.module(name)
                    }
                };
                if let std::collections::btree_map::Entry::Vacant(slot) = jobs.entry(dest) {
                    let include = if entry.stage == Stage::Vertex {
                        None
                    } else {
                        let coverage = pass != MaterialPass::Surface;
                        // Keep capture, visibility, depth, motion, shadow and blend programs identical.
                        let mode = diagnostic.filter(|_| {
                            !coverage
                                && !transparent
                                && entry.stage == Stage::Fragment
                                && !catalog.modules[name].defines("SASHIKO_QUALITY")
                        });
                        let [surface, coverage_code, diagnostic_code] = &mut projections;
                        let projected = if coverage {
                            coverage_code
                        } else if mode.is_some() {
                            diagnostic_code
                        } else {
                            surface
                        };
                        if projected.is_none() {
                            *projected = Some(emit::include(&t, coverage, mode)?.into());
                        }
                        projected.clone()
                    };
                    slot.insert(Job {
                        source: name.clone(),
                        stage: entry.stage,
                        variant,
                        include,
                    });
                }
            }
        }
    }
    Ok(())
}

fn catalog() -> Result<Catalog, Error> {
    let path = super::shader_cooker()?.with_file_name("standard-programs.json");
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

pub(super) struct Jobs {
    catalog: Catalog,
    stages: BTreeMap<String, Job>,
}

pub(super) fn prepare(
    format: ShaderFormat,
    targets: Vec<super::Selection>,
    files: &[&Path],
    scenes: &[&Path],
    diagnostic: Option<Diagnostic>,
) -> Result<Jobs, Error> {
    let catalog = catalog()?;
    let mut stages = BTreeMap::new();
    if !files.is_empty() || !scenes.is_empty() {
        let modules = super::plan(format, targets.iter().map(|t| &t.settings))?;
        append(
            &catalog,
            &modules,
            targets
                .iter()
                .any(|t| t.clip_distance && t.settings.virtual_shadows),
            templates(files, scenes)?,
            &mut stages,
            diagnostic,
        )?;
    } else if targets.iter().all(|t| t.materials.is_empty()) {
        return Err("material cook requires --material, --scene or a target with materials".into());
    }
    for target in targets.into_iter().filter(|t| !t.materials.is_empty()) {
        let modules = super::plan(format, [&target.settings])?;
        for (name, graph) in target.materials {
            // The native VT variants share the direct graph's substrate and depth.
            let streamed = if format == ShaderFormat::Wgsl {
                [None, None, None]
            } else {
                [
                    graph.paged_ground(),
                    graph.hybrid_ground(),
                    graph.compact_ground(),
                ]
            };
            for graph in std::iter::once(graph).chain(streamed.into_iter().flatten()) {
                let levels = graph
                    .plan_lods()
                    .and_then(|plan| plan.compile())
                    .map_err(|e| format!("material {name}: {e}"))?;
                let entries = levels
                    .templates()
                    .enumerate()
                    .map(|(lod, t)| (format!("{name} LOD {lod}"), t.clone()));
                append(
                    &catalog,
                    &modules,
                    target.clip_distance,
                    entries,
                    &mut stages,
                    diagnostic,
                )?;
            }
        }
    }
    if stages.is_empty() {
        return Err("profile contains no compatible material stages".into());
    }
    Ok(Jobs { catalog, stages })
}

impl Jobs {
    pub(super) fn print(&self) -> Result<(), Error> {
        let names: BTreeMap<_, _> = self
            .stages
            .iter()
            .map(|(name, job)| (name, &job.source))
            .collect();
        println!("{}", serde_json::to_string_pretty(&names)?);
        Ok(())
    }

    pub(super) fn cook(
        self,
        format: ShaderFormat,
        output: &Path,
        sdk: Option<&Path>,
    ) -> Result<(), Error> {
        compiler::compile(&self.catalog, self.stages, format, output, sdk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_only_changes_forward_color_includes() -> Result<(), Error> {
        let scratch = crate::store::Scratch::new(&std::env::temp_dir())?;
        let path = scratch.0.join("probe.json");
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
              "materials":{"opaque":{"version":1,"nodes":[{"op":"surface","material":{}}],"output":0}},
              "targets":[{"backends":["vulkan","d3d12"],"settings":{"virtual_shadows":true,
              "geometry":[{"techniques":["forward_plus"],"max_transforms":16,"shadows":true}]}}]
            }))?,
        )?;
        for format in [ShaderFormat::SpirV, ShaderFormat::Dxil] {
            let build = |mode| {
                prepare(
                    format,
                    super::super::read_profiles(&[&path], format)?,
                    &[],
                    &[],
                    mode,
                )
            };
            let normal = build(None)?;
            let test = build(Some(Diagnostic::NoShadow))?;
            assert!(normal.stages.keys().eq(test.stages.keys()));
            let mut changes = 0;
            for (key, job) in normal.stages {
                let other = &test.stages[&key];
                if job.include != other.include {
                    assert!(
                        job.stage == Stage::Fragment && job.variant.pass == MaterialPass::Surface
                    );
                    assert!(
                        other
                            .include
                            .as_ref()
                            .unwrap()
                            .contains("#define SASHIKO_DIAG_NO_SHADOW")
                    );
                    changes += 1;
                }
            }
            assert!(changes > 0);
        }
        assert!(Diagnostic::parse("flat\n#include").is_err());
        Ok(())
    }

    #[test]
    fn clipped_shadow_vertices_supplement_opted_in_vulkan_profiles() -> Result<(), Error> {
        let scratch = crate::store::Scratch::new(&std::env::temp_dir())?;
        let path = scratch.0.join("shadow.json");
        let mut profile = serde_json::json!({
            "materials": {"opaque": {
                "version": 1, "nodes": [{"op": "surface", "material": {}}], "output": 0
            }},
            "targets": [{"backends": ["vulkan", "d3d12"], "settings": {
                "virtual_shadows": true, "virtual_shadow_meshlets": true,
                "geometry": [{"techniques": ["forward_plus"], "max_transforms": 16, "shadows": true}]
            }}]
        });
        let vertices = |format| -> Result<_, Error> {
            let targets = super::super::read_profiles(&[&path], format)?;
            let jobs = prepare(format, targets, &[], &[], None)?;
            Ok(jobs
                .stages
                .into_values()
                .filter(|job| {
                    job.stage == Stage::Vertex && job.source.starts_with("virtual_shadow/")
                })
                .map(|job| job.source)
                .collect::<std::collections::BTreeSet<_>>())
        };
        fs::write(&path, serde_json::to_vec(&profile)?)?;
        let mut expected = vertices(ShaderFormat::SpirV)?;
        assert!(expected.contains("virtual_shadow/camera_depth.vert"));
        assert!(!expected.contains("virtual_shadow/camera_instances.vert"));
        for mode in ["caster", "meshlet"] {
            assert!(expected.contains(&format!("virtual_shadow/{mode}.vert")));
            assert!(!expected.contains(&format!("virtual_shadow/{mode}_clipped.vert")));
        }
        profile["virtual_shadow_clip_distance"] = true.into();
        fs::write(&path, serde_json::to_vec(&profile)?)?;
        assert_eq!(vertices(ShaderFormat::Dxil)?, expected);
        for mode in ["caster", "meshlet"] {
            expected.insert(format!("virtual_shadow/{mode}_clipped.vert"));
        }
        assert_eq!(vertices(ShaderFormat::SpirV)?, expected);
        Ok(())
    }
}
