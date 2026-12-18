use super::*;
use sashiko_asset::Digest;
use std::time::{Duration, Instant};

fn data(side: u32) -> Vec<u8> {
    let trees = (0..side * side)
        .map(|i| Instance {
            id: i.into(),
            prototype: 0,
            members: 1,
            scale: [1.; 3],
            root: [(i % side) as f32 * 4. + 2., 0., (i / side) as f32 * 4. + 2.],
            ..Default::default()
        })
        .collect::<Vec<_>>();
    Domain {
        origin: [0.; 2],
        side: side as f32 * 4.,
    }
    .cook(
        Digest::of(b"v"),
        &[Prototype {
            center: [0., 6., 0.],
            size: [4., 12.],
            digest: Digest::of(b"p"),
        }],
        &trees,
        None,
    )
    .unwrap()
    .bytes
}

fn camera(x: f32) -> View {
    View::new(Vec3::new(x, 3., 4.), Vec3::Z, 1080, 1.)
}

#[test]
fn wind_envelope_contains_off_center_scaled_meshes_and_cards() {
    let prototype = Prototype {
        center: [0.6, 5., -0.7],
        size: [4., 11.],
        digest: Digest::of(b"shifted"),
    };
    let tree = Instance {
        root: [25., 11., -6.],
        scale: [1.1, 1.7, 2.],
        yaw: 0.8,
        members: 1,
        ..Default::default()
    };
    let placement = Placement::new(tree, prototype).unwrap();
    let radius = Placement::model_radius(prototype, 7.) * 2.;
    assert!(radius < 15.);
    assert!(radius >= placement.radius());
    let eye = placement.center + Vec3::Z * 3.;
    let camera = View::new(eye, -Vec3::Z, 1080, 1.);
    for gust in [[-1., 0.], [1., 0.], [0., 1.], [1., -1.]] {
        for (detail, point) in [
            (Detail::Full, [0.6, 5., 6.3]),
            (Detail::Relief, [2.6, 10.5, 1.3]),
            (Detail::Impostor, [0.5, 0.5, 0.5]),
        ] {
            History::default().single(&placement, camera, detail, |d| {
                let bent = d
                    .with_wind(|_| gust.into())
                    .transform
                    .transform_point(point);
                assert!((Vec3::from(bent) - placement.center).length() <= radius);
            });
        }
    }
}

#[test]
fn only_query_the_wind_field_for_layers_that_can_move() {
    let tree = Instance {
        root: [2., 1., -4.],
        scale: [1.; 3],
        members: 1,
        ..Default::default()
    };
    let prototype = Prototype {
        center: [0., 5., 0.],
        size: [4., 10.],
        digest: Digest::of(b"wind"),
    };
    let placement = Placement::new(tree, prototype).unwrap();
    for (distance, expected) in [(5., 1), (500., 0)] {
        let eye = placement.center + Vec3::Z * distance;
        let view = View::new(eye, -Vec3::Z, 1080, 1.);
        let (mut draws, mut queries) = (0, 0);
        History::default().single(&placement, view, Detail::Full, |draw| {
            draws += 1;
            let _ = draw.with_wind(|root| {
                assert_eq!(root, tree.root);
                queries += 1;
                [0.1, 0.2].into()
            });
        });
        assert_eq!((draws, queries), (1, expected));
    }
}

#[test]
fn standalone_tree_identity_covers_its_full_cooked_source() {
    let source = ViewLayout::Square.impostor(0);
    let mut tree = cook_tree(TreeSource::Static(vec![(
        source.into(),
        Surface::solid([45, 85, 15, 255]),
    )]))
    .unwrap();
    let bytes = tree.encode();
    let (prototype, model) = decode_tree(&bytes).unwrap();
    assert_eq!(model, tree);
    assert_eq!(prototype.center, tree.canopy.center.to_array());
    assert_eq!(prototype.size, tree.canopy.size);
    assert_eq!(prototype.digest, Digest::of(&bytes));
    assert!(decode_tree(&bytes[..bytes.len() - 1]).is_err());
    tree.parts[0].surface.factor[0] = 0.5;
    assert_ne!(
        prototype.digest,
        decode_tree(&tree.encode()).unwrap().0.digest
    );
}

#[test]
fn registered_models_keep_one_shadow_and_unique_motion_for_both_lod_layers()
-> sashiko_renderer::PipelineResult<()> {
    use sashiko_renderer::{
        material::{Materials, graph},
        mesh::{MeshCapacity, Meshes},
        pbr::AtlasTile,
        scene::RenderObject,
    };
    // Both aspect ratios need nine views, four widths of deep stands
    // and four widths of strips for the eight horizontal directions.
    assert_eq!(Cards::MESHES, 2 * (5 * 9 + 4 * 8));
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: Cards::MESHES + 1,
        retired_mesh_versions: 1,
    })?;
    let cards = Cards::register(&mut meshes)?;
    let material = Materials::default().create_pbr(graph::Material::dielectric(), &[])?;
    let mesh = meshes.create(ViewLayout::Square.impostor(0).render_mesh()?)?;
    let part = RenderObject::new(mesh, material);
    let model = || {
        let mut m = cards.model(
            ViewLayout::Square,
            std::array::from_fn(|_| vec![part; 2]),
            mesh,
            material,
            Some((part, 0)),
        );
        m.tile = AtlasTile::new(4, 2, 3).unwrap();
        m
    };
    let bytes = data(8);
    let scene = || archive(bytes.clone());
    let p = scene().prototypes()[0];
    let stale = Prototype {
        digest: Digest::of(b"wrong"),
        ..p
    };
    assert!(Registered::new(scene(), vec![(stale, model())], camera(0.)).is_err());
    let mut registered = Registered::new(scene(), vec![(p, model())], camera(0.))?;
    let limit = registered.object_capacity();
    registered.replace(archive(data(4)), camera(0.))?;
    assert_eq!(registered.forest().population(), 16);
    assert!(registered.replace(archive(data(16)), camera(0.)).is_err());
    assert_eq!(registered.forest().population(), 16);
    assert_eq!(registered.object_capacity(), limit);
    registered.replace(scene(), camera(0.))?;
    let mut objects = Vec::with_capacity(limit);
    for x in [0., 8., 18., 50., 5000.] {
        objects.clear();
        if x == 0. {
            registered.render(camera(x), &mut objects);
            assert!(objects.iter().all(|o| o.motion.is_none()));
        } else {
            registered.render_with_wind(camera(x), &mut objects, |_| [0.8, 0.].into());
            if x == 8. {
                assert!(objects.iter().any(|o| o.motion.is_some()));
            }
        }
        assert_eq!(objects.iter().filter(|o| o.casts_shadow).count(), 64);
        assert!(objects.len() <= limit);
        assert_eq!(objects.capacity(), limit);
    }
    let model = model();
    let mut f = Forest::prepare(scene())?;
    let mut seen = [false; 6];
    let mut blended = false;
    for x in 0..200 {
        let v = camera(x as f32);
        f.update(v);
        objects.clear();
        f.draw(
            v,
            |_| Visibility::Caster,
            |d| {
                seen[d.level.index()] = true;
                model.emit(d.with_wind(|_| [0.8, 0.].into()), &mut objects);
            },
        );
        let moving = objects.iter().filter_map(|o| o.motion).collect::<Vec<_>>();
        assert_eq!(
            moving
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            moving.len()
        );
        assert_eq!(
            objects
                .iter()
                .filter(|o| !o.camera_visible && o.casts_shadow)
                .count(),
            64
        );
        assert!(objects.iter().all(|o| o.camera_visible != o.casts_shadow));
        assert!(objects.iter().filter(|o| o.casts_shadow).all(|o| {
            o.mesh == mesh
                && matches!(
                    o.indirect_shadow_source,
                    sashiko_renderer::scene::IndirectShadowSource::Disabled
                )
        }));
        blended |= objects.len() > 64 * 3;
    }
    assert!(blended && seen[1..=4].iter().all(|v| *v));
    let mut far = Forest::prepare(archive(data(16)))?;
    let v = camera(5000.);
    far.update(v);
    objects.clear();
    far.draw(
        v,
        |_| Visibility::Caster,
        |draw| model.emit(draw, &mut objects),
    );
    assert!(!objects.is_empty());
    assert!(
        objects
            .iter()
            .all(|o| o.camera_visible && o.casts_shadow && o.mesh != mesh)
    );
    Ok(())
}

#[test]
fn single_tree_inspection_uses_the_runtime_projection_and_one_shadow_per_angle() {
    let tree = Instance {
        scale: [1.; 3],
        members: 1,
        ..Default::default()
    };
    let prototype = Prototype {
        center: [0., 6., 0.],
        size: [4., 12.],
        digest: Digest::of(b"p"),
    };
    let mut history = History::default();
    let mut show = |ray: Vec3, height, detail| {
        let mut levels = Vec::new();
        let mut shadows = 0;
        let view = View::new(Vec3::from(prototype.center) + ray, -ray, height, 1.);
        history.single(
            &Placement::new(tree, prototype).unwrap(),
            view,
            detail,
            |d| {
                levels.push(d.level);
                shadows += usize::from(d.casts_shadow);
            },
        );
        assert_eq!(shadows, 1);
        levels
    };
    for (i, distance) in [2., 8., 19., 43., 100.].into_iter().enumerate() {
        let levels = show(Vec3::Z * distance, 1080, Detail::Auto);
        assert_eq!(levels.len(), 1);
        assert_eq!(levels[0].index(), i);
    }
    // A continuous orbit crosses the top-view threshold at 45 degrees.
    let high = Vec3::new(0., 105., 100.);
    for _ in 1..STEPS {
        assert_eq!(
            show(high, 1080, Detail::Auto),
            [Level::Impostor(0), Level::Impostor(8)]
        );
    }
    assert_eq!(show(high, 1080, Detail::Auto), [Level::Impostor(8)]);
    // Camera cuts must never blend from an edge-on or back-facing sheet.
    assert_eq!(
        show(Vec3::X * 100., 1080, Detail::Auto),
        [Level::Impostor(2)]
    );
    assert_eq!(
        show(Vec3::Z * 100., 1080, Detail::Auto),
        [Level::Impostor(0)]
    );
    assert_eq!(
        show(-Vec3::Z * 100., 1080, Detail::Auto),
        [Level::Impostor(4)]
    );
    assert_eq!(
        show(Vec3::Y * 100., 1080, Detail::Auto),
        [Level::Impostor(8)]
    );
    assert_eq!(show(Vec3::new(0., 95., 100.), 1080, Detail::Auto).len(), 2);
    // Interrupt the blend. One of its two sheets is nearly invisible.
    assert_eq!(
        show(Vec3::X * 100., 1080, Detail::Auto),
        [Level::Impostor(2)]
    );
    // A cut to a mesh in the middle of an angle fade retires both old views.
    assert_eq!(show(Vec3::new(100., 0., 100.), 1080, Detail::Auto).len(), 2);
    assert_eq!(show(Vec3::Z * 43., 2160, Detail::Auto), [Level::Mesh(2)]);
    assert_eq!(
        show(Vec3::Z * 100., 1080, Detail::Auto),
        [Level::Impostor(0)]
    );
    assert_eq!(show(Vec3::X, 1080, Detail::Impostor), [Level::Impostor(2)]);
    assert_eq!(show(Vec3::Z * 200., 1080, Detail::Relief), [Level::Relief]);
}
fn archive(bytes: Vec<u8>) -> Archive {
    Archive::from_bytes(bytes, Digest::of(b"v")).unwrap()
}

fn check(f: &mut Forest, v: View) {
    f.update(v);
    assert_eq!(
        f.coverage(),
        (255 * f.population() as u64, f.population() as u64)
    );
    let mut owners = 0;
    let mut visible = 0;
    let mut total = 0;
    f.draw(
        v,
        |_| Visibility::Caster,
        |draw| {
            let n = draw.instance.members as usize;
            if draw.casts_shadow {
                owners += n;
            }
            visible += n;
            total += 1;
        },
    );
    assert_eq!(
        owners,
        f.population(),
        "exactly one shadow owner per represented tree"
    );
    assert!((owners..=2 * owners).contains(&visible));
    assert!(total <= f.instance_capacity() * 2);
    assert!(f.stats.resident + f.stats.pending <= f.stats.slots);
    assert_eq!(
        f.stats.resident + f.stats.pending + f.free.len(),
        f.stats.slots
    );
}

#[test]
fn all_children_are_required_and_a_late_page_still_fades_for_fifteen_updates() {
    let mut f = Forest::prepare(archive(data(16))).unwrap();
    let root = f.nodes.len() - 1;
    assert_eq!(root, 4);
    let child = f.states[0].page.take();
    f.stats.resident -= 1;
    f.stats.pending += 1;
    let view = camera(1.);
    for _ in 0..20 {
        check(&mut f, view);
        assert_eq!(f.active.len(), 1);
        assert_eq!(f.states[root].phase, 0);
    }
    f.states[0].page = child;
    f.stats.resident += 1;
    f.stats.pending -= 1;
    for step in 1..=STEPS {
        check(&mut f, view);
        assert_eq!(f.states[root].phase, step);
        if step < STEPS {
            assert_eq!(f.active.len(), 5);
            assert_eq!(f.active[0].mix, Some((step * 17, true)));
            assert!(
                f.active[1..]
                    .iter()
                    .all(|a| a.mix == Some((step * 17, false)))
            );
        }
    }
    for step in (0..STEPS).rev() {
        check(&mut f, camera(5000.));
        assert_eq!(f.states[root].phase, step);
    }
}

#[test]
fn a_stand_switches_depth_with_hysteresis_and_one_shadow_owner() {
    let mut budget = Budget::default();
    budget.pages.limit = 1;
    let mut forest = Forest::with_budget(archive(data(64)), budget).unwrap();
    let placed = forest
        .states
        .last()
        .unwrap()
        .page
        .as_ref()
        .unwrap()
        .prepared[0];
    let tree = placed.instance;
    let stand = |deep| {
        Level::Stand(Canopy::stand_view(
            0,
            tree.members,
            tree.scale[0] / tree.scale[1],
            deep,
        ))
    };
    let (thin, deep) = (stand(false), stand(true));
    assert_ne!(thin, deep);
    let mut render = |distance| {
        let v = View::new(placed.center + Vec3::Z * distance, -Vec3::Z, 1080, 1.);
        forest.update(v);
        let mut levels = Vec::new();
        let mut owners = 0;
        forest.draw(
            v,
            |p| {
                if p.instance.id == tree.id {
                    Visibility::Caster
                } else {
                    Visibility::Hidden
                }
            },
            |d| {
                levels.push(d.level);
                owners += usize::from(d.casts_shadow);
            },
        );
        assert_eq!(owners, 1);
        levels
    };
    assert_eq!(render(100.), [thin]);
    for _ in 1..STEPS {
        assert_eq!(render(65.), [thin, deep]);
    }
    assert_eq!(render(65.), [deep]);
    assert_eq!(render(100.), [deep]);
    assert_eq!(render(155.), [deep, thin]);
}

#[test]
fn over_budget_root_is_rejected_and_impossible_detail_holds_the_parent() {
    let mut b = Budget::default();
    b.pages.limit = 0;
    assert!(Forest::with_budget(archive(data(16)), b.clone()).is_err());
    b.pages.limit = 5;
    b.per_frame.io_bytes = 1;
    let mut f = Forest::with_budget(archive(data(32)), b).unwrap();
    for _ in 0..30 {
        check(&mut f, camera(1.));
    }
    assert!(f.stats.deferred > 0);
    assert_eq!(f.stats.requests, 0);
    assert_eq!(f.stats.visible_pages, 1);
}

#[test]
fn staged_edits_charge_live_slots_and_keep_the_last_good_frontier_on_error() {
    let bytes = data(16);
    let open = || archive(bytes.clone());
    let mut budget = Budget {
        pages: Capacity {
            initial: 5,
            limit: 5,
            peak_limit: 9,
        },
        ..Budget::default()
    };
    let mut limited = Forest::with_budget(open(), budget.clone()).unwrap();
    check(&mut limited, camera(1.));
    let coverage = limited.coverage();
    assert!(limited.replace(open(), None, |_| Ok(())).is_err());
    assert_eq!(limited.coverage(), coverage);
    drop(limited);

    budget.pages.peak_limit = 10;
    let pool = budget.pool.clone();
    let mut forest = Forest::with_budget(open(), budget).unwrap();
    check(&mut forest, camera(1.));
    let one = forest.memory();
    assert_eq!(one.gpu_bytes, forest.object_capacity() as u64 * 96 * 3);
    let rejected = forest.replace(open(), None, |next| {
        assert_eq!(next.stats().resident, 5);
        assert_eq!(pool.usage().reserved.gpu_bytes, 2 * one.gpu_bytes);
        Err(invalid("failed model check"))
    });
    assert_eq!(rejected.unwrap_err().to_string(), "failed model check");
    assert_eq!(forest.coverage(), coverage);
    assert_eq!(pool.usage().reserved, one);
    forest.replace(archive(data(8)), None, |_| Ok(())).unwrap();
    check(&mut forest, camera(1.));
    assert_eq!(forest.population(), 64);
    assert_eq!(pool.usage().reserved, forest.memory());
    assert_eq!(pool.usage().reserved.gpu_bytes, one.gpu_bytes);
    assert!(pool.usage().reserved.cpu_bytes < one.cpu_bytes);
    drop(forest);
    assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
}

#[test]
fn a_shared_pool_accounts_for_replacement_and_returns_slots_after_retirement() {
    let bytes = data(8);
    let one = Forest::prepare(archive(bytes.clone())).unwrap().memory();
    let limit = StreamMemory::new(2 * one.cpu_bytes, 2 * one.gpu_bytes);
    let pool = StreamPool::new(limit);
    let load = || {
        Forest::with_budget(
            archive(bytes.clone()),
            Budget {
                pool: pool.clone(),
                ..Budget::default()
            },
        )
    };
    let old = load().unwrap();
    let mut next = load().unwrap();
    assert_eq!(pool.usage().reserved, limit);
    assert!(load().is_err());
    check(&mut next, camera(2.));
    drop(old);
    assert_eq!(pool.usage().reserved, one);
    drop(load().unwrap());
    drop(next);
    assert_eq!(pool.usage().peak, limit);
    assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
}

#[test]
fn blocked_read_and_transient_failure_recover_without_a_partial_sibling_set() {
    use std::io::{Cursor, Read, Seek, SeekFrom};
    use std::sync::mpsc;

    struct Gate {
        data: Cursor<Vec<u8>>,
        owner: std::thread::ThreadId,
        release: Option<mpsc::Receiver<()>>,
        blocked: mpsc::Sender<()>,
    }
    impl Seek for Gate {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            self.data.seek(pos)
        }
    }
    impl Read for Gate {
        fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
            if std::thread::current().id() != self.owner
                && let Some(release) = self.release.take()
            {
                self.blocked.send(()).unwrap();
                release.recv_timeout(Duration::from_secs(5)).unwrap();
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.data.read(dst)
        }
    }

    let (release, wait) = mpsc::channel();
    let (blocked, signal) = mpsc::channel();
    let reader = Gate {
        data: Cursor::new(data(32)),
        owner: std::thread::current().id(),
        release: Some(wait),
        blocked,
    };
    let mut b = Budget::default();
    b.pages.limit = 5;
    let archive = Archive::read(reader, Digest::of(b"v")).unwrap();
    let mut f = Forest::with_budget(archive, b).unwrap();
    let root = f.nodes.len() - 1;
    check(&mut f, camera(1.));
    signal.recv_timeout(Duration::from_secs(5)).unwrap();
    let initial = f.stats.bytes_read;
    assert_eq!(initial, (f.nodes[root].count() * STRIDE) as u64);
    let requested = f.stats.bytes_requested;
    assert!(requested > initial);
    for _ in 0..32 {
        check(&mut f, camera(1.));
        assert_eq!((f.stats.pending, f.stats.visible_pages), (4, 1));
        assert_eq!(f.active[0].index, root);
    }
    release.send(()).unwrap();
    let mut fades = 0;
    let until = Instant::now() + Duration::from_secs(5);
    while f.states[root].phase < STEPS {
        check(&mut f, camera(1.));
        if f.stats.transitions > 0 {
            assert_eq!(f.stats.resident, 5);
            assert_eq!(f.stats.visible_pages, 5);
            fades += 1;
        }
        assert!(Instant::now() < until);
        std::thread::yield_now();
    }
    assert_eq!(fades, STEPS - 1);
    assert_eq!((f.stats.requests, f.stats.failures), (5, 1));
    assert_eq!(f.stats.bytes_read, requested);
    assert!(f.stats.bytes_requested > requested);
    assert_eq!(f.stats.visible_pages, 4);
}

#[test]
fn corrupt_optional_page_stops_retrying_without_exposing_a_partial_set() {
    let mut bytes = data(16);
    let start = 40 + u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    bytes[start] ^= 1;
    let mut f = Forest::prepare(archive(bytes)).unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while f.stats.failures < 4 {
        check(&mut f, camera(1.));
        assert_eq!(f.stats.visible_pages, 1);
        assert!(Instant::now() < end);
        std::thread::yield_now();
    }
    for _ in 0..20 {
        check(&mut f, camera(1.));
    }
    assert_eq!(f.stats.requests, 3);
    let mut bad = data(16);
    *bad.last_mut().unwrap() ^= 1;
    assert!(Forest::prepare(archive(bad)).is_err());
}

#[test]
fn review_resolves_every_pick_at_a_distance_independently_of_the_previous_camera() {
    let mut f = Forest::prepare(archive(data(16))).unwrap();
    for x in [0., 5000., 5., -5000.] {
        let v = camera(x);
        f.snapshot(v);
        let mut ids = [false; 256];
        f.draw(
            v,
            |_| Visibility::Caster,
            |d| {
                assert_eq!(d.instance.members, 1);
                if d.casts_shadow {
                    assert!(!std::mem::replace(&mut ids[d.instance.id as usize], true));
                }
            },
        );
        assert!(ids.into_iter().all(|b| b));
    }
}

#[test]
fn an_unknown_initial_camera_warms_whole_coarse_levels_when_there_is_room() {
    let mut budget = Budget::default();
    budget.pages.limit = 64;
    let mut f = Forest::with_budget(archive(data(64)), budget).unwrap();
    assert_eq!(f.stats.resident, 1 + 4 + 16);
    assert_eq!(f.stats.requests, 0);
    check(&mut f, camera(1.));
    assert!(f.stats.visible_pages > 1);
    assert_eq!(f.stats.transitions, 0);
}

#[test]
fn warm_start_draws_nearby_leaves_and_rejects_a_missing_model_even_for_lazy_pages() {
    let mut b = Budget::default();
    b.pages.limit = 25;
    let v = camera(1.);
    let mut f = Forest::prepare_at(archive(data(64)), b, Some(v)).unwrap();
    assert!(f.check_models(|_| None).is_err());
    check(&mut f, v);
    assert!(f.active.iter().any(|a| f.nodes[a.index].is_leaf()));
    assert_eq!(f.stats.transitions, 0);
    assert_eq!(f.stats.requests, 0);
    assert!(f.stats.resident < f.nodes.len());
}

#[test]
fn moving_budget_reaches_new_leaves_after_teleports_and_reclaims_cancelled_work() {
    let mut b = Budget::default();
    b.pages.limit = 25;
    let pool = b.pool.clone();
    let mut f = Forest::with_budget(archive(data(64)), b).unwrap();
    assert_eq!(pool.usage().reserved, f.memory());
    for x in [0., 10000., 255., 128., 1., 255., 1.] {
        let view = camera(x);
        let end = Instant::now() + Duration::from_secs(6);
        for _ in 0..200 {
            check(&mut f, view);
            std::thread::yield_now();
        }
        while f.stats.pending > 0
            || f.stats.transitions > 0
            || f.states.iter().any(|s| s.wanted && s.page.is_none())
        {
            check(&mut f, view);
            assert!(Instant::now() < end);
            std::thread::yield_now();
        }
        if x < 256. {
            assert!(f.active.iter().any(|e| f.nodes[e.index].is_leaf()));
        } else {
            assert_eq!(f.stats.resident, 1);
        }
    }
    assert_eq!(f.stats.failures, 0);
    drop(f);
    assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
}
