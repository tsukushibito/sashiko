use super::*;
use crate::terrain::{
    DetailLevel, GridSpec, GroundRelief, RockInstance, RockKind, RockLibrary, RockMaterial,
    RockMesh, RockPose, RockPrototype, TerrainGrid, TerrainSample, TerrainSnapshot,
};
use std::sync::Arc;

fn test_river() -> TerrainDetail {
    let grid = TerrainGrid::try_from(GridSpec {
        origin: [0; 2],
        spacing_mm: 1600,
        tile_cells: 4,
        tiles: [1; 2],
    })
    .unwrap();
    let base = TerrainSnapshot::from_fn(grid, 1, |[x, _]| {
        let mut s = TerrainSample::soil(-0.44 - 0.032 * x as f32);
        s.river_depth = 0.5;
        s.flow = [2., 0.];
        s
    })
    .unwrap();
    TerrainDetail::sample(
        &base,
        5000,
        |_| DetailLevel::Eighth,
        |p| GroundRelief {
            elevation: -0.44 - 0.02 * p.world[0],
            compaction: 0.,
        },
    )
    .unwrap()
}

fn rocks(detail: &TerrainDetail) -> RockField {
    // Flat vertical sides, twice as long across the current as along it.
    let mesh = RockMesh {
        positions: vec![
            [-0.5, -0.5, -0.5],
            [0.5, -0.5, -0.5],
            [0.5, -0.5, 0.5],
            [-0.5, -0.5, 0.5],
            [-0.5, 0.5, -0.5],
            [0.5, 0.5, -0.5],
            [0.5, 0.5, 0.5],
            [-0.5, 0.5, 0.5],
        ]
        .into_iter()
        .map(Vec3::from)
        .collect(),
        triangles: vec![
            [0, 1, 2],
            [0, 2, 3],
            [4, 6, 5],
            [4, 7, 6],
            [0, 4, 1],
            [1, 4, 5],
            [1, 5, 2],
            [2, 5, 6],
            [2, 6, 3],
            [3, 6, 7],
            [3, 7, 0],
            [0, 7, 4],
        ],
    };
    RockField {
        library: Arc::new(RockLibrary {
            prototypes: vec![RockPrototype {
                lods: std::array::from_fn(|_| mesh.clone()),
                collision: mesh.clone(),
                indirect: mesh,
                error: [0.; 3],
            }],
            material: Arc::new(RockMaterial {
                edge: 64,
                period_m: 1.,
                color: vec![0; 4 * (4 * 64 * 64 - 1) / 3],
                relief: vec![0; 4 * (4 * 64 * 64 - 1) / 3],
                weather: vec![0; 4 * (4 * 64 * 64 - 1) / 3],
            }),
        }),
        instances: vec![RockInstance {
            id: 1,
            parent: None,
            owner: detail.base().grid().tile_at([3.2, 3.2]).unwrap(),
            prototype: 0,
            kind: RockKind::Block,
            pose: RockPose {
                center: Vec3::new(3.2, 0., 3.2),
                size: Vec3::new(0.88, 1.2, 1.68),
                yaw: 0.,
                tilt: 0.,
            },
            wetness: 0.2,
            weathering: 0.2,
        }],
        mineral_surface: true,
    }
}
fn area() -> StreamReach {
    StreamReach {
        min: [0.; 2],
        max: [6.4; 2],
        seed: 9,
    }
}

#[test]
fn rotated_section_parts_the_flow_and_changes_the_jump() {
    let detail = test_river();
    let sheet = detail.river();
    let mut field = rocks(&detail);
    let get = |r: &RockField| Shoals::prepare(area(), &detail, &sheet, Some(r));
    let cuts = get(&field);
    let at = |p: [f32; 2]| {
        let q = Vec2::from(p);
        let flow = Vec2::new(2., 0.);
        Station::new(
            Vec3::new(p[0], 0., p[1]),
            -0.28,
            flow,
            1.,
            cuts.sample(q, flow),
        )
    };
    let front = at([2.7, 3.2]);
    let side = at([3.2, 4.1]);
    let back = at([3.85, 3.2]);
    assert!(front.position.y() > 0.035 && front.flow.x() < 0.5 && front.impact > 0.25);
    assert!(side.position.y() < -0.012 && side.flow.x() > 2.4 && side.foam < front.foam * 0.3);
    assert!(back.flow.x() < 2. && back.flow.x() > 0. && back.foam > 0. && back.foam < front.foam);
    assert!(at([2.68, 4.12]).flow.y() > 0. && at([2.68, 2.28]).flow.y() < 0.);
    field.instances[0].pose.yaw = std::f32::consts::FRAC_PI_2;
    let upstream = Vec2::new(2.28, 3.2);
    assert!(get(&field).sample(upstream, Vec2::new(2., 0.)).pressure > 0.85);
    assert!(at(upstream.to_array()).position.y() < 0.014);
    for h in [2., -2.] {
        field.instances[0].pose.center[1] = h;
        let cut = get(&field).sample(upstream, Vec2::new(2., 0.));
        assert_eq!((cut.pressure, cut.wake), (0., 0.));
    }
}

#[test]
fn a_rock_outside_the_local_window_can_still_leave_a_wake_inside_it() {
    let detail = test_river();
    let sheet = detail.river();
    let mut field = rocks(&detail);
    field.instances[0].pose.tilt = 0.36;
    let mut window = area();
    window.min = [3.95, 2.65];
    window.max = [5.65, 3.75];
    let all = Shoals::prepare(area(), &detail, &sheet, Some(&field));
    let local = Shoals::prepare(window, &detail, &sheet, Some(&field));
    let flow = Vec2::new(2., 0.);
    for p in [[4.1, 2.7], [4.9, 3.2], [5.4, 3.6]] {
        let expected = all.sample(p.into(), flow);
        let actual = local.sample(p.into(), flow);
        assert!(expected.wake > 0.);
        assert_eq!((actual.wake, actual.seam), (expected.wake, expected.seam));
    }
}

#[test]
fn refined_contacts_interpolate_the_exact_animated_triangles() {
    let detail = test_river();
    let sheet = detail.river();
    let field = rocks(&detail);
    let current = StreamSurface::prepare(&detail, &sheet, Some(area()), Some(&field));
    assert!(!current.jets.is_empty());
    assert!(current.faces.len() > sheet.triangles().len());
    let mut moving = 0;
    let mut edges = HashMap::new();
    for (i, _) in sheet.triangles().enumerate() {
        for tri in current.triangles(i) {
            let [a, b, c] = tri.map(|s| s.position);
            let p = (a + b + c) / 3.;
            let point = xz(p);
            let index = sheet
                .triangle_index(detail.hit(point.to_array()).unwrap())
                .unwrap();
            assert_eq!(i, index);
            assert!((b - a).cross(c - a).y() > 0.);
            for seconds in [0., 1.7, 21.5] {
                let phase = StreamSurface::phase(seconds);
                let contact = current.sample(index, point, phase).unwrap();
                let y = contact.elevation;
                let bed = y - contact.depth;
                assert!((bed - detail.height(point.to_array()).unwrap()).abs() < 1e-5);
                assert!(contact.normal.y() > 0. && (contact.normal.length() - 1.).abs() < 1e-5);
                let expected = tri.map(|s| s.height(phase)).iter().sum::<f32>() / 3.;
                assert!((expected - y).abs() < 1e-5 && contact.current.x().is_finite());
                if (y - p.y()).abs() > 0.001 {
                    moving += 1
                }
            }
            for (a, b) in [(a, b), (b, c), (c, a)] {
                let mut key = [a, b].map(|q| q.to_array().map(f32::to_bits));
                key.sort();
                *edges.entry(key).or_insert(0) += 1;
            }
        }
    }
    assert!(moving > 100);
    for (edge, count) in edges {
        if count != 2 {
            let [a, b] = edge.map(|bits| xz(Vec3::from(bits.map(f32::from_bits))));
            assert!(area().margin(((a + b) * 0.5).to_array()) < 1e-4);
            assert_eq!(count, 1)
        }
    }
}

#[test]
fn still_water_dry_lips_and_window_boundaries_stay_stationary() {
    let p = Vec3::ZERO;
    let collision = Reaction {
        pressure: 1.,
        spray: 1.,
        wake: 1.,
        ..Default::default()
    };
    for (bed, velocity, weight) in [(0., 2., 1.), (-0.1, 0., 1.), (-0.1, 2., 0.)] {
        let q = Station::new(p, bed, Vec2::new(velocity, 0.), weight, collision);
        assert_eq!(
            (q.position, q.swell, q.foam, q.wash, q.impact),
            (p, [0.; 4], 0., 0., 0.)
        );
    }
}

fn runtime() -> TerrainRuntime {
    use crate::terrain::{GroundMaterial, HydrologyMap, TerrainLayout};
    let detail = test_river();
    let drainage = Arc::new(HydrologyMap::build(detail.base(), 1).unwrap());
    let pools = Arc::new(detail.drainage(drainage).unwrap());
    let scene = TerrainLayout {
        stream: Some(StreamReach {
            min: [0.9; 2],
            max: [5.55; 2],
            ..area()
        }),
        ..Default::default()
    };
    let materials = std::array::from_fn(|i| GroundMaterial {
        id: i.to_string(),
        name: "Ground".into(),
        width_m: 1.,
        uptake: 0.2,
        capillary: 0.1,
        darkening: 0.25,
        roughness_loss: 0.4,
        film: 0.2,
        normal_scale: 1.,
        albedo: [0.22; 3],
        rule: i as u8,
        weight: 1.,
        moisture: [0., 1.],
        slope: [0., 90.],
        bank: [0., 1.],
        soil: [0., 1.],
        catchment: [0., 1.],
        shade: [0., 1.],
    });
    let field = Arc::new(rocks(&detail));
    TerrainRuntime::build(detail, &scene, &materials, pools, None, Some(field), None).unwrap()
}

#[test]
fn paint_reuses_the_stream_but_removing_a_boulder_clears_its_wake() {
    let prior = runtime();
    let base = prior.detail.base();
    let paint = TerrainSnapshot::from_fn(base.grid(), 2, |p| {
        let mut sample = base.vertex(p);
        sample.cover[0] = 180;
        sample
    })
    .unwrap();
    let detail = prior.detail.with_materials(&paint).unwrap();
    let edit = |rocks: Option<Arc<RockField>>| {
        let delta = prior.changes_to(&detail, None, rocks.as_deref());
        assert!(!delta.samples.is_empty());
        TerrainRuntime::build(
            detail.clone(),
            &prior.scene,
            &prior.habitat.palette,
            prior.pools.clone(),
            None,
            rocks,
            Some((&prior, &delta)),
        )
        .unwrap()
    };
    let painted = edit(prior.rocks.clone());
    assert!(Arc::ptr_eq(&prior.stream, &painted.stream));
    assert!(!painted.stream.jets.is_empty());
    let cleared = edit(None);
    assert!(!Arc::ptr_eq(&prior.stream, &cleared.stream));
    assert!(cleared.stream.jets.is_empty());
    assert!(
        cleared
            .stream
            .stations
            .iter()
            .all(|v| v.wash == 0. && v.foam == 0.)
    );
}

#[test]
fn rising_crest_catches_drops_above_the_mean_water_and_keeps_footing_stable() {
    let runtime = runtime();
    let p = [2.68, 3.17];
    let mean = runtime.contact(p, &[]).unwrap();
    let a = Vec3::new(p[0] + 0.005, mean.0 + 0.12, p[1]);
    let b = Vec3::new(p[0], mean.0 + 0.025, p[1]);
    assert!(runtime.impact(a, b, &[]).is_none());
    let mut hits = Vec::new();
    for i in 0..60 {
        let phase = StreamSurface::phase(i as f32 / 60.);
        let h = runtime.stream_impact(a, b, &[], phase).unwrap();
        let sample = runtime
            .stream_contact(xz(h).to_array(), &[], phase)
            .unwrap();
        assert!((h.y() - sample.elevation).abs() < 0.00006);
        assert!(sample.depth > mean.1 && sample.current.x() < 0.9);
        assert!(h.y() <= mean.0 + CEILING);
        hits.push(h.y());
    }
    assert!(hits.iter().any(|v| (v - hits[0]).abs() > 0.001));
    assert_eq!(runtime.contact(p, &[]).unwrap(), mean);
}

#[test]
fn moving_the_eye_changes_spray_size_only_and_the_jet_starts_at_the_crest() {
    let detail = test_river();
    let sheet = detail.river();
    let current = StreamSurface::prepare(&detail, &sheet, Some(area()), Some(&rocks(&detail)));
    let mut count = 0;
    for tick in 0..120 {
        let now = tick as f32 / 60.;
        let near = Vec3::new(2.7, 0.5, 3.2);
        let far = near + Vec3::Y * 7.;
        assert!(current.spray(far + Vec3::Y * 2., now).next().is_none());
        for (a, b) in current.spray(near, now).zip(current.spray(far, now)) {
            assert_eq!(
                (a.origin, a.current, a.age, a.energy, a.seed),
                (b.origin, b.current, b.age, b.energy, b.seed)
            );
            assert!(b.fade < a.fade && a.age >= 0. && a.age < 0.16);
            let p = xz(a.origin);
            let index = sheet
                .triangle_index(detail.hit(p.to_array()).unwrap())
                .unwrap();
            let y = current
                .sample(index, p, StreamSurface::phase(now - a.age))
                .unwrap()
                .elevation;
            assert!((y + 0.002 - a.origin.y()).abs() < 1e-5);
            count += 1;
        }
    }
    assert!(count > 0);
}
