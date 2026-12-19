//! Cross-check the rendered bed, collision geometry and subcell water storage.
use super::*;

#[test]
fn cross_tracks_and_renew_shared_tile_edges() -> Result<()> {
    let cook = TerrainCook::new(ravine())?;
    let start = Instant::now();
    let ground = Ground::new(&cook)?;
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
    let (new, delta) = ground.rebuild(&changed.cooked)?;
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
    let ground = Ground::new(&cook)?;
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
