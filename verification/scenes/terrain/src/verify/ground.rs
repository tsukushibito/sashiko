//! Cross-check the rendered bed, collision geometry and subcell water storage.
use super::*;

#[test]
fn cross_tracks_and_renew_shared_tile_edges() -> Result<()> {
    let cook = TerrainCook::new(ravine())?;
    let start = Instant::now();
    let ground = crate::lab::prepare(&cook)?;
    eprintln!("ground setup {:?}", start.elapsed());
    for (x, z, n, step) in [(-5.65, 0., 55, 0.055), (-4.5, 0., 180, 0.056)] {
        let mut feet = ground.feet([x, z])?;
        let mut gap = 0f32;
        let mut jump = 0f32;
        let mut wear = 0f32;
        for _ in 0..n {
            let prev = feet;
            feet = ground.walk(feet, Vec3::X * step);
            let s = ground.detail.sample_at([feet.x(), feet.z()]).unwrap();
            gap = gap.max((feet.y() - s.elevation).abs());
            jump = jump.max((feet.y() - prev.y()).abs());
            wear = wear.max(s.compaction);
        }
        eprintln!(
            "walk {x} to {:?}: max foot error {gap}, jump {jump}, compaction {wear}",
            feet
        );
        assert!(gap < 0.05 && jump < 0.05 && wear > 0.7);
    }
    let changed = cook.apply(&[mound()])?;
    let start = Instant::now();
    let (new, delta) = crate::lab::rebuild(&ground, &changed.cooked)?;
    eprintln!(
        "boundary edit {:?}, collision {:?}",
        start.elapsed(),
        delta.collision
    );
    assert!((new.feet([-7., 0.])?.y() - ground.feet([-7., 0.])?.y()) > 0.5);
    let mut weather = water(&cook, &ground)?;
    let env = timeline(true)?;
    for n in 1..120 {
        advance(&mut weather, &env, n)?;
    }
    let levels = weather.ponds();
    assert!(ground.contact([-4.8125, 3.5625], levels).unwrap().1 > 0.);
    assert!(ground.contact([-4., 0.], levels).unwrap().1 == 0.);
    Ok(())
}

#[test]
fn ravine_relief_preserves_samples_and_exposes_more_than_two_water_bodies() -> Result<()> {
    let cook = TerrainCook::new(ravine())?;
    let ground = crate::lab::prepare(&cook)?;
    let mut rain = water(&cook, &ground)?;
    let map = cook.hydrology().unwrap();
    for i in 0..map.cells().len() {
        let p = map.center(i);
        assert!(
            (ground.detail.height(p).unwrap() - ground.detail.base().height(p).unwrap()).abs()
                < 0.00001
        );
    }
    let env = timeline(true)?;
    let mut coverage = [0; 3];
    for tick in 1..=240 {
        advance(&mut rain, &env, tick)?;
        if let Some(row) = [16, 119, 240].iter().position(|&t| t == tick) {
            for c in ground.pools.pools() {
                let (y, h) = ground.contact(c.center, rain.ponds()).unwrap();
                if h > 0.0006 {
                    coverage[row] += 1;
                    assert!((y - h - ground.detail.height(c.center).unwrap()).abs() < 0.00001);
                }
            }
        }
    }
    let [dry, wet, later] = coverage;
    assert!(wet > 100 && wet > dry && wet > later, "{coverage:?}");
    Ok(())
}

#[test]
fn subcell_storage_is_conservative_and_camera_independent() -> Result<()> {
    let cook = TerrainCook::new(ravine())?;
    let detail = cook.detail(1_600_000)?;
    let net = std::sync::Arc::new(detail.drainage(cook.hydrology().unwrap().clone())?);
    let env = timeline(true)?;
    let create =
        || sashiko::environment::water::TerrainWater::detailed(net.clone(), [1; 32], 0, STEP);
    let mut water = create()?;
    let mut control = create()?;
    let mut peak = 0.;
    let mut max_cover = 0.;
    let mut stains = 0;
    let dry = net.channel_coverage().iter().sum::<f32>();
    assert!(net.channel_coverage().iter().any(|&v| v > 0. && v < 1.));
    for tick in 1..=240 {
        advance(&mut water, &env, tick)?;
        advance(&mut control, &env, tick)?;
        let residual = water.balance().retained_m3() - water.stored_m3();
        assert!(residual.abs() < 1e-6, "{tick}: {residual}");
        // Survey the entire watershed in one run. The other never asks
        // for a contact, a GI image, or a shoreline before the last tick.
        if ![1, 119, 167, 210, 240].contains(&tick) {
            continue;
        }
        let mut active = 0;
        let mut road = 0;
        let mut covered = 0.;
        for (b, s) in net.pools().iter().zip(water.ponds()) {
            let [x, z] = b.center;
            assert!(s.damp_line_m >= s.level_m && s.damp_line_m <= b.spill);
            assert!((0. ..=1.).contains(&s.stain) && (0. ..=1.).contains(&s.turbidity));
            if s.level_m > b.bottom + 0.0006 {
                active += 1;
                if x < -3. && x > -8. && z.abs() < 15. {
                    road += 1;
                }
            } else if s.stain > 0.05 && s.damp_line_m > b.bottom + 0.005 && tick == 210 {
                stains += 1;
            }
        }
        for s in water.soil_water() {
            assert!((0. ..=1.).contains(&s.coverage) && (0. ..=1.).contains(&s.saturation));
            assert!((0. ..=0.32).contains(&s.film_mm) && s.standing_mm >= 0.);
            covered += s.coverage;
        }
        match tick {
            1 => assert_eq!(covered, dry),
            119 => {
                peak = water.turbidity();
                max_cover = covered;
                assert!(active > 100 && road > 10 && peak > 0.5 && covered > dry);
            }
            240 => assert!(water.turbidity() < peak && covered < max_cover && road == 0),
            _ => (),
        }
    }
    assert!(stains > 10);
    assert_eq!(water.checkpoint(), control.checkpoint());
    Ok(())
}

#[test]
fn published_ravine_restores_the_bed_and_water_without_a_recipe() -> Result<()> {
    use sashiko::landscape::{TerrainAsset, TerrainRuntime};
    use sashiko_world_review_core::terrain::TerrainReview;
    let root = std::env::temp_dir().join(format!("sashiko-ravine-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    let mut review = TerrainReview::open(&root, ravine)?;
    let original = crate::lab::prepare(review.cook())?;
    let first = review.publish()?;
    let package = root.join("world");
    assert!(TerrainAsset::open(&package, 1000).is_err());
    let asset = TerrainAsset::open(&package, 1_600_000)?;
    assert_eq!(first.revision, asset.revision);
    let restored = TerrainRuntime::new(&asset)?;
    for id in original.detail.base().grid().tiles() {
        assert_eq!(original.detail.tile(id), restored.detail.tile(id));
    }
    assert_eq!(original.pools.encode(), restored.pools.encode());
    assert_eq!(original.feet([-4.5, 0.])?, restored.feet([-4.5, 0.])?);
    let mut live = water(review.cook(), &original)?;
    let mut loaded = restored.water(asset.document.to_bytes(), STEP)?;
    let env = timeline(true)?;
    for n in 1..=160 {
        advance(&mut live, &env, n)?;
        advance(&mut loaded, &env, n)?;
    }
    assert_eq!(live.checkpoint(), loaded.checkpoint());
    let before = review.data().base;
    let op = Brush::Lower.draw(review.cook(), 3, &[[32., 0.]], 36., 0.5)?;
    assert!(
        review
            .edit(&[op])
            .unwrap_err()
            .to_string()
            .contains("terrain detail triangle budget")
    );
    assert_eq!(review.data().base, before);
    let op = Brush::Grass.draw(review.cook(), 3, &[[-7., 0.]], 2.4, 0.5)?;
    let changes = review.edit(&[op])?;
    assert!(changes.collision.is_empty() && changes.drainage.is_empty());
    let (next, _) = crate::lab::rebuild(&original, review.cook())?;
    assert!(std::sync::Arc::ptr_eq(&original.physics, &next.physics));
    assert!(std::sync::Arc::ptr_eq(&original.pools, &next.pools));
    let full = TerrainCook::new(review.cook().document().clone())?;
    assert_eq!(next.detail.base().tiles(), full.surface().tiles());
    std::fs::remove_dir_all(&root)?;
    Ok(())
}

#[test]
fn trunks_block_walking_but_not_ground_queries_or_herbs() -> Result<()> {
    let mut source = ravine();
    let xz = [-3.5, 0.];
    for (id, asset, trunk) in [(1, "sugi", 0.24), (2, "fern", 0.)] {
        source.scene.plants.push(sashiko::terrain::Plant {
            id,
            asset: asset.to_owned(),
            trunk,
            xz: if id == 1 { xz } else { [-4.7, 0.] },
            yaw: 0.,
            scale: 1.,
        });
    }
    let ground = crate::lab::prepare(&TerrainCook::new(source.clone())?)?;
    let soil = ground.feet(xz)?;
    let hit = ground.ray(soil + Vec3::Y * 2., Vec3::Y * (-4.)).unwrap();
    assert!((hit.y() - soil.y()).abs() < 0.04);
    let walk = |g: &sashiko::landscape::TerrainRuntime| -> Result<f32> {
        let mut feet = g.feet([-5.6, 0.])?;
        for _ in 0..44 {
            feet = g.walk(feet, Vec3::X * 0.05);
            if g.scene.plants.len() == 2 {
                let radial = (feet.x() - xz[0]).hypot(feet.z() - xz[1]);
                assert!(radial > 0.45, "capsule entered trunk: {feet:?}");
            }
        }
        Ok(feet.x())
    };
    let stop = walk(&ground)?;
    assert!(stop > -4.45 && stop < -3.7, "stopped at {stop}");
    source.scene.plants.remove(0);
    let (cleared, delta) = crate::lab::rebuild(&ground, &TerrainCook::new(source)?)?;
    assert!(delta.collision.is_empty());
    assert!(walk(&cleared)? > -3.55);
    Ok(())
}
