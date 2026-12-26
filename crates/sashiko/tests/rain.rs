#![cfg(all(feature = "rendering", feature = "vfx"))]

use sashiko::{
    environment::{
        Environment, Keyframe, SECOND, Snapshot, Time, Weather,
        water::{Receiver, Response, WaterGrid},
    },
    math::{Vec2, Vec3},
    rain::{
        Patch, Puddles, Rain, RainContact, RainImpact, RainModel, RainSettings, RainSurface,
        RippleField, WetMaterial,
    },
};
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_renderer_pbr::material::Materials;

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

fn forecast(rain_mm_h: f32) -> Snapshot {
    Environment::new(
        Default::default(),
        [Keyframe {
            at: 0,
            weather: Weather {
                rain_mm_h,
                wind: Vec2::new(3., 0.),
                ..Default::default()
            },
        }],
    )
    .unwrap()
    .snapshot(Time::default())
}

const PATCH: Patch = Patch {
    center: Vec2::ZERO,
    size: Vec2::new(4., 4.),
};

#[test]
#[ignore = "fixed-step rain cost on an idle host"]
fn rain_tick_cost() {
    use std::{hint::black_box, time::Instant};
    let mut rain = Rain::new(PATCH, 6.7, 42).unwrap();
    let weather = forecast(24.);
    let mut times = Vec::with_capacity(2400);
    for tick in 0..2520 {
        let start = Instant::now();
        rain.tick(
            black_box(&weather),
            1000.,
            |a, b| (b.y() <= 0.).then(|| RainContact::at(a + (b - a) * (a.y() / (a.y() - b.y())))),
            |hit| {
                black_box(hit);
            },
        )
        .unwrap();
        let ns = start.elapsed().as_nanos();
        if tick >= 120 {
            times.push(ns);
        }
    }
    times.sort_unstable();
    println!(
        "rain_tick ns p50={} p95={} p99={} {:?}",
        times[1200],
        times[2280],
        times[2376],
        rain.stats()
    );
}

#[test]
#[ignore = "CPU cost of rasterizing film, puddles and overlapping rings"]
fn rain_maps_cost() {
    use std::{hint::black_box, time::Instant};
    let mut materials = Materials::default();
    let patch = Patch {
        center: Vec2::new(0., -0.5),
        size: Vec2::new(15.5, 11.5),
    };
    let surface = WetMaterial {
        dry: [0.5; 3],
        wet: [0.2; 3],
        dry_roughness: 0.7,
        wet_roughness: 0.3,
    };
    let mut puddles = Puddles::new(&mut materials, surface, patch, [512, 384], 96).unwrap();
    let mut storm = forecast(24.);
    let mut water = WaterGrid::new(&storm, Vec2::new(-7.8, -6.5), 0.4, [40, 31], |p| {
        let mut r = Receiver::open(Response::SOIL);
        r.basin_mm = (0.18 - 0.02 * p.dot(p)).max(0.);
        (0., r)
    })
    .unwrap();
    storm.time.weather = SECOND * 120;
    water.advance(&storm).unwrap();
    let mut times = Vec::with_capacity(1200);
    for i in 0..1320 {
        let angle = i as f32 * 0.35;
        puddles.tick();
        assert!(puddles.impact(Vec2::new(angle.sin(), angle.cos()), &water));
        let start = Instant::now();
        puddles
            .update(black_box(&mut materials), black_box(&water))
            .unwrap();
        let ns = start.elapsed().as_nanos();
        if i >= 120 {
            times.push(ns);
        }
    }
    times.sort_unstable();
    let mut hash = 0_u64;
    for name in ["water", "ripples"] {
        for pixel in materials
            .frame_pixels_mut(puddles.material(), name)
            .unwrap()
        {
            hash = hash
                .wrapping_mul(31)
                .wrapping_add(u32::from_le_bytes(*pixel) as u64);
        }
    }
    println!(
        "rain_maps ns p50={} p95={} p99={} checksum={hash}",
        times[599], times[1139], times[1187]
    );
}

// Keep the counting interval isolated in its own test executable.
#[test]
fn rain_is_bounded_replayable_and_allocation_free_through_retirement() {
    let mut materials = Materials::default();
    let surface = WetMaterial {
        dry: [0.5; 3],
        wet: [0.2; 3],
        dry_roughness: 0.7,
        wet_roughness: 0.3,
    };
    let mut puddles = Puddles::new(&mut materials, surface, PATCH, [128, 128], 2).unwrap();
    let h = puddles.material();
    let rock = surface.create(&mut materials).unwrap();
    let heavy = forecast(90.);
    let mut storm = forecast(24.);
    let dry = forecast(0.);
    let mut water = WaterGrid::new(&storm, Vec2::new(-2., -2.), 1., [5, 5], |_| {
        (
            0.,
            Receiver {
                basin_mm: 2.,
                ..Receiver::open(Response::SOIL)
            },
        )
    })
    .unwrap();
    let mut rain = Rain::new(PATCH, 6., 24).unwrap();
    assert!(Rain::new(PATCH, f32::NAN, 24).is_err());
    for scale in [f32::NAN, f32::INFINITY, 0., -1.] {
        assert!(
            Rain::with_settings(
                PATCH,
                6.,
                24,
                RainSettings {
                    shutter_s: scale,
                    ..Default::default()
                }
            )
            .is_err()
        );
    }
    assert!(rain.follow(Vec2::ZERO, f32::NAN).is_err());
    assert!(rain.follow(Vec2::new(f32::INFINITY, 0.), 6.).is_err());
    let mut field = RippleField::new(PATCH, [128, 128], 2).unwrap();
    let mut pixels = vec![[0; 4]; 128 * 128];
    assert!(field.write(&mut pixels[..2]).is_err());
    assert_eq!(Rain::atlas().len(), 32 * 32 * 4);

    let before = HeapSnapshot::now();
    assert!(!puddles.impact(Vec2::ZERO, &water));
    storm.time.weather = 3600 * SECOND;
    water.advance(&storm).unwrap();
    WetMaterial::set(&mut materials, rock, water.wetness(Vec2::ZERO).unwrap()).unwrap();
    assert!(!puddles.impact(Vec2::new(3., 0.), &water));
    assert!(puddles.impact(Vec2::ZERO, &water));
    assert!(puddles.impact(Vec2::new(-2., 2.), &water));
    assert!(!puddles.impact(Vec2::ZERO, &water));
    for _ in 0..12 {
        puddles.tick();
    }
    puddles.update(&mut materials, &water).unwrap();
    assert!(
        materials
            .frame_pixels_mut(h, "water")
            .unwrap()
            .iter()
            .all(|p| p[..2] == [255; 2])
    );
    let waves = materials.frame_pixels_mut(h, "ripples").unwrap();
    for p in [Vec2::ZERO, Vec2::new(-2., 2.)] {
        assert!(field.impact(p));
    }
    assert!(!field.impact(Vec2::ZERO));
    for _ in 0..12 {
        field.tick();
    }
    field.write(&mut pixels).unwrap();
    assert_eq!(pixels, waves);
    field.clear();
    assert_eq!(field.active_rings(), 0);
    let tilted = |p: &&[u8; 4]| p[..2] != [128; 2];
    assert!(waves.iter().filter(tilted).count() > 32);
    assert_eq!(waves[64 * 128 + 64][..2], [128; 2]);
    for _ in 12..36 {
        puddles.tick();
    }
    puddles.update(&mut materials, &water).unwrap();
    assert_eq!(puddles.active_rings(), 0);
    assert_eq!(
        materials
            .frame_pixels_mut(h, "ripples")
            .unwrap()
            .iter()
            .filter(tilted)
            .count(),
        0
    );

    let mut expected = None;
    for _ in 0..2 {
        rain.reset();
        let mut impacts = 0;
        let mut births = 0;
        // Flat roof. Verify direction, one swept hit per drop, and no
        // segments below the contact plane, including the last segment.
        let mut hits = Vec3::ZERO;
        for i in 0..120 {
            rain.tick(
                if i < 40 { &storm } else { &dry },
                1000.,
                |a, b| {
                    assert!(b.y() < a.y() && b.x() > a.x());
                    (b.y() <= 3.)
                        .then(|| RainContact::at(a + (b - a) * ((a.y() - 3.) / (a.y() - b.y()))))
                },
                |hit| {
                    let p = hit.contact.point;
                    assert!(hit.velocity.y() < 0. && (0. ..=1.).contains(&hit.fraction));
                    assert!((p.y() - 3.).abs() < 1e-5);
                    hits += p;
                    impacts += 1;
                },
            )
            .unwrap();
            if i == 39 {
                births = rain.stats().falling + impacts;
            }
            assert_eq!(rain.stats().rejected, 0);
        }
        assert!(births > 0);
        assert_eq!(impacts, births);
        assert_eq!(*expected.get_or_insert(hits), hits);
        assert_eq!(rain.stats(), Default::default());
        assert_eq!(rain.layer().world.stats(), Default::default());
    }

    // Moving the birth plane must not teleport drops already in flight.
    rain.reset();
    rain.tick(&storm, 1., |_, _| None, |_| unreachable!())
        .unwrap();
    rain.follow(Vec2::new(100., 0.), 12.).unwrap();
    rain.tick(&storm, 1., |_, _| None, |_| unreachable!())
        .unwrap();
    let mut counts = [0; 2];
    rain.tick(
        &dry,
        1.,
        |a, _| {
            counts[usize::from(a.x() > 50.)] += 1;
            None
        },
        |_| unreachable!(),
    )
    .unwrap();
    assert!(counts.iter().all(|n| (10..=11).contains(n)));
    rain.follow(PATCH.center, 6.).unwrap();

    // Worst-case burst. All trajectories end on the same accepted tick.
    rain.reset();

    for _ in 0..84 {
        rain.tick(&heavy, 1., |_, _| None, |_| unreachable!())
            .unwrap();
    }
    let full = rain.stats().falling;
    assert_eq!(full, 20 * 84);
    rain.tick(&heavy, 1., |_, end| Some(RainContact::at(end)), |_| ())
        .unwrap();
    let stats = rain.stats();
    assert_eq!(
        (stats.hits, stats.splashing, stats.rejected),
        (full, full, 0)
    );
    for _ in 0..96 {
        rain.tick(&dry, 1., |_, _| None, |_| unreachable!())
            .unwrap();
    }
    assert_eq!(rain.layer().world.stats(), Default::default());
    assert_eq!(HeapSnapshot::now().since(before), HeapSnapshot::default());
}

#[test]
fn footfalls_follow_stride_and_world_impulses_ignore_camera_cuts() {
    use sashiko::rain::Footsteps;
    use sashiko_renderer_pbr::passes::water::WaterImpulses;
    let mut steps = Footsteps::default();
    let mut field = RippleField::new(PATCH, [128; 2], 4).unwrap();
    let mut upload = WaterImpulses::default();
    let mut drops = Rain::new(PATCH, 4., 5663).unwrap();
    let weather = forecast(0.);
    let before = HeapSnapshot::now();
    let mut p = Vec2::new(-1., 0.);
    assert!(steps.walk(p, p).is_none());
    assert!(steps.walk(p, Vec2::new(100., 200.)).is_none());
    let mut count = 0;
    for _ in 0..50 {
        let to = p + Vec2::new(0.03, 0.);
        if let Some(step) = steps.walk(p, to) {
            assert_eq!(step.position.y().is_sign_positive(), count % 2 == 0);
            assert!((step.speed_m_s - 1.8).abs() < 1e-4);
            assert_eq!(step.energy(0.0002), 0.);
            assert!(step.energy(0.002) < step.energy(0.02));
            assert!(field.disturb(step.position, Vec2::ZERO, 1., true));
            assert!(
                drops
                    .foot_spray(
                        Vec3::new(step.position.x(), 0., step.position.y()),
                        step.energy(0.1)
                    )
                    .unwrap()
                    > 0
            );
            count += 1;
        }
        p = to;
    }
    assert_eq!(count, 2);
    assert!(field.disturb(Vec2::ZERO, Vec2::new(1., -0.5), 0.8, false));
    field.follow(Vec2::new(16., 16.)).unwrap();
    let hit = field.waves().next().unwrap();
    for _ in 0..12 {
        field.tick();
        drops
            .tick(&weather, 0.5, |_, _| None, |_| panic!("dry sky"))
            .unwrap();
        upload.update(field.waves()).unwrap();
    }
    field.follow(Vec2::ZERO).unwrap();
    assert_eq!(field.waves().next().unwrap().center, hit.center);
    let advected = field.waves().last().unwrap();
    assert!((advected.center[0] - 0.2).abs() < 1e-6 && (advected.center[1] + 0.1).abs() < 1e-6);
    assert!(!advected.foot && hit.foot);
    for _ in 12..36 {
        field.tick();
    }
    assert_eq!(field.active_rings(), 2);
    for _ in 36..76 {
        field.tick();
    }
    upload.update(field.waves()).unwrap();
    assert_eq!(field.active_rings(), 0);
    assert_eq!(drops.stats().rejected, 0);
    assert_eq!(HeapSnapshot::now().since(before), HeapSnapshot::default());
}

#[test]
fn spectra_conserve_volume_and_storm_density_keeps_growing() {
    let mut last = (0., 0, 0);
    for rate in [0., 2., 8., 24., 50., 90.] {
        let model = RainModel::new(rate);
        let mut flux = 0.;
        let mut speed = 0.;
        for c in model.classes() {
            assert!(c.fall_m_s > speed && c.diameter_mm >= 0.2 && c.diameter_mm <= 6.);
            speed = c.fall_m_s;
            let radius = c.diameter_mm as f64 / 2000.;
            flux += c.number_m3 as f64
                * c.fall_m_s as f64
                * std::f64::consts::TAU
                * radius.powi(3)
                * 2.
                / 3.
                * 3_600_000.;
        }
        assert!((flux - rate as f64).abs() < 0.0001);
        let mut rain = Rain::new(PATCH, 4., 27).unwrap();
        let sky = forecast(rate);
        let mut hits = 0;
        for i in 0..660 {
            rain.tick(
                &sky,
                1.,
                |a, b| {
                    (b.y() <= 0.).then(|| RainContact::at(a + (b - a) * (a.y() / (a.y() - b.y()))))
                },
                |_| hits += usize::from(i >= 60),
            )
            .unwrap();
        }
        let now = (model.extinction_per_m(), rain.stats().volume_samples, hits);
        if rate > 0. {
            assert!(now.0 > last.0 && now.1 > last.1 && now.2 > last.2)
        } else {
            assert_eq!(now, (0., 0, 0))
        }
        last = now;
    }
}

#[test]
fn water_response_follows_normal_energy_and_reserves_footsteps() {
    let mut hit = RainImpact {
        contact: RainContact {
            surface: RainSurface::River,
            depth_m: 0.001,
            current: Vec2::new(2., 0.),
            ..RainContact::at(Vec3::ZERO)
        },
        velocity: Vec3::new(2., -8., 0.),
        tick: 5,
        fraction: 0.24,
        diameter_mm: 2.,
    };
    assert_eq!(hit.relative(), -Vec3::Y * 8.);
    let shallow = hit.wave_strength();
    hit.contact.depth_m = 0.1;
    assert!(hit.wave_strength() > shallow);
    let energy = hit.energy_j();
    hit.diameter_mm *= 2.;
    assert!((hit.energy_j() - energy * 8.).abs() < 1e-8);
    let mut field = RippleField::new(PATCH, [32; 2], 32).unwrap();
    for _ in 0..28 {
        assert!(field.impact(Vec2::ZERO))
    }
    assert!(!field.impact(Vec2::ZERO));
    for _ in 0..4 {
        assert!(field.disturb(Vec2::ZERO, Vec2::ZERO, 2., true))
    }
}
