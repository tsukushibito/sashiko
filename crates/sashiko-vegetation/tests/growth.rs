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
        let mut population = [0; 3];
        for (h, habitat) in Habitat::ALL.into_iter().enumerate() {
            d.environment.habitat = habitat;
            for seed in 0..3 {
                d.growth.seed = seed;
                let t = grow(&d).unwrap();
                let n = t.segments().len();
                population[h] += n;
                offset[h] += t.segments().iter().map(|s| s.tip.x()).sum::<f32>() / n as f32;
            }
        }

        assert!(offset[1] > offset[0]);
        assert!(population[2] < population[0]);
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

#[test]
fn loaded_branches_avoid_ground_and_obstacles_without_stretching() {
    // An early, drooping whorl shifts the base of its twigs near the ground.
    let mut d = Design::preset("sugi").unwrap();
    d.growth.seed = 56;
    d.species.first_branch = 1;
    d.species.angle_deg = 94.;
    d.species.gravitropism = -0.15;
    d.species.flexibility = 1.;
    let rock = Obstacle {
        center: Vec3::new(2., 3., 0.),
        radius: 1.5,
    };
    d.environment.obstacles.push(rock);
    d.growth.simulation = Simulation::Light;
    let rest = grow(&d).unwrap();
    let axes: std::collections::HashMap<_, _> = rest
        .axes()
        .map(|(base, s)| (s.id, (s.tip, (s.tip - base).length())))
        .collect();
    d.growth.simulation = Simulation::Full;
    let bent = grow(&d).unwrap();
    let mut lowered = false;
    for (base, s) in bent.axes() {
        let (tip, length) = axes[&s.id];
        let ab = s.tip - base;
        assert!((ab.length() - length).abs() < 1e-5);
        assert!(s.tip.y() > 0.);
        let t = ((rock.center - base).dot(ab) / ab.dot(ab)).clamp(0., 1.);
        assert!(rock.center.distance_squared(base + ab * t) > rock.radius.powi(2));
        lowered |= s.tip.y() < tip.y() - 0.05;
    }
    assert!(lowered);
}
