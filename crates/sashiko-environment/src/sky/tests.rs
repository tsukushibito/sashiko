use super::*;
use crate::{Environment, Keyframe, Settings, Time, Weather};

fn sample(t: u64) -> Snapshot {
    Environment::new(
        Settings::default(),
        [Keyframe {
            at: 0,
            weather: Weather::default(),
        }],
    )
    .unwrap()
    .snapshot(Time {
        solar: t,
        ..Default::default()
    })
}

#[test]
fn twilight_and_daylight_are_continuous() {
    let sky = Sky::default().prepare().unwrap();
    let mut s = sample(79 * DAY);
    let mut previous = 0.0008;
    for n in -2000..9000 {
        let h = n as f32 / 100.;
        s.sun.direction = direction(0., h);
        let v = sky.at(&s);
        assert!(v.sky_lux >= previous && v.sky_lux <= previous * 1.03);
        if n <= 0 {
            assert_eq!(v.direct_lux, 0.)
        }
        previous = v.sky_lux;
    }
    let noon = sky.at(&s);
    assert_eq!(noon.direct_lux, 90000.);
    assert!((noon.sky_lux - 13326.).abs() < 0.01);
    s.background.cloud_cover = 1.;
    let dark = sky.at(&s);
    assert!(dark.direct_lux < 0.1 * noon.direct_lux && dark.sky_lux < noon.sky_lux);
}

#[test]
fn independent_phase_visibility_and_periodic_motion() {
    let recipe = Sky {
        moons: vec![
            Moon {
                orbit: Some(Path {
                    altitude_deg: 90.,
                    ..Path::default()
                }),
                orbit_days: 2.,
                phase_mode: Phase::Cycle,
                ..Default::default()
            },
            Moon {
                id: "second".into(),
                orbit: Some(Path::default()),
                primary: false,
                phase_mode: Phase::Fixed,
                phase_offset: 0.25,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let sky = recipe.prepare().unwrap();
    let dark = sky.at(&sample(0));
    let full = sky.at(&sample(DAY));
    assert_eq!(dark.moons[0].illuminated, 0.);
    assert_eq!(full.moons[0].illuminated, 1.);
    assert_eq!(full.moons[1], dark.moons[1]);
    assert!((full.moons[1].illuminated - 0.5).abs() < 1e-6);
    assert_eq!(full.direct_lux, 0.08);
    let mut controls = [MoonControl::default(); 4];
    controls[0].visible = false;
    let hidden = sky.preview(&sample(DAY), controls);
    assert_eq!(hidden.direct_lux, 0.);
    assert_eq!(hidden.moons[0], Disc::default());
    assert!(full.sky_lux > hidden.sky_lux);
    assert_eq!(sky.at(&sample(DAY * 2)).moons[0].illuminated, 0.);
    assert_eq!(sky.at(&sample(u64::MAX)), sky.at(&sample(u64::MAX)));
}

#[test]
fn validation_and_deterministic_stars() {
    let mut recipe = Sky::default();
    recipe.stars.count = 65537;
    assert!(recipe.clone().prepare().is_err());
    recipe.stars.count = 50;
    recipe.moons = vec![Moon::default(); 2];
    assert!(recipe.clone().prepare().is_err());
    recipe.moons.clear();
    recipe.star.push(Star::default());
    let sky = recipe.clone().prepare().unwrap();
    let mut atlas = sky.atlas();
    assert!(atlas.0 == sky.atlas().0);
    assert!(atlas.set_moon(4, &[]).is_err());
    recipe.stars.seed += 1;
    let other = recipe.prepare().unwrap().atlas();
    assert!(other.0 != atlas.0);
    let manual = |a: &Atlas| {
        let header = 4 * ((5 * 64 + 32) * 2048 + 1024 + 32);
        let [x, y, z, n] = a.0[header..header + 4].try_into().unwrap();
        let first = u32::from_le_bytes([x, y, z, 0]) as usize;
        let k = 4 * 512 * 2048 + 12 * first;
        a.0[k..k + 12 * n as usize]
            .as_chunks::<12>()
            .0
            .iter()
            .find(|p| p[7] == 0)
            .copied()
            .unwrap()
    };
    assert_eq!(manual(&atlas), manual(&other));
    assert!(manual(&atlas)[4] > 0);
}

#[test]
fn point_directions_match_across_cube_faces_and_corners() {
    // Walk every non-empty bin as the shader does, including replicas.
    // A 16-bit sub-bin centre should be accurate to a small fraction of a
    // pixel even on a 4K display.
    for (azimuth_deg, altitude_deg, faces) in [(45., 0., 2), (45., 35.26439, 3), (0., 90., 1)] {
        let star = Star {
            azimuth_deg,
            altitude_deg,
            ..Default::default()
        };
        let sky = Sky {
            stars: Stars {
                count: 0,
                ..Default::default()
            },
            star: vec![star],
            ..Default::default()
        }
        .prepare()
        .unwrap();
        let p = sky.atlas().0;
        let mut hits = [false; 6];
        for (tile, hit) in hits.iter_mut().enumerate() {
            for i in 0..4096 {
                let k = 4 * ((tile * 64 + i / 64) * 2048 + 1024 + i % 64);
                let [a, b, c, n] = p[k..k + 4].try_into().unwrap();
                if n == 0 {
                    continue;
                }
                *hit = true;
                assert_eq!(n, 1);
                let j = 4 * 512 * 2048 + 12 * u32::from_le_bytes([a, b, c, 0]) as usize;
                let offset =
                    |idx| f32::from(u16::from_le_bytes([p[idx], p[idx + 1]])) * 2. / 65535. - 0.5;
                let mut dir = [
                    if tile < 3 { 1. } else { -1. },
                    (i as f32 % 64. + offset(j)) / 32. - 1.,
                    ((i / 64) as f32 + offset(j + 2)) / 32. - 1.,
                ];
                dir.rotate_right(tile % 3);
                let delta =
                    Vec3::from(dir).normalize_or_zero() - direction(azimuth_deg, altitude_deg);
                assert!(delta.length() < 1.5e-6);
            }
        }
        assert_eq!(hits.into_iter().filter(|h| *h).count(), faces);
    }
}

#[test]
fn custom_paths_and_auto_phase_track_the_same_light() {
    let orbit = Path {
        altitude_deg: 60.,
        ..Path::default()
    };
    let sky = Sky {
        sun: Solar {
            orbit: Some(orbit),
            ..Default::default()
        },
        moons: vec![Moon {
            orbit: Some(orbit),
            ..Default::default()
        }],
        ..Default::default()
    }
    .prepare()
    .unwrap();
    let frame = sky.at(&sample(DAY));
    assert_eq!(frame.sun.direction, frame.light_direction);
    assert_eq!(frame.sun.direction, frame.moons[0].direction);
    assert!(frame.moons[0].illuminated < 1e-6);
    let reversed = Path {
        period_days: -1.,
        ..orbit
    };
    let forward = Path {
        period_days: 1.,
        ..orbit
    };
    assert!((forward.at(DAY / 4) - reversed.at(DAY * 3 / 4)).length() < 1e-5);
}

#[test]
fn crowded_catalog_is_bounded_and_prefers_authored_sources() {
    let sky = Sky {
        stars: Stars {
            count: 400,
            clusters: vec![Cluster {
                count: 400,
                azimuth_deg: 0.,
                altitude_deg: 0.,
                radius_deg: 0.,
            }],
            ..Default::default()
        },
        star: vec![Star::default()],
        ..Default::default()
    }
    .prepare()
    .unwrap();
    let atlas = sky.atlas();
    let k = 4 * ((5 * 64 + 32) * 2048 + 1024 + 32);
    assert_eq!(atlas.0[k + 3], 24);
    let first = u32::from_le_bytes([atlas.0[k], atlas.0[k + 1], atlas.0[k + 2], 0]) as usize;
    assert_eq!(atlas.0[4 * 512 * 2048 + 12 * first + 7], 0);
    let mut invalid = sky.settings().clone();
    invalid.stars.count = 399;
    assert!(invalid.prepare().is_err());
}
