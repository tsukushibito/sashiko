//! Cross-check the detailed bed against the untouched hydrology time series.
use super::*;
use sashiko::terrain::TerrainDetail;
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
    let mut weather = water(&cook)?;
    let env = timeline(true)?;
    for n in 1..120 {
        advance(&mut weather, &env, n)?;
    }
    let levels = ground.levels(&weather);
    assert!(levels.iter().all(Option::is_some));
    assert!(ground.contact([-5., 3.], levels).unwrap().1);
    assert!(!ground.contact([-4., 0.], levels).unwrap().1);
    Ok(())
}

fn level(water: &sashiko::environment::water::TerrainWater, k: usize) -> f32 {
    water.map().cells()[k].elevation + water.levels()[k].pool_mm * 0.001
}

#[test]
fn ravine_relief_preserves_water_and_connects_the_reflecting_pools() -> Result<()> {
    let cook = TerrainCook::new(ravine())?;
    let mut original = water(&cook)?;
    let start = Instant::now();
    let mesh = cook.detail(1_600_000)?;
    let elapsed = start.elapsed();
    let grid = mesh.base().grid();
    let count = grid
        .tiles()
        .map(|id| mesh.tile(id).unwrap().triangles().len())
        .sum::<usize>();
    let map = cook.hydrology().unwrap();
    for i in 0..map.cells().len() {
        let p = map.center(i);
        assert!((mesh.height(p).unwrap() - mesh.base().height(p).unwrap()).abs() < 0.00001);
    }
    let start = Instant::now();
    let river = mesh.river();
    let pools = reflecting_pools(&cook).map(Option::unwrap);
    let sheets = pools.map(|i| mesh.basin(map, i).unwrap());
    eprintln!(
        "detail {elapsed:?} ({count} triangles), water {:?} (river {}, pools {:?})",
        start.elapsed(),
        river.triangles().len(),
        sheets.each_ref().map(|s| s.triangles().len())
    );
    let mut detailed = water(&cook)?;
    let env = timeline(true)?;
    let mut max_residual = 0f64;
    let mut coverage = [[0; 2]; 3];
    for tick in 1..=240 {
        advance(&mut original, &env, tick)?;
        advance(&mut detailed, &env, tick)?;
        assert_eq!(original.balance(), detailed.balance());
        assert_eq!(original.levels(), detailed.levels());
        max_residual =
            max_residual.max((detailed.balance().retained_m3() - detailed.stored_m3()).abs());
        if let Some(row) = [16, 119, 240].iter().position(|&t| t == tick) {
            for (i, &k) in pools.iter().enumerate() {
                if detailed.levels()[k].pool_mm > 0.6 {
                    coverage[row][i] =
                        wet_area(&mesh, &sheets[i], map.center(k), level(&detailed, k));
                }
            }
        }
    }
    eprintln!("pool coverage at frames 17,120,241: {coverage:?}, max residual {max_residual:e} m3");
    let [before, peak, after] = coverage;
    for ((dry, wet), later) in before.into_iter().zip(peak).zip(after) {
        assert!(wet > dry && wet > later);
    }
    assert!(max_residual < 1e-6);
    Ok(())
}

fn wet_area(
    mesh: &TerrainDetail,
    sheet: &sashiko::terrain::WaterSheet,
    [x, z]: [f32; 2],
    level: f32,
) -> usize {
    let mut count = 0;
    for j in -50..50 {
        for i in -50..50 {
            let p = [x + i as f32 * 0.05, z + j as f32 * 0.05];
            let hit = mesh.hit(p).unwrap();
            if let Some(y) = sheet.visible_height(hit, level) {
                assert!(hit.ground.elevation < y && y <= level + 1e-6);
                count += 1;
            }
        }
    }
    count
}
