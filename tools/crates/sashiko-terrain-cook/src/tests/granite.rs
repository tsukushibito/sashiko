use super::document;
use crate::{
    TerrainCook,
    granite::{PROTOTYPES, RIVER_STONES, RockPin, RockRecipe},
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
            prototype: RIVER_STONES.end as u16,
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
fn stream_anchors_extend_the_library_only_while_referenced() {
    let mut doc = document();
    doc.bedrock.get_or_insert_default().rocks = Some(RockRecipe {
        pins: vec![example()],
        ..Default::default()
    });
    let normal = TerrainCook::new(doc.clone()).unwrap();
    let count = |c: &TerrainCook| c.rocks().unwrap().library.prototypes.len();
    assert_eq!(count(&normal), PROTOTYPES);
    let mut reach = doc.clone();
    let pin = &mut reach.bedrock.as_mut().unwrap().rocks.as_mut().unwrap().pins[0];
    pin.prototype = (RIVER_STONES.end - 1) as u16;
    let river = normal.update(reach).unwrap().cooked;
    assert_eq!(count(&river), RIVER_STONES.end);
    river.rocks().unwrap().library.validate().unwrap();
    let restored = river.update(doc).unwrap().cooked;
    assert_eq!(count(&restored), PROTOTYPES);
    assert_eq!(
        restored.rocks().unwrap().instances,
        normal.rocks().unwrap().instances
    );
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
    assert_eq!(new.changes.rocks.placement, [[2, 2], [1, 3]]);
    assert_eq!(new.changes.rocks.collision, [[2, 2], [1, 3]]);
    assert!(new.changes.collision.is_empty());
    assert!(!new.changes.rocks.surface);
    let placed = new.cooked.rocks().unwrap();
    assert_eq!(placed.instances[0].id, 81);
    assert_eq!(placed.instances[0].owner, [1, 3]);
    assert!(Arc::ptr_eq(&placed.library, &first.library));
    assert_eq!(first.instances[0].pose, example().pose);
    let mut invalid = (**first).clone();
    let grid = before.surface().grid();
    invalid.instances[0].wetness = 1. - 0.5 * invalid.instances[0].wetness;
    let wet = sashiko_terrain::RockChanges::between(grid, Some(first), Some(&invalid));
    assert!(wet.collision.is_empty() && wet.placement.is_empty());
    assert_eq!(wet.shading, [[2, 2]]);
    invalid.instances[0].kind = RockKind::Scree;
    let gone = sashiko_terrain::RockChanges::between(grid, Some(&invalid), None);
    assert!(gone.collision.is_empty());
    assert_eq!(gone.placement, [[2, 2]]);
    invalid.instances[0].parent = Some(81);
    assert!(
        invalid
            .validate_placements(before.surface().grid())
            .is_err()
    );
}

#[test]
fn validate_cook_budget_and_rule_identity_before_scatter() {
    use crate::granite::RockRule;
    let mut doc = document();
    let rule = RockRule::default();
    for rules in [
        vec![rule, rule],
        vec![RockRule { id: 0, ..rule }],
        vec![RockRule {
            spacing_m: 0,
            ..rule
        }],
        vec![RockRule {
            fragments: 13,
            ..rule
        }],
        vec![RockRule {
            cliff_density: f32::NAN,
            ..rule
        }],
    ] {
        doc.bedrock.get_or_insert_default().rocks = Some(RockRecipe {
            rules,
            ..Default::default()
        });
        assert!(doc.validate().is_err());
    }
    let grid = sashiko_terrain::GridSpec {
        spacing_mm: 100_000,
        tile_cells: 256,
        tiles: [2, 2],
        origin: [0, 0],
    }
    .try_into()
    .unwrap();
    assert!(
        RockRecipe {
            rules: vec![rule],
            ..Default::default()
        }
        .validate(grid)
        .is_err()
    );
}

#[test]
fn rules_follow_world_coordinates_and_keep_whole_groups_in_the_root_tile() {
    use crate::{
        Geology, Landform, TerrainSource,
        granite::{RockRule, RockSupport},
    };
    use sashiko_terrain::GridSpec;
    let mut doc = document();
    let grid = |tile_cells| {
        GridSpec {
            origin: [-96, -96],
            spacing_mm: 500,
            tile_cells,
            tiles: [192 / tile_cells; 2],
        }
        .try_into()
        .unwrap()
    };
    doc.recipe.grid = grid(32);
    doc.recipe.erosion.steps = 0;
    doc.recipe.source = TerrainSource::Generated {
        landform: Landform {
            geology: Geology::Granite,
            datum: 2.,
            grade: [0.12, 1.05],
            relief: 1.,
            wavelength: 21.,
            detail: 0.4,
            stamps: vec![],
        },
    };
    let rule = RockRule {
        cliff_density: 1.,
        min_exposure: 0.,
        spacing_m: 12,
        ..Default::default()
    };
    doc.bedrock.get_or_insert_default().rocks = Some(RockRecipe {
        rules: vec![
            RockRule {
                id: 8,
                spacing_m: 24,
                ..rule
            },
            rule,
        ],
        ..Default::default()
    });
    let before = TerrainCook::new(doc.clone()).unwrap();
    let field = before.rocks().unwrap();
    assert!(field.instances.len() > 30);
    let root = field.instances[0];
    let mut multi_tile = 0;
    for a in &field.instances {
        let s = RockSupport::inspect(
            before.surface(),
            before.bedrock().unwrap(),
            &field.library.prototypes[a.prototype as usize].collision,
            a.pose,
        );
        assert!(s.grounded());
        if let Some(id) = a.parent {
            let parent = field.instances.iter().find(|p| p.id == id).unwrap();
            assert_eq!(a.owner, parent.owner);
            let c = a.pose.center;
            let here = doc
                .recipe
                .grid
                .lattice([c.x(), c.z()])
                .map(|v| (v as u16) / 32);
            multi_tile += usize::from(here != a.owner);
        }
    }
    assert!(multi_tile > 0);
    doc.bedrock
        .as_mut()
        .unwrap()
        .rocks
        .as_mut()
        .unwrap()
        .rules
        .reverse();
    let same = before.update(doc.clone()).unwrap();
    assert!(same.changes.rocks.placement.is_empty());
    assert!(Arc::ptr_eq(field, same.cooked.rocks().unwrap()));
    doc.recipe.grid = grid(64);
    let other = before.update(doc.clone()).unwrap();
    let retiling = &other.cooked.rocks().unwrap().instances;
    assert_eq!(retiling.len(), field.instances.len());
    let by_id = retiling
        .iter()
        .map(|p| (p.id, p))
        .collect::<std::collections::BTreeMap<_, _>>();
    for a in &field.instances {
        let b = by_id[&a.id];
        assert_eq!(
            *a,
            sashiko_terrain::RockInstance {
                owner: a.owner,
                ..*b
            }
        );
    }
    let mut invalid = (**field).clone();
    let p = invalid
        .instances
        .iter_mut()
        .find(|p| p.parent.is_some())
        .unwrap();
    p.owner[0] = (p.owner[0] + 1) % 6;
    assert!(
        invalid
            .validate_placements(before.surface().grid())
            .is_err()
    );
    doc.bedrock
        .as_mut()
        .unwrap()
        .rocks
        .as_mut()
        .unwrap()
        .pins
        .push(RockPin {
            id: root.id,
            prototype: root.prototype,
            pose: root.pose,
            kind: root.kind,
        });
    let pinned = other.cooked.update(doc).unwrap();
    let placed = &pinned.cooked.rocks().unwrap().instances;
    assert_eq!(placed.iter().filter(|p| p.id == root.id).count(), 1);
    assert!(!placed.iter().any(|p| p.parent == Some(root.id)));
}
