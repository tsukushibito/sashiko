use super::support::present;
use super::*;
use sashiko_qa_core::Part;
use serde_json::json;
use std::io::Write;

pub(super) fn part_name(slot: usize) -> String {
    use geometry::{OBJECTS, OUTCROP, STREAM_BED, STRUCTURES, SURROUND, TILES, TRAIL_DEBRIS};
    if slot < TILES.len() {
        return format!("tile-{slot:02}");
    }
    match slot {
        OUTCROP => "bedrock",
        STRUCTURES => "structures",
        SURROUND => "surround",
        STREAM_BED => "stream-bed",
        TRAIL_DEBRIS => "trail-debris",
        i if (OBJECTS - 2..OBJECTS).contains(&i) => {
            ["cedar-trunks", "cedar-crowns"][i + 2 - OBJECTS]
        }
        i if (OBJECTS - 4..OBJECTS - 2).contains(&i) => {
            ["distant-rock", "distant-shrub"][i + 4 - OBJECTS]
        }
        i => geometry::NAMES[i - TILES.len() + 1],
    }
    .to_owned()
}

impl Stage {
    pub(super) fn observation(&self, _n: u32) -> (Vec<Part>, serde_json::Value) {
        let mut parts: Vec<Part> = self
            .objects
            .iter()
            .map(|o| {
                let i = o.motion.expect("stable terrain slot").instance as usize;
                let name = part_name(i);
                Part {
                    token: i as u32 + 1,
                    object: name.clone(),
                    source: "ravine".into(),
                    part: name,
                    lod: None,
                    coverage: o.transform.capture_coverage(),
                    casts_shadow: o.casts_shadow,
                    morph: None,
                }
            })
            .collect();
        if !self.terrain_only {
            for (name, token) in ["river", "pools"].into_iter().zip(geometry::WATER_TOKENS) {
                parts.push(Part {
                    token,
                    object: name.into(),
                    source: "ravine".into(),
                    part: name.into(),
                    lod: None,
                    coverage: 255,
                    casts_shadow: false,
                    morph: None,
                });
            }
        }
        let rain = &self.weather;
        let water = &rain.water;
        let stats = rain.drops.stats();
        let trail = water.wetness(Vec2::new(-4.85, 3.25)).unwrap();
        let p = self.feet;
        let q = self.ground.query([p.x(), p.z()]).unwrap();
        let state = json!({
            "route":self.scene.name(),"clock":self.snapshot.time.weather,"sun":self.sky.direct_lux,
            "lighting":format!("{:?}",self.light),"ddgi":self.probes.is_some(),"wet_gi":self.light==Light::Dynamic,
            "erosion_m3":self.cook.as_ref().map(|c| c.erosion().eroded_m3), "elevation":self.ground.detail.height([-7.,0.]),
            "generation":self.ground.detail.base().generation(),"tiles":self.ground.detail.base().tiles().len(),
            "feet":p.to_array(),"ground":q.elevation,"river_depth":q.river_depth,
            "rain": self.snapshot.background.rain_mm_h,"wind":self.snapshot.background.wind.to_array(),
            "water":water.stored_m3(),"pool":water.pool_m3(),"infiltration":water.balance().infiltration_m3,
            "residual":water.stored_m3()-water.balance().retained_m3(),"runoff":water.balance().runoff_m3,
            "rain_impacts":rain.rain_impacts,"foot_impacts":rain.foot_impacts,"foot_sprays":rain.foot_sprays,
            "basins":water.ponds().len(),"turbidity":water.turbidity(),
            "film":trail.film,"trail_mm":trail.pool_mm,"rings":rain.rings.active_rings(),
            "drops":stats.falling,"splash":stats.splashing,"volume_samples":stats.volume_samples,"secondary":stats.secondary,"rejected":stats.rejected,
            "sound":rain.sound.levels,"rms":rain.sound.rms,"faults":rain.sound.faults(),"device":rain.sound.live(),
        });
        (parts, state)
    }
}

pub(super) fn qa(
    root: &Path,
    assets: &Path,
    mut backend: RuntimeConfig,
    options: &Options,
) -> Result<()> {
    let run = sashiko_qa_core::run_spec(root).map_err(|e| e.to_string())?;
    if run.scenario.game != "terrain-lab"
        || run.api != backend.shader_format().asset_directory()
        || run.technique.is_some()
        || run.occlusion.is_some()
        || run.material_lod.is_some()
    {
        return Err("expected terrain-lab with the selected API and default technique".into());
    }
    let scene = Scene::parse(&run.scenario.route)?;
    if let RuntimeConfig::Vulkan(config) = &mut backend {
        config.window_ray_query = Light::for_scene(scene) != Light::Ibl;
    }
    let (host, renderer, stage) = open(
        assets,
        backend,
        scene,
        run.scenario.extent,
        true,
        options,
        None,
    )?;
    let settings = json!({"tick_hz":60,"shadows":"vsm","atlas_size":4096,"ssr":false,"grid":stage.rt.ground.detail.base().grid().dimensions()});
    let routes = Scene::ALL.map(Scene::name);
    support::serve(root, run, &routes, settings, host, renderer, stage)
}

pub(super) use sashiko::landscape::render::survey_ev;

pub(super) fn shots(
    output: &Path,
    assets: &Path,
    backend: RuntimeConfig,
    scene: Scene,
    options: &Options,
) -> Result<()> {
    let extent = options.extent()?;
    std::fs::create_dir(output)?;
    let (mut host, mut renderer, mut stage) =
        open(assets, backend, scene, extent, false, options, None)?;
    let gallery = options.satoyama.and_then(satoyama::View::gallery_len);
    let frames = if let Some(count) = gallery {
        satoyama::HOLD * count as u32
    } else if stage.grass_demo {
        720
    } else if options.still {
        if stage.steady {
            2 * stage.rt.display_hz
        } else {
            1
        }
    } else if stage.steady {
        10 * stage.rt.display_hz
    } else if scene.storm() {
        241
    } else {
        65
    };
    if options.settle_at.is_some_and(|n| n > frames) {
        return Err("--settle-at exceeds the shot count".into());
    }
    let mut log = if let Some(survey) = options.survey {
        let mut file =
            std::io::BufWriter::new(std::fs::File::create(output.join("survey.ndjson"))?);
        let (parts, _) = stage.observation(0);
        writeln!(
            file,
            "{}",
            json!({
                "display_hz":stage.rt.display_hz,"steady":stage.steady,
                "water_view":format!("{:?}",stage.rt.water_view),
                "ground_style":options.ground_style, "camera":format!("{survey:?}"), "extent":extent, "scene":scene.name(),
                "objects":parts.iter().map(|p| &p.object).collect::<Vec<_>>(),
                "rock_lod":options.rock_lod,
                "rock_instances":stage.rt.ground.rocks.as_ref().map_or(0, |r| r.instances.len()),
                "prop_groups":stage.rt.gi_groups.len(), "warmup":48,
                "auto_exposure":options.auto_exposure,
                "compensation_ev":stage.rt.post.camera(stage.rt.lens.eye.to_array()).settings().compensation_ev,
                "ssr":stage.rt.post.camera(stage.rt.lens.eye.to_array()).settings().ssr > 0.,
                "shadows":format!("{:?}", options.shadows.unwrap_or(Shadows::Vsm)),
            })
        )?;
        Some(file)
    } else {
        None
    };
    let mut audio = std::io::BufWriter::new(std::fs::File::create(output.join("audio.f32"))?);
    let mut grass = if stage.rt.grass.active() {
        Some(std::io::BufWriter::new(std::fs::File::create(
            output.join("grass.ndjson"),
        )?))
    } else {
        None
    };
    let mut tick = 0;
    for n in 1..=frames {
        let next = (n * 60u32).div_ceil(stage.rt.display_hz);
        while tick < next {
            tick += 1;
            stage.update(&mut renderer, tick, false)?;
            for frame in stage.rt.weather.sound.block.iter() {
                for channel in frame {
                    audio.write_all(&channel.to_le_bytes())?;
                }
            }
        }
        if (log.is_some()
            || options.grass_route.is_some()
            || options.grass_demo
            || options.pine.is_some())
            && n == 1
        {
            // Prime shadows, TAA and probes without consuming weather ticks.
            for _ in 0..48 {
                if options.survey.is_some() || options.pine.is_some() {
                    stage.rt.update_ground_pages(&mut renderer)?;
                }
                present(&mut host, &mut renderer, &mut stage, 0, None, |_, _| Ok(()))?;
                stage.rt.tick += 1;
            }
        }
        let save = if gallery.is_some() {
            options.all_frames || n.is_multiple_of(satoyama::HOLD)
        } else if options.still {
            n == frames
        } else {
            options.all_frames
                || options.settle_at == Some(n)
                || (stage.steady && (n == frames || n == stage.rt.display_hz * 5))
                || (stage.grass_demo && matches!(n, 260 | 360 | 480 | 600 | 720))
                || matches!(n, 1 | 17 | 32 | 48 | 65 | 96 | 120 | 168 | 210 | 241)
        };
        present(
            &mut host,
            &mut renderer,
            &mut stage,
            n,
            save.then_some(CapturePlane::DisplayColor),
            |_, capture| save_png(&output.join(format!("{n:03}.png")), capture),
        )?;
        if let Some(file) = &mut grass {
            writeln!(
                file,
                "{}",
                json!({
                    "frame":n,"steps":stage.rt.grass.motion.steps,"leaf_impacts":stage.rt.grass.motion.strikes,
                    "drips":stage.rt.weather.drips,"water":stage.rt.grass.motion.water,
                    "rustle":stage.rt.weather.sound.grass_levels,"faults":stage.rt.weather.sound.faults(),
                    "shadow_triangles":stage.rt.grass.shadow_triangles,"shadow_instances":stage.rt.grass.shadow_instances,
                    "eye":stage.rt.lens.eye.to_array(),"yaw":stage.rt.lens.yaw,"pitch":stage.rt.lens.pitch,
                    "sun":stage.rt.sky.sun.direction.to_array(),
                    "water_view":format!("{:?}",stage.rt.water_view),
                    "cloud_cover":stage.rt.snapshot.background.cloud_cover,
                    "sky_ev":options.sky_exposure.then(|| survey_ev(&stage.rt.sky))
                })
            )?;
        }
        // Make the previous exposure measurement available at every step,
        // including those without PNG output. Timing runs never take this path.
        if !renderer.wait_idle(WAIT)? {
            return Err("display capture did not retire".into());
        }
        if options.settle_at == Some(n) {
            // Repeat presentation, including actual page dispatch and publication,
            // without stepping the camera, weather or audio simulation.
            for elapsed in 1..=120 {
                stage.rt.tick += 1;
                stage.rt.update_ground_pages(&mut renderer)?;
                let capture = options.all_frames || matches!(elapsed, 1 | 10 | 30 | 60 | 120);
                present(
                    &mut host,
                    &mut renderer,
                    &mut stage,
                    n + elapsed,
                    capture.then_some(CapturePlane::DisplayColor),
                    |_, image| save_png(&output.join(format!("hold-{elapsed:03}.png")), image),
                )?;
                if !renderer.wait_idle(WAIT)? {
                    return Err("settled capture did not retire".into());
                }
                if capture && let Some(stats) = stage.rt.ground_page_stats() {
                    println!("hold {elapsed}: {:?}", stats.stream);
                }
            }
            break;
        }
        if let Some(file) = &mut log {
            let stats = stage.rt.weather.drops.stats();
            let ev = if options.auto_exposure {
                renderer
                    .adapted_ev()
                    .ok_or("missing exposure measurement")?
            } else {
                survey_ev(&stage.rt.sky)
            };
            writeln!(
                file,
                "{}",
                json!({
                    "n":n,"tick":tick, "drops":stats.falling,
                    "splashes":stats.splashing,"secondary":stats.secondary,
                    "volume_samples":stats.volume_samples,
                    "hits":stats.hits,"rejected":stats.rejected,
                    "wind":stage.rt.snapshot.background.wind.to_array(),
                    "eye":stage.rt.lens.eye.to_array(), "yaw":stage.rt.lens.yaw,
                    "pitch":stage.rt.lens.pitch, "ev":ev,
                    "clock":stage.rt.snapshot.time.weather,"sun":stage.rt.snapshot.time.solar,
                    "sky_lux":stage.rt.sky.sky_lux,"direct_lux":stage.rt.sky.direct_lux,
                    "light_dir":stage.rt.sky.light_direction.to_array(),
                    "moon":stage.rt.sky.moons[0].direction.to_array(),
                    "lit":stage.rt.sky.moons[0].illuminated,
                    "rain":stage.rt.snapshot.background.rain_mm_h,
                    "pool":stage.rt.weather.water.pool_m3(),
                    "trail_depth":stage.rt.ground.contact([-4.8125,3.5625],stage.rt.weather.water.ponds()).unwrap().1,
                    "residual":stage.rt.weather.water.stored_m3()-stage.rt.weather.water.balance().retained_m3(),
                    "turbidity":stage.rt.weather.water.turbidity(),
                    "foot_impacts":stage.rt.weather.foot_impacts,"foot_sprays":stage.rt.weather.foot_sprays,
                    "rain_impacts":stage.rt.weather.rain_impacts,"feet":stage.feet.to_array(),
                    "rings":stage.rt.weather.rings.active_rings(),
                })
            )?;
        }
    }
    audio.flush()?;
    if let Some(mut file) = log {
        file.flush()?;
    }
    stage.finish(renderer)
}

pub(super) fn save_png(
    path: &Path,
    capture: sashiko_renderer_pbr::WindowCapture<'_>,
) -> Result<()> {
    let srgb = std::array::from_fn::<_, 256, _>(|i| {
        let x = i as f32 / 255.;
        let y = if x <= 0.0031308 {
            x * 12.92
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        };
        (255. * y).round() as u8
    });
    let [w, h] = capture.extent;
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    // A survey can contain thousands of lossless frames.
    encoder.set_compression(png::Compression::Fastest);
    let rgb: Vec<_> = capture
        .bytes
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| p[..3].iter().map(|&x| srgb[x as usize]))
        .collect();
    encoder.write_header()?.write_image_data(&rgb)?;
    Ok(())
}
