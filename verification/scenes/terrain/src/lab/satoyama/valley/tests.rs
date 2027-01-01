use super::*;

// Exercise the authored layers in ordinary CI without generating the
// kilometre-wide meshes or loading the vegetation assets.
fn layout() -> (TerrainDocument, Valley) {
    let mut doc = crate::lab::ravine();
    crate::lab::pine::plant(&mut doc, true);
    super::super::hills(&mut doc, true).unwrap();
    let valley = Valley::shape(&mut doc).unwrap();
    doc.validate().unwrap();
    (doc, valley)
}

#[test]
fn both_tributaries_join_the_last_river_pass_at_its_water_level() {
    let (doc, _) = layout();
    let mut rivers = doc
        .layers
        .iter()
        .filter(|l| l.enabled)
        .flat_map(|l| &l.strokes)
        .filter_map(|s| match &s.effect {
            TerrainEffect::River { levels, .. } => Some((&s.area.points, levels)),
            _ => None,
        })
        .rev();
    let (main, heights) = rivers.next().unwrap();
    let mut confluences = Vec::new();
    for (fork, levels) in rivers {
        assert!(levels.windows(2).all(|p| p[0] > p[1]));
        let mouth = fork.last().unwrap();
        let knot = main.iter().position(|p| p == mouth).unwrap();
        assert_eq!(levels.last(), Some(&heights[knot]));
        let [x, z] = *mouth;
        let [a, b] = fork[fork.len() - 2];
        let [u, v] = main[knot + 1];
        assert!(
            (x - a) * (u - x) + (z - b) * (v - z) > 0.,
            "opposing currents at {mouth:?}"
        );
        confluences.push(knot);
    }
    confluences.sort_unstable();
    confluences.dedup();
    assert_eq!(confluences.len(), 2);
}

#[test]
fn trail_bridges_the_open_river_between_two_landings() {
    let (doc, valley) = layout();
    let [x, _, z] = climb::CROSSING;
    let path = &valley.trail.path;
    let route = &doc.scene.tracks["saddle"];
    assert_eq!(&route.path, path);
    assert!(!route.cart);
    assert_eq!(
        doc.scene.tracks["forest"].path,
        valley.lanes[FOREST_LANE].path
    );
    assert!(!doc.scene.tracks["forest"].cart);
    let fork = path[0];
    assert!(valley.lanes[FOREST_LANE].path.contains(&fork));
    assert_eq!(path.last(), Some(&climb::LOOKOUT));
    assert!(valley.stream.touches([x, z]));
    let (left, right) = path
        .windows(2)
        .find(|p| p[0][1] > z && p[1][1] <= z)
        .map(|p| (p[0], p[1]))
        .unwrap();
    for landing in [left, right] {
        assert_eq!(landing[0], x);
        assert!(!valley.stream.touches(landing));
        assert!((landing[1] - z).abs() < 10.2);
    }
}

#[test]
fn wear_follows_the_graded_lines_across_material_boundaries() {
    let (doc, valley) = layout();
    let tracks = &doc.scene.tracks;
    assert_eq!(tracks.len(), 6);
    for (index, name) in ["west", "east", "forest", "hamlet"].into_iter().enumerate() {
        assert!(!tracks[name].cart);
        assert_eq!(tracks[name].path, valley.lanes[index].path);
        assert!(tracks[name].radius < TRACKS[index].1);
        assert!(tracks[name].radius > valley.lanes[index].radius);
        assert!(doc.layers.iter().flat_map(|l| &l.strokes).any(|s| {
            matches!(s.effect, TerrainEffect::Footpath { depth_m } if depth_m > 0.)
                && s.area.radius <= valley.lanes[index].radius
                && s.area.polyline().eq(tracks[name].path.iter().copied())
        }));
    }
    let path = &tracks["meadow"];
    assert!(!path.cart);
    assert_eq!(path.path.first(), TRAIL.first());
    assert_eq!(path.path.last(), TRAIL.last());
    for knot in TRAIL {
        assert!(path.distance_squared(knot) < 1e-6);
    }
}

#[test]
fn a_walked_turn_guides_the_way_to_the_footbridge_without_posts_or_wheel_cuts() {
    let (mut doc, _) = layout();
    let mut grades = 0;
    let mut bend = None;
    for s in doc
        .layers
        .iter()
        .filter(|l| l.enabled)
        .flat_map(|l| &l.strokes)
    {
        match &s.effect {
            TerrainEffect::Road { grading, .. } => {
                assert!(grading.is_some_and(|g| !g.wheel_ruts));
                grades += 1;
            }
            TerrainEffect::Footpath { .. } if s.area.points.last() == Some(&[174., -29.]) => {
                bend = Some(&s.area);
            }
            _ => {}
        }
    }
    assert_eq!(grades, TRACKS.len() + 2);
    let bend = bend.expect("the cut for the wide path must not erase the turn");
    for (name, point) in [
        ("forest", bend.points[0]),
        ("saddle", *bend.points.last().unwrap()),
    ] {
        assert!(doc.scene.tracks[name].distance_squared(point) < 0.01);
    }
    structures::build(&mut doc.scene);
    for [x, z] in [[172.5, -28.1], [181., -73.4], [144.4, -175.]] {
        assert!(
            !doc.scene
                .blocks
                .iter()
                .any(|b| { (b.base[0] - x).hypot(b.base[2] - z) < 1.5 })
        );
    }
}

#[test]
fn cedar_boughs_clear_the_turn_onto_the_logging_road() {
    let (mut doc, _) = layout();
    let scene = &mut doc.scene;
    let cedar = &STOCK[2];
    let edge = cedar.variants[1];
    scene.woodland.insert(edge.into(), cedar.material.into());
    // A stem beside the bend and one farther up the same slope.
    let stems = [[158.6, -6.31], [149.3, -3.5]];
    let start = scene.plants.len();
    for (i, xz) in stems.into_iter().enumerate() {
        scene.plants.push(Plant {
            id: (start + i + 1) as u64,
            asset: edge.into(),
            trunk: cedar.trunk,
            xz,
            scale: 1.1,
            yaw: 0.,
        });
    }
    let crown = CrownSet {
        stock: cedar,
        height_m: 18.5,
        spread_m: 7.7,
    };
    let mut counts = [0, 2, 0];
    Valley::prune_cedars(scene, start, &crown, &mut counts);
    assert_eq!(counts, [0, 1, 1]);
    let pair = &scene.plants[start..];
    assert_eq!(pair[0].asset, cedar.variants[2]);
    assert_eq!(pair[1].asset, edge);
    for (tree, xz) in pair.iter().zip(stems) {
        assert_eq!(tree.xz, xz);
        assert_eq!(tree.trunk, cedar.trunk);
        assert_eq!(tree.scale, 1.1);
    }
}

#[test]
fn debris_tongues_leave_both_treads_and_tributary_beds_open() {
    let (doc, mut valley) = layout();
    let trail = &doc.scene.tracks["saddle"];
    let road = &doc.scene.tracks["forest"];
    for channel in &mut valley.forks {
        channel.radius = 1.;
    }
    for slip in slips::scars() {
        for k in 0..=10 {
            let p = slip.at(k as f32 / 10., 0.);
            assert!(
                !valley.forks.iter().any(|f| f.touches(p)),
                "slide obstructs a watercourse at {p:?}"
            );
            for lane in [trail, road] {
                assert!(
                    lane.distance_squared(p).sqrt() > lane.radius + 1.,
                    "slide crosses a path at {p:?}"
                );
            }
        }
    }
}
