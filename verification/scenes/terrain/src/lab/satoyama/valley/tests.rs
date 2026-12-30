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
    let (_, valley) = layout();
    let [x, _, z] = climb::CROSSING;
    let path = &valley.trail.path;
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
