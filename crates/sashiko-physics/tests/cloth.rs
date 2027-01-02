use sashiko_math::{Pose3, Vec3};
use sashiko_physics::cloth::*;
use std::f32::consts::TAU;

const DT: f32 = 1. / 60.;
fn tick(targets: &[Vec3]) -> Step<'_> {
    Step {
        targets,
        root: Pose3::IDENTITY,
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
            max_distance: if pin { 0. } else { 10. },
        },
        Particle {
            rest: -Vec3::Y * 0.5,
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
