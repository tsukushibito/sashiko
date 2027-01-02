use sashiko_math::{Pose3, Vec3};
use sashiko_physics::cloth::*;
use std::f32::consts::TAU;

const DT: f32 = 1. / 60.;
fn tick(targets: &[Vec3]) -> Step<'_> {
    Step {
        targets,
        root: Pose3::IDENTITY,
        normals: None,
        previous: &[],
        current: &[],
        ground: None,
        gravity: -Vec3::Y * 9.81,
        wind: Vec3::ZERO,
        seconds: DT,
    }
}
fn line(pin: bool, settings: Settings) -> Cloth {
    let p = [
        Particle {
            rest: Vec3::ZERO,
            backstop: None,
            max_distance: if pin { 0. } else { 10. },
        },
        Particle {
            rest: -Vec3::Y * 0.5,
            backstop: None,
            max_distance: 10.,
        },
    ];
    Cloth::new(
        ClothAsset::chain(&p, 0.05, Fabric::default()).unwrap(),
        settings,
    )
    .unwrap()
}
fn inertial() -> Settings {
    Settings {
        damping_per_second: 0.,
        ..Default::default()
    }
}

#[test]
fn hanging_strip_and_substep_compliance() {
    let p = [
        Vec3::ZERO,
        Vec3::X * 0.2,
        -Vec3::Y * 0.3,
        Vec3::new(0.2, -0.3, 0.),
    ];
    let fabric = Fabric {
        stretch: 0.04,
        shear: 1e4,
        ..Default::default()
    };
    let asset = ClothAsset::strip(
        &p.map(|rest| Particle {
            rest,
            backstop: None,
            max_distance: -rest.y(),
        }),
        2,
        fabric,
    )
    .unwrap();
    // Gravity on the lower half of a 20 x 30 cm patch, shared by two vertical springs.
    let extension = 0.2 * 0.3 * fabric.kg_per_m2 * 9.81 * 0.25 * fabric.stretch;
    let mut lengths = Vec::new();
    for substeps in [2, 4, 8] {
        let mut c = Cloth::new(
            asset.clone(),
            Settings {
                substeps,
                ..Default::default()
            },
        )
        .unwrap();
        for _ in 0..120 {
            c.step(tick(&p)).unwrap();
        }
        let x = c.positions();
        let length = ((x[2] - x[0]).length() + (x[3] - x[1]).length()) * 0.5;
        assert!(
            (length - 0.3 - extension).abs() < extension * 0.03,
            "{substeps}: {length}"
        );
        lengths.push(length);
    }
    assert!(
        lengths
            .iter()
            .all(|l| (l - lengths[0]).abs() < extension * 0.03)
    );
}

#[test]
fn pendulum_period_and_free_fall() {
    let mut c = line(true, inertial());
    let p = [Vec3::ZERO, Vec3::new(0.05, -0.497494, 0.)];
    c.reset(&p, Pose3::IDENTITY).unwrap();
    let mut crossings = vec![];
    let mut prev = p[1].x();
    for t in 1..160 {
        c.step(tick(&p)).unwrap();
        let now = c.positions()[1].x();
        if prev >= 0. && now < 0. {
            crossings.push(t);
        }
        prev = now;
    }
    let period = (crossings[1] - crossings[0]) as f32 * DT;
    assert!((period - TAU * (0.5f32 / 9.81).sqrt()).abs() < 2. * DT);
    let mut c = line(false, inertial());
    for _ in 0..12 {
        c.step(tick(&p)).unwrap();
    }
    assert!((c.positions()[0].y() + 0.5 * 9.81 * 0.2 * 0.2).abs() < 0.005);
}

#[test]
fn sudden_stop_and_interpolation() {
    let particles = std::array::from_fn::<_, 8, _>(|i| Particle {
        rest: -Vec3::Y * (i as f32 * 0.08),
        backstop: None,
        max_distance: if i == 0 { 0. } else { 2. },
    });
    let mut c = Cloth::new(
        ClothAsset::chain(&particles, 0.06, Fabric::default()).unwrap(),
        Settings::default(),
    )
    .unwrap();
    for t in 1..150 {
        let root = Pose3::from_translation(Vec3::X * (t.min(24) as f32 * 0.07));
        let targets = particles.map(|p| root.transform_point(p.rest));
        let previous = c.positions().to_vec();
        c.step(Step {
            root,
            ..tick(&targets)
        })
        .unwrap();
        let mut out = [Vec3::ZERO; 8];
        c.interpolate(0.5, &mut out).unwrap();
        for ((a, b), p) in previous.into_iter().zip(c.positions()).zip(out) {
            assert_eq!(p, (a + *b) * 0.5);
        }
        for edge in c.positions().windows(2) {
            assert!((edge[0] - edge[1]).length() <= 0.08 * 1.031, "{t} {edge:?}");
        }
    }
}

#[test]
fn fast_limb_and_smooth_initial_recovery() {
    let mut c = line(
        false,
        Settings {
            substeps: 1,
            ..Default::default()
        },
    );
    let p = [Vec3::ZERO, -Vec3::Y * 0.5];
    let limb = |x| Capsule {
        a: Vec3::new(x, -0.7, 0.),
        b: Vec3::new(x, 0.2, 0.),
        radii: [0.033, 0.046],
    };
    c.step(Step {
        previous: &[limb(-0.12)],
        current: &[limb(0.12)],
        gravity: Vec3::ZERO,
        ..tick(&p)
    })
    .unwrap();
    assert!(c.positions().iter().all(|p| p.x() > 0.155));
    c.reset(&p, Pose3::IDENTITY).unwrap();
    let body = [Capsule::sphere(Vec3::ZERO, 0.08)];
    for t in 1..=12 {
        c.step(Step {
            normals: None,
            previous: &body,
            current: &body,
            gravity: Vec3::ZERO,
            ..tick(&p)
        })
        .unwrap();
        if t == 1 {
            assert!(c.positions()[0].length() < 0.011);
        }
    }
    assert!(body[0].distance(c.positions()[0]) >= 0.);
}

#[test]
fn friction_holds_a_strip_on_the_body() {
    let p = [
        Vec3::ZERO,
        Vec3::Z * 0.3,
        -Vec3::Y * 0.5,
        Vec3::new(0., -0.5, 0.3),
    ];
    let asset = ClothAsset::strip(
        &p.map(|rest| Particle {
            rest,
            backstop: None,
            max_distance: 1.,
        }),
        2,
        Fabric::default(),
    )
    .unwrap();
    let leg = Capsule {
        a: Vec3::new(-0.106, 0.1, 0.),
        b: Vec3::new(-0.106, -0.6, 0.),
        radii: [0.1; 2],
    };
    let body = [
        leg,
        Capsule {
            a: leg.a + p[1],
            b: leg.b + p[1],
            ..leg
        },
    ];
    let mut c = Cloth::new(asset, Settings::default()).unwrap();
    for _ in 0..90 {
        c.step(Step {
            normals: None,
            previous: &body,
            current: &body,
            gravity: Vec3::new(-9.81, -2., 0.),
            ..tick(&p)
        })
        .unwrap();
    }
    for (x, target) in c.positions().iter().zip(p) {
        assert!(x.distance_squared(target) < 1e-7);
    }
}

#[test]
fn chain_drag_uses_relative_wind() {
    let p = [Vec3::ZERO, -Vec3::Y * 0.5];
    let mut c = line(false, Settings::default());
    for speed in [-5., 0., 5.] {
        c.reset(&p, Pose3::IDENTITY).unwrap();
        c.step(Step {
            wind: Vec3::X * speed,
            gravity: Vec3::ZERO,
            ..tick(&p)
        })
        .unwrap();
        assert_eq!(c.positions()[1].x().total_cmp(&0.), speed.total_cmp(&0.));
    }
    let mut c = line(
        false,
        Settings {
            translation_inertia: 0.,
            ..inertial()
        },
    );
    let root = Pose3::from_translation(Vec3::X * DT);
    let targets = p.map(|v| root.transform_point(v));
    c.step(Step {
        wind: Vec3::X,
        gravity: Vec3::ZERO,
        root,
        ..tick(&targets)
    })
    .unwrap();
    assert!((c.positions()[1].x() - DT).abs() < 1e-7);
}

#[test]
fn finite_triangles_and_translation_relative_air() {
    let p = [Vec3::ZERO, Vec3::X, -Vec3::Y, Vec3::X - Vec3::Y];
    let points = p.map(|rest| Particle {
        rest,
        backstop: None,
        max_distance: 1.,
    });
    assert!(ClothAsset::tube(&points, 2, Fabric::default()).is_err());
    assert!(ClothAsset::strip(&[points[0]; 4], 2, Fabric::default()).is_err());
    assert!(ClothAsset::chain(&points, 0., Fabric::default()).is_err());
    let a = ClothAsset::strip(&points, 2, Fabric::default()).unwrap();
    let mut c = Cloth::new(
        a,
        Settings {
            translation_inertia: 0.,
            ..inertial()
        },
    )
    .unwrap();
    let root = Pose3::from_translation(Vec3::Z * (DT * 3.));
    let targets = p.map(|x| root.transform_point(x));
    for speed in [0., 3., 6.] {
        c.reset(&p, Pose3::IDENTITY).unwrap();
        c.step(Step {
            root,
            wind: Vec3::Z * speed,
            gravity: Vec3::ZERO,
            ..tick(&targets)
        })
        .unwrap();
        let delta = c.positions()[0].z() - targets[0].z();
        if speed == 3. {
            assert!(delta.abs() < 1e-6);
        } else {
            assert!(delta * (speed - 3.) > 0.);
        }
    }
}

#[test]
fn floor_activation_and_failed_calculation_preserve_history() {
    let p = [Vec3::Y, -Vec3::Y * 0.5];
    let mut c = line(false, Settings::default());
    c.settle(
        Step {
            ground: Some(0.),
            ..tick(&p)
        },
        90,
    )
    .unwrap();
    assert_eq!(c.positions(), c.previous_positions());
    assert!(c.positions()[1].y() >= c.asset().radius() - 1e-6);
    let before = c.positions().to_vec();
    let step = Step {
        wind: Vec3::X * 1e19,
        seconds: 1e18,
        ..tick(&p)
    };
    assert_eq!(c.step(step), Err(Error::Numerical));
    assert_eq!(c.positions(), before);
    assert_eq!(c.previous_positions(), before);
}

#[test]
fn deterministic_rejection_reset_and_teleport() {
    let mut a = line(true, Settings::default());
    let mut b = line(true, Settings::default());
    let p = [Vec3::ZERO, -Vec3::Y * 0.5];
    for t in 0..10_000 {
        let step = Step {
            wind: Vec3::X * (t as f32 * 0.1).sin(),
            ..tick(&p)
        };
        if t == 100 {
            let before = a.positions().to_vec();
            for bad in [
                Step {
                    seconds: f32::NAN,
                    ..step
                },
                Step {
                    targets: &p[..1],
                    ..step
                },
                Step {
                    wind: Vec3::X * f32::MAX,
                    ..step
                },
                Step {
                    current: &[Capsule::sphere(Vec3::ZERO, 1.)],
                    ..step
                },
            ] {
                assert!(a.step(bad).is_err());
                assert_eq!(a.positions(), before);
            }
            assert!(a.reset(&[Vec3::ONE; 1], Pose3::IDENTITY).is_err());
        }
        a.step(step).unwrap();
        b.step(step).unwrap();
        for (x, y) in a.positions().iter().zip(b.positions()) {
            assert_eq!(
                x.to_array().map(f32::to_bits),
                y.to_array().map(f32::to_bits)
            );
        }
    }
    let root = Pose3::from_translation(Vec3::X * 100.);
    let q = p.map(|v| root.transform_point(v));
    a.teleport(&q, root).unwrap();
    b.reset(&q, root).unwrap();
    let mut out = p;
    a.interpolate(0., &mut out).unwrap();
    assert_eq!(out, q);
    for c in [&mut a, &mut b] {
        c.step(Step {
            root,
            gravity: Vec3::ZERO,
            ..tick(&q)
        })
        .unwrap();
        assert_eq!(c.positions(), q);
    }
}

fn skirt(
    backstop: Option<f32>,
    follow_target_lengths: bool,
    deformation_inertia: f32,
) -> (Cloth, [Vec3; 12]) {
    let rest =
        std::array::from_fn(|i| Vec3::new((i % 4) as f32 * 0.1 - 0.15, -0.12 * (i / 4) as f32, 0.));
    let particles = rest.map(|p| Particle {
        rest: p,
        max_distance: if p.y() == 0. { 0. } else { 0.3 },
        backstop,
    });
    let asset = ClothAsset::strip(&particles, 4, Fabric::default()).unwrap();
    (
        Cloth::new(
            asset,
            Settings {
                follow_target_lengths,
                deformation_inertia,
                ..Settings::default()
            },
        )
        .unwrap(),
        rest,
    )
}

#[test]
fn backstop_moves_turns_holds_and_releases() {
    let (mut cloth, rest) = skirt(Some(0.008), false, 1.);
    let mut resting = rest;
    for frame in 0..360 {
        let angle = (frame.min(90) as f32 / 90.) * 1.3;
        let (s, c) = angle.sin_cos();
        let n = Vec3::new(s, 0., c);
        let targets =
            rest.map(|p| Vec3::new(c, 0., -s) * p.x() + Vec3::Y * p.y() + Vec3::X * (0.1 * angle));
        cloth
            .step(Step {
                normals: Some(&[n; 12]),
                wind: n * if frame < 330 { -6. } else { 6. },
                ..tick(&targets)
            })
            .unwrap();
        for (i, &p) in cloth.positions().iter().enumerate() {
            let gap = (p - targets[i]).dot(n);
            assert!(gap >= -0.008001, "{frame}/{i}: {gap}");
            if frame == 240 {
                resting[i] = p;
                if i >= 4 {
                    assert!(gap < -0.00799, "{i}: {gap}");
                }
            }
            if (241..330).contains(&frame) {
                assert!(
                    p.distance_squared(resting[i]) < 1e-10,
                    "{frame}/{i}: {p:?} {:?}",
                    resting[i]
                );
            }
            if frame == 359 && i >= 8 {
                assert!(gap > 0.06, "{gap}");
            }
        }
    }
}

#[test]
fn widening_without_forces_only_follows_when_enabled() {
    for follow in [false, true] {
        let (mut cloth, rest) = skirt(None, follow, 0.);
        for frame in 1..=36 {
            let width = 1. + 0.4 * frame.min(18) as f32 / 18.;
            let targets = rest.map(|p| Vec3::new(p.x() * width, p.y(), 0.));
            cloth
                .step(Step {
                    gravity: Vec3::ZERO,
                    ..tick(&targets)
                })
                .unwrap();
            let hem = cloth.positions()[11] - cloth.positions()[8];
            if follow {
                for (p, target) in cloth.positions().iter().zip(targets) {
                    assert!(
                        p.distance_squared(target) < 1e-10,
                        "{frame}: {p:?} {target:?}"
                    );
                }
            } else if frame == 36 {
                assert!(hem.length() < 0.31);
            }
        }
    }
}

#[test]
fn deformation_inertia_allows_lag_without_retracting_the_widened_hem() {
    let [carried, partial, free] = [0., 0.5, 1.].map(|share| {
        let (mut cloth, rest) = skirt(Some(0.), true, share);
        // Widen as the surface recedes. Match its air velocity so a fully
        // carried panel sees no normal drag.
        for frame in 1..=18 {
            let t = frame as f32 / 18.;
            let targets = rest.map(|p| p + Vec3::X * (0.4 * p.x() * t) - Vec3::Z * (0.09 * t));
            cloth
                .step(Step {
                    gravity: Vec3::ZERO,
                    normals: Some(&[Vec3::Z; 12]),
                    wind: -Vec3::Z * 0.3,
                    ..tick(&targets)
                })
                .unwrap();
            let p = cloth.positions();
            assert!(p.iter().zip(targets).all(|(x, q)| x.z() >= q.z() - 1e-6));
            assert!((p[11] - p[8]).length() > 0.3 * (1. + 0.4 * t) * 0.99);
        }
        let p = cloth.positions();
        0.09 + (p[8].z() + p[11].z()) * 0.5
    });
    assert!(carried.abs() < 1e-5);
    assert!(
        carried < partial && partial < free && free > 0.001,
        "{carried}, {partial}, {free}"
    );
}

#[test]
fn deformation_inertia_is_independent_of_lengths_and_root_motion() {
    assert_eq!(Settings::default().deformation_inertia, 1.);
    let rest = [Vec3::ZERO, -Vec3::Y * 0.5];
    let points = rest.map(|rest| Particle {
        rest,
        backstop: None,
        max_distance: 1.,
    });
    let asset = ClothAsset::chain(&points, 0.05, Fabric::default()).unwrap();
    for share in [-0.1, 1.1, f32::NAN, f32::INFINITY] {
        assert!(matches!(
            Cloth::new(
                asset.clone(),
                Settings {
                    deformation_inertia: share,
                    ..Default::default()
                }
            ),
            Err(Error::Input)
        ));
    }
    // A root translation plus an equal pose offset along the ribbon.
    let root = Pose3::from_translation(Vec3::Y * 0.05);
    let targets = rest.map(|p| p + Vec3::Y * 0.1);
    for follow_target_lengths in [false, true] {
        for deformation_inertia in [0., 0.5, 1.] {
            let mut cloth = Cloth::new(
                asset.clone(),
                Settings {
                    translation_inertia: 1.,
                    deformation_inertia,
                    follow_target_lengths,
                    ..Default::default()
                },
            )
            .unwrap();
            cloth
                .step(Step {
                    root,
                    gravity: Vec3::ZERO,
                    ..tick(&targets)
                })
                .unwrap();
            assert!((cloth.positions()[0].y() - 0.05 * (1. - deformation_inertia)).abs() < 1e-6);
        }
    }
}

#[test]
fn backstop_and_target_lengths_at_a_running_stop() {
    let (mut cloth, rest) = skirt(Some(0.), true, 1.);
    let leg = |z| Capsule {
        a: Vec3::new(0.04, -0.09, z - 0.065),
        b: Vec3::new(0.08, -0.3, z - 0.065),
        radii: [0.085, 0.09],
    };
    let mut previous = [leg(0.)];
    for frame in 0..120 {
        let z = frame.min(30) as f32 * 3.6 * DT;
        let root = Pose3::from_translation(Vec3::Z * z);
        let targets = rest.map(|p| root.transform_point(p + Vec3::X * (p.x() * z * 0.2)));
        let current = [leg(z)];
        cloth
            .step(Step {
                root,
                normals: Some(&[Vec3::Z; 12]),
                previous: &previous,
                current: &current,
                ..tick(&targets)
            })
            .unwrap();
        for (i, &p) in cloth.positions().iter().enumerate() {
            assert!(p.z() >= z - 1e-6);
            if frame > 12 && i >= 4 {
                assert!(current[0].distance(p) >= cloth.asset().radius() - 1e-5);
                assert!(p.distance_squared(cloth.positions()[i - 4]) < (0.12 * 1.03_f32).powi(2));
            }
        }
        previous = current;
    }
}

#[test]
fn backstop_validation_and_replay() {
    let (mut a, rest) = skirt(Some(0.), true, 0.65);
    let (mut b, _) = skirt(Some(0.), true, 0.65);
    let mut points = a.asset().particles().to_vec();
    for bad in [-0.1, f32::NAN, f32::INFINITY] {
        points[5].backstop = Some(bad);
        assert!(ClothAsset::strip(&points, 4, Fabric::default()).is_err());
    }
    for frame in 0..10_000 {
        let (s, c) = (frame as f32 * 0.03).sin_cos();
        let targets = rest.map(|p| p + Vec3::X * (0.2 * (1. - c) * p.x()));
        let (x, z) = (0.3 * s).sin_cos();
        let normals = [Vec3::new(x, 0., z); 12];
        let step = Step {
            normals: Some(&normals),
            wind: Vec3::Z * (s * 4.),
            ..tick(&targets)
        };
        if frame == 80 {
            for ns in [
                None,
                Some(&normals[..11]),
                Some(&[Vec3::ZERO; 12]),
                Some(&[Vec3::Y * 1.01; 12]),
                Some(&[Vec3::Z * f32::NAN; 12]),
            ] {
                let bad = Step {
                    normals: ns,
                    ..step
                };
                assert_eq!(a.step(bad), Err(Error::Input));
                assert_eq!(a.settle(bad, 2), Err(Error::Input));
                assert_eq!(a.positions(), b.positions());
                assert_eq!(a.previous_positions(), b.previous_positions());
            }
        }
        a.step(step).unwrap();
        b.step(step).unwrap();
        for (p, q) in a.positions().iter().zip(b.positions()) {
            assert_eq!(
                p.to_array().map(f32::to_bits),
                q.to_array().map(f32::to_bits)
            );
        }
    }
}

#[test]
fn mixed_backstops_take_priority_over_the_floor_but_never_move_pins() {
    let rest = [Vec3::ZERO, Vec3::X, Vec3::X * 2.];
    let points = std::array::from_fn::<_, 3, _>(|i| Particle {
        rest: rest[i],
        max_distance: if i == 0 { 0. } else { 0.1 },
        backstop: [Some(0.), Some(0.001), None][i],
    });
    let asset = ClothAsset::chain(&points, 0.1, Fabric::default()).unwrap();
    let mut cloth = Cloth::new(asset, Settings::default()).unwrap();
    let ns = [-Vec3::Y; 3];
    let step = Step {
        normals: Some(&ns),
        ground: Some(0.),
        ..tick(&rest)
    };
    cloth.settle(step, 3).unwrap();
    let p = cloth.positions();
    assert_eq!(p[0], rest[0]);
    assert!((p[1].y() - 0.001).abs() < 1e-6);
    // Initial floor recovery may carry the free particle above the floor.
    assert!(p[2].y() >= cloth.asset().radius() - 1e-6);
}

#[test]
fn following_allows_short_links_and_long_tethers() {
    let (mut cloth, rest) = skirt(None, true, 1.);
    for scale in [0.6, 1.4] {
        let targets = rest.map(|p| p * scale);
        cloth.reset(&targets, Pose3::IDENTITY).unwrap();
        for _ in 0..60 {
            cloth
                .step(Step {
                    gravity: Vec3::ZERO,
                    ..tick(&targets)
                })
                .unwrap();
        }
        for (p, target) in cloth.positions().iter().zip(targets) {
            assert!(p.distance_squared(target) < 1e-10);
        }
    }
}
