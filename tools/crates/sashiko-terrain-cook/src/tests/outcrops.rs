use super::*;
use crate::granite::{RockEdit, RockGuide, RockPin, RockRecipe, RockReserve, RockRule};
use sashiko_math::Vec3;
use sashiko_terrain::{RockKind, RockPose};

fn edit(edit: RockEdit) -> TerrainOperation {
    Rocks { edit }
}

fn path(z: f32) -> BrushPath {
    BrushPath {
        points: vec![[-82., z], [-24., z + 4.], [10., z - 2.], [74., z]],
        radius: 0.7,
        core: 0.6,
        spline: true,
    }
}

fn source() -> TerrainDocument {
    let mut doc = document();
    doc.recipe.grid = GridSpec {
        origin: [-192, -192],
        spacing_mm: 500,
        tile_cells: 32,
        tiles: [12, 12],
    }
    .try_into()
    .unwrap();
    doc.recipe.erosion.steps = 0;
    doc.bedrock.get_or_insert_default().rocks = Some(RockRecipe {
        rules: vec![RockRule {
            spacing_m: 12,
            ..RockRule::default()
        }],
        guides: vec![
            RockGuide {
                id: 1,
                path: path(-55.),
                kind: RockKind::Wall,
                step_m: 5.,
                span_m: 6.2,
            },
            RockGuide {
                id: 2,
                path: path(0.),
                kind: RockKind::Block,
                step_m: 3.,
                span_m: 2.,
            },
            RockGuide {
                id: 3,
                path: path(58.),
                kind: RockKind::Scree,
                step_m: 1.1,
                span_m: 0.3,
            },
        ],
        ..Default::default()
    });
    doc
}

fn matches_fresh(c: &TerrainCook) {
    let encoded = serde_json::to_vec(c.document()).unwrap();
    let fresh = TerrainCook::neighbour(serde_json::from_slice(&encoded).unwrap(), Some(c)).unwrap();
    assert_eq!(
        c.rocks().unwrap().instances,
        fresh.rocks().unwrap().instances
    );
    let a = c.bedrock().unwrap();
    let b = fresh.bedrock().unwrap();
    for id in a.grid().tiles() {
        assert_eq!(a.tile(id), b.tile(id), "stale geology at {id:?}");
    }
}

#[test]
fn pin_exclude_restore_and_relocate_across_sectors_keep_unrelated_groups() {
    let start = TerrainCook::new(source()).unwrap();
    let field = start.rocks().unwrap();
    for kind in [RockKind::Wall, RockKind::Block, RockKind::Scree] {
        assert!(
            field
                .instances
                .iter()
                .any(|v| v.kind == kind && v.parent.is_none())
        );
    }
    let p = field
        .instances
        .iter()
        .find(|v| v.parent.is_some() && v.kind == RockKind::Scree && v.pose.center.z() > 40.)
        .unwrap();
    let excluded = start
        .apply(&[edit(RockEdit::Exclude { id: p.id })])
        .unwrap();
    assert_eq!(excluded.placement_work.evaluated, 1);
    assert!(excluded.placement_work.reused > 300);
    assert_eq!(
        excluded.cooked.rocks().unwrap().instances.len() + 1,
        field.instances.len()
    );
    assert!(excluded.changes.rocks.collision.is_empty());
    matches_fresh(&excluded.cooked);
    let restored = excluded
        .cooked
        .apply(&[edit(RockEdit::Restore { id: p.id })])
        .unwrap();
    assert_eq!(restored.cooked.rocks().unwrap().instances, field.instances);
    let placed = RockPin {
        id: p.id,
        kind: RockKind::Block,
        prototype: 6,
        pose: RockPose {
            center: Vec3::new(-70., 2., -25.),
            size: Vec3::new(2., 1.3, 1.6),
            yaw: 1.,
            tilt: 0.1,
        },
    };
    let move_to = |rock| edit(RockEdit::Pin { rock });
    let moved = restored.cooked.apply(&[move_to(placed)]).unwrap();
    assert!(moved.placement_work.evaluated > 1 && moved.placement_work.reused > 100);
    assert!(moved.recomputed.is_empty() && moved.changes.bedrock.is_empty());
    assert!(!moved.changes.rocks.collision.is_empty());
    matches_fresh(&moved.cooked);
    let applied = moved
        .cooked
        .apply(&[edit(RockEdit::Reserve {
            reserve: RockReserve {
                id: 1,
                area: BrushPath::circle([-70., -25.], 40.),
            },
        })])
        .unwrap();
    assert_eq!(
        applied
            .cooked
            .rocks()
            .unwrap()
            .instances
            .iter()
            .find(|i| i.id == p.id)
            .unwrap()
            .pose,
        placed.pose
    );
    matches_fresh(&applied.cooked);
    let mut newer = placed;
    newer.pose.center = Vec3::new(67., 2., 5.);
    newer.pose.yaw += 0.2;
    newer.pose.size = newer.pose.size * 1.1;
    let modified = applied.cooked.apply(&[move_to(newer)]).unwrap();
    matches_fresh(&modified.cooked);
    let reverted = modified
        .cooked
        .apply(&[
            edit(RockEdit::Unpin { id: p.id }),
            edit(RockEdit::RemoveReserve { id: 1 }),
        ])
        .unwrap();
    assert_eq!(reverted.cooked.rocks().unwrap().instances, field.instances);
    let clean = modified
        .cooked
        .update(modified.cooked.document().clone())
        .unwrap();
    assert!(Arc::ptr_eq(
        clean.cooked.rocks().unwrap(),
        modified.cooked.rocks().unwrap()
    ));
    assert_eq!(clean.placement_work.evaluated, 0);
    assert!(
        modified
            .cooked
            .apply(&[edit(RockEdit::Exclude { id: p.id })])
            .is_err()
    );
    newer.pose.center += Vec3::Y * 10.;
    assert!(modified.cooked.apply(&[move_to(newer)]).is_err());
    assert!(
        modified
            .cooked
            .apply(&[
                move_to(placed),
                draw(1, 1, [-70., -25.], 3., TerrainEffect::Protect { value: 1. })
            ])
            .is_err()
    );
}

#[test]
fn masks_local_geology_and_guide_changes_match_an_independent_cook() {
    let start = TerrainCook::new(source()).unwrap();
    let patch = BedrockPatch {
        id: 1,
        area: BrushPath::circle([-66., -54.], 9.),
        geology: Geology::Sandstone,
        joint_azimuth_deg: 72.,
        joint_spacing_m: 1.6,
        weathering: 0.93,
    };
    let next = start
        .apply(&[edit(RockEdit::Strata {
            patch: patch.clone(),
        })])
        .unwrap();
    assert!(!next.changes.bedrock.is_empty() && next.changes.bedrock.len() <= 6);
    assert!(next.recomputed.is_empty() && next.changes.collision.is_empty());
    assert!(next.placement_work.evaluated > 0 && next.placement_work.reused > 300);
    let bed = next.cooked.bedrock().unwrap();
    let at = bed.nearest([-66., -54.]).unwrap();
    assert_eq!(at.geology, patch.geology);
    assert!(at.weathering > 0.7 && at.joint_spacing_m < 1.2);
    assert!(Arc::ptr_eq(
        start.bedrock().unwrap().tile([11, 11]).unwrap(),
        bed.tile([11, 11]).unwrap()
    ));
    matches_fresh(&next.cooked);
    let add = RockEdit::Guide {
        guide: RockGuide {
            id: 4,
            path: path(20.),
            kind: RockKind::Wall,
            step_m: 10.,
            span_m: 11.,
        },
    };
    let encoded = serde_json::to_vec(&edit(add)).unwrap();
    let guide = next
        .cooked
        .apply(&[serde_json::from_slice(&encoded).unwrap()])
        .unwrap();
    assert_eq!(guide.placement_work.evaluated, 16);
    assert!(guide.changes.bedrock.is_empty());
    let clear = guide
        .cooked
        .apply(&[
            draw(1, 1, [29., -50.], 7., TerrainEffect::Protect { value: 1. }),
            draw(1, 2, [-25., 22.], 10., TerrainEffect::Raise { metres: 3. }),
            edit(RockEdit::Reserve {
                reserve: RockReserve {
                    id: 9,
                    area: BrushPath::circle([32., 19.], 9.),
                },
            }),
        ])
        .unwrap();
    for v in &clear.cooked.rocks().unwrap().instances {
        let p = v.pose.center;
        assert!((p.x() - 32.).hypot(p.z() - 19.) >= 9.);
        assert!(
            clear
                .cooked
                .bedrock()
                .unwrap()
                .nearest([p.x(), p.z()])
                .unwrap()
                .protection
                <= 0.05
        );
    }
    matches_fresh(&clear.cooked);
    let undo = clear.cooked.update(start.document().clone()).unwrap();
    assert_eq!(
        undo.cooked.rocks().unwrap().instances,
        start.rocks().unwrap().instances
    );
}

#[test]
fn freeze_preserves_the_group_and_survives_its_guide_being_removed() {
    let start = TerrainCook::new(source()).unwrap();
    let f = start.rocks().unwrap();
    let first = f
        .instances
        .iter()
        .find(|p| p.kind == RockKind::Wall && p.parent.is_none())
        .unwrap();
    let child = f
        .instances
        .iter()
        .find(|p| p.parent == Some(first.id))
        .unwrap();
    let freeze = |rock| edit(RockEdit::Freeze { rock });
    let locked = start
        .apply(&[freeze(first.into()), freeze(child.into())])
        .unwrap();
    assert!(Arc::ptr_eq(f, locked.cooked.rocks().unwrap()));
    assert!(locked.changes.rocks.placement.is_empty() && locked.changes.rocks.collision.is_empty());
    let without = locked
        .cooked
        .apply(&[edit(RockEdit::RemoveGuide { id: 1 })])
        .unwrap();
    matches_fresh(&without.cooked);
    for original in [first, child] {
        let current = without
            .cooked
            .rocks()
            .unwrap()
            .instances
            .iter()
            .find(|p| p.id == original.id)
            .unwrap();
        assert_eq!(RockPin::from(current), RockPin::from(original));
        assert!(current.parent.is_none());
    }
    let restored = without
        .cooked
        .update(locked.cooked.document().clone())
        .unwrap();
    assert_eq!(restored.cooked.rocks().unwrap().instances, f.instances);
    let mut stale = RockPin::from(first);
    stale.pose.yaw += 0.1;
    assert!(start.apply(&[freeze(stale)]).is_err());
}

#[test]
fn full_detail_picker_can_select_non_solid_scree_but_not_through_the_ground() {
    let mut doc = document();
    let pose = RockPose {
        center: Vec3::new(-0.2, 2.08, 0.3),
        size: Vec3::new(0.39, 0.29, 0.32),
        yaw: -0.7,
        tilt: 0.2,
    };
    let pin = RockPin {
        id: 42,
        prototype: 3,
        kind: RockKind::Scree,
        pose,
    };
    doc.bedrock.get_or_insert_default().rocks = Some(RockRecipe {
        pins: vec![pin],
        ..Default::default()
    });
    let c = TerrainCook::new(doc).unwrap();
    let f = c.rocks().unwrap();
    let detail = &c.prepared().unwrap().detail;
    let from = pose.center + Vec3::Y * 8.;
    let (rock, hit) = f.pick(detail, from, Vec3::Y * (-12.)).unwrap();
    assert_eq!(rock.id, 42);
    assert!(hit.y() > 2.);
    assert!(f.pick(detail, from, Vec3::Y * (-0.1)).is_none());
    assert!(f.pick(detail, from, Vec3::ZERO).is_none());
    let a = Vec3::new(-25., 14., -25.);
    let b = Vec3::new(25., -10., 25.);
    let down = detail.bed_ray(a, b - a).unwrap();
    let up = detail.bed_ray(b, a - b).unwrap();
    assert!((up.y() - down.y()).abs() < 0.001);
    let mut hidden = (**f).clone();
    hidden.instances[0].pose.center += Vec3::Y * (-5.);
    assert!(hidden.pick(detail, from, Vec3::Y * (-20.)).is_none());
}

#[test]
fn a_small_guided_pebble_can_enter_shallow_wash_but_not_the_channel_or_reservations() {
    use crate::granite::{RockSupport, prototype};
    let mut doc = document();
    doc.bedrock = Some(Default::default());
    let TerrainSource::Uniform { sample } = &mut doc.recipe.source else {
        unreachable!()
    };
    sample.river_depth = 0.027;
    doc.layers[0].strokes.push(TerrainStroke {
        id: 1,
        area: BrushPath::circle([3., 0.], 1.),
        effect: TerrainEffect::Protect { value: 1. },
    });
    let bed = TerrainCook::new(doc).unwrap();
    let map = bed.bedrock().unwrap();
    assert!(map.nearest([0.; 2]).unwrap().bank > 0.48);
    let shell = prototype(42, 7, 0.5).unwrap().collision;
    let pose = RockPose {
        center: Vec3::new(0., 2., 0.),
        size: Vec3::new(0.18, 0.12, 0.14),
        yaw: 0.,
        tilt: 0.,
    };
    let test = |p, k| RockSupport::for_kind(bed.surface(), map, &shell, p, k);
    assert!(test(pose, RockKind::Scree).grounded());
    assert!(test(pose, RockKind::Block).blocked);
    assert!(
        test(
            RockPose {
                size: Vec3::new(0.6, 0.2, 0.2),
                ..pose
            },
            RockKind::Scree
        )
        .blocked
    );
    assert!(
        test(
            RockPose {
                center: Vec3::new(3., 2., 0.),
                ..pose
            },
            RockKind::Scree
        )
        .blocked
    );
    // The mask is unchanged. Water deeper than 35 mm between two grid
    // vertices must win, even beside the mask's shallow sample.
    let grid = bed.surface().grid();
    let tiles = grid
        .tiles()
        .map(|id| {
            Arc::new(
                TerrainTile::sample(grid, id, |p| {
                    let mut pixel = bed.surface().vertex(p);
                    if grid.world(p)[0] > 0. {
                        pixel.river_depth = 0.27;
                    }
                    pixel
                })
                .unwrap(),
            )
        })
        .collect();
    let deeper = TerrainSnapshot::from_tiles(grid, 1, tiles).unwrap();
    assert!(RockSupport::for_kind(&deeper, map, &shell, pose, RockKind::Scree).blocked);
}

#[test]
fn reject_ambiguous_ids_invalid_spans_and_unbounded_paths_before_geometry() {
    let mut doc = source();
    let r = doc.bedrock.as_mut().unwrap().rocks.as_mut().unwrap();
    let grid = doc.recipe.grid;
    let mut g = r.guides[0].clone();
    r.guides.push(g.clone());
    assert!(r.validate(grid).is_err());
    r.guides.pop();
    g.id = 9;
    for bad in [f32::NAN, -1., 0., 0.01, 65.] {
        g.step_m = bad;
        r.guides.push(g.clone());
        assert!(r.validate(grid).is_err());
        r.guides.pop();
    }
    g.step_m = 2.;
    g.path.points = vec![[0., 0.]];
    r.guides.push(g);
    assert!(r.validate(grid).is_err());
}
