//! Support for the permanent pond mesh. Near triangles refine the same
//! diagonal as their parent, so a bound at every fine vertex also holds
//! in every face interior and at every intermediate geomorph weight.
use super::*;

pub(super) fn include(out: &mut [f32], layout: AtlasLayout, id: TileId, bed: &[TerrainSample]) {
    const N: usize = DETAIL_CELLS as usize + 1;
    const M: usize = OVERVIEW_CELLS as usize;
    const D: usize = DOWNSAMPLE;
    let stride = usize::from(layout.side()) * M + 1;
    let [x0, z0] = id.map(|i| usize::from(i) * M);
    let height = |k: usize| f64::from(bed[k].elevation);
    for z in 0..M {
        for x in 0..M {
            let i = D * (z * N + x);
            let j = (z0 + z) * stride + x0 + x;
            let [a, b, c, d] = [i, i + D, i + D * N, i + D * (N + 1)].map(height);
            let mut below = [0_f64; 2];
            for v in 0..=D {
                for u in 0..=D {
                    let y = height(i + v * N + u);
                    let [s, t] = [u, v].map(|q| q as f64 / D as f64);
                    if u + v <= D {
                        below[0] = below[0].min(y - (a * (1. - s - t) + b * s + c * t));
                    }
                    if u + v >= D {
                        below[1] =
                            below[1].min(y - (d * (s + t - 1.) + b * (1. - t) + c * (1. - s)));
                    }
                }
            }
            let mut lower = |index: usize, y: f64, offset: f64| {
                let low = y + offset;
                let mut v = low as f32;
                if f64::from(v) > low {
                    v = v.next_down();
                }
                out[index] = out[index].min(v);
            };
            for (vertices, delta) in [
                ([(j, a), (j + 1, b), (j + stride, c)], below[0]),
                ([(j + stride + 1, d), (j + 1, b), (j + stride, c)], below[1]),
            ] {
                // Preserve the accepted terrain range at its lower limit.
                let bottom = vertices.iter().any(|(_, y)| y + delta < -100_000.);
                for (k, y) in vertices {
                    lower(k, y, if bottom { -100_000. - y } else { delta });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vertices_in_both_halves_bound_the_floor_on_shared_edges() {
        let layout = AtlasLayout::new([-2; 2], 4).unwrap();
        let g = layout.grid();
        let mut floor = vec![f32::INFINITY; g.sample_count()];
        let fine = layout.window([0; 2], [4; 2]).unwrap();
        let source = |[x, z]: [usize; 2]| {
            TerrainSample::soil(
                -5. + x as f32 * 0.06 - z as f32 * 0.08 + ((x * 13 + z * 17) % 19) as f32 * 0.046,
            )
        };
        for id in g.tiles() {
            let bed = TerrainTile::sample(fine, id, source).unwrap();
            include(&mut floor, layout, id, bed.samples());
        }
        let bound = sashiko_terrain::TerrainSnapshot::from_fn(g, 1, |[x, z]| {
            TerrainSample::soil(floor[z * g.dimensions()[0] + x])
        })
        .unwrap();
        for z in 0..fine.dimensions()[1] {
            for x in 0..fine.dimensions()[0] {
                let at = [x, z];
                let y = bound.height(fine.world(at)).unwrap();
                let delta = source(at).elevation - y;
                assert!((-0.00001..2.).contains(&delta));
            }
        }
    }
}
