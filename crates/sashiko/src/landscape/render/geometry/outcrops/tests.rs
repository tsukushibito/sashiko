use super::*;
use crate::terrain::{RockLibrary, RockMaterial, RockMesh};
use std::sync::Arc;

fn rock(id: u64, z: f32) -> RockInstance {
    RockInstance {
        id,
        owner: [0; 2],
        parent: None,
        prototype: 0,
        kind: RockKind::Wall,
        pose: RockPose {
            center: Vec3::new(0., 0., z),
            size: Vec3::new(1., 1., 1.),
            yaw: 0.,
            tilt: 0.,
        },
        weathering: 0.74,
        wetness: 0.18,
    }
}

fn field() -> RockField {
    let mesh = RockMesh {
        positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
        triangles: vec![[0, 1, 2]],
    };
    let texels = vec![128; 4 * (64 * 64 * 4 - 1) / 3];
    let library = RockLibrary {
        prototypes: vec![RockPrototype {
            lods: [mesh.clone(), mesh.clone(), mesh.clone()],
            error: [0., 0.04, 0.12],
            collision: mesh.clone(),
            indirect: mesh,
        }],
        material: Arc::new(RockMaterial {
            edge: 64,
            period_m: 2.56,
            color: texels.clone(),
            relief: texels.clone(),
            weather: texels,
        }),
    };
    RockField {
        library: Arc::new(library),
        mineral_surface: true,
        instances: vec![rock(1, -5.), rock(2, -12.4), rock(3, -63.), rock(4, 5.)],
    }
}

#[test]
fn atlas_controls_preserve_position_normal_and_token() -> Result<()> {
    let mut r = rock(1, -13.);
    r.pose.size = Vec3::new(12., 3.25, 6.25);
    r.pose.yaw = -0.38;
    r.pose.tilt = 0.17;
    r.weathering = 1.;
    r.wetness = 0.;
    let transform = site_transform(&r, true, true)?;
    let p = Vec3::new(0.33, -0.45, 0.06);
    assert!(
        (Vec3::from(transform.transform_point(p.to_array())) - r.pose.point(p)).length() < 0.00001
    );
    let normal = Vec3::from(transform.transform_normal(p.to_array())).normalize_or_zero();
    assert!((normal - r.pose.normal(p)).length() < 0.00001);
    let plain = site_transform(&r, false, true)?;
    assert_eq!(plain.with_atlas_tile(AtlasTile::new(16, 15, 0)?), transform);
    Ok(())
}

#[test]
fn swept_caster_keeps_occluders_behind_the_eye_and_rejects_unrelated_rocks() {
    let lens = Lens::look([0.; 3], [0., 0., -1.]);
    for sun in [
        Vec3::Z,
        Vec3::X,
        Vec3::Y,
        Vec3::new(-1., 0.4, -0.3).normalize_or_zero(),
    ] {
        let view = Camera::new(lens, [1920, 1080], Some(sun), None);
        for d in [1., 10., 48.] {
            for p in [Vec3::new(0., 0., -d), Vec3::new(-0.87 * d, 0.36 * d, -d)] {
                assert!(view.depth(p, 0.001).is_some());
                for t in [0., 30., 150.] {
                    assert!(view.casts(p + sun * t, 0.001));
                }
            }
        }
        assert!(!view.casts(-sun * 110., 2.));
    }
    let camera = Camera::new(lens, [1920, 1080], Some(Vec3::Z), None);
    assert!(camera.depth(Vec3::Z * 4., 1.).is_none());
    assert!(camera.casts(Vec3::Z * 4., 1.));
    assert!(!camera.casts(Vec3::X * 99., 2.));
    assert!(camera.depth(Vec3::Z, 3.).is_some());
}

#[test]
fn three_meshes_cover_four_placements_and_one_shadow_per_transition() -> Result<()> {
    let f = field();
    f.library.validate()?;
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 3,
        retired_mesh_versions: 3,
    })?;
    let mut materials = Materials::default();
    let material = materials.create_pbr(ir::Material::dielectric(), &[])?;
    let mut set = Outcrops::default().edited(&mut meshes, Some(&f), material, false)?;
    let lens = Lens::look([0.; 3], [0., 0., -1.]);
    let first = set.draw(lens, [1920, 1080], Some(Vec3::Z), &[]);
    assert_eq!(first.iter().filter(|p| p.camera_visible).count(), 3);
    assert_eq!(set.counts.transitions, 0);
    let lens = Lens::look([0., 0., -2.5], [0., 0., -4.]);
    let draws = set.draw(lens, [1920, 1080], Some(Vec3::Z), &[]);
    assert_eq!(draws.iter().filter(|p| p.camera_visible).count(), 4);
    assert_eq!(draws.iter().filter(|p| p.casts_shadow).count(), 4);
    assert_eq!(draws.iter().filter(|p| !p.camera_visible).count(), 1);
    assert_eq!(set.counts.transitions, 1);
    assert_eq!(set.counts.camera, [2, 1, 1]);
    let capacity = set.visible.capacity();
    for _ in 0..4 {
        let draws = set.draw(lens, [1920, 1080], Some(Vec3::Z), &[]);
        assert_eq!(draws.iter().filter(|p| p.casts_shadow).count(), 4);
    }
    assert_eq!(set.counts.transitions, 0);
    assert_eq!(set.counts.camera, [2, 0, 1]);
    assert!(set.force_lod(Some(3)).is_err());
    for i in 0..3 {
        set.force_lod(Some(i))?;
        set.draw(lens, [1280, 720], None, &[]);
        assert_eq!(set.counts.camera[usize::from(i)], 3);
        assert_eq!(set.counts.shadows, 0);
        assert_eq!(set.visible.capacity(), capacity);
    }
    set.release(&mut meshes)?;
    Ok(())
}

#[test]
fn edit_reuses_live_meshes_across_rollback_and_acceptance() -> Result<()> {
    let mut f = field();
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 3,
        // Two distinct libraries retire without a GPU collection between.
        retired_mesh_versions: 6,
    })?;
    let material = Materials::default().create_pbr(ir::Material::dielectric(), &[])?;
    let old = Outcrops::default().edited(&mut meshes, Some(&f), material, false)?;
    f.instances.pop();
    let rejected = old.edited(&mut meshes, Some(&f), material, false)?;
    rejected.release(&mut meshes)?;
    let edited = old.edited(&mut meshes, Some(&f), material, false)?;
    assert!(Arc::ptr_eq(
        &edited.families[0].levels,
        &old.families[0].levels
    ));
    assert_eq!(edited.families[0].sites.len(), 3);
    assert_eq!(old.families[0].sites.len(), 4);
    old.release(&mut meshes)?;
    edited.release(&mut meshes)?;
    let fresh = Outcrops::default().edited(&mut meshes, Some(&f), material, false)?;
    fresh.release(&mut meshes)
}
