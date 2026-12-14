//! Produce budgeted surface pages from a cooked scene's immutable transport inputs.
use super::*;
use sashiko_lightmap_bake::{
    Allocation, BakeOptions, BudgetLightmap, Mesh, SceneBaker, SurfaceSample,
};
use std::io::{BufWriter, Write};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recipe {
    #[serde(default = "default_samples")]
    samples: u32,
    /// Nominal linear texels per metre, before chart guards and mip storage.
    #[serde(default = "default_texels_per_metre")]
    texels_per_metre: f32,
    /// Cap the combined renderer page payload, including its border and lookup table.
    #[serde(default)]
    max_surface_bytes: Option<u64>,
    #[serde(default)]
    probe_budget: super::probe_plan::Budget,
    #[serde(default)]
    rough_reflection_lightmaps: Option<bool>,
    #[serde(default = "default_bc6h")]
    bc6h: bool,
    #[serde(default = "default_denoise")]
    denoise: bool,
    #[serde(default)]
    adaptive: Option<bool>,
    #[serde(default)]
    surface_error_target: Option<f32>,
    #[serde(default)]
    experimental_surface_criteria: Option<ExperimentalCriteria>,
    /// Trace independent high-sample receivers for offline quality measurement.
    #[serde(default)]
    evaluate: bool,
    #[serde(default)]
    probe_primitives: Vec<usize>,
}

fn default_samples() -> u32 {
    1024
}

fn default_texels_per_metre() -> f32 {
    4.
}

impl Recipe {
    fn target(&self) -> Option<f32> {
        self.surface_error_target
            .or_else(|| self.adaptive.is_none().then_some(0.1))
    }
}

#[derive(Default, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
struct ExperimentalCriteria {
    direct: bool,
    contrast_weight: f32,
    extra_sites: Sites,
    seed_offset: u32,
    audit: bool,
}

impl ExperimentalCriteria {
    fn standard() -> Self {
        Self {
            direct: true,
            contrast_weight: 0.,
            extra_sites: Sites::Uniform,
            seed_offset: 2027,
            audit: true,
        }
    }
}

#[derive(Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Sites {
    #[default]
    None,
    Uniform,
    NormalVariation,
}

pub(super) fn default_bc6h() -> bool {
    true
}

pub(super) fn default_denoise() -> bool {
    true
}

struct Receiver {
    placement: usize,
    evaluation_stride: usize,
    sources: Vec<u32>,
    normals: Vec<[[f32; 3]; 3]>,
    uvs: Vec<[[f32; 2]; 3]>,
}

fn evaluate(
    page: &BudgetLightmap,
    baker: &mut SceneBaker,
    receivers: &[Receiver],
    meshes: &[Mesh],
    measured: &mut HashSet<(usize, u32)>,
) -> Result<Vec<serde_json::Value>, Error> {
    // A fixed set of source triangle centres, independent of any adaptive splits.
    let mut points = Vec::new();
    let mut estimates = Vec::new();
    for face in &page.faces {
        let id = (face.mesh, face.source_triangle);
        let rec = &receivers[id.0];
        let source = (rec.placement, rec.sources[id.1]);
        if !face.source_triangle.is_multiple_of(rec.evaluation_stride) || measured.contains(&source)
        {
            continue;
        }
        let [a, b, c] = face.barycentric.map(|p| Vec2::new(p[1], p[2]));
        let p = Vec2::splat(1. / 3.) - a;
        let det = (b - a).perp_dot(c - a);
        let v = p.perp_dot(c - a) / det;
        let w = (b - a).perp_dot(p) / det;
        let weights = [1. - v - w, v, w];
        if weights.iter().any(|&x| x < -1e-5) {
            continue;
        }
        measured.insert(source);
        let [a, b, c] = meshes[id.0].triangles[id.1].map(Vec3::from);
        points.push(SurfaceSample {
            position: ((a + b + c) / 3.).into(),
            normal: rec.normals[id.1]
                .map(Vec3::from)
                .into_iter()
                .sum::<Vec3>()
                .normalize_or((b - a).cross(c - a).normalize())
                .into(),
        });
        let uv: Vec2 = face
            .indices
            .into_iter()
            .zip(weights)
            .map(|(i, w)| Vec2::from(page.vertices[i as usize].uv) * w)
            .sum();
        let [width, height] = page.size;
        let xy = uv * Vec2::new(width as f32, height as f32) - 0.5;
        let lo = xy.floor();
        let frac = xy - lo;
        let at = |dx: usize, dy: usize| {
            let p = page.rgba16f[(lo.y as usize + dy).min(height - 1) * width
                + (lo.x as usize + dx).min(width - 1)];
            Vec3::from_array(std::array::from_fn(|i| half::f16::from_bits(p[i]).to_f32()))
        };
        let estimate = at(0, 0)
            .lerp(at(1, 0), frac.x)
            .lerp(at(0, 1).lerp(at(1, 1), frac.x), frac.y);
        estimates.push((rec.placement, rec.sources[id.1], estimate.to_array()));
    }
    let reference = baker.indirect(&points, 4096, 0x51ab)?;
    Ok(estimates
        .into_iter()
        .zip(reference)
        .map(|((placement, triangle, estimate), reference)| {
            serde_json::json!([placement, triangle, estimate, reference])
        })
        .collect())
}

fn write_page(
    out: &Path,
    index: usize,
    result: &BudgetLightmap,
    receivers: &[Receiver],
) -> Result<(), Error> {
    let mut atlas = BufWriter::new(fs::File::create(out.join(format!("{index}.rgba16f")))?);
    for p in &result.rgba16f {
        for c in p {
            atlas.write_all(&c.to_le_bytes())?;
        }
    }
    atlas.flush()?;
    let mut direct = BufWriter::new(fs::File::create(
        out.join(format!("{index}.static.rgb32f")),
    )?);
    for rgb in result
        .static_direct
        .as_ref()
        .ok_or("missing static direct mip")?
    {
        for c in rgb {
            direct.write_all(&c.to_le_bytes())?;
        }
    }
    direct.flush()?;
    // Fixed-size face records: placement, source triangle, then each corner's
    // barycentric coordinates and lightmap UV. Material UVs remain in the source.
    let mut draw = BufWriter::new(fs::File::create(out.join(format!("{index}.faces")))?);
    for f in &result.faces {
        let r = &receivers[f.mesh];
        draw.write_all(&u32::try_from(r.placement)?.to_le_bytes())?;
        draw.write_all(&r.sources[f.source_triangle].to_le_bytes())?;
        for (i, b) in f.indices.iter().zip(f.barycentric) {
            for v in b.into_iter().chain(result.vertices[*i as usize].uv) {
                draw.write_all(&v.to_le_bytes())?;
            }
        }
    }
    draw.flush()?;
    Ok(())
}

fn budgeted_page(
    baker: &mut SceneBaker<'_>,
    recipe: &Recipe,
    receivers: &mut [Receiver],
    meshes: &[Mesh],
) -> Result<BudgetLightmap, Error> {
    let area: f64 = meshes
        .iter()
        .flat_map(|m| &m.triangles)
        .map(|t| {
            let [a, b, c] = t.map(Vec3::from);
            f64::from((b - a).cross(c - a).length()) * 0.5
        })
        .sum();
    // Size each page for its world area. Increase the budget only where
    // the minimum chart interiors and their mandatory guards require it.
    let mut side = 32usize;
    while side < 1024 && ((side * side) as f64) < area * f64::from(recipe.texels_per_metre).powi(2)
    {
        side *= 2;
    }
    let normals: Vec<_> = receivers.iter().map(|r| r.normals.clone()).collect();
    let uvs: Vec<_> = receivers
        .iter_mut()
        .map(|r| std::mem::take(&mut r.uvs))
        .collect();
    let mut compact = meshes.iter().map(|m| m.triangles.len()).sum::<usize>() > side * side;
    let mut texture_bytes = (side * side * 32 - 8) / 3;
    loop {
        let mut options = BakeOptions::new(texture_bytes, recipe.samples);
        if recipe.adaptive == Some(true) {
            options.allocation = Allocation::Adaptive;
        }
        let result = baker.bake_with_attributes(
            meshes,
            &normals,
            compact.then_some(uvs.as_slice()),
            options,
        );
        match result {
            Ok(page) => return Ok(page),
            Err(e) => {
                let Some(limit) =
                    e.downcast_ref::<sashiko_lightmap_bake::InsufficientTextureBudget>()
                else {
                    return Err(e);
                };
                if compact {
                    if limit.minimum <= texture_bytes {
                        return Err(e);
                    }
                    texture_bytes = limit.minimum;
                }
                compact = true;
            }
        }
    }
}

fn transport_profile(t: sashiko_lighting::DispatchTiming) -> serde_json::Value {
    let r = t.ray_query;
    serde_json::json!({
        "dispatches": r.dispatches, "receivers": r.receivers,
        "gpu_s": (!t.missing_gpu).then_some(t.gpu.as_secs_f64()),
        "upload_s": r.upload.as_secs_f64(), "readback_s": r.readback.as_secs_f64(),
        "record_submit_s": r.record_submit.as_secs_f64(), "fence_wait_s": t.wait.as_secs_f64(),
        "fence_return_to_next_submit_s": r.between_submits.as_secs_f64(),
    })
}

fn profile_row(mut file: &fs::File, row: serde_json::Value) -> Result<(), Error> {
    writeln!(file, "{row}")?;
    eprintln!("Surface profile {row}");
    Ok(())
}

pub(crate) fn run(dir: &Path, recipe: &Path, destination: &Path) -> Result<(), Error> {
    let recipe = serde_json::from_slice(&fs::read(recipe)?)?;
    generate(dir, &source(dir)?, recipe, destination)
}

pub(super) fn generate(
    dir: &Path,
    original: &[u8],
    recipe: Recipe,
    destination: &Path,
) -> Result<(), Error> {
    if bake_backend()? == BakeBackend::Cpu {
        return Err(
            "CPU surface baking is unsupported. SceneBaker requires Vulkan Ray Query".into(),
        );
    }
    let profiling = std::env::var_os("SASHIKO_PROFILE_SURFACE_BAKE").is_some();
    let start = profiling.then(std::time::Instant::now);
    // Publish all pages, drawing records and measurements as one generation.
    // A failed retry cannot leave an existing manifest pointing at new pages.
    if destination.exists() {
        return Err("choose a new directory for the budget atlas generation".into());
    }
    let root = destination.parent().ok_or("missing atlas output parent")?;
    let scratch = crate::store::Scratch::new(root)?;
    let out = &scratch.0;
    let profile = profiling
        .then(|| fs::File::create(out.join("profile.jsonl")))
        .transpose()?;
    if !recipe.texels_per_metre.is_normal() || recipe.texels_per_metre <= 0. {
        return Err("invalid texel density".into());
    }
    let target = recipe.target();
    if let Some(target) = target
        && (!target.is_normal() || target <= 0. || recipe.adaptive == Some(true))
    {
        return Err(
            "surface_error_target requires a finite positive fraction and adaptive=false".into(),
        );
    }
    if recipe.experimental_surface_criteria.is_some() && target.is_none() {
        return Err("experimental_surface_criteria requires surface_error_target".into());
    }
    let scene: ScenePackage = serde_json::from_slice(original)?;
    scene.validate()?;
    let store = ObjectStore::new(dir);
    let mut cache = MeshCache::new();
    let transport = transport_geometry(&scene, &store, &mut cache, Some(&recipe.probe_primitives))?;
    let triangle_count = transport.triangles.len();
    let (materials, textures) = materials::materials(&scene, &store)?;
    // Keep explicit emitter sampling for the constant-material model. The
    // textured estimator samples emissive hits on its cosine paths instead.
    let constant = scene.environment.is_none()
        && scene.settings.sun_lux == 0.
        && materials.iter().all(|m| {
            m.alpha_cutoff.is_none()
                && m.base_texture.is_none()
                && m.emission_texture.is_none()
                && m.orm_texture.is_none()
        });
    let mut world;
    let mut baker = if constant {
        let mut meshes: Vec<_> = materials
            .iter()
            .map(|m| Mesh {
                diffuse: m.diffuse.map(|v| v * (1. - m.metallic)),
                emission: m.emissive_nits,
                triangles: Vec::new(),
            })
            .collect();
        for t in transport.triangles {
            let [a, b, c] = t.positions.map(Vec3::from);
            if (b - a).cross(c - a).try_normalize().is_some() {
                meshes[t.material].triangles.push(t.positions);
            }
        }
        SceneBaker::diffuse(&meshes, scene.settings.sky_color, recipe.samples)?
    } else {
        world = BakeScene::new(transport.triangles, materials, textures)?;
        let light = materials::sky(&scene, &store, &mut world)?;
        SceneBaker::new(&world, light, recipe.samples)?
    };
    if let (Some(file), Some(start)) = (&profile, start) {
        baker.enable_timing()?;
        profile_row(
            file,
            serde_json::json!({"stage":"scene_setup","wall_s":start.elapsed().as_secs_f64()}),
        )?;
    }
    if recipe
        .probe_primitives
        .iter()
        .any(|&i| i >= scene.primitives.len())
    {
        return Err("unknown probe primitive".into());
    }
    let modes = scene
        .primitives
        .iter()
        .map(|p| {
            Ok(store
                .load(&p.material)?
                .material()?
                .parameters()?
                .factors
                .alpha_mode)
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let mut pages = Vec::new();
    let mut receivers: Vec<(Receiver, Mesh)> = Vec::new();
    let mut measurement_start = 0;
    let mut measured = HashSet::new();
    let mut pending = 0;
    let mut zero_area = 0;
    let mut comparisons = Vec::new();
    let mut surface_bytes = 0u64;
    let mut target_report = None;
    let mut store_page = |result: BudgetLightmap,
                          receivers: &[Receiver],
                          meshes: &[Mesh],
                          baker: &mut SceneBaker<'_>|
     -> Result<(), Error> {
        let index = pages.len();
        let transport = baker.take_timing();
        if let Some(t) = transport {
            eprintln!(
                "Page {index} transport: GPU {:?}, host wait {:?}, host transfer {:?}, live VMA {} bytes",
                (!t.missing_gpu).then_some(t.gpu),
                t.wait,
                t.transfer,
                result.gpu_workspace_bytes
            );
        }
        let placements = result
            .faces
            .iter()
            .map(|f| receivers[f.mesh].placement)
            .collect::<HashSet<_>>()
            .len();
        let [pitch, rows] = super::budget_attach::payload_extent(result.size, placements)?;
        surface_bytes += (pitch * rows * 16) as u64;
        if recipe
            .max_surface_bytes
            .is_some_and(|budget| surface_bytes > budget)
        {
            return Err(format!("surface pages exceed the configured byte budget at page {index}: {surface_bytes} bytes").into());
        }
        let writing = profiling.then(std::time::Instant::now);
        write_page(out, index, &result, receivers)?;
        let write_time = writing.map(|start| start.elapsed());
        if let (Some(file), Some(write_time), Some(p), Some(t)) =
            (&profile, write_time, &result.profile, transport)
        {
            profile_row(
                file,
                serde_json::json!({
                    "stage":"page", "page":index, "final_s":result.final_time.as_secs_f64(),
                    "page_measure_s":result.measure_time.as_secs_f64(), "page_layout_s":result.layout_time.as_secs_f64(),
                    "triangle_lookup_s":p.triangle_lookup.as_secs_f64(),
                    "index_build_s":p.index_build.as_secs_f64(), "indexed_charts":p.indexed_charts,
                    "index_bytes":p.index_bytes,
                    "receiver_setup_s":p.receiver_setup.as_secs_f64(),
                    "transport_wall_s":p.transport.as_secs_f64(), "accumulate_s":p.accumulate.as_secs_f64(),
                    "guards_and_encode_s":p.guards_and_encode.as_secs_f64(),
                    "write_s":write_time.as_secs_f64(), "transport":transport_profile(t),
                }),
            )?;
        }
        if recipe.evaluate {
            let begin = profiling.then(std::time::Instant::now);
            comparisons.extend(evaluate(&result, baker, receivers, meshes, &mut measured)?);
            if let (Some(file), Some(begin), Some(t)) = (&profile, begin, baker.take_timing()) {
                profile_row(
                    file,
                    serde_json::json!({
                        "stage":"evaluation", "page":index, "wall_s":begin.elapsed().as_secs_f64(),
                        "transport":transport_profile(t),
                    }),
                )?;
            }
        }
        eprintln!(
            "Page {index}: {:?}, {} faces, {:.2}s",
            result.size,
            result.faces.len(),
            result.final_time.as_secs_f64()
        );
        pages.push(serde_json::json!({"size":result.size,"charts":result.chart_rects,"faces":result.faces.len(),"bytes":result.rgba16f.len()*8,
            "device":result.device,"layout_seconds":result.layout_time.as_secs_f64(),"probe_seconds":result.measure_time.as_secs_f64(),"trace_seconds":result.final_time.as_secs_f64()}));
        Ok(())
    };
    let mut flush = |batch: &mut Vec<(Receiver, Mesh)>| -> Result<(), Error> {
        if batch.is_empty() {
            return Ok(());
        }
        let (mut receivers, meshes): (Vec<_>, Vec<_>) = batch.drain(..).unzip();
        if let Some(target) = target {
            let normals = receivers
                .iter_mut()
                .map(|r| std::mem::take(&mut r.normals))
                .collect::<Vec<_>>();
            let uvs = receivers
                .iter_mut()
                .map(|r| std::mem::take(&mut r.uvs))
                .collect::<Vec<_>>();
            use sashiko_lightmap_bake::{ExtraSites, SurfaceCriteria};
            let standard = ExperimentalCriteria::standard();
            let c = recipe
                .experimental_surface_criteria
                .as_ref()
                .unwrap_or(&standard);
            let criteria = SurfaceCriteria {
                direct: c.direct,
                contrast_weight: c.contrast_weight,
                extra_sites: match c.extra_sites {
                    Sites::None => ExtraSites::None,
                    Sites::Uniform => ExtraSites::Uniform,
                    Sites::NormalVariation => ExtraSites::NormalVariation,
                },
                seed_offset: c.seed_offset,
                audit: c.audit,
            };
            let placement_ids: Vec<_> = receivers.iter().map(|r| r.placement).collect();
            let packing = sashiko_lightmap_bake::SurfacePacking {
                mesh_placements: &placement_ids,
                max_raw_bytes: recipe.max_surface_bytes,
                page_bytes: &|size, count| {
                    super::budget_attach::page_bytes(size, count, recipe.bc6h)
                },
            };
            let planning = profiling.then(std::time::Instant::now);
            let mut plan = baker.plan_surface(
                &meshes,
                &normals,
                &uvs,
                recipe.texels_per_metre,
                target,
                recipe.samples,
                criteria,
                packing,
            )?;
            if let (Some(file), Some(begin), Some(t)) = (&profile, planning, baker.take_timing()) {
                profile_row(
                    file,
                    serde_json::json!({
                        "stage":"plan", "wall_s":begin.elapsed().as_secs_f64(),
                        "measure_s":plan.report.measure_time.as_secs_f64(),
                        "layout_s":plan.report.layout_time.as_secs_f64(), "transport":transport_profile(t),
                    }),
                )?;
            }
            if recipe.evaluate {
                for (r, n) in receivers.iter_mut().zip(normals) {
                    r.normals = n;
                }
            } else {
                drop(normals);
            }
            drop(uvs);
            let mut required = 0u64;
            let mut extents = std::collections::BTreeMap::new();
            let mut planned_texels = 0u64;
            for (extent, charts) in plan.layouts() {
                *extents.entry(extent).or_insert(0usize) += 1;
                planned_texels += extent[0] as u64 * extent[1] as u64;
                let placements = charts
                    .map(|mesh| receivers[mesh].placement)
                    .collect::<HashSet<_>>();
                let [pitch, rows] = super::budget_attach::payload_extent(extent, placements.len())?;
                required += (pitch * rows * 16) as u64;
            }
            let total: usize = extents.values().sum();
            eprintln!(
                "Surface error target {target}: planned {required} uncompressed bytes, {total} pages (extent: count): {extents:?}"
            );
            let r = &plan.report;
            target_report = Some(
                serde_json::json!({"target":target,"experimental_criteria":c,"nominal_texels_per_metre":recipe.texels_per_metre,"area_m2_by_density":r.area_by_density,"audit_unmet_area_m2":r.audit_unmet_area,"unmet_area_m2":r.unmet_area,"dimension_limited_area_m2":r.dimension_limited_area,"cuts":r.accepted_cuts,"rotated_charts":r.rotated_charts,"measure_seconds":r.measure_time.as_secs_f64(),"layout_seconds":r.layout_time.as_secs_f64()}),
            );
            let start = std::time::Instant::now();
            let mut completed_texels = 0u64;
            for completed in 1..=total {
                let page = baker
                    .bake_next_surface_page(&mut plan)?
                    .ok_or("missing planned page")?;
                completed_texels += page.size[0] as u64 * page.size[1] as u64;
                store_page(page, &receivers, &meshes, &mut baker)?;
                let remaining = start.elapsed().as_secs_f64()
                    * (planned_texels - completed_texels) as f64
                    / completed_texels as f64;
                eprintln!(
                    "Surface pages {completed}/{total}, estimated remaining surface bake {remaining:.0}s"
                );
            }
        } else {
            let page = budgeted_page(&mut baker, &recipe, &mut receivers, &meshes)?;
            store_page(page, &receivers, &meshes, &mut baker)?;
        }
        Ok(())
    };
    let chunk_faces = if triangle_count <= 16384 { 16384 } else { 8192 };
    for (id, placement) in scene.placements.iter().enumerate() {
        if modes[placement.primitive] != AlphaMode::Opaque
            || recipe.probe_primitives.contains(&placement.primitive)
        {
            continue;
        }
        let source = mesh(
            &store,
            &mut cache,
            scene.primitives[placement.primitive].mesh,
        )?;
        let tr = transform(placement.transform)?;
        let winding = if tr.mirrored() { [0, 2, 1] } else { [0, 1, 2] };
        for (chunk, indices) in source
            .indices
            .as_chunks::<3>()
            .0
            .chunks(chunk_faces)
            .enumerate()
        {
            if pending + indices.len() > 16384 {
                for (r, _) in &mut receivers[measurement_start..] {
                    r.evaluation_stride = pending.div_ceil(512).max(1);
                }
                if target.is_none() {
                    flush(&mut receivers)?;
                }
                measurement_start = receivers.len();
                pending = 0;
            }
            let mut triangles = Vec::new();
            let mut sources = Vec::new();
            let mut uvs = Vec::new();
            let mut normals = Vec::new();
            for (i, tri) in indices.iter().enumerate() {
                let t =
                    winding.map(|k| tr.transform_point(source.vertices[tri[k] as usize].position));
                let [a, b, c] = t.map(Vec3::from);
                if (b - a).cross(c - a).try_normalize().is_none() {
                    zero_area += 1;
                    continue;
                }
                sources.push(u32::try_from(chunk * chunk_faces + i)?);
                triangles.push(t);
                normals.push(winding.map(|k| {
                    Vec3::from(tr.transform_normal(source.vertices[tri[k] as usize].normal))
                        .normalize_or_zero()
                        .into()
                }));
                uvs.push(winding.map(|k| source.vertices[tri[k] as usize].uv));
            }
            if !sources.is_empty() {
                pending += sources.len();
                receivers.push((
                    Receiver {
                        placement: id,
                        evaluation_stride: 1,
                        sources,
                        normals,
                        uvs,
                    },
                    Mesh {
                        triangles,
                        diffuse: [0.; 3],
                        emission: [0.; 3],
                    },
                ));
            }
        }
    }
    for (r, _) in &mut receivers[measurement_start..] {
        r.evaluation_stride = pending.div_ceil(512).max(1);
    }
    flush(&mut receivers)?;
    baker.finish()?;
    if recipe.evaluate {
        fs::write(
            out.join("comparison.json"),
            serde_json::to_vec(&comparisons)?,
        )?;
    }
    fs::write(
        out.join("atlas.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"source":Digest::of(original).to_string(),"transport_triangles":triangle_count,
        "zero_area":zero_area,"samples":recipe.samples,"adaptive":recipe.adaptive.unwrap_or(false),"surface_error_target":target_report,"bc6h":recipe.bc6h,"denoise":recipe.denoise,
        "rough_reflection_lightmaps":recipe.rough_reflection_lightmaps.unwrap_or(true),
        "probe_budget":recipe.probe_budget,"probe_primitives":recipe.probe_primitives,"max_surface_bytes":recipe.max_surface_bytes,"surface_page_bytes":surface_bytes,"pages":pages}),
        )?,
    )?;
    if let (Some(file), Some(start)) = (profile, start) {
        profile_row(
            &file,
            serde_json::json!({"stage":"total","wall_s":start.elapsed().as_secs_f64()}),
        )?;
    }
    fs::rename(out, destination)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Recipe;
    use serde_json::json;

    #[test]
    fn shipped_scene_recipes_use_scene_baker_settings() {
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/renderer-scenes/assets");
        for file in [
            "sponza/bake.json",
            "bistro/bake.json",
            "namaqualand/section-settings.json",
        ] {
            let data = std::fs::read(assets.join(file)).unwrap();
            let value: serde_json::Value = serde_json::from_slice(&data).unwrap();
            let recipe: Recipe = serde_json::from_value(value["lighting_bake"].clone()).unwrap();
            assert_eq!(recipe.samples, 1024);
            assert_eq!(recipe.target(), Some(0.1));
        }
        for name in ["sponza", "bistro", "lucy", "namaqualand"] {
            let bytes = std::fs::read(assets.join(name).join("budget.json")).unwrap();
            let _: Recipe = serde_json::from_slice(&bytes).unwrap();
        }
    }

    #[test]
    fn omitted_surface_settings_use_standard_bake() {
        let standard: Recipe = serde_json::from_value(json!({})).unwrap();
        assert_eq!(
            (
                standard.samples,
                standard.texels_per_metre,
                standard.target()
            ),
            (1024, 4., Some(0.1))
        );
        let custom: Recipe = serde_json::from_value(
            json!({"samples":512,"texels_per_metre":8,"surface_error_target":0.05}),
        )
        .unwrap();
        assert_eq!(
            (custom.samples, custom.texels_per_metre, custom.target()),
            (512, 8., Some(0.05))
        );
    }

    #[test]
    fn omitted_allocation_uses_ten_percent_and_explicit_modes_are_preserved() {
        let mut options = json!({"samples": 2048, "texels_per_metre": 32});
        let target = |options| serde_json::from_value::<Recipe>(options).unwrap().target();
        assert_eq!(target(options.clone()), Some(0.1));
        for adaptive in [true, false] {
            options["adaptive"] = json!(adaptive);
            assert_eq!(target(options.clone()), None);
        }
        options["surface_error_target"] = json!(0.05);
        assert_eq!(target(options), Some(0.05));
    }

    #[test]
    fn surface_compression_defaults_on_and_can_be_disabled() {
        let mut recipe = json!({ "samples": 128, "texels_per_metre": 8 });
        assert!(
            serde_json::from_value::<Recipe>(recipe.clone())
                .unwrap()
                .bc6h
        );
        recipe["bc6h"] = json!(false);
        assert!(!serde_json::from_value::<Recipe>(recipe).unwrap().bc6h);
    }

    #[test]
    fn denoising_defaults_on_independently_of_compression() {
        let recipe = |options| serde_json::from_value::<Recipe>(options).unwrap();
        assert!(recipe(json!({"samples": 128, "texels_per_metre": 8, "bc6h": false})).denoise);
        let raw = recipe(json!({"samples": 128, "texels_per_metre": 8, "denoise": false}));
        assert!(raw.bc6h);
        assert!(!raw.denoise);
    }
}
