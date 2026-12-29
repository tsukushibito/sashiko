use super::*;

#[test]
fn rejected_face_does_not_leave_an_incomplete_triangle() {
    let mut mesh = WaterMesh::default();
    let v = WaterVertex {
        bed: [0.; 3],
        river_level: 0.1,
        current: [0.; 2],
        ..Default::default()
    };
    let x = WaterVertex {
        bed: [1., 0., 0.],
        ..v
    };
    let z = WaterVertex {
        bed: [0., 0., 1.],
        ..v
    };
    let bad = WaterVertex {
        river_level: f32::NAN,
        ..z
    };
    assert!(mesh.triangle([v, x, bad], None).is_err());
    for aeration in [-0.01, 1.01, f32::NAN] {
        assert!(
            mesh.triangle([v, x, WaterVertex { aeration, ..z }], None)
                .is_err()
        );
    }
    assert!(mesh.triangle([v, x, z], Some(MAX_BASINS as u32)).is_err());
    let crest = WaterVertex {
        swell: [0.012, 0.003, -0.001, 0.],
        wash: 0.03,
        ..z
    };
    assert!(mesh.triangle([v, x, crest], Some(0)).is_err());
    for bad in [
        WaterVertex {
            swell: [f32::NAN; 4],
            ..z
        },
        WaterVertex { wash: -2., ..z },
    ] {
        assert!(mesh.triangle([v, x, bad], None).is_err());
    }
    assert!(mesh.vertices.is_empty() && mesh.indices.is_empty());
    let bounds = Bounds::new([0.; 3], [1.; 3]).unwrap();
    assert!(WaterMesh::default().finish(bounds).unwrap().is_none());
    mesh.triangle([v, x, z], Some(0)).unwrap();
    assert_eq!(mesh.indices, [0, 1, 2]);
    assert!(mesh.finish(bounds).unwrap().is_some());
}

#[test]
fn adjacent_faces_reuse_only_identical_corners_in_draw_order() {
    let mut mesh = WaterMesh::default();
    let [a, b, c, d] = [[0., 0.], [0., 1.], [1., 0.], [1., 1.]].map(|[x, z]| WaterVertex {
        bed: [x, 0., z],
        river_level: 0.1,
        current: [0.; 2],
        ..Default::default()
    });
    mesh.triangle([a, b, c], None).unwrap();
    mesh.triangle([c, b, d], None).unwrap();
    mesh.triangle(
        [
            a,
            b,
            WaterVertex {
                current: [1., 0.],
                ..c
            },
        ],
        None,
    )
    .unwrap();
    mesh.triangle([a, b, c], Some(0)).unwrap();
    mesh.triangle([c, b, d], Some(1)).unwrap();
    assert_eq!(mesh.indices, [0, 1, 2, 2, 1, 3, 0, 1, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(mesh.vertices.len(), 11);
    mesh.triangle([a, b, WaterVertex { aeration: 1., ..c }], None)
        .unwrap();
    assert_eq!(&mesh.indices[15..], &[0, 1, 11]);
    assert_eq!(mesh.vertices.len(), 12);
    for changed in [
        WaterVertex {
            swell: [0.003; 4],
            ..c
        },
        WaterVertex { wash: 0.025, ..c },
    ] {
        mesh.triangle([a, b, changed], None).unwrap();
    }
    // A static vertex that also belongs to a moving face participates in
    // that face's reprojection. Never clip just one edge in the shader.
    assert_eq!(&mesh.indices[18..], &[12, 13, 14, 0, 1, 15]);
    for (j, &idx) in mesh.indices[18..].iter().enumerate() {
        let tag = f32::from_le_bytes(mesh.vertices[idx as usize][28..32].try_into().unwrap());
        assert_eq!(tag < -2.5, j >= 3);
    }
}

#[test]
fn dry_rows_and_live_impulses_are_bounded_at_public_input() {
    let mut levels = WaterLevels::default();
    levels.update([[1.5, 2.0, 0.7, -1.]].into_iter()).unwrap();
    assert_eq!(levels.len, 1);
    for bad in [
        [f32::NAN, 0., 0., 0.],
        [0., 0., 1.2, 0.],
        [0., 0., 1., -0.5],
    ] {
        assert!(levels.update([[0.; 4], bad].into_iter()).is_err());
        assert_eq!(levels.len, 0);
    }
    assert!(
        levels
            .update(std::iter::repeat_n([0.; 4], MAX_BASINS + 1))
            .is_err()
    );
    let mut waves = WaterImpulses::default();
    let hit = WaterImpact {
        center: [0.; 2],
        age: 0.,
        strength: 1.5,
        foot: true,
    };
    assert!(
        waves
            .update(std::iter::repeat_n(hit, WaterImpulses::CAPACITY + 1))
            .is_err()
    );
    waves.update([hit].into_iter()).unwrap();
    assert_eq!(&waves.bytes[0][12..], &(-1.5f32).to_le_bytes());
    waves.update(std::iter::empty()).unwrap();
    assert_eq!(waves.count, 0);
    assert_eq!(waves.bytes[0], [0; 16]);
    assert!(
        WaterOptics {
            refractive_index: 0.9,
            ..Default::default()
        }
        .check()
        .is_err()
    );
}
