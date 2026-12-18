//! End-to-end CPU tests for the Valley adapter. Test fixtures are also used
//! by the opt-in desktop test for the same project.
use crate::{Game, Input, Progress};
use crate::{
    review::{checkout, project},
    valley::world,
};
use sashiko::asset::world::Layers;
use sashiko::math::Vec3;
use sashiko_world_cook::WorldSource;
use sashiko_world_review_core::{Operation, storage::Stage};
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

fn write_prototypes(assets: &std::path::Path) -> io::Result<()> {
    // The headless project only needs the catalog of trunk radii. The GPU
    // review runs with the actual cooked prototypes.
    std::fs::write(
        assets.join("trees.json"),
        serde_json::to_vec(&crate::valley::trees::sample_catalog())?,
    )
}

pub(crate) fn dense_forest(assets: &std::path::Path) -> io::Result<crate::valley::Layout> {
    let project = checkout();
    let mut source = WorldSource::read(&project.source(), &project.grid, project.limits)?;
    let biomes = source.biomes.as_mut().unwrap();
    // The stress fixture replaces the authored forest with a uniform mix.
    for biome in biomes.definitions.values_mut() {
        for rule in ["sugi", "sapling", "fern"] {
            biome.scatter.remove(rule);
        }
    }
    for (name, density) in [("tree", 0.056), ("fir", 0.104)] {
        let rule = biomes.catalog.rules.get_mut(name).unwrap();
        rule.candidates_per_m2 = 0.25;
        rule.spacing_m = 2.25;
        rule.cluster_m = None;
        for (id, biome) in &mut biomes.definitions {
            if !matches!(id.as_str(), "desert" | "snowfield") {
                biome.scatter.insert(name.into(), density);
            }
        }
    }
    let revision = sashiko_world_cook::cook(
        world::bake(&source)?,
        &project.grid,
        project.limits,
        &assets.join("world"),
    )?;
    write_prototypes(assets)?;
    let (current, layout) = world::open(assets)?;
    assert_eq!(current, revision);
    Ok(layout)
}

#[test]
fn dense_forest_survives_streaming_and_replacement() -> io::Result<()> {
    use crate::valley::{Layout, Prop, Valley, at, cell};
    use sashiko::physics::Bodies;

    let stage = Stage::new(&std::env::temp_dir())?;
    let layout = dense_forest(stage.path())?;
    let mut valley = Valley::new();
    let center = at([-100., 100.]);
    // Original empty loads may still be in flight when the new layout arrives.
    valley.prefetch(center);
    let initial = valley.physics.config().capacity;
    valley.set_layout(layout.clone()).unwrap();
    let grown = valley.physics.config().capacity;
    assert!(grown.bodies > initial.bodies);
    let deadline = Instant::now() + Duration::from_secs(15);
    while valley.published < 9 {
        valley.update(center, 0);
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    let mut trunks = 0;
    for i in [10, 11, 12, 15, 16, 17, 20, 21, 22] {
        let r = cell(i);
        let props = &valley.surface(r).unwrap().props;
        let expected = layout
            .generated(r)
            .filter(|(_, rule)| !rule.ground_cover)
            .count();
        assert_eq!(props.len(), expected);
        trunks += props
            .iter()
            .filter(|p| matches!(p.kind, Prop::Tree | Prop::Fir))
            .count();
    }
    assert!(trunks > 2048, "exercise the old physics limit: {trunks}");
    let budget = layout.landscape.as_ref().unwrap().peak();
    assert!(budget.forest_trees >= trunks);
    assert_eq!(
        budget.forest_trees,
        (0..25)
            .map(|i| layout
                .generated(cell(i))
                .filter(|(_, rule)| {
                    !rule.ground_cover
                        && matches!(Prop::from_asset(&rule.asset), Some(Prop::Tree | Prop::Fir))
                })
                .count())
            .sum::<usize>()
    );
    assert!(budget.props >= valley.surface(cell(16)).unwrap().props.len());
    let trunk = valley
        .surface(cell(16))
        .unwrap()
        .props
        .iter()
        .skip(64)
        .find(|p| p.tree.is_some())
        .copied()
        .unwrap();
    let hits_trunk = |v: &Valley| {
        let top = trunk.position + Vec3::Y * (2. * trunk.size.y());
        v.physics
            .ray(top + Vec3::Y, -Vec3::Y * 1.5, Bodies::Fixed)
            .is_some()
    };
    assert!(hits_trunk(&valley));
    // All old and new leases must fit. No stale collider may survive retirement.
    valley.set_layout(Layout::default()).unwrap();
    assert!(!hits_trunk(&valley));
    assert_eq!(valley.physics.config().capacity, grown);
    valley.set_layout(layout).unwrap();
    assert_eq!(valley.physics.config().capacity, grown);
    assert!(hits_trunk(&valley));
    Ok(())
}

fn check_forest(land: &world::Landscape) {
    use sashiko::vegetation::tree::{Preset, SugiStand};

    let mut bands = [0; SugiStand::ALL.len()];
    let (mut young, mut ferns) = (0, 0);
    let mut cover = [[0usize; sashiko::vegetation::herb::HerbKind::ALL.len()]; 2];
    for item in (0..25).flat_map(|i| land.map.generated([i % 5, i / 5])) {
        let rule = &land.map.rules()[item.rule as usize];
        let tree = land.trees.tree(item.id);
        if let Some(site) = land.trees.ground_cover(&land.map, item) {
            assert!(site.far <= world::HERB_RANGE && site.scale > 0.);
            let sample = land.map.sample(item.xz).unwrap();
            if let Some(i) = ["forest", "grassland"]
                .iter()
                .position(|&id| sample.dominant().id == id)
            {
                cover[i][site.kind as usize] += 1;
            }
        }
        match rule.asset.as_str() {
            "sugi" => bands[tree.unwrap().prototype.stand().unwrap() as usize] += 1,
            "sapling" => {
                let p = tree.unwrap().prototype;
                assert_eq!(p.species(), Preset::Sugi);
                assert_eq!(p.stand(), None);
                young += 1;
            }
            "fern" => {
                assert!(rule.ground_cover && tree.is_none());
                ferns += 1;
            }
            _ => {}
        }
    }
    assert!(bands.iter().all(|n| *n > 0), "{bands:?}");
    assert!(young > 0 && ferns > young);
    eprintln!("ground cover by dominant biome (forest, grassland) {cover:?}");
    assert!(cover.iter().flatten().all(|&n| n > 0), "{cover:?}");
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
    let assets = root.join("both");
    let source = assets.join("source");
    write_prototypes(&assets)?;
    let (revision, layout) = world::open(&assets)?;
    assert_eq!(revision, both);
    let land = layout.landscape.as_ref().unwrap();
    check_forest(land);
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

#[test]
fn flow_edits_and_deletion_use_stable_ids_and_the_selected_generation() -> io::Result<()> {
    use sashiko::asset::world::route::Section;
    use sashiko_world_review_core::{
        Decision, Mark, Mode, Note, Proposal, Review, Scope, Tool,
        survey::{ProfileQuery, SurveyQuery},
    };
    let temp = Stage::new(&std::env::temp_dir())?;
    let mut p = project(temp.path().canonicalize()?);
    let assets = p.root.join("game");
    // Install an already authored stream in a private copy, without opening
    // a GPU window or changing the example sources or active game.
    p.compile(&checkout().source(), &assets, &[river(158.)])?;
    std::fs::create_dir_all(&p.game)?;
    std::fs::rename(assets.join("source"), p.source())?;
    p.viewpoint.extent = [480, 320];
    let mut r = Review::create(&p, &assets, &Review::inbox(&assets)?, "水流を調整")?;
    let dir = p.root.join("overview");
    let mut view = p.viewpoint;
    view.overhead = true;
    view.layer = sashiko_world_review_core::ReviewLayer::Routes;
    r.overview(view, "vulkan", None, &dir)?;
    let frame = r.capture(r.data.revision, &[dir.join("0000")])?;
    let note = Note {
        frame,
        text: "この川を調整".into(),
        mode: Mode::Terrain,
        strokes: vec![Mark {
            tool: Tool::Pin,
            points: vec![[270, 254]],
            radius: 1,
        }],
        ..Default::default()
    };
    let first = r.annotate(r.data.revision, note.clone(), None)?;
    assert_eq!(
        r.data.instructions[&first].target.route.as_deref(),
        Some("brook")
    );
    let mut route = r.route_source(r.data.base)?.remove(0);
    let Section::River { speed, .. } = &mut route.section else {
        panic!("expected a river")
    };
    *speed = 2.;
    let proposal = |op| Proposal {
        summary: "小川".into(),
        operations: vec![op],
        requires: vec![],
        reason: String::new(),
    };
    r.propose(
        r.data.revision,
        &first,
        proposal(Operation::PutRoute { route }),
    )?;
    let candidate = r.chosen(Scope::Candidate)?;
    assert_ne!(candidate.revision, r.data.base);
    let change = candidate.earthworks.as_ref().unwrap();
    assert!(!change.cells.is_empty());
    assert_eq!((change.cut_m3, change.fill_m3), (0., 0.));
    let q = SurveyQuery {
        points: vec![[49., 152.]],
        ..Default::default()
    };
    let point = r.survey(candidate.revision, q.clone())?.points.remove(0);
    assert_eq!(point.route.as_deref(), Some("brook"));
    let velocity = point.water.unwrap().velocity;
    assert!((velocity[0].hypot(velocity[1]) - 2.).abs() < 0.001);
    let mut profile = ProfileQuery {
        route: Some("brook".into()),
        across_at: Some(29.),
        half_width: Some(9.),
        spacing: Some(0.1),
        ..Default::default()
    };
    let cross = r.profile(candidate.revision, &profile)?;
    assert_eq!(cross.samples.len(), 181);
    assert_eq!(cross.samples.last().unwrap().distance, 18.);
    assert!(cross.samples.windows(2).all(|p| p[0].xz != p[1].xz));
    assert!(cross.samples[0].water.is_none());
    assert!(
        cross
            .samples
            .iter()
            .any(|p| p.water.is_some_and(|level| level > p.after))
    );
    profile.across_at = Some(99.);
    assert!(r.profile(candidate.revision, &profile).is_err());
    let second = r.annotate(r.data.revision, note, None)?;
    let mut remove = proposal(Operation::RemoveRoute { id: "brook".into() });
    let rev = r.data.revision;
    assert!(
        r.propose(rev, &second, remove.clone())
            .unwrap_err()
            .to_string()
            .contains("both edit")
    );
    assert_eq!(r.reload()?.data.revision, rev);
    remove.requires.push(first.clone());
    remove.reason = "流速案の後に取り除く".into();
    r.propose(rev, &second, remove)?;
    let deleted = r.chosen(Scope::Candidate)?.revision;
    let longitudinal = ProfileQuery {
        route: Some("brook".into()),
        ..Default::default()
    };
    let original_line = r.profile(deleted, &longitudinal)?;
    assert!(original_line.samples.iter().all(|p| p.water.is_none()));
    assert!(
        original_line
            .samples
            .iter()
            .any(|p| (p.after - p.before).abs() > 0.5)
    );
    assert!(
        r.decide(
            r.data.revision,
            &[(second, Decision::Accepted, String::new())]
        )
        .is_err()
    );
    r.decide(
        r.data.revision,
        &[(first, Decision::Accepted, String::new())],
    )?;
    r.preview(r.data.revision)?;
    let approved = r.chosen(Scope::Preview)?.revision;
    assert!(r.survey(approved, q)?.points[0].water.is_some());
    assert_eq!(p.verify(&assets.join("world"))?, r.data.base);
    Ok(())
}
