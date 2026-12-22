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
