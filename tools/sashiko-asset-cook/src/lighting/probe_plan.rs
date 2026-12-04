//! Shared probe cooking and publication for surface bakes and probe-only updates.
use super::*;
use rayon::prelude::*;
use sashiko_asset::scene::{ReflectionCapture, ReflectionCatalog, SceneReflections};
use sashiko_lighting_bake::ProbeBudget;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Budget {
    stored_bytes: u64,
    resident_bytes: u64,
}
impl Default for Budget {
    fn default() -> Self {
        let cap = ProbeBudget::default();
        Self {
            stored_bytes: cap.stored_bytes,
            resident_bytes: cap.resident_bytes,
        }
    }
}
impl Budget {
    fn caps(self) -> ProbeBudget {
        ProbeBudget {
            stored_bytes: self.stored_bytes,
            resident_bytes: self.resident_bytes,
        }
    }
}

pub(super) fn products(
    dir: &Path,
    scene: &ScenePackage,
    settings: &Settings,
    store: &ObjectStore,
    input: &BakeInputs,
) -> Result<(BlobRef, ReflectionCatalog), Error> {
    let probe_backend = match input.backend {
        BakeBackend::VulkanRayQuery => BakeBackend::Auto,
        b => b,
    };
    if settings.reflection_probes.is_none() {
        let material_inputs: Vec<_> = scene.primitives[..input.primitive_count]
            .iter()
            .map(|p| (p.material, p.images[0], p.images[2], p.images[3]))
            .collect();
        let key = Digest::of(&serde_json::to_vec(&(
            "joint-probes-surface-coverage-v2",
            crate::cache::Cache::converter()?,
            input.geometry,
            material_inputs,
            &scene.environment,
            scene.settings.sun_color,
            scene.settings.sun_direction,
            scene.settings.sun_lux,
            scene.settings.sky_color,
            &input.probe_receivers[..input.primitive_count],
            settings.probe_budget,
            &settings.irradiance_probes,
            format!("{probe_backend:?}"),
        ))?);
        return probe_cache::get_or_bake(
            dir,
            "joint",
            key,
            |(d, r): &(BlobRef, ReflectionCatalog)| {
                store.load(d).is_ok()
                    && r.captures
                        .iter()
                        .all(|c| store.load(&c.radiance_depth).is_ok())
            },
            || auto(dir, settings, input, probe_backend),
        );
    }
    let irradiance = settings.irradiance_probes.unwrap_or_default();
    let world = &input.world;
    let light = input.light;
    let probe_receivers = &input.probe_receivers;
    let keys = probe_cache::Keys::new(
        scene,
        settings,
        input.geometry,
        probe_backend,
        input.fallback,
        input.primitive_count,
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
                    spacing: irradiance.spacing_metres,
                    max_depth: irradiance.max_depth,
                    rays_per_probe: 256,
                    sh_order: irradiance.sh_order,
                },
            )?;
            eprintln!("Irradiance probe backend: {:?}", probes.execution().method);
            probes
                .bake_with_receiver_materials(probe_receivers)?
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
        || reflections::bake(dir, scene, settings, store, world, light, input.fallback),
    )?;
    check_budget(settings.probe_budget, diffuse, &reflections)?;
    Ok((diffuse, reflections))
}

fn check_budget(
    budget: Budget,
    diffuse: BlobRef,
    catalog: &ReflectionCatalog,
) -> Result<(), Error> {
    let stored = diffuse.size
        + serde_json::to_vec(catalog)?.len() as u64
        + catalog
            .captures
            .iter()
            .map(|c| c.radiance_depth.size)
            .sum::<u64>();
    let pixels = (diffuse.size - 8) / 16;
    let resident = if pixels > 256 {
        pixels.next_multiple_of(256) * 16
    } else {
        pixels * 16
    } + ProbeBudget::reflection_residency(
        catalog.captures.len(),
        catalog.resident_probes.min(catalog.captures.len()),
    );
    if stored > budget.stored_bytes || resident > budget.resident_bytes {
        return Err(format!(
            "probe layout requires {stored} stored and {resident} resident bytes; limits {} and {}",
            budget.stored_bytes, budget.resident_bytes
        )
        .into());
    }
    eprintln!(
        "Probe budget: {stored} stored bytes, {resident} peak resident bytes, {} reflection captures, {} resident slots",
        catalog.captures.len(),
        catalog.resident_probes
    );
    Ok(())
}

fn auto(
    dir: &Path,
    settings: &Settings,
    input: &BakeInputs,
    backend: BakeBackend,
) -> Result<(BlobRef, ReflectionCatalog), Error> {
    let budget = settings.probe_budget.caps();
    let irradiance = settings.irradiance_probes.unwrap_or_default();
    let world = &input.world;
    let (lo, hi) = input.fallback;
    let extent = (hi - lo).max_element().max(0.01);
    // A visible room must be coverable with the resident set. Derive reach
    // from that set before searching for smaller, local corrections.
    let slots = budget
        .resident_slots(ReflectionProbes::MAX_COUNT + 1, 0)
        .or_else(|| budget.resident_slots(1, 0))
        .unwrap_or(1);
    let coverage_spacing = (extent / (2. * (slots as f32).sqrt())).max(0.5);
    let detail_spacing = (extent / 40.).max(0.5);
    let spacing = (coverage_spacing * detail_spacing).sqrt();
    let limit = (budget.stored_bytes
        / (ReflectionProbes::CAPTURE_BYTES as u64 + ProbeBudget::CAPTURE_RECORD_BYTES as u64))
        .clamp(1, 16384) as usize;
    let policy = ReflectionPlacementSettings {
        method: ReflectionPlacementMethod::Supported,
        spacing,
        capture_height: spacing.min(1.5),
        blend_distance: (spacing * 0.25).min(0.5),
        max_probes: limit,
        ..Default::default()
    };
    let start = std::time::Instant::now();
    let mut seed = world.place_reflection_probes(policy)?;
    let wide = world.place_reflection_probes(ReflectionPlacementSettings {
        spacing: coverage_spacing * 1.5,
        ..policy
    })?;
    seed.extend(wide);
    eprintln!(
        "Probe placement: {} geometric candidates in {:.2}s",
        seed.len(),
        start.elapsed().as_secs_f64()
    );
    let mut ranked = world.ranked_reflection_captures(input.light, spacing, limit, &seed)?;
    eprintln!(
        "Probe placement: {} ranked captures in {:.2}s",
        ranked.len(),
        start.elapsed().as_secs_f64()
    );
    if ranked.is_empty() {
        let fallback = ReflectionProbeDesc {
            position: ((lo + hi) * 0.5).to_array(),
            min: (lo - Vec3::ONE).to_array(),
            max: (hi + Vec3::ONE).to_array(),
            blend_distance: 0.5,
        };
        ranked.push(sashiko_lighting_bake::RankedCapture {
            probe: seed.first().copied().unwrap_or(fallback),
            gain: 0.,
            receivers: Vec::new(),
        });
    }
    let gains: Vec<_> = ranked.iter().map(|p| p.gain).collect();
    let integrate = |spacing, depth| {
        world
            .prepare_probe_bake(
                [input.light],
                ProbeSettings {
                    backend,
                    sh_order: irradiance.sh_order,
                    spacing,
                    max_depth: depth,
                    rays_per_probe: 256,
                },
            )?
            .bake_budgeted(&input.probe_receivers, budget, &gains)
    };
    let (coarse, n_coarse) = integrate(irradiance.spacing_metres, irradiance.max_depth)?;
    let (volume, count, layout) = if settings.irradiance_probes.is_none() {
        let (fine, n_fine) = integrate((extent / 256.).max(0.5), 8)?;
        if world.prefer_finer_volume(&coarse, &fine, input.light)? {
            (fine, n_fine, "fine")
        } else {
            (coarse, n_coarse, "coarse")
        }
    } else {
        (coarse, n_coarse, "authored")
    };
    eprintln!(
        "Probe placement: selected {layout} irradiance grid in {:.2}s",
        start.elapsed().as_secs_f64()
    );
    let resident_probes = budget
        .resident_slots(count, volume.rgba32f().len() as u64)
        .ok_or("invalid planned probe residency")?;
    let mut data = Vec::new();
    volume.write(&mut data)?;
    let diffuse = object(dir, &data)?;
    ranked.truncate(count);
    let mut captures = Vec::with_capacity(ranked.len());
    // Bound the number of in-flight atlases. Indexed collection preserves the
    // placement ranking, and only the caller publishes content-addressed blobs.
    for batch in ranked.chunks_mut(8) {
        let blobs: Result<Vec<_>, String> = batch
            .par_iter()
            .map(|fitted| {
                world
                    .bake_reflection_capture(fitted.probe, input.light)
                    .map_err(|error| error.to_string())
            })
            .collect();
        for (fitted, blob) in batch.iter_mut().zip(blobs?) {
            let p = fitted.probe;
            let reference = object(dir, &blob)?;
            captures.push(ReflectionCapture {
                position: p.position,
                min: p.min,
                max: p.max,
                blend_distance: p.blend_distance,
                receivers: std::mem::take(&mut fitted.receivers),
                radiance_depth: reference,
            });
        }
    }
    let catalog = ReflectionCatalog {
        captures,
        resident_probes,
        blended_probes: 4,
    };
    check_budget(settings.probe_budget, diffuse, &catalog)?;
    Ok((diffuse, catalog))
}

pub(super) fn on_source(
    dir: &Path,
    scene: &ScenePackage,
    settings: &Settings,
    store: &ObjectStore,
    cache: &mut MeshCache,
) -> Result<(BlobRef, SceneReflections), Error> {
    settings.validate(scene.primitives.len())?;
    let transport = transport_geometry(scene, store, cache, None)?;
    let input = BakeInputs::new(scene, settings, store, None, transport)?;
    let (d, r) = products(dir, scene, settings, store, &input)?;
    Ok((d, SceneReflections::Catalog(r)))
}

/// Replace just the probe products. The surface index pins the diffuse object
/// hash, so republish it together with the catalog in the same manifest switch.
pub(crate) fn refresh(dir: &Path, recipe: &Path) -> Result<(), Error> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Recipe {
        lighting_bake: Settings,
    }
    let settings: Recipe = serde_json::from_slice(&fs::read(recipe)?)?;
    let _lock = crate::store::lock(&dir.join("scene-cook.lock"))?;
    let manifest = fs::read(dir.join("scene.json"))?;
    let original = crate::store::read_if_present(&source_record(dir, &manifest))?
        .ok_or("probe refresh needs the original lighting inputs")?;
    let src: ScenePackage = serde_json::from_slice(&original)?;
    let mut scene: ScenePackage = serde_json::from_slice(&manifest)?;
    src.validate()?;
    scene.validate()?;
    let store = ObjectStore::new(dir);
    let baked = scene
        .baked
        .as_mut()
        .ok_or("probe refresh needs existing surface pages")?;
    let old = SurfaceLightmapIndex::from_bytes(&store.load(&baked.index)?)?;
    if old.scenario_count() != 1 {
        return Err("probe refresh requires a single lighting scenario".into());
    }
    (baked.diffuse, baked.reflections) = on_source(
        dir,
        &src,
        &settings.lighting_bake,
        &store,
        &mut MeshCache::new(),
    )?;
    baked.index = object(
        dir,
        &SurfaceLightmapIndex::new(
            old.scenario_count(),
            old.pages().to_vec(),
            baked.diffuse.hash.to_bytes(),
        )?
        .to_bytes(),
    )?;
    publish(dir, &scene, &original)
}

/// Export independent reference receivers and the decoded capture pixels for
/// tools/lightmap/probe_quality.py. The package and baseline must share objects.
pub(crate) fn references(
    dir: &Path,
    previous: &Path,
    output: &Path,
    view: Option<&str>,
    pixel_file: Option<&Path>,
) -> Result<(), Error> {
    #[derive(Deserialize)]
    struct PixelList {
        extent: [u32; 2],
        pixels: Vec<[u32; 2]>,
    }
    let manifest = fs::read(dir.join("scene.json"))?;
    let source = fs::read(source_record(dir, &manifest))?;
    let baseline = fs::read(previous)?;
    let old_source = fs::read(source_record(dir, &baseline))?;
    if source != old_source {
        return Err("reference packages must share original lighting inputs".into());
    }
    let src: ScenePackage = serde_json::from_slice(&source)?;
    src.validate()?;
    let store = ObjectStore::new(dir);
    let transport = transport_geometry(&src, &store, &mut MeshCache::new(), None)?;
    let input = BakeInputs::new(&src, &Settings::default(), &store, None, transport)?;
    let mut sites = Vec::new();
    let mut diagnostic = None;
    let reference = if let Some(name) = view {
        let pose = src.view(name)?;
        let forward = Vec3::from(pose.forward).normalize();
        let right = forward.cross(Vec3::from(pose.up)).normalize();
        let up = right.cross(forward);
        let half = (pose.vertical_fov_degrees.to_radians() * 0.5).tan();
        let selection: PixelList = match pixel_file {
            Some(path) => serde_json::from_slice(&fs::read(path)?)?,
            None => PixelList {
                extent: [64, 36],
                pixels: (0..36).flat_map(|y| (0..64).map(move |x| [x, y])).collect(),
            },
        };
        let [w, h] = selection.extent;
        if w == 0 || h == 0 || selection.pixels.iter().any(|&[x, y]| x >= w || y >= h) {
            return Err("invalid probe reference pixel coordinates".into());
        }
        let half_x = half * w as f32 / h as f32 * if pose.mirror_x { -1. } else { 1. };
        let rays = selection.pixels.iter().copied().map(|[x, y]| {
            let dx = (2. * (x as f32 + 0.5) / w as f32 - 1.) * half_x;
            let dy = (1. - 2. * (y as f32 + 0.5) / h as f32) * half;
            (
                pose.position,
                (forward + dx * right + dy * up).normalize().to_array(),
            )
        });
        let sites = input
            .world
            .probe_references_along_rays(input.light, rays, 1024)?;
        if pixel_file.is_some() {
            let scene: ScenePackage = serde_json::from_slice(&manifest)?;
            let Some(SceneReflections::Catalog(catalog)) = scene.baked.map(|b| b.reflections)
            else {
                return Err("pixel reference needs a reflection catalog".into());
            };
            diagnostic = Some((selection.pixels, catalog));
        }
        sites
    } else {
        input.world.probe_references(input.light, 2048, 1024)?
    };
    for site in reference {
        let r = site.receiver;
        let sp = site.specular;
        let mut record = serde_json::json!({"p":r.position,"n":r.geometric_normal,"v":r.view,"rough":r.roughness,"diffuse":site.diffuse,
        "reflection":std::array::from_fn::<_,3,_>(|i|sp.from_geometry[i]+sp.from_sky[i]),"sky":sp.unobstructed,"response":sp.unit_response});
        if let Some((pixels, catalog)) = &diagnostic {
            record["traced_sky"] = serde_json::json!(sp.from_sky);
            record["sky_mask"] = serde_json::json!(input.world.surface_sky_mask(
                sashiko_lighting_bake::SurfaceSample {
                    position: r.position,
                    normal: r.geometric_normal,
                }
            ));
            record["pixel"] = serde_json::json!(pixels[site.ray_index]);
            record["visible"] = serde_json::json!(
                catalog
                    .captures
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| input
                        .world
                        .receiver_sees_capture(r.position, r.geometric_normal, c.position)
                        .then_some(i))
                    .collect::<Vec<_>>()
            );
        }
        sites.push(record);
    }
    if sites.is_empty() {
        return Err("no valid held-out receivers".into());
    }
    let parent = output.parent().ok_or("invalid reference destination")?;
    let tmp = crate::store::Scratch::new(parent)?;
    for (tag, data) in [("old", baseline), ("new", manifest)] {
        let scene: ScenePackage = serde_json::from_slice(&data)?;
        scene.validate()?;
        let b = scene.baked.ok_or("missing probes")?;
        let SceneReflections::Catalog(c) = b.reflections else {
            return Err("expected capture catalog".into());
        };
        fs::write(
            tmp.0.join(format!("{tag}-diffuse")),
            &**store.load(&b.diffuse)?,
        )?;
        fs::write(tmp.0.join(format!("{tag}.json")), serde_json::to_vec(&c)?)?;
        for capture in &c.captures {
            let dst = tmp.0.join(capture.radiance_depth.hash.to_string());
            if !dst.exists() {
                let obj = store.load(&capture.radiance_depth)?;
                fs::write(dst, ReflectionProbes::decode_capture(&obj)?)?;
            }
        }
    }
    fs::write(tmp.0.join("receivers.json"), serde_json::to_vec(&sites)?)?;
    fs::rename(&tmp.0, output)?;
    Ok(())
}
