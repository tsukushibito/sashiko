use super::*;
use crate::terrain::{GridSpec, ProbeSite, TerrainGrid};

#[test]
fn landscape_sky_preserves_illuminance_and_changes_color_with_clouds() {
    let lux = 13_000.;
    let radiance = |color| {
        let DdgiSky::UpperHemisphere(rgb) = ProbeCoverage::Landscape.sky(lux, color) else {
            panic!("sky light must require an unobstructed upward ray");
        };
        rgb
    };
    let [r, g, b] = radiance([0.57, 0.71, 1.]);
    assert!(r < g && g < b);
    assert!(((0.2126 * r + 0.7152 * g + 0.0722 * b) * std::f32::consts::PI - lux).abs() < 0.01);
    let [r, g, b] = radiance([1.; 3]);
    assert_eq!([r, g], [b; 2]);
}

#[test]
fn tracked_probes_keep_receivers_and_trees_beyond_the_authored_site() -> Result<()> {
    let grid = TerrainGrid::try_from(GridSpec {
        origin: [-320, -240],
        spacing_mm: 1600,
        tile_cells: 32,
        tiles: [20, 20],
    })?;
    let mut scene = Rays {
        bounds: grid.bounds(),
        probes: Some(ProbeSite {
            min: [-8., -2., -15.],
            max: [28., 13., 24.],
            counts: [12, 5, 12],
            updates: 80,
        }),
        ..Default::default()
    };
    let bank = Vec3::new(-247., -6., 406.);
    let [x, z] = grid.lattice([bank.x(), bank.z()]).map(|v| v as usize);

    let ([columns, rows], _) = scene.receiver_grid(grid);
    assert!(!columns.contains(&x) && !rows.contains(&z));
    assert!(scene.includes_tree(Vec3::ZERO, 4.));
    assert!(!scene.includes_tree(bank, 4.));
    let (site, far) = scene.probe_layout();
    assert_eq!(far, None);
    let local = scene.tracking()?;
    assert_eq!((local.probes(), local.updates()), (720, 80));

    scene.coverage = ProbeCoverage::Landscape;
    assert_eq!(scene.receiver_grid(grid), ([0..640, 0..640], 1));
    assert!(scene.includes_tree(bank, 4.));
    let (near, far) = scene.probe_layout();
    let scale = far.expect("two tracked levels") as f32;
    for axis in 0..3 {
        let width = site.max[axis] - site.min[axis];
        let focused = near.max[axis] - near.min[axis];
        assert!((near.min[axis] + near.max[axis] - site.min[axis] - site.max[axis]).abs() < 1e-5);
        assert!((focused - 0.8 * width).abs() < 1e-5);
        assert!((focused * scale - 4. * width).abs() < 1e-4);
    }
    let tracked = scene.tracking()?;
    assert_eq!((tracked.probes(), tracked.updates()), (1440, 160));
    Ok(())
}

#[test]
fn dense_resident_fields_reduce_resolution_without_clipping_the_last_cell() -> Result<()> {
    let grid = TerrainGrid::try_from(GridSpec {
        origin: [0; 2],
        spacing_mm: 500,
        tile_cells: 257,
        tiles: [7, 5],
    })?;
    let scene = Rays {
        bounds: grid.bounds(),
        coverage: ProbeCoverage::Landscape,
        ..Default::default()
    };
    let ([columns, rows], step) = scene.receiver_grid(grid);
    assert_eq!((columns, rows, step), (0..1799, 0..1285, 3));
    Ok(())
}
