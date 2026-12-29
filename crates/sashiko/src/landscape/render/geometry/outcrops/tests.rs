use super::*;
use crate::terrain::{RockLibrary, RockMaterial, RockMesh};
use std::sync::Arc;

#[test]
fn regular_tiles_cover_both_sides_of_a_split_and_fall_back_on_other_meshes() {
    for (n, sides) in [(24, 2), (12, 1)] {
        let mut mesh = RockMesh {
            positions: vec![Vec3::ZERO; (n + 1) * (n + 1)],
            triangles: Vec::new(),
        };
        for _ in 0..6 * sides {
            for y in 0..n {
                for x in 0..n {
                    let a = (y * (n + 1) + x) as u32;
                    let b = a + n as u32 + 1;
                    mesh.triangles.extend([[a, a + 1, b], [b, a + 1, b + 1]]);
                }
            }
        }
        let labels = shadow::tiles(&mesh).unwrap();
        let mut counts = vec![0; 6 * sides * (n / 6).pow(2)];
        for &k in &labels {
            counts[k as usize] += 1;
        }
        assert_eq!(labels.len(), mesh.triangles.len());
        assert!(counts.iter().all(|&k| k == 72));
        assert_eq!(labels[2 * n], labels[0]);
        assert_ne!(labels[12], labels[0]);
        mesh.triangles.swap(0, 2 * n * (n - 1));
        assert!(shadow::tiles(&mesh).is_none());
        mesh.triangles.pop();
        assert!(shadow::tiles(&mesh).is_none());
    }
}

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
fn resident_rock_budget_counts_each_stone_once_including_landmarks() {
    assert_eq!(stream_rock_capacity(0, 0), 4096);
    assert_eq!(stream_rock_capacity(315, 36), 315);
    assert_eq!(stream_rock_capacity(80, 80), 80);
    assert_eq!(stream_rock_capacity(9000, 54), 4096 + 54);
}

#[test]
fn sharpen_a_joint_without_splitting_the_shell_or_flipping_its_normals() {
    let shell = RockMesh {
        positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::X + Vec3::Y, Vec3::Z],
        triangles: vec![[0, 1, 2], [2, 1, 3], [1, 0, 4]],
    };
    let sharp = crease::normals(&shell);
    assert_eq!(sharp.len(), shell.positions.len());
    let smooth = shell.normals();
    assert!(sharp[2].dot(smooth[2]) < 0.999);
    for (n, before) in sharp.into_iter().zip(smooth) {
        assert!((n.dot(n) - 1.).abs() < 1e-6);
        assert!(n.dot(before) > 0.95);
    }
    let plane = RockMesh {
        positions: shell.positions[..4].to_vec(),
        triangles: shell.triangles[..2].to_vec(),
    };
    assert_eq!(crease::normals(&plane), vec![Vec3::Z; 4]);
}

#[test]
fn horizon_and_instance_agree_on_wicking_and_gravel_age() {
    let mut r = rock(1, -8.);
    r.wetness = 0.38;
    r.kind = RockKind::Scree;
    let cell = mineral::site(&r);
    let upper = mineral::shell_controls(cell, Vec3::Y * 0.5);
    let lower = mineral::shell_controls(cell, Vec3::Y * -0.5);
    assert!(upper[1] < r.wetness && lower[1] > r.wetness);
    assert_eq!(upper[0], lower[0]);
    assert!(upper[0] < 1.);
    assert_eq!(
        upper,
        [
            (cell[0] as f32 + 0.5) / 16.,
            (cell[1] as f32 + mineral::chart(Vec3::Y * 0.5)[1]) / 16.,
        ]
    );
    r.pose.center += Vec3::X;
    assert_eq!(cell, mineral::site(&r));
    r.id = 2;
    let sibling = mineral::site(&r);
    assert_eq!(cell[1], sibling[1]);
    assert_ne!(cell[0], sibling[0]);
}

#[test]
fn only_wholly_visible_trees_can_skip_branch_clipping() {
    let lens = Lens::look([0.; 3], [0., 0., -1.]);
    let view = Camera::new(lens, [1920, 1080], None, None);
    let depth = 10.;
    let center = -Vec3::Z * depth;
    assert!(view.contains_sphere(center, 1.));
    for i in 0..2 {
        for sign in [-1., 1.] {
            let edge = center + view.axes[i] * (sign * view.slopes[i] * depth);
            assert!(view.depth(edge, 1.).is_some());
            assert!(!view.contains_sphere(edge, 1.));
        }
    }
    assert!(!view.contains_sphere(-Vec3::Z, 1.));
    assert!(!view.contains_sphere(-Vec3::Z * view.far, 1.));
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
        meshes: LEVELS,
        retired_mesh_versions: LEVELS,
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
    assert_eq!(set.counts.camera, [2, 1, 1, 0]);
    let capacity = set.visible.capacity();
    for _ in 0..4 {
        let draws = set.draw(lens, [1920, 1080], Some(Vec3::Z), &[]);
        assert_eq!(draws.iter().filter(|p| p.casts_shadow).count(), 4);
    }
    assert_eq!(set.counts.transitions, 0);
    assert_eq!(set.counts.camera, [2, 0, 1, 0]);
    assert!(set.force_lod(Some(4)).is_err());
    for i in 0..LEVELS as u8 {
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
        meshes: LEVELS,
        // Two distinct libraries retire without a GPU collection between.
        retired_mesh_versions: 2 * LEVELS,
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

#[test]
fn tiny_rock_switches_to_the_horizon_hull_without_a_second_shadow() -> Result<()> {
    let mut f = field();
    let mut stone = rock(1, -28.);
    stone.pose.size = Vec3::new(0.08, 0.09, 0.07);
    stone.kind = RockKind::Scree;
    f.instances = vec![stone];
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: LEVELS,
        retired_mesh_versions: LEVELS,
    })?;
    let material = Materials::default().create_pbr(ir::Material::dielectric(), &[])?;
    let mut set = Outcrops::default().edited(&mut meshes, Some(&f), material, false)?;
    let eye = |z| Lens::look([0., 0., z], [0., 0., -28.]);
    set.draw(eye(0.), [1920, 1080], Some(Vec3::Z), &[]);
    assert_eq!(set.counts.camera, [0, 0, 0, 1]);
    assert_eq!(set.counts.triangles, 24);
    for z in [-20., -20., 0., -20., -20., -20., -20., -20.] {
        let objects = set.draw(eye(z), [1920, 1080], Some(Vec3::Z), &[]);
        assert!(objects.len() <= 2);
        assert_eq!(objects.iter().filter(|a| a.casts_shadow).count(), 1);
    }
    assert_eq!(set.counts.transitions, 0);
    assert_eq!(set.counts.camera, [0, 0, 1, 0]);
    Ok(())
}
