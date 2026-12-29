use super::*;

fn stand_view() -> View {
    View {
        camera: Camera::new(
            Lens::look([0.; 3], [0., 0., -1.]),
            [1920, 1080],
            Some(Vec3::Z),
        ),
        wet: 0,
        seconds: 0.,
        wind: Vec2::ZERO,
    }
}

fn pine(z: f32) -> Site {
    let root = Vec3::Z * z;
    Site {
        root,
        tip: root + Vec3::Y,
        center: root,
        radius: 0.25,
        pose: Transform::IDENTITY,
        scale: 1.,
        phase: 0.,
        crown_bounds: [root, root + Vec3::Y],
    }
}

#[test]
fn only_visible_fine_stems_share_the_bark_budget() {
    let view = stand_view();
    // All three qualify by stem distance. The first is behind the eye,
    // the last uses LOD 1, and only the middle one can draw relief.
    let sites = [pine(1.), pine(-2.), pine(-4.3)];
    let mut history = camera::PlanHistory::new(sites.len());
    let mut entries = [Candidate::default(); TREE_LIMIT];
    history.begin(None, 7);
    let (order, budget) = view.select(&sites, &mut history, &mut entries);
    assert_eq!(order.len(), 3);
    assert!(order[0].casts && order[0].selection.is_none());
    assert!(order[1].relief);
    assert!(order[2].selection.is_some() && !order[2].relief);
    assert_eq!(budget, PATCH_LIMIT);
    history.begin(Some(7), 8);
    let (_, budget) = view.select(
        &[pine(-1.), pine(-2.), pine(-4.3)],
        &mut history,
        &mut entries,
    );
    assert_eq!(budget, PATCH_LIMIT / 2);
}

#[test]
fn retry_uses_the_last_submitted_stem_fade() {
    let view = stand_view();
    let mut history = camera::PlanHistory::new(1);
    let mut entries = [Candidate::default(); TREE_LIMIT];
    let mut fine = |previous, current, z| {
        history.begin(previous, current);
        let (order, _) = view.select(&[pine(z)], &mut history, &mut entries);
        order[0]
            .selection
            .and_then(|lod| lod.layers(255).find(|l| l.level == 0))
            .map_or(0, |l| l.coverage())
    };
    assert_eq!(fine(None, 1, -2.), 255);
    let first_step = fine(Some(1), 2, -4.3);
    assert!((1..255).contains(&first_step));
    assert_eq!(fine(Some(1), 3, 1.), 0);
    assert_eq!(fine(Some(1), 4, -4.3), first_step);
    assert!(fine(Some(4), 5, -4.3) < first_step);
    assert_eq!(fine(None, 6, -4.3), 0);
}

#[test]
fn bark_opening_only_modulates_ambient_occlusion() {
    let graphs =
        ir::MaterialGraph::named_from_json(include_bytes!("../../materials.json")).unwrap();
    let graph = &graphs["bark_contact"];
    let ir::Node::Blend { a, b, weight } = &graph.nodes[graph.output.0] else {
        panic!("expected bark AO blend")
    };
    let ir::Scalar::Map {
        texture,
        channel: ir::Channel::A,
        factor,
    } = weight
    else {
        panic!("expected opening fraction in alpha")
    };
    assert_eq!(texture.image, "contact");
    assert_eq!(texture.uv.set, 1);
    assert_eq!(factor.value(), 1.);
    let surface = |id: ir::SurfaceId, expected: f32| {
        let ir::Node::Surface { material } = &graph.nodes[id.0] else {
            panic!("expected a bark surface")
        };
        let ir::Scalar::Map {
            texture,
            channel: ir::Channel::R,
            factor,
        } = &material.ao
        else {
            panic!("expected AO in ORM red")
        };
        assert_eq!(texture.image, "orm");
        assert_eq!(factor.value(), expected);
        material.clone()
    };
    let mut closed = surface(*a, 0.25);
    let open = surface(*b, 1.);
    closed.ao = open.ao.clone();
    assert_eq!(closed, open);
    assert_eq!(graph.compile().unwrap().maps().len(), 4);
}

#[test]
fn upper_plates_use_the_distance_to_the_stem_instead_of_the_roots() {
    let root = Vec3::ZERO;
    let tip = Vec3::new(2., 9., 0.);
    assert!((stem_range(root, tip, tip * 0.85 + Vec3::Z * 0.3) - 0.3).abs() < 1e-4);
    assert!((stem_range(root, tip, tip + Vec3::Y) - 1.).abs() < 1e-4);
    assert!((stem_range(root, tip, -Vec3::Y) - 1.).abs() < 1e-4);
}

#[test]
fn shadow_groups_split_dense_cells_and_separate_distant_shoots() {
    let mut mesh = Buffer::default();
    // 21 disjoint triangles fill the first group. The second still has
    // room for one triangle, but the last shoot lies in another cell.
    for _ in 0..41 {
        mesh.triangle([Vec3::ZERO, Vec3::X, Vec3::Y], Vec3::Z)
            .unwrap();
    }
    mesh.triangle([Vec3::ZERO, Vec3::Y, Vec3::Z * 5.], Vec3::X)
        .unwrap();
    let labels = shadow_groups(&mesh);
    assert_eq!(labels.len(), 42);
    assert_ne!(labels[0], labels[21]);
    assert_eq!(labels[21], labels[40]);
    assert_ne!(labels[40], labels[41]);
    MeshData::surface_with_shadow_meshlets(
        &mesh.vertices,
        &mesh.indices,
        sashiko_renderer_pbr::mesh::ShadowPartition::Labels(&labels),
    )
    .unwrap();
}

#[test]
fn gaps_and_separate_fades_survive_when_they_fit() {
    let a = [0, 255, 255, 0, 170, 34, 34, 0];
    assert_eq!(
        ranges(a.len(), 6, |i| a[i]).collect::<Vec<_>>(),
        [(1..3, 255), (4..5, 170), (5..7, 34)]
    );
}

#[test]
fn a_bounded_draw_list_keeps_both_the_tip_and_the_root() {
    for budget in [1, 2, 10, 32, 128] {
        let mut submitted = [0; 355];
        let requested = |i: usize| [255, 0, 17, 34, 51][i % 5];
        let mut draws = 0;
        for (r, alpha) in ranges(submitted.len(), budget, requested) {
            assert!(submitted[r.clone()].iter().all(|&a| a == 0));
            submitted[r].fill(alpha);
            draws += 1;
        }
        assert!(draws <= budget);
        assert!(
            submitted
                .into_iter()
                .enumerate()
                .all(|(i, a)| a >= requested(i))
        );
    }
}
