use super::*;
use crate::terrain::{
    DetailLevel, GridSpec, GroundRelief, TerrainGrid, TerrainSample, TerrainSnapshot,
};

#[test]
fn gravel_axes_do_not_collapse_on_either_side_of_the_valley() {
    for i in -256..=256 {
        for j in -18..=18 {
            let x = i as f32 * 8.;
            let z = j as f32 * 5.5;
            let [u, v] = grain_chart([x, z]);
            let a = grain_chart([x + 0.5, z]);
            let b = grain_chart([x, z + 0.5]);
            let det = (a[0] - u) * (v - b[1]) - (b[0] - u) * (v - a[1]);
            assert!(det > 0.5 * 0.625_f32.powi(2), "at {x}, {z}: {det}");
        }
    }
}

#[test]
fn coarse_vertices_fans_and_eighth_cells_share_one_chart() -> Result<()> {
    let grid = TerrainGrid::try_from(GridSpec {
        origin: [-3, -4],
        spacing_mm: 375,
        tile_cells: 3,
        tiles: [2, 1],
    })?;
    let base =
        TerrainSnapshot::from_fn(grid, 1, |[i, j]| TerrainSample::soil((i + j) as f32 * 0.2))?;
    let detail = TerrainDetail::sample(
        &base,
        4096,
        |ij| match ij {
            [2, 1] => DetailLevel::Quarter,
            [3, 1] => DetailLevel::Eighth,
            _ => DetailLevel::Base,
        },
        |site| GroundRelief {
            elevation: site.world[0] * site.world[1],
            compaction: 0.,
        },
    )?;
    let chart = Chart::build(&detail)?;
    let get = |i: usize, j: usize| -> [f32; 4] {
        let offset = STRIDE * (i + j * chart.desc.width as usize);
        std::array::from_fn(|k| {
            f32::from_le_bytes(
                chart.data[offset + k * 4..offset + k * 4 + 4]
                    .try_into()
                    .unwrap(),
            )
        })
    };
    assert_eq!(get(0, 0)[2..], [0., 0.]);
    let [w, h] = grid.dimensions();
    for j in 0..h {
        for i in 0..w {
            let [x, z] = grid.world([i, j]);
            let expected = grain_chart([x, z]);
            let p = get(i, j);
            for k in 0..2 {
                assert!((p[k] - expected[k]).abs() < 1e-5);
            }
        }
    }
    let patch = |x, z| {
        let [_, _, u, v] = get(x, z);
        assert!(v as usize >= h);
        (u as usize, v as usize)
    };
    let (a, b) = patch(2, 1);
    let (c, d) = patch(3, 1);
    let (e, f) = patch(4, 1);
    for i in 0..EDGE {
        for k in 0..2 {
            assert!((get(a + 8, b + i)[k] - get(c, d + i)[k]).abs() < 1e-5);
            assert!((get(c + 8, d + i)[k] - get(e, f + i)[k]).abs() < 1e-5);
        }
    }
    Ok(())
}
