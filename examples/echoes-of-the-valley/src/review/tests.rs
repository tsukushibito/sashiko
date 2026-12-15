use super::*;
use crate::{Game, Input, Progress};
use sashiko::asset::world::{Layers, WorldSource};
use sashiko::math::Vec3;
use sashiko_world_review::{Operation, storage::Stage};
use std::{
    io,
    time::{Duration, Instant},
};

pub(crate) fn road(z: f32) -> Operation {
    serde_json::from_value(serde_json::json!({
        "op":"put_route","route":{"id":"east-path","material":"sand","shoulder":4.,
        "section":{"kind":"road","max_grade":0.15},
        "points":[{"xz":[24.,z],"y":3.,"width":6.},{"xz":[50.,z],"y":2.5,"width":7.},
                  {"xz":[82.,z],"y":0.5,"width":5.}]}
    }))
    .unwrap()
}

pub(crate) fn river(z: f32) -> Operation {
    serde_json::from_value(serde_json::json!({
        "op":"put_route","route":{"id":"brook","material":"rock","shoulder":5.,
        "section":{"kind":"river","depth":1.2,"speed":0.9},
        "points":[{"xz":[20.,z],"y":1.0,"width":6.},{"xz":[49.,z-6.],"y":0.3,"width":8.},
                  {"xz":[80.,z],"y":-1.5,"width":6.}]}
    }))
    .unwrap()
}

/// Walk the real motor over the regional seam after reopening the cooked
/// generation. Wait for streaming without advancing the input or game clock.
pub(crate) fn walk(layout: crate::valley::Layout, z: f32) -> io::Result<()> {
    let mut game = Game::new(Progress::default());
    game.player = Vec3::new(26., layout.height(26., z), z);
    game.world
        .set_layout(layout)
        .map_err(|e| io::Error::other(format!("{e:?}")))?;
    let begin = Instant::now();
    let mut frames = 0;
    while game.player.x() < 79. {
        if !game.tick(Input {
            walk: [1., 0.],
            ..Input::default()
        }) {
            std::thread::yield_now();
        } else {
            frames += 1;
            let p = game.player;
            let floor = game.world.layout().height(p.x(), p.z());
            assert!(
                (p.y() - floor).abs() < 0.10 && (p.z() - z).abs() < 0.3,
                "left road at {p:?}, floor {floor}"
            );
        }
        assert!(
            frames < 1800 && begin.elapsed() < Duration::from_secs(20),
            "walk stalled at {:?}",
            game.player
        );
    }
    eprintln!("walked {} fixed ticks to {:?}", frames, game.player);
    Ok(())
}

#[test]
fn recook_routes_then_walk_and_restore_the_original_world() -> io::Result<()> {
    let project = checkout();
    let tmp = Stage::new(&std::env::temp_dir())?;
    let root = tmp.path();
    let compile = |name: &str, source: &std::path::Path, ops: &[Operation]| {
        let start = Instant::now();
        let report = project.compile(source, &root.join(name), ops)?;
        eprintln!(
            "{name}: {:?} {} samples {}",
            start.elapsed(),
            report.samples,
            report.revision
        );
        Ok::<_, io::Error>(report.revision)
    };
    let base = compile("base", &project.source(), &[])?;
    let both = compile("both", &project.source(), &[road(190.), river(158.)])?;
    let source = root.join("both/source");
    let (revision, layout) = world::open(&root.join("both/world"))?;
    assert_eq!(revision, both);
    let land = layout.landscape.as_ref().unwrap();
    let routes = land.routes.as_ref().unwrap();
    let water = routes.water([49., 152.], layout.height(49., 152.)).unwrap();
    assert!(water.depth > 0.9 && water.velocity[0] > 0.);
    for (p, slot) in [([50., 190.], 0), ([50., 152.], 1)] {
        assert!(land.map.sample(p).unwrap().material(slot).unwrap() > 0.95);
    }
    for i in 0..25 {
        for g in land.map.generated([i % 5, i / 5]) {
            assert!(!routes.at(g.xz).is_some_and(|(_, hit)| hit.weight >= 1.));
        }
    }
    walk(layout, 190.)?;
    let draft = WorldSource::read(&source, &project.grid, project.limits)?;
    assert!(draft.layers.terrain.is_empty());
    let item = serde_json::from_str(
        r#"{"op":"add","item":{"id":"wall","kind":"boulder","x":50,"z":190,"scale":1,"turn":0}}"#,
    )?;
    assert!(
        project
            .compile(&source, &root.join("invalid"), &[item])
            .is_err()
    );
    let moved = compile("moved", &source, &[river(150.), road(196.)])?;
    assert_ne!(moved, both);
    let snapshot = Layers::open(&root.join("moved/world"), &project.grid, project.limits)?;
    let lines = snapshot.layers.routes.unwrap();
    assert!(lines.water([49., 152.], -10.).is_none());
    let restored = compile(
        "restored",
        &root.join("moved/source"),
        &["east-path", "brook"].map(|id| Operation::RemoveRoute { id: id.into() }),
    )?;
    assert_eq!(base, restored);
    Ok(())
}
