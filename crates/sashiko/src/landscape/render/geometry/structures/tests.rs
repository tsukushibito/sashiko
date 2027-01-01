use super::*;

fn sample(finish: BlockFinish, size: [f32; 3]) -> TerrainBlock {
    TerrainBlock {
        base: [56.98, 0.142, 1.67],
        size,
        top: [size[0], size[2]],
        yaw: -0.37,
        tint: [135, 112, 89],
        finish,
    }
}

#[test]
fn profiles_have_a_tangent_frame_and_cover_their_own_triangles() {
    use BlockFinish::*;
    for b in [
        sample(Fieldstone, [1.12, 0.56, 0.89]),
        sample(Fieldstone, [0.35, 0.27, 0.41]),
    ] {
        let mesh = build(&[b], None).unwrap();
        assert_eq!(mesh.indices.len() % 3, 0);
        assert!((90..6000).contains(&mesh.vertices.len()));
        for vertex in &mesh.vertices {
            let bytes = vertex.encode();
            let f = bytes.as_chunks::<4>().0;
            let component = |k: usize| f32::from_le_bytes(f[k]);
            let vec = |i: usize| Vec3::new(component(i), component(i + 1), component(i + 2));
            let n = vec(3);
            let t = vec(6);
            assert!((n.length() - 1.).abs() < 1e-4 && (t.length() - 1.).abs() < 1e-4);
            assert!(t.dot(n).abs() < 1e-4);
            assert!((0.0..1.).contains(&component(10)) && (0.0..1.).contains(&component(11)));
        }
        for tri in mesh.indices.as_chunks::<3>().0 {
            let [p, q, r] = tri.map(|k| Vec3::from(mesh.vertices[k as usize].position()));
            assert!(
                (q - p).cross(r - p).length() > 1e-10,
                "{:?} {tri:?}",
                b.finish
            );
        }
    }
}

#[test]
fn rolled_timber_uses_the_supplied_atlas_and_local_axes() {
    use crate::asset::{MeshBlob, MeshVertex, terrain::timber::Kit};
    let board = sample(BlockFinish::CrossPlank(0), [0.29, 0.106, 3.6]);
    let raw = MeshBlob {
        vertices: [[0., 1., 0.], [0., 1., 0.5], [0.5, 1., 0.]]
            .into_iter()
            .map(|position| MeshVertex {
                position,
                normal: [0., 1., 0.],
                tangent: [0., 0., 1., 1.],
                uv: [0.25, 0.5],
                uv1: Some([0., 1.]),
            })
            .collect(),
        indices: vec![0, 1, 2],
    };
    let blocks = [board, board];
    let kit = Kit::read(&raw.encode().unwrap(), &blocks).unwrap();
    assert!(build(&blocks, None).is_err());
    let mesh = build(&blocks, Some(&kit)).unwrap();
    assert_eq!(mesh.indices, [0, 1, 2, 3, 4, 5]);
    let cut = textures::joinery::cuts(&blocks).next().unwrap();
    let expected = uv_at(cut.end, 0.25, 0.5);
    let p = mesh.vertices[1].position();
    let (s, c) = board.yaw.sin_cos();
    for (got, want) in p.into_iter().zip([
        board.base[0] - s * 1.8,
        board.base[1] + board.size[1],
        board.base[2] + c * 1.8,
    ]) {
        assert!((got - want).abs() < 0.00001);
    }
    let bytes = mesh.vertices[1].encode();
    let f = bytes.as_chunks::<4>().0;
    for (slot, want) in [
        (4, 1.),
        (6, -s),
        (8, c),
        (10, expected[0]),
        (11, expected[1]),
    ] {
        assert!((f32::from_le_bytes(f[slot]) - want).abs() < 0.00001);
    }
}
