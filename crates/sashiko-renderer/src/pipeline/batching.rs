//! Sort opaque objects in coarse view-depth bands. Within the resulting
//! camera and shadow lists only adjacent matching model draws are merged.
use super::{Transform, pbr};
use pbr::Draw::{self, Instanced};

// In meters. Group geometry within each band to avoid trading most of the
// instancing benefit for exact depth order. Ties follow the authored order.
const BAND_WIDTH: f64 = 24.;

// Use the nearest corner, even for a large object straddling the camera.
// Project in f64 so the intermediate offsets cover the full f32 world range.
fn nearest(origin: [f32; 3], direction: [f64; 3], bounds: pbr::Bounds) -> f64 {
    (0..3)
        .map(|i| {
            let coord = if direction[i] >= 0. {
                bounds.min()[i]
            } else {
                bounds.max()[i]
            };
            (f64::from(coord) - f64::from(origin[i])) * direction[i]
        })
        .sum()
}

fn depth_band(origin: [f32; 3], direction: [f64; 3], bounds: pbr::Bounds) -> u32 {
    (nearest(origin, direction, bounds) / BAND_WIDTH) as u32
}

// Distant cutouts in a shared atlas cover few pixels each. Keep the
// ordinary 24 m bands up close, then double their width with distance so
// instancing one grove is inexpensive even across a long sight line.
fn atlas_band(band: u32) -> u32 {
    if band < 4 { band } else { 1 << band.ilog2() }
}

// A directional light has no eye. Preserve the sign on both sides of the
// world origin, and start at the corner closest to the sun.
fn sun_band(to_sun: [f64; 3], bounds: pbr::Bounds) -> i64 {
    (nearest([0.; 3], to_sun.map(|d| -d), bounds) / BAND_WIDTH).floor() as i64
}

#[derive(Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct ShadowKey {
    band: i64,
    masked: bool,
    material: super::MaterialHandle,
    mesh: Option<crate::mesh::MeshHandle>,
    first_index: u32,
    source: usize,
    pub slot: usize,
}

impl ShadowKey {
    pub fn new(
        view: &super::PreparedView,
        bounds: Option<pbr::Bounds>,
        draw: &super::Draw,
        masked: bool,
        (source, mesh): (usize, Option<crate::mesh::MeshHandle>),
        slot: usize,
    ) -> Self {
        Self {
            band: bounds.map_or(i64::MAX, |b| sun_band(view.sun_direction, b)),
            masked,
            material: draw.material,
            mesh,
            first_index: draw.mesh.first_index,
            source,
            slot,
        }
    }
}

#[derive(Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct OpaqueKey {
    band: u32,
    geometry: Option<(super::MaterialHandle, Option<crate::mesh::MeshHandle>, u32)>,
    pub index: usize,
}

impl OpaqueKey {
    pub fn new(
        view: &super::PreparedView,
        bounds: Option<pbr::Bounds>,
        draw: &super::Draw,
        mesh: Option<crate::mesh::MeshHandle>,
        index: usize,
    ) -> Self {
        let band = bounds.map_or(u32::MAX, |b| {
            let band = depth_band(view.sort_origin, view.sort_direction, b);
            if draw.transform.as_ref().is_some_and(Transform::uses_atlas) {
                atlas_band(band)
            } else {
                band
            }
        });
        Self {
            band,
            geometry: bounds.map(|_| (draw.material, mesh, draw.mesh.first_index)),
            index,
        }
    }
}

fn single(draw: &Draw) -> Option<(pbr::IndexedDraw, u32)> {
    match *draw {
        Instanced {
            geometry,
            first_transform,
            instance_count: 1,
        } => Some((geometry, first_transform)),
        _ => None,
    }
}

pub(super) fn merge(draws: &mut Vec<Draw>, transforms: &mut Vec<Transform>, limit: usize) {
    let mut read = 0;
    let mut write = 0;
    while read < draws.len() {
        let first = read;
        read += 1;
        let Some((geometry, start)) = single(&draws[first]) else {
            if write != first {
                draws[write] = draws[first];
            }
            write += 1;
            continue;
        };
        let mut contiguous = true;
        while let Some((next, index)) = draws.get(read).and_then(single) {
            if next != geometry {
                break;
            }
            contiguous &= index as usize == start as usize + (read - first);
            read += 1;
        }
        let len = read - first;
        // Reuse the original range whenever possible. Visibility gaps and
        // transforms shared by several materials can leave a disjoint run.
        let first_transform = if contiguous {
            start
        } else if len <= limit - transforms.len() {
            let offset = transforms.len() as u32;
            for draw in &draws[first..read] {
                let (_, index) = single(draw).expect("grouped model draw");
                transforms.push(transforms[index as usize]);
            }
            offset
        } else {
            // Never resize the prepared table or drop output to create a batch.
            if first != write {
                draws.copy_within(first..read, write);
            }
            write += len;
            continue;
        };
        // SceneLimits bounds the table by u32. Batch::record splits the range
        // at descriptor page boundaries, using at most one command per input.
        draws[write] = Instanced {
            geometry,
            first_transform,
            instance_count: len as u32,
        };
        write += 1;
    }
    draws.truncate(write);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_renderer_core::graph::{BufferDesc, GraphPool};

    #[test]
    fn distant_atlas_instances_group_without_changing_near_depth_bands() {
        assert_eq!(
            [0, 1, 2, 3, 4, 7, 8, 15, 16].map(atlas_band),
            [0, 1, 2, 3, 4, 4, 8, 8, 16]
        );
        assert_eq!(atlas_band(u32::MAX), 1 << 31);
    }

    #[test]
    fn light_order_keeps_signed_bands_and_uses_the_sunward_corner() {
        let bounds = pbr::Bounds::new([-30., -2., 0.], [52., 5., 4.]).unwrap();
        assert_eq!(sun_band([1., 0., 0.], bounds), -3);
        assert_eq!(sun_band([-1., 0., 0.], bounds), -2);
        assert_eq!(sun_band([0., -1., 0.], bounds), -1);
    }

    #[test]
    fn depth_uses_the_nearest_projected_corner_relative_to_the_eye() {
        let bounds = pbr::Bounds::new([50., -500., -2.], [110., 100., 5.]).unwrap();
        // The far side and a large lateral offset must not push the draw back.
        assert_eq!(depth_band([4., 0., 0.], [1., 0., 0.], bounds), 1);
        assert_eq!(depth_band([162., 0., 0.], [-1., 0., 0.], bounds), 2);
        assert_eq!(depth_band([100., 0., 0.], [1., 0., 0.], bounds), 0);
        // (50 - 0) * 0.6 + (5 - 0) * -0.8 = 26 metres.
        assert_eq!(depth_band([0.; 3], [0.6, 0., -0.8], bounds), 1);
    }

    fn mesh() -> pbr::IndexedDraw {
        let mut pool = GraphPool::new(Default::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        pbr::IndexedDraw {
            vertices: graph.buffer("vertices", BufferDesc { size: 144 }).unwrap(),
            indices: graph.buffer("indices", BufferDesc { size: 24 }).unwrap(),
            material: 0,
            first_index: 0,
            index_count: 3,
        }
    }

    fn instances(draw: Draw, transforms: &[Transform]) -> &[Transform] {
        let Instanced {
            first_transform,
            instance_count,
            ..
        } = draw
        else {
            panic!("model draw")
        };
        &transforms[first_transform as usize..(first_transform + instance_count) as usize]
    }

    #[test]
    fn contiguous_runs_do_not_require_spare_capacity_or_cross_batch_boundaries() {
        let g = mesh();
        let mut draws = vec![
            Draw::model(g, 1023),
            Draw::model(g, 1024),
            Draw::model(pbr::IndexedDraw { material: 1, ..g }, 0),
            Draw::model(
                pbr::IndexedDraw {
                    first_index: 3,
                    ..g
                },
                1,
            ),
            Draw::WorldSpaceIndexed(g),
            Draw::model(g, 2),
        ];
        let mut table = vec![Transform::IDENTITY; 1025];
        merge(&mut draws, &mut table, 1025);
        assert_eq!(draws.len(), 5);
        assert_eq!(instances(draws[0], &table).len(), 2);
        assert_eq!(draws[0].command_count(), 2);
        assert!(matches!(draws[3], Draw::WorldSpaceIndexed(_)));
        assert_eq!(table.len(), 1025);
    }

    #[test]
    fn visibility_gaps_repack_in_order_or_leave_the_original_draws_intact() {
        let g = mesh();
        let moved = Transform::new([[1., 0., 0., 2.], [0., 1., 0., 0.], [0., 0., 1., 0.]]).unwrap();
        for limit in [3, 5] {
            let mut table = Vec::with_capacity(limit);
            table.extend([Transform::IDENTITY, moved]);
            let base = table.as_ptr();
            let mut draws = vec![Draw::model(g, 1), Draw::model(g, 0), Draw::model(g, 1)];
            merge(&mut draws, &mut table, limit);
            assert_eq!(draws.len(), if limit == 5 { 1 } else { 3 });
            assert_eq!(base, table.as_ptr());
            let ordered: Vec<_> = draws
                .iter()
                .flat_map(|&d| instances(d, &table))
                .copied()
                .collect();
            assert_eq!(ordered, [moved, Transform::IDENTITY, moved]);
            assert_eq!(&table[..2], &[Transform::IDENTITY, moved]);
        }
    }
}
