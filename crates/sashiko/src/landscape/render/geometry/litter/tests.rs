use super::*;
use crate::landscape::render::decals;
use crate::terrain::{
    DetailLevel, GridSpec, GroundMaterial, GroundRelief, GroundTrack, HydrologyMap, TerrainDetail,
    TerrainGrid, TerrainLayout, TerrainSample, TerrainSnapshot,
};
use std::sync::Arc;

fn hillside() -> Ground {
    let grid = TerrainGrid::try_from(GridSpec {
        origin: [0; 2],
        spacing_mm: 1600,
        tile_cells: 4,
        tiles: [1; 2],
    })
    .unwrap();
    let base =
        TerrainSnapshot::from_fn(grid, 1, |[x, _]| TerrainSample::soil(x as f32 * 0.8)).unwrap();
    let detail = TerrainDetail::sample(
        &base,
        5000,
        |_| DetailLevel::Eighth,
        |p| GroundRelief {
            elevation: 0.5 * p.world[0],
            compaction: 0.,
        },
    )
    .unwrap();
    let drainage = Arc::new(HydrologyMap::build(&base, 1).unwrap());
    let pools = Arc::new(detail.drainage(drainage).unwrap());
    let mut scene = TerrainLayout::default();
    scene.tracks.insert(
        "test".into(),
        GroundTrack {
            path: vec![[3.2, 1.], [3.2, 5.4]],
            radius: 0.9,
            cart: true,
        },
    );
    let materials = std::array::from_fn(|i| GroundMaterial {
        id: i.to_string(),
        name: "Ground".into(),
        width_m: 1.,
        uptake: 0.2,
        capillary: 0.1,
        darkening: 0.25,
        roughness_loss: 0.4,
        film: 0.2,
        normal_scale: 1.,
        albedo: [0.22; 3],
        rule: i as u8,
        weight: 1.,
        moisture: [0., 1.],
        slope: [0., 90.],
        bank: [0., 1.],
        soil: [0., 1.],
        catchment: [0., 1.],
        shade: [0., 1.],
    });
    Ground::build(detail, &scene, &materials, pools, None, None, None).unwrap()
}

fn lift(v: PbrVertex) -> f32 {
    let [x, y, _] = v.position();
    y - 0.5 * x
}

#[test]
fn near_litter_stays_solid_and_distant_coverage_changes_gradually() {
    let lens = Lens::look([0.; 3], [0., 0., -1.]);
    for extent in [[640, 360], [1280, 720], [1920, 1080]] {
        let camera = Camera::new(lens, extent, Some(Vec3::Z));
        let page = |z| TrailPage {
            slot: 0,
            center: Vec3::Z * z,
            radius: 0.5,
        };
        assert_eq!(page(-10.).coverage(&camera), 255);
        let mut last = 255;
        for i in 100..850 {
            let next = page(-0.1 * i as f32).coverage(&camera);
            assert!(next <= last && last - next <= 3);
            last = next;
        }
        assert_eq!(last, 0);
        let behind = page(4.);
        assert_eq!(behind.coverage(&camera), 0);
        assert!(camera.casts(behind.center, behind.radius));
    }
}

#[test]
fn stone_skirts_and_sprays_cross_the_bank_and_leaf_ribs_rest_on_it() -> Result<()> {
    let land = hillside();
    let (at, up) = verge::contact(&land, Vec3::new(3.2, 0., 3.2)).unwrap();
    let mut scatter = Scatter {
        land: &land,
        mesh: &mut Buffer::default(),
    };
    for seed in 0..128 {
        let first = scatter.mesh.vertices.len();
        let shape = Chip::new(seed, 0.);
        let facets = shape.facets as usize;
        scatter.pebble(at, up, seed, shape)?;
        let stone = &scatter.mesh.vertices[first..];
        assert!(lift(stone[0]) > 0.);
        for j in 0..facets {
            assert!(lift(stone[1 + 2 * j]) > 0.);
            assert!(lift(stone[2 + 2 * j]) < 0.);
        }

        let first = scatter.mesh.vertices.len();
        scatter.moss(at, up, seed, 0.14)?;
        let moss = &scatter.mesh.vertices[first..];
        assert!(moss.iter().any(|v| lift(*v) > 0.001));
        for &k in &[0, 1, 2, 3, 4, 7, 8, 11, 12, 13, 14, 15] {
            assert!(lift(moss[k]) < 0.);
        }

        let first = scatter.mesh.vertices.len();
        scatter.leaves(&[Leaf::new(at, up, seed)])?;
        let leaf = &scatter.mesh.vertices[first..];
        assert!(leaf.iter().all(|v| lift(*v) >= -0.0001));
        assert!(leaf.iter().any(|v| lift(*v) < 0.0006));
    }

    // Check the XZ winding even on the chipped bevels. Masking is two-sided,
    // so a reversed triangle can otherwise show up only in the lighting.
    let (triangles, extra) = scatter.mesh.indices.as_chunks::<3>();
    assert!(extra.is_empty());
    for tri in triangles {
        let pos = |i: usize| Vec3::from(scatter.mesh.vertices[tri[i] as usize].position());
        let normal = (pos(1) - pos(0)).cross(pos(2) - pos(0));
        assert!(normal.y() > 0., "flipped or degenerate triangle {tri:?}");
    }
    Ok(())
}

#[test]
fn overlapping_blades_are_pressed_down_and_remain_ordered() -> Result<()> {
    let land = hillside();
    let (at, up) = verge::contact(&land, Vec3::new(3.2, 0., 3.2)).unwrap();
    let mut page = Pages::default();
    let mut scatter = page.at(&land, at);
    let leaf = Leaf::new(at, up, 131);
    scatter.leaves(&[leaf, leaf])?;
    let vertices = &scatter.mesh.vertices;
    let (lower, upper) = vertices.split_at(vertices.len() / 2);
    let center = lower.len() / 6 * 2 + lower.len() / 12;
    assert!(lift(lower[center]) < 0.0005);
    assert!(lift(upper[center]) - lift(lower[center]) >= 0.001);
    Ok(())
}

#[test]
fn loose_contacts_match_the_debris_sites_and_only_project_onto_soil() -> Result<()> {
    let land = hillside();
    let mut expected = vec![];
    verge::clusters(&land, |cluster| {
        cluster.scatter(&land, |at, _, _, kind| {
            if matches!(&kind, Kind::Pebble(chip) if chip.radius >= 0.029)
                || matches!(kind, Kind::Moss { spread } if spread > 0.072)
            {
                expected.push(at.to_array());
            }
            Ok(())
        })
    })?;
    let set = decals::Set::landscape(&land)?;
    assert!(!expected.is_empty());
    let contacts = &set.marks[set.marks.len() - expected.len()..];
    for (mark, center) in contacts.iter().zip(expected) {
        assert_eq!(mark.center, center);
        assert_eq!(mark.receivers, decals::SOIL);
    }
    assert!(set.pack()?.is_some());
    assert_eq!(trail_debris(&land)?.pages.len(), 1);
    Ok(())
}
