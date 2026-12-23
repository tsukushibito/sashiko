//! Split the authored detail triangles once, at preparation. Shared edge
//! positions stay bit-identical across the two materials and the shadow pass.
use super::*;
use crate::terrain::{BedrockMap, BedrockSample, Geology, RockInstance, RockKind, TerrainDetail};

// The prototype carries relative height in its local chart. The atlas adds
// a constant per-placement bias without a second set of instance data.
pub(super) const BINS: u8 = 16;
pub(super) fn chart(p: Vec3) -> [f32; 2] {
    [0.5, 0.5 - p.y() * (0.45 * BINS as f32)]
}

pub(super) fn site(rock: &RockInstance) -> [u8; 2] {
    // A gravel fan can contain dozens of clasts in one geology sample.
    // Exposed flakes and darker worn chips travel together. Preserve the
    // catchment's moisture bias even when the gravel is moved or decimated.
    let mut age = rock.weathering;
    if rock.kind == RockKind::Scree {
        let chips = rock.id.wrapping_mul(0x9e3779b97f4a7c15);
        age += (chips >> 56) as f32 * (0.51 / 255.) - 0.17;
    }
    [age, rock.wetness].map(|v| (v * BINS as f32).min((BINS - 1) as f32) as u8)
}

pub(super) fn shell_controls(cell: [u8; 2], p: Vec3) -> [f32; 2] {
    let uv = chart(p);
    std::array::from_fn(|i| (cell[i] as f32 + uv[i]) / BINS as f32)
}

pub(in crate::landscape::render) fn map(ground: TerrainSurface<'_>) -> Option<&BedrockMap> {
    ground
        .rocks
        .filter(|r| r.mineral_surface)
        .and(ground.bedrock)
}

fn reserved(s: BedrockSample) -> bool {
    s.bank > 0.3 || s.protection > 0.1 || (s.road > 0.2 && s.slope_rad < 0.65)
}

fn grade(s: BedrockSample) -> f32 {
    if s.geology == Geology::Sandstone || reserved(s) {
        return 0.;
    }
    // Small bumps in the soil must not seed a full metre of crushed
    // stone. Reserve the apron for a real cut or exposed steep slope.
    let slope = ((s.slope_rad - 0.60) * 2.37).clamp(0., 1.);
    let natural = slope + (1. - slope) * s.exposure * (0.22 + 0.42 * slope);
    if s.geology != Geology::Granite {
        return natural;
    }
    // A graded face can be shallower than the undisturbed hillside.
    // Let deep excavations expose the host rock, but keep their floor,
    // protected areas and compacted carriageway covered.
    let cut = ((-s.earthwork_m - 0.35) * 0.5).clamp(0., 1.);
    let flank = ((s.slope_rad - 0.29) * 2.3).clamp(0., 1.);
    natural.max(s.exposure * cut * flank * (1. - s.road))
}

const EXPOSED: f32 = 0.33;

pub(super) fn exposed(face: [BedrockSample; 3]) -> bool {
    face.into_iter().any(|s| grade(s) > EXPOSED) && !face.into_iter().all(reserved)
}

/// Values above one represent an increasingly thick sediment mantle.
pub(super) fn controls(s: BedrockSample) -> [f32; 2] {
    let coat = ((0.83 - grade(s)) / (0.83 - EXPOSED)).clamp(0., 1.);
    let age = s.weathering + coat * (2. - s.weathering);
    [age.min(2.), s.wetness]
}

/// One uninterrupted apron across all tiles. Both material passes evaluate
/// the same gravel on the first two rings (the incident triangle and the
/// filter support of the chart). Further out, fade into the local biome.
/// The two chamfer sweeps are linear in lattice area, even for a solid cliff.
pub(in crate::landscape::render) fn apron(map: &BedrockMap, contacts: &[u8]) -> Vec<u8> {
    let grid = map.grid();
    let [w, h] = grid.dimensions();
    apron_region(
        grid,
        [0; 2],
        [w, h],
        |p| map.nearest(grid.world(p)).unwrap(),
        |[x, z]| contacts.get(z * w + x) == Some(&255),
    )
}

/// The largest possible run including both transition rings is < 5 m.
/// Cooking a rectangle with an extra border reproduces the full distance
/// field on its interior, without allocating it for the rest of the map.
pub(in crate::landscape::render) fn apron_region(
    grid: crate::terrain::TerrainGrid,
    [x0, z0]: [usize; 2],
    [w, h]: [usize; 2],
    samples: impl Fn([usize; 2]) -> BedrockSample,
    contact: impl Fn([usize; 2]) -> bool,
) -> Vec<u8> {
    let coords = |i: usize| [x0 + i % w, z0 + i / w];
    let site = |i: usize| samples(coords(i));
    let mut distance = (0..w * h)
        .map(|i| {
            let s = site(i);
            if grade(s) > EXPOSED {
                0_u16
            } else if s.bank > 0.27 && s.protection <= 0.05 && s.road <= 0.18 {
                // Deposited granite continues above the current waterline.
                // Fade from the shoulder of the channel, including dry bends.
                16
            } else if contact(coords(i)) {
                // Also put coarse fragments at the foot of an isolated
                // boulder. Unlike a material boundary, no full ring is needed.
                18
            } else {
                u16::MAX
            }
        })
        .collect::<Vec<_>>();
    for reverse in [false, true] {
        let at = |i| if reverse { w * h - 1 - i } else { i };
        for i in 0..w * h {
            let mut d = distance[at(i)];
            if !i.is_multiple_of(w) {
                d = d.min(distance[at(i - 1)].saturating_add(10));
            }
            if i >= w {
                d = d.min(distance[at(i - w)].saturating_add(10));
                if !i.is_multiple_of(w) {
                    d = d.min(distance[at(i - w - 1)].saturating_add(14));
                }
                if i % w + 1 < w {
                    d = d.min(distance[at(i - w + 1)].saturating_add(14));
                }
            }
            distance[at(i)] = d;
        }
    }
    distance
        .into_iter()
        .enumerate()
        .map(|(i, d)| {
            let s = site(i);
            let [x, z] = grid.world(coords(i));
            let lobe = (x * 0.72 + z * 0.49 + 1.7 * (z * 0.5 - x * 0.14).sin()).sin();
            let run = 0.88
                + 0.48 * lobe
                + 1.37 * s.deposited_m.min(1.)
                + 0.29 * s.wetness
                + 0.56 * s.curvature.clamp(0., 1.);
            let t = (1. - (f32::from(d) - 20.) * grid.spacing() / (run * 10.)).clamp(0., 1.);
            let guard = if reserved(s) {
                // Even a reserved vertex can belong to the mineral pass on
                // one side of an edge. Preserve its chart on that first ring
                // and give roads and protected sites their original colour beyond.
                let fade = ((f32::from(d) - 14.) / 10.).clamp(0., 1.);
                (s.road.max(s.protection) * 1.4).min(1.) * fade
            } else {
                0.
            };
            (255. * t * t * (3. - 2. * t) * (1. - guard) + 0.5) as u8
        })
        .collect()
}

pub(super) fn indirect(ground: TerrainSurface<'_>, xz: [f32; 2], rgb: [f32; 3]) -> [f32; 3] {
    let Some(site) = map(ground).and_then(|m| m.nearest(xz)) else {
        return rgb;
    };
    let w = ((grade(site) - 0.26) * 2.65).clamp(0., 1.);
    std::array::from_fn(|k| rgb[k] + w * ([0.257, 0.25, 0.235][k] - rgb[k]))
}

pub(super) fn partition(
    detail: &TerrainDetail,
    ids: &[TileId],
    map: &BedrockMap,
    patch: &mut Buffer,
    stone: &mut Buffer,
) -> Result<()> {
    let mut offset = 0;
    let mut kept = 0;
    for &id in ids {
        let mesh = detail.tile(id).ok_or("missing rock face")?;
        let sites = mesh
            .vertices()
            .iter()
            .map(|p| map.nearest([p.x(), p.z()]).ok_or("missing rock sample"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut remap = vec![u32::MAX; sites.len()];
        for &face in mesh.triangles() {
            // Include all triangles incident to an exposed vertex. The
            // outside edge is then made entirely of buried vertices.
            if !exposed(face.map(|i| sites[i as usize])) {
                patch.indices[kept..kept + 3].copy_from_slice(&face.map(|i| i + offset));
                kept += 3;
                continue;
            }
            for i in face.map(|i| i as usize) {
                if remap[i] == u32::MAX {
                    let sample = sites[i];
                    remap[i] = u32::try_from(stone.vertices.len())?;
                    stone.add(mesh.vertices()[i], mesh.normals()[i], controls(sample))?;
                }
                stone.indices.push(remap[i]);
            }
        }
        offset += u32::try_from(sites.len())?;
    }
    patch.indices.truncate(kept);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{
        DetailLevel, GridSpec, GroundRelief, TerrainGrid, TerrainSample, TerrainSnapshot,
    };

    fn positions(buffer: &Buffer) -> Vec<[[u8; 12]; 3]> {
        buffer
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                t.map(|i| {
                    buffer.vertices[i as usize].encode()[..12]
                        .try_into()
                        .unwrap()
                })
            })
            .collect()
    }

    #[test]
    fn displacement_and_winding_survive_material_and_detail_seams() -> Result<()> {
        let grid = TerrainGrid::try_from(GridSpec {
            origin: [-4, -4],
            spacing_mm: 500,
            tile_cells: 4,
            tiles: [2, 1],
        })?;
        let surface = TerrainSnapshot::from_fn(grid, 1, |[x, _]| TerrainSample::soil(x as f32))?;
        let detail = TerrainDetail::sample(
            &surface,
            5000,
            |[x, z]| {
                if x == 3 && z == 2 {
                    DetailLevel::Quarter
                } else {
                    DetailLevel::Base
                }
            },
            |p| GroundRelief {
                elevation: p.world[0] * 2. + 4.,
                compaction: 0.,
            },
        )?;
        let tiles = grid
            .tiles()
            .map(|id| {
                let [x, _] = grid.tile_origin(id);
                (0..25)
                    .map(|i| BedrockSample {
                        geology: Geology::Granite,
                        exposure: if x + i % 5 >= 4 { 1. } else { 0. },
                        joint_azimuth_rad: 0.,
                        joint_spacing_m: 1.,
                        weathering: 0.4,
                        eroded_m: 0.,
                        deposited_m: 0.,
                        slope_rad: if x + i % 5 >= 4 { 0.9 } else { 0. },
                        curvature: 0.,
                        catchment_m2: 0.,
                        wetness: 0.,
                        earthwork_m: 0.,
                        road: 0.,
                        bank: 0.,
                        protection: 0.,
                    })
                    .collect()
            })
            .collect();
        let strata = BedrockMap::from_tiles(grid, tiles)?;
        let mut flank = strata.nearest(grid.world([4, 1])).unwrap();
        flank.slope_rad = 0.57;
        assert!(grade(flank) < EXPOSED);
        flank.earthwork_m = -5.;
        assert!(grade(flank) > EXPOSED);
        assert!(controls(flank)[0] < 1.);
        for covered in [
            BedrockSample { road: 1., ..flank },
            BedrockSample { bank: 0.7, ..flank },
            BedrockSample {
                protection: 1.,
                ..flank
            },
            BedrockSample {
                slope_rad: 0.13,
                ..flank
            },
            BedrockSample {
                geology: Geology::Alluvium,
                ..flank
            },
        ] {
            assert!(grade(covered) < EXPOSED);
        }
        let talus = apron(&strata, &[]);
        assert_eq!(&talus[2..6], &[255; 4]);
        assert!(talus[0] < talus[1] && talus[1] < talus[2]);
        let mut contact = vec![0; grid.sample_count()];
        contact[0] = 255;
        let loose = apron(&strata, &contact);
        assert_eq!(loose[0], 255);
        assert!(loose[1] >= talus[1]);
        // Isolate a river over a gentle bed. Deposits reach both banks,
        // respect a crossing and use the same mask in a regional cook.
        let wash = |p: [usize; 2]| {
            let mut s = strata.nearest(grid.world(p)).unwrap();
            s.exposure = 0.;
            s.slope_rad = 0.;
            s.bank = f32::from(p[0] == 4);
            s.road = f32::from(p[1] == 2);
            s.protection = f32::from(p[1] == 3);
            s
        };
        let bank = apron_region(grid, [0; 2], grid.dimensions(), wash, |_| false);
        assert_eq!(bank[4], 255);
        assert!(bank[3] > 0 && bank[5] > 0);
        let w = grid.dimensions()[0];
        assert_eq!(bank[w * 2 + 4], 0);
        assert_eq!(bank[w * 3 + 4], 0);
        let local = apron_region(grid, [2, 0], [5, 5], wash, |_| false);
        for row in 0..5 {
            assert_eq!(
                &local[5 * row..5 * row + 5],
                &bank[w * row + 2..w * row + 7]
            );
        }
        let ids = [[0, 0], [1, 0]];
        let (mut soil, _) = patch(&detail, &ids)?;
        let mut expected = positions(&soil);
        let mut rocks = Buffer::default();
        partition(&detail, &ids, &strata, &mut soil, &mut rocks)?;
        assert!(!rocks.indices.is_empty() && !soil.indices.is_empty());
        let mut actual = positions(&soil);
        actual.extend(positions(&rocks));
        expected.sort_unstable();
        actual.sort_unstable();
        assert_eq!(expected, actual);
        Ok(())
    }
}
