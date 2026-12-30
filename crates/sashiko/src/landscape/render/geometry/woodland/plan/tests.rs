use super::*;

fn candidate(index: usize, visible: bool, casts: bool) -> Candidate {
    Candidate {
        index,
        visible,
        casts,
        distance_sq: 1.,
    }
}

#[test]
fn camera_and_shadow_ranks_ignore_unrelated_trees() {
    // Equal distances exercise the stable placement tie-break. The
    // first block would have used up every colour LOD and clipping slot.
    let mut order = (0..DETAILED)
        .rev()
        .flat_map(|i| {
            [
                candidate(i + DETAILED, true, false),
                candidate(i, false, true),
            ]
        })
        .collect::<Vec<_>>();
    order.sort_unstable_by(Candidate::compare);
    let mut ranks = Ranks::new(NEAR_MOTION);
    for &c in &order[..DETAILED] {
        assert_eq!(ranks.take(c, true), (None, Some(c.index), false));
    }
    for (i, &c) in visible(&order).enumerate() {
        assert_eq!(c.index, i + DETAILED);
        assert_eq!(ranks.take(c, true), (Some(i), None, i < NEAR_MOTION));
    }
    let both = candidate(2 * DETAILED, true, true);
    assert_eq!(
        ranks.take(both, true),
        (Some(DETAILED), Some(DETAILED), false)
    );
}

#[test]
fn shadow_wind_only_spends_unused_camera_slots() {
    let mut ranks = Ranks::new(NEAR_MOTION - 1);
    let shadow = candidate(0, false, true);
    assert_eq!(ranks.take(shadow, false), (None, Some(0), false));
    assert_eq!(ranks.take(shadow, true), (None, Some(1), true));
    assert_eq!(ranks.take(shadow, true), (None, Some(2), false));
    for i in 0..NEAR_MOTION - 1 {
        let both = candidate(i + 3, true, true);
        assert_eq!(ranks.take(both, true), (Some(i), Some(i + 3), true));
    }
}

fn stand(behind_eye: usize) -> Result<(Prepared, Lens, Snapshot)> {
    use crate::environment::{Environment, Keyframe, Weather};
    // The same tiny stand-in geometry suffices for every part. Exercise
    // classification, the actual LOD histories and both draw lists.
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 0,
    })?;
    let v = PbrVertex::new([0.; 3], [0., 1., 0.], [1., 0., 0., 1.], [0.; 2])?;
    let mesh = meshes.create(MeshData::surface(&[v; 3], &[0, 1, 2])?)?;
    let leaf = Materials::default().create_pbr(ir::Material::dielectric(), &[])?;
    let group = (0..MESHES)
        .map(|_| Piece {
            mesh,
            materials: [leaf; 3],
            triangles: 1,
        })
        .collect();
    let sites = (0..=behind_eye)
        .map(|i| {
            let root = Vec3::Z * if i == 0 { -6. } else { 2. };
            Site {
                key: 0,
                pose: Transform::IDENTITY,
                root,
                center: root,
                radius: 0.5,
                height: 1.,
                width: 0.5,
                errors: [1.; 5],
                trunk: 0.1,
                phase: 0.,
                horizon: Default::default(),
                bed: 0.,
                parent: 0.,
                lift: 0.,
                detail: 1.,
                importance: 1.,
                turn: [0., 1.],
            }
        })
        .collect::<Vec<_>>();
    let budget = CameraBudget::new(sites.len(), false);
    let shadows = ShadowBudget::new(sites.iter().map(|s| (s.center, s.radius)));
    let limit = budget.draws + shadows.draws();
    let p = Prepared {
        shadows,
        ridge: Default::default(),
        crowns: vec![ridge::Crown::new(&Mesh::default(), &Mesh::default(), 1.)],
        _images: vec![],
        models: vec![group],
        foliage: vec![Default::default()],
        bark: vec![Default::default()],
        sprigs: vec![None],
        budget,
        order: Vec::with_capacity(sites.len()),
        history: camera::PlanHistory::new(sites.len()),
        sites,
        batches: Draws {
            counts: vec![0; RUNS],
            draws: Vec::with_capacity(limit),
        },
        visible: Vec::with_capacity(limit),
    };
    let lens = Lens::look([0.; 3], [0., 0., -1.]);
    let weather = Weather {
        wind: Vec2::new(3., 1.),
        ..Default::default()
    };
    let env = Environment::new(Default::default(), [Keyframe { at: 0, weather }])?
        .snapshot(Default::default());
    Ok((p, lens, env))
}

#[test]
fn crowns_shading_the_path_compete_for_the_same_two_slots() -> Result<()> {
    let (mut p, lens, _) = stand(4)?;
    let camera = Camera::new(lens, [1280, 720], None);
    let sun = (Vec3::X + Vec3::Y).normalize_or_zero();
    let sites = [
        // A low shrub outside its reach and two nearby trees on the left.
        ([0., -0.6, -4.5], 1.5, 0.8),
        ([-7., 2., -3.], 9., 10.),
        ([-8., 2., -3.], 9., 10.),
        // Both right-hand crowns meet the ray. Only the first is close enough.
        ([10., 7., -3.], 15., 10.),
        ([18., 14., -3.], 20., 10.),
    ];
    p.history.begin(None, 1);
    for (i, (center, height, width)) in sites.into_iter().enumerate() {
        let s = &mut p.sites[i];
        s.center = Vec3::from(center);
        s.height = height;
        s.width = width;
        p.history.start(i, true);
        p.order.push(Candidate {
            distance_sq: s.center.dot(s.center),
            ..candidate(i, false, true)
        });
    }
    assert_eq!(Shadows::targets(&p, &camera, sun), [3, 1]);
    let opposite = (Vec3::Y - Vec3::X).normalize_or_zero();
    assert_eq!(Shadows::targets(&p, &camera, opposite), [1, 2]);
    p.sites[3].detail = 0.;
    assert_eq!(Shadows::targets(&p, &camera, sun), [1, 2]);
    Ok(())
}

#[test]
fn enabling_shadows_behind_the_eye_preserves_visible_lod_and_motion() -> Result<()> {
    let (mut p, lens, env) = stand(DETAILED)?;
    let limit = p.budget.draws + p.shadows.draws();
    let mut reference = None;
    for (i, sun) in [None, Some(Vec3::Z), None].into_iter().enumerate() {
        p.history.begin((i as u64).checked_sub(1), i as u64);
        let counts = build(&mut p, lens, [1920, 1080], sun, &env, 0., None)?;
        assert_eq!(
            counts.casters,
            if sun.is_some() { p.sites.len() } else { 0 }
        );
        assert!(counts.branch_shadows <= BRANCH_SHADOWS);
        assert_eq!(p.batches.draws.capacity(), limit);
        let camera: Vec<_> = p
            .batches
            .draws
            .iter()
            .filter(|(_, d)| d.camera_visible)
            .map(|(key, d)| (*key, d.motion.unwrap(), d.transform.model_key()))
            .collect();
        assert_eq!(camera.len(), PARTS);
        assert_eq!(counts.levels, [1, 0, 0, 0, 0, 0]);
        if let Some(expected) = &reference {
            assert_eq!(&camera, expected);
        } else {
            reference = Some(camera);
        }
    }
    Ok(())
}

#[test]
fn cancelled_plans_do_not_advance_bark_or_projection_fades() -> Result<()> {
    let (mut p, far, env) = stand(0)?;
    // At six metres the tree uses LOD 1 and a projection. At two metres
    // the camera requests LOD 0 and the sun requests individual branches.
    p.sites[0].errors[0] = 0.004;
    let near = Lens::look([0., 0., -4.], [0., 0., -6.]);
    let mut trees = Woodland {
        prepared: Some(p),
        ..Default::default()
    };
    let mut record = |previous, current, lens| -> Result<_> {
        trees.begin_plan(previous, current);
        trees.plan(lens, [1920, 1080], Some(Vec3::Z), &env, 0., None)?;
        let draws = trees.draw(&[]);
        let poses = |camera| {
            draws
                .iter()
                .filter(|d| d.camera_visible == camera)
                .map(|d| (d.transform, d.motion))
                .collect::<Vec<_>>()
        };
        Ok((poses(true), poses(false)))
    };
    let base = record(None, 10, far)?;
    let transition = record(Some(10), 11, near)?;
    assert_eq!(transition.0.len(), base.0.len() + PARTS);
    assert_eq!(transition.1.len(), base.1.len() + 1);
    // Abandon two recordings, including one where the entire tree vanishes.
    record(Some(10), 12, Lens::look([100., 0., 0.], [100., 0., -1.]))?;
    assert_eq!(record(Some(10), 13, near)?, transition);
    let next = record(Some(13), 14, near)?;
    assert_ne!(next.0, transition.0);
    assert_ne!(next.1, transition.1);
    let cut = record(None, 15, near)?;
    assert_eq!(cut.0.len(), PARTS);
    assert_eq!(cut.1.len(), 2);
    Ok(())
}
