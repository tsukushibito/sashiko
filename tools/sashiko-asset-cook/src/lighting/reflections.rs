use super::*;
use rayon::prelude::*;
use sashiko_asset::scene::{ReflectionCapture, ReflectionCatalog};
use sashiko_lighting_bake::RankedCapture;

pub(super) fn bake(
    dir: &Path,
    scene: &ScenePackage,
    settings: &Settings,
    store: &ObjectStore,
    input: &BakeInputs,
) -> Result<ReflectionCatalog, Error> {
    let world = &input.world;
    let light = input.light;
    let probes = if let Some(b) = scene
        .baked
        .as_ref()
        .filter(|_| settings.reflection_probes.is_none())
    {
        match &b.reflections {
            sashiko_asset::scene::SceneReflections::Atlas(blob) => {
                ReflectionProbes::from_bytes(&store.load(blob)?)?
                    .probes()
                    .to_vec()
            }
            sashiko_asset::scene::SceneReflections::Catalog(c) => c
                .captures
                .iter()
                .map(|p| ReflectionProbeDesc {
                    position: p.position,
                    min: p.min,
                    max: p.max,
                    blend_distance: p.blend_distance,
                })
                .collect(),
        }
    } else {
        let defaults = ReflectionPlacement::default();
        let policy = settings.reflection_probes.as_ref().unwrap_or(&defaults);
        let observers: Vec<_> = scene.settings.views.values().map(|v| v.position).collect();
        let placement = policy.settings(&observers);
        let mut probes = world.place_reflection_probes(placement)?;
        if probes.is_empty() && policy.method == ReflectionPlacementMethod::Supported {
            return Err("no supported reflection captures; check spacing and capture height, or use remedy for scenes without floors".into());
        }
        // Stratified directions across each landmark camera; the generic library
        // accepts arbitrary observations and does not depend on a particular scene.
        let rays = |width, height| {
            scene.settings.views.values().flat_map(move |view| {
                let forward = Vec3::from(view.forward).normalize_or_zero();
                let right = forward.cross(Vec3::from(view.up)).normalize_or_zero();
                let up = right.cross(forward);
                let half_height = (0.5 * view.vertical_fov_degrees.to_radians()).tan();
                (0..height).flat_map(move |y| {
                    (0..width).map(move |x| {
                        let dx =
                            (2. * (x as f32 + 0.5) / width as f32 - 1.) * half_height * 16. / 9.;
                        let dy = (1. - 2. * (y as f32 + 0.5) / height as f32) * half_height;
                        (view.position, (forward + dx * right + dy * up).to_array())
                    })
                })
            })
        };
        if policy.method == ReflectionPlacementMethod::Supported {
            world.refine_reflection_receivers(
                &mut probes,
                placement.spacing,
                placement.max_probes,
                rays(32, 24),
            )?;
        }
        if policy.repair && !probes.is_empty() {
            let quality = world.repair_reflection_placement(&mut probes, placement, light)?;
            eprintln!(
                "Reflection placement: {} captures, {:?}, held-out mean RGB error {:.5} -> {:.5}",
                probes.len(),
                quality.decision,
                quality.before.mean_rgb_error,
                quality.after.mean_rgb_error
            );
            if policy.method == ReflectionPlacementMethod::Supported {
                let replaced = world.fit_reflection_receivers(
                    &mut probes,
                    placement.spacing,
                    policy.blended_probes,
                    light,
                    rays(56, 36),
                )?;
                eprintln!(
                    "Reflection receiver fit: replaced {replaced} of {} captures",
                    probes.len()
                );
            }
        }
        probes
    };
    let probes = if probes.is_empty() {
        let (lo, hi) = input.fallback;
        vec![ReflectionProbeDesc {
            min: (lo - Vec3::ONE).to_array(),
            max: (hi + Vec3::ONE).to_array(),
            position: ((lo + hi) * 0.5).to_array(),
            blend_distance: 1.,
        }]
    } else {
        probes
    };
    let previous = scene.baked.as_ref().and_then(|b| match &b.reflections {
        sashiko_asset::scene::SceneReflections::Catalog(c) => {
            Some((c.resident_probes, c.blended_probes))
        }
        _ => None,
    });
    let (resident_probes, blended_probes) = settings
        .reflection_probes
        .as_ref()
        .map(|p| (p.resident_probes, p.blended_probes))
        .or(previous)
        .unwrap_or((ReflectionProbes::MAX_COUNT, 4));
    if !(1..=ReflectionProbes::MAX_COUNT).contains(&resident_probes)
        || !(1..=4).contains(&blended_probes)
    {
        return Err("resident_probes must be 1..32 and blended_probes must be 1..4".into());
    }
    let mut ranked: Vec<_> = probes
        .into_iter()
        .map(|probe| RankedCapture {
            probe,
            gain: 0.,
            receivers: Vec::new(),
        })
        .collect();
    let captures = bake_ranked(dir, input, &mut ranked)?;
    Ok(ReflectionCatalog {
        resident_probes,
        blended_probes,
        captures,
    })
}

pub(super) fn bake_ranked(
    dir: &Path,
    input: &BakeInputs,
    ranked: &mut [RankedCapture],
) -> Result<Vec<ReflectionCapture>, Error> {
    #[cfg(feature = "bake-vulkan")]
    let mut gpu = if matches!(
        input.backend,
        BakeBackend::Auto | BakeBackend::Vulkan | BakeBackend::VulkanRayQuery
    ) {
        match sashiko_lighting_bake::ReflectionTracer::prepare(&input.world, input.light) {
            Ok(None) if input.backend == BakeBackend::VulkanRayQuery => {
                return Err("reflection ray queries unavailable".into());
            }
            Ok(tracer) => tracer,
            Err(error) if input.backend == BakeBackend::Auto => {
                eprintln!("Reflection ray query initialization: {error}");
                None
            }
            Err(error) => return Err(error),
        }
    } else {
        None
    };
    let mut captures = Vec::with_capacity(ranked.len());
    // Bound the readbacks and atlases in flight and retain placement order.
    for batch in ranked.chunks_mut(8) {
        let cpu = || -> Result<Vec<_>, String> {
            batch
                .par_iter()
                .map(|fitted| {
                    input
                        .world
                        .bake_reflection_capture(fitted.probe, input.light)
                        .map_err(|error| error.to_string())
                })
                .collect()
        };
        #[cfg(feature = "bake-vulkan")]
        let blobs = match &mut gpu {
            Some(tracer) => {
                let readbacks = batch
                    .iter()
                    .map(|p| tracer.capture(p.probe))
                    .collect::<Result<Vec<_>, _>>()?;
                readbacks
                    .into_par_iter()
                    .map(|capture| capture.encode())
                    .collect::<Result<Vec<_>, _>>()?
            }
            None => cpu()?,
        };
        #[cfg(not(feature = "bake-vulkan"))]
        let blobs = cpu()?;
        let references = blobs
            .par_iter()
            .map(|blob| object(dir, blob).map_err(|error| error.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        for (fitted, reference) in batch.iter_mut().zip(references) {
            let p = fitted.probe;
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
    #[cfg(feature = "bake-vulkan")]
    if let Some(tracer) = gpu {
        tracer.finish()?;
    }
    Ok(captures)
}
