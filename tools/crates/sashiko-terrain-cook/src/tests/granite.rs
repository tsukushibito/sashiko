use super::document;
use crate::{
    TerrainCook,
    granite::{RockPin, RockRecipe},
};
use sashiko_math::Vec3;
use sashiko_terrain::{RockKind, RockPose};
use std::sync::Arc;

fn example() -> RockPin {
    RockPin {
        id: 81,
        prototype: 4,
        kind: RockKind::Block,
        pose: RockPose {
            center: Vec3::new(0., 2., 0.),
            size: Vec3::new(2., 1., 3.),
            yaw: 0.14,
            tilt: -0.1,
        },
    }
}

#[test]
fn supports_reject_floating_buried_and_straddling_a_small_reservation() {
    use crate::{TerrainEffect, granite::RockSupport};
    use sashiko_terrain::RockMesh;
    let mut doc = document();
    doc.bedrock = Some(Default::default());
    let original = TerrainCook::new(doc).unwrap();
    let mut pose = example().pose;
    let hull = RockMesh {
        positions: (0..8)
            .map(|i| {
                let sign = |bit| if i & bit == 0 { -0.5 } else { 0.5 };
                Vec3::new(sign(1), sign(2), sign(4))
            })
            .collect(),
        triangles: vec![],
    };
    let check = |cook: &TerrainCook, pose| {
        RockSupport::inspect(cook.surface(), cook.bedrock().unwrap(), &hull, pose)
    };
    assert!(check(&original, pose).grounded());
    let protected = original
        .apply(&[super::draw(
            1,
            3,
            [0., 0.],
            0.5,
            TerrainEffect::Protect { value: 1. },
        )])
        .unwrap()
        .cooked;
    assert!(hull.positions.iter().all(|&v| {
        let p = pose.point(v);
        protected
            .bedrock()
            .unwrap()
            .nearest([p.x(), p.z()])
            .unwrap()
            .protection
            == 0.
    }));
    let blocked = check(&protected, pose);
    assert!(blocked.blocked && !blocked.grounded());
    for y in [-2., 6.] {
        pose.center = Vec3::new(0., y, 0.);
        let report = check(&original, pose);
        assert!(!report.blocked && !report.grounded());
    }
    pose.center = Vec3::new(8., 2., 0.);
    assert!(check(&original, pose).blocked);
}

#[test]
fn reject_dangling_anchors_before_generating_textures() {
    let mut doc = document();
    let pin = example();
    for pins in [
        vec![pin, pin],
        vec![RockPin { id: 0, ..pin }],
        vec![RockPin {
            prototype: 12,
            ..pin
        }],
        vec![RockPin {
            pose: RockPose {
                center: Vec3::new(12., 0., 0.),
                ..pin.pose
            },
            ..pin
        }],
    ] {
        doc.bedrock.get_or_insert_default().rocks = Some(RockRecipe {
            pins,
            ..Default::default()
        });
        assert!(doc.validate().is_err());
    }
}

#[test]
fn seam_identity_and_prototypes_survive_a_transform_edit() {
    let mut doc = document();
    let mut pin = example();
    doc.bedrock.get_or_insert_default().rocks = Some(RockRecipe {
        pins: vec![pin],
        ..Default::default()
    });
    let before = TerrainCook::new(doc.clone()).unwrap();
    let first = before.rocks().unwrap();
    assert_eq!(first.instances[0].owner, [2, 2]);
    first.library.validate().unwrap();
    pin.pose.center = Vec3::new(-0.1, 2., 8.);
    doc.bedrock.as_mut().unwrap().rocks.as_mut().unwrap().pins[0] = pin;
    let new = before.update(doc).unwrap();
    let placed = new.cooked.rocks().unwrap();
    assert_eq!(placed.instances[0].id, 81);
    assert_eq!(placed.instances[0].owner, [1, 3]);
    assert!(Arc::ptr_eq(&placed.library, &first.library));
    assert_eq!(first.instances[0].pose, example().pose);
    let mut invalid = (**first).clone();
    invalid.instances[0].parent = Some(81);
    assert!(
        invalid
            .validate_placements(before.surface().grid())
            .is_err()
    );
}
