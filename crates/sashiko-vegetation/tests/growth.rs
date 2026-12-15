use sashiko_vegetation::*;

fn design(index: usize) -> Design {
    serde_json::from_str(PRESETS[index].1).unwrap()
}

#[test]
fn deterministic_individuals_and_sound_skeletons() {
    let mut d = design(1);
    let tree = grow(&d).unwrap();
    assert_eq!(tree, grow(&d).unwrap());
    d.growth.seed += 1;
    assert_ne!(tree.segments(), grow(&d).unwrap().segments());
    for (i, (base, s)) in tree.axes().enumerate() {
        assert_eq!(s.parent.is_none(), i == 0);
        if let Some(p) = s.parent {
            assert!(p < i);
            assert!(s.year > tree.segments()[p].year);
        }
        assert!(s.tip.y() > 0. && s.tip.length().is_finite() && s.radius > 0.);
        assert_eq!(
            base,
            s.parent.map_or(Vec3::ZERO, |p| tree.segments()[p].tip)
        );
        assert!(s.tip.distance_squared(base) > 1e-10);
    }
}

#[test]
fn canopy_competition_changes_growth_at_the_forest_edge() {
    for index in 0..3 {
        let mut d = design(index);
        let mut offset = [0.; 3];
        for (h, habitat) in Habitat::ALL.into_iter().enumerate() {
            d.environment.habitat = habitat;
            for seed in 0..3 {
                d.growth.seed = seed;
                let t = grow(&d).unwrap();
                let n = t.segments().len();
                offset[h] += t.segments().iter().map(|s| s.tip.x()).sum::<f32>() / n as f32;
            }
        }

        assert!(offset[1] > offset[0]);
    }
}

#[test]
fn capacity_and_cancellation_never_return_a_partial_tree() {
    let mut d = design(0);
    assert_eq!(grow_with_cancel(&d, || true), Err(Error::Cancelled));
    d.growth.max_segments = 2;
    assert_eq!(grow(&d), Err(Error::Capacity("segments")));
    d.growth.age = 1;
    assert_eq!(grow(&d).unwrap().segments().len(), 1);
    d.environment.obstacles.push(Obstacle {
        center: Vec3::Y * 0.4,
        radius: 0.25,
    });
    assert_eq!(grow(&d), Err(Error::Invalid("blocked trunk")));
}
