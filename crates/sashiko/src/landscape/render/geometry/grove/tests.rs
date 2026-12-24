use super::*;

#[test]
fn close_bark_uses_the_second_chart_for_ambient_occlusion_only() {
    let graphs =
        ir::MaterialGraph::named_from_json(include_bytes!("../../materials.json")).unwrap();
    let graph = &graphs["bark_contact"];
    let ir::Node::Blend { a, b, weight } = &graph.nodes[graph.output.0] else {
        panic!("expected an AO blend")
    };
    let ir::Scalar::Map {
        texture, channel, ..
    } = weight
    else {
        panic!("missing ambient visibility map")
    };
    assert_eq!(texture.image, "contact");
    assert_eq!(texture.uv.set, 1);
    assert_eq!(*channel, ir::Channel::A);
    let surface = |id: ir::SurfaceId| {
        let ir::Node::Surface { material } = &graph.nodes[id.0] else {
            panic!("expected a bark surface")
        };
        material.clone()
    };
    let (mut dark, lit) = (surface(*a), surface(*b));
    assert_ne!(dark.ao, lit.ao);
    dark.ao = lit.ao.clone();
    assert_eq!(dark, lit);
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
    MeshData::pbr_with_shadow_meshlets(
        &mesh.vertices,
        &mesh.indices,
        sashiko_renderer::mesh::ShadowPartition::Labels(&labels),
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
