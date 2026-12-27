use crate::{Result, lab::*};
use sashiko::math::{Vec2, Vec3};
use sashiko_world_cook::terrain::TerrainCook;
use serde_json::{Value, json};
use std::time::Instant;

#[cfg(test)]
mod ground;
mod woodland;

pub fn satoyama(
    doc: Option<sashiko_world_cook::terrain::TerrainDocument>,
    sectors: Option<&std::path::Path>,
) -> Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(&woodland::check(doc, sectors)?)?
    );
    Ok(())
}

pub fn run(route: Option<&str>) -> Result<()> {
    let only = route.map(Scene::parse).transpose()?;
    let start = Instant::now();
    let cook = TerrainCook::new(ravine())?;
    let generated = start.elapsed();
    let ground = crate::lab::prepare(&cook)?;
    let setup = start.elapsed();
    let mut rows = Vec::new();
    for scene in Scene::ALL {
        if !only.map_or(scene != Scene::Fixed, |s| s == scene) {
            continue;
        }
        let start = Instant::now();
        let measurements = check(scene, &cook, &ground)?;
        rows.push(json!({"scene":scene.name(),"ms":start.elapsed().as_secs_f64()*1000.,"checks":measurements}));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "generation_ms":generated.as_secs_f64()*1000.,
            "setup_ms":setup.as_secs_f64()*1000.,
            "results":rows,
        }))?
    );
    Ok(())
}

fn check(scene: Scene, cook: &TerrainCook, ground: &Ground) -> Result<Value> {
    let surface = cook.surface();
    let grid = surface.grid();
    if scene.storm() {
        return storm(cook, ground);
    }
    match scene {
        Scene::Generation => {
            let repeat = TerrainCook::new(ravine())?;
            let mut low = f32::MAX;
            let mut high = f32::MIN;
            let mut stream = 0;
            for (a, b) in surface.tiles().iter().zip(repeat.surface().tiles()) {
                assert_eq!(a.samples(), b.samples());
                for q in a.samples() {
                    low = low.min(q.elevation);
                    high = high.max(q.elevation);
                    stream += usize::from(q.river_depth > 0.);
                }
            }
            assert!(high - low > 20. && stream > 1000);
            let mut manual = ravine();
            manual.rivers.as_mut().unwrap().min_catchment_m2 = None;
            let manual = TerrainCook::new(manual)?;
            let mut extra = 0;
            let mut close = 0;
            let [w, h] = grid.dimensions();
            for j in 0..h {
                for i in 0..w {
                    let at = [i, j];
                    if surface.vertex(at).river_depth > 0.
                        && manual.surface().vertex(at).river_depth == 0.
                    {
                        extra += 1;
                        let [x, z] = grid.world(at);
                        if x > -10. && x < -3. && z.abs() < 10. {
                            close += 1;
                        }
                    }
                }
            }
            assert!(
                extra > 100 && close == 0,
                "branch placement {extra} / {close}"
            );
            Ok(
                json!({"heights":[low,high],"stream_samples":stream,"auto_samples":extra,"near_trail":close}),
            )
        }
        Scene::Erosion => {
            let e = cook.erosion();
            assert!(
                e.eroded_m3 > 0.
                    && e.deposited_m3 > 0.
                    && e.slumped_m3 > 0.
                    && e.residual_m3.abs() < 1e-6
            );
            Ok(
                json!({"eroded_m3":e.eroded_m3,"deposited_m3":e.deposited_m3,
                "slumped_m3":e.slumped_m3,"residual_m3":e.residual_m3}),
            )
        }
        Scene::Edit => {
            let path = [[-14., 2.], [-14., 3.], [-13., 4.]];
            for b in Brush::ALL {
                let stroke = b.draw(cook, 3, &path, 1.1, 0.4)?;
                let d = cook.document().apply(&[stroke])?;
                d.validate()?;
                assert!(!b.name().is_empty());
                if matches!(b, Brush::Road | Brush::River) {
                    assert!(b.draw(cook, 3, &path[..1], 1.1, 0.4).is_err());
                    let c = cook.update(d)?;
                    assert!(!c.changes.samples.is_empty());
                    if b == Brush::River {
                        assert!(c.cooked.surface().query(path[1]).unwrap().river_depth > 0.2);
                    }
                }
            }
            let modified = cook.apply(&[mound()])?;
            let p = [-7., 0.];
            let (changed, detail_changes) = crate::lab::rebuild(ground, &modified.cooked)?;
            let dh = changed.feet(p)?.y() - ground.feet(p)?.y();
            assert!((dh - 1.25).abs() < 0.001, "height change {dh}");
            let undo = modified.cooked.update(ravine())?;
            for (a, b) in surface.tiles().iter().zip(undo.cooked.surface().tiles()) {
                assert_eq!(a.samples(), b.samples());
            }
            Ok(
                json!({"rise_m":dh,"recomputed":modified.recomputed,"replaced":detail_changes.collision}),
            )
        }
        Scene::Seam => {
            let [w, h] = grid.dimensions();
            let mut rays = 0;
            let mut worst = 0f32;
            // Include transition fans, fine edge vertices and the midpoints
            // between them. Sample each shared edge only once.
            const STEPS: usize = 16;
            let step = grid.spacing() / STEPS as f32;
            let [x0, z0] = grid.world([0, 0]);
            for z in 0..=(h - 1) * STEPS {
                let shared = z % (grid.cells() * STEPS) == 0;
                let stride = if shared { 1 } else { grid.cells() * STEPS };
                for x in (0..=(w - 1) * STEPS).step_by(stride) {
                    let p = [x0 + x as f32 * step, z0 + z as f32 * step];
                    let Some(y) = ground.ray(Vec3::new(p[0], 256., p[1]), -Vec3::Y * 512.) else {
                        return Err(format!("missing shared edge at {p:?}").into());
                    };
                    worst = worst.max((ground.detail.height(p).unwrap() - y.y()).abs());
                    rays += 1;
                }
            }
            assert!(worst < 0.0002, "ray mismatch {worst}");
            Ok(json!({"vertices":rays,"max_error_m":worst}))
        }
        Scene::Walk => {
            let mut feet = ground.feet([-4.5, 0.])?;
            let mut depth = 0f32;
            let mut gap = 0f32;
            for _ in 0..180 {
                feet = ground.walk(feet, Vec3::X * 0.056);
                let q = ground.query([feet.x(), feet.z()]).unwrap();
                depth = depth.max(q.river_depth);
                gap = gap.max((feet.y() - q.elevation).abs());
            }
            assert!(
                feet.x() > 3. && depth > 0.1 && gap < 0.05,
                "ford {feet:?} {depth} {gap}"
            );
            Ok(json!({"end_x_m":feet.x(),"depth_m":depth,"max_foot_gap_m":gap}))
        }
        _ => unreachable!(),
    }
}

fn storm(cook: &TerrainCook, ground: &Ground) -> Result<Value> {
    // Two repeatable probes on the trail. Nothing in the simulation or
    // rendering selects depressions by camera or by these locations.
    let beds = [[-4.8125, 3.5625], [-4.75, -5.25]].map(|p| {
        let k = ground.pools.at(ground.detail.hit(p).unwrap()).unwrap();
        let c = &ground.pools.pools()[k as usize];
        (c.center, c.bottom, c.spill, k)
    });
    assert_ne!(beds[0].3, beds[1].3);
    let env = timeline(true)?;
    let mut rain = water(cook, ground)?;
    let mut peak = 0f64;
    let mut puddle = 0f32;
    let mut stored = 0f64;
    let mut error = 0f64;
    let mut contacts = [0u32; 2];
    let mut resume = water(cook, ground)?;
    for tick in 1..=240 {
        let snapshot = advance(&mut rain, &env, tick)?;
        if tick == 84 {
            let save = serde_json::to_vec(rain.checkpoint())?;
            resume.restore(&serde_json::from_slice(&save)?)?;
            let changed = cook.apply(&[mound()])?.cooked;
            let mut edited = water(&changed, &crate::lab::prepare(&changed)?)?;
            edited.transfer_from(&rain)?;
            assert!((edited.stored_m3() - rain.stored_m3()).abs() < 1e-7);
        } else if tick > 84 {
            advance(&mut resume, &env, tick)?;
            assert_eq!(resume.balance(), rain.balance());
            assert_eq!(resume.ponds(), rain.ponds());
            assert_eq!(resume.turbidity(), rain.turbidity());
        }
        let p = rain.wetness(Vec2::new(-4.85, 3.25)).unwrap();
        peak = peak.max(rain.pool_m3());
        puddle = puddle.max(p.pool_mm);
        stored = stored.max(rain.stored_m3());
        error = error.max((rain.balance().retained_m3() - rain.stored_m3()).abs());
        if tick == 95 {
            assert!(snapshot.sample(Vec3::ZERO).ambience(1.).rain > 0.9 && p.film > 0.8);
        }
        if tick == 119 {
            let levels = rain.ponds();
            // The same drainage cell can have exposed soil and a puddle.
            for ([x, z], _, _, _) in beds {
                for j in -12..=12 {
                    for i in -12..=12 {
                        let p = [x + i as f32 * 0.125, z + j as f32 * 0.125];
                        let (y, depth) = ground.contact(p, levels).unwrap();
                        let target = Vec3::new(p[0], y, p[1]);
                        let v = Vec3::new(0.025, 0.12, 0.016);
                        let hit = ground
                            .impact(target + v, target - v, levels)
                            .ok_or("rain missed terrain or pool")?;
                        assert!(
                            (hit - target).length() < 0.0002,
                            "impact {hit:?} vs {target:?}"
                        );
                        if depth > 0. {
                            assert!(ground.detail.height(p).unwrap() < y);
                        } else {
                            assert_eq!(ground.detail.height(p).unwrap(), y);
                        }
                        contacts[usize::from(depth > 0.)] += 1;
                    }
                }
            }
            assert!(contacts.into_iter().all(|count| count > 0));
        }
    }
    assert_eq!(resume.checkpoint(), rain.checkpoint());
    let b = rain.balance();
    assert!(
        puddle > 2. && rain.wetness(Vec2::new(-4.85, 3.25)).unwrap().pool_mm < 0.01,
        "trail {puddle} mm"
    );
    assert!(b.runoff_m3 > 0. && b.stream_inflow_m3 > 0. && peak > 0. && error < 1e-6);
    assert!(
        rain.stored_m3() < stored * 0.5,
        "remaining / peak m³ {} / {stored} (pools {} m³)",
        rain.stored_m3(),
        rain.pool_m3()
    );
    Ok(
        json!({"reflecting_basins":beds,"peak_stored_m3":stored,"peak_pools_m3":peak,"trail_pool_mm":puddle,
        "stored_m3":rain.stored_m3(),"residual_m3":error,"balance":b,
        "soil_pool_contacts":contacts}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registered_routes() {
        use std::path::Path;
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap();
        let project = toml::from_str::<toml::Value>(&read("sashiko.toml")).unwrap();
        let routes = project["qa"]["scenarios"].as_table().unwrap();
        let presets = project["profile"]["presets"].as_table().unwrap();
        assert_eq!(routes.len(), 8);
        assert_eq!(presets.len(), Scene::ALL.len() + 4);
        for (name, scene) in [
            ("terrain-close", Scene::Rain),
            ("terrain-close-gi", Scene::Gi),
        ] {
            let profile =
                toml::from_str::<toml::Value>(&read(presets[name].as_str().unwrap())).unwrap();
            let args: Vec<_> = profile["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            assert_eq!(
                args,
                ["--scene", scene.name(), "--bare-ground", "--camera", "7"]
            );
        }
        for (name, scene) in [
            ("terrain-ground", Scene::Rain),
            ("terrain-ground-gi", Scene::Gi),
        ] {
            let profile =
                toml::from_str::<toml::Value>(&read(presets[name].as_str().unwrap())).unwrap();
            assert_eq!(profile["args"][1].as_str(), Some(scene.name()));
            assert_eq!(profile["args"][2].as_str(), Some("--terrain-only"));
        }
        for s in Scene::ALL {
            let name = s.name();
            let profile =
                toml::from_str::<toml::Value>(&read(presets[name].as_str().unwrap())).unwrap();
            assert_eq!(profile["args"][1].as_str(), Some(name));
            if s == Scene::Fixed {
                continue;
            }
            let qa =
                toml::from_str::<sashiko_qa_core::Scenario>(&read(routes[name].as_str().unwrap()))
                    .unwrap();
            qa.validate().unwrap();
            assert_eq!(qa.game, "terrain-lab");
            assert_eq!(qa.route, name);
            assert_eq!(qa.end(), if s.storm() { 241 } else { 65 });
            assert_eq!(qa.save.last().unwrap()[1], qa.end());
        }
    }
    #[test]
    fn ravine_scenarios() {
        run(None).unwrap();
    }
}
