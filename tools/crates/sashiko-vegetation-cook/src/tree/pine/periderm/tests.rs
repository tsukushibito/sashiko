use super::*;
use std::collections::BTreeSet;

fn cylinder() -> Bed {
    let mut bed = Bed::default();
    for y in [0., 0.5] {
        let centre = Vec3::Y * y;
        let row: Vec<_> = (0..128)
            .map(|i| {
                let n = flat(-TAU * i as f32 / 128.);
                vertex(centre + n * 0.26, n, Vec3::Y.cross(n), [0.; 2], 1.)
            })
            .collect();
        bed.add(y, Ring::new(centre, 0.26), &row);
    }
    bed
}

#[test]
fn neighbouring_strips_share_the_cut_across_the_trunk_seam() {
    let bed = cylinder();
    let lattice = Lattice {
        columns: 37,
        id: 52,
    };
    for row in 1..=3 {
        let (a, tag) = lattice.site(-1, row);
        let (b, wrapped) = lattice.site(36, row);
        assert_eq!(tag, wrapped);
        let points = lattice.cell(a, -1, row);
        for point in points {
            let sample = |site| {
                let [u, v] = lattice.warp(site + point);
                bed.sample(u, v)
            };
            let (x, y) = (sample(a), sample(b));
            assert!(x.p.distance_squared(y.p) < 1e-10);
            assert!(x.n.dot(y.n) > 0.9999);
        }
    }
}

#[test]
fn closed_scales_have_a_buried_back_and_a_free_edge() {
    let bed = cylinder();
    let lattice = Lattice {
        columns: 45,
        id: 42,
    };
    let mut mesh = Mesh::default();
    let (center, tag) = lattice.site(0, 2);
    let plate = Plate {
        center,
        tag,
        age: 0.75,
        radius: 0.26,
    };
    plate.grow(&bed, &lattice, &lattice.cell(center, 0, 2), &mut mesh);
    let height = |v: &Vertex| v.position.x().hypot(v.position.z()) - 0.26;
    let mut raised = false;
    let (rows, remainder) = mesh.vertices[2..].as_chunks::<{ SECTION as usize }>();
    assert!(remainder.is_empty());
    let last = rows.len() - 1;
    for (i, row) in rows.iter().enumerate() {
        let (a, b) = (row.first().unwrap(), row.last().unwrap());
        assert_eq!(
            (a.position, a.normal, a.tangent),
            (b.position, b.normal, b.tangent)
        );
        assert!(a.uv[0] < b.uv[0]);
        assert!(height(a) < 0. && height(&row[4]) > height(a));
        // The tips may sink into the wood. The central part stays clear.
        if 3 * i >= last && 3 * i <= 2 * last {
            assert!(height(&row[4]) > 0.);
        }
        raised |= height(&row[1]).max(height(&row[7])) > 0.;
    }
    assert!(raised);

    // Weld by position only. A closed, consistently wound surface uses
    // each directed edge once and has exactly one reverse edge.
    let key = |i: u32| {
        mesh.vertices[i as usize]
            .position
            .to_array()
            .map(f32::to_bits)
    };
    let mut edges = BTreeSet::new();
    for &[a, b, c] in mesh.indices.as_chunks::<3>().0 {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            assert!(edges.insert((key(i), key(j))));
        }
    }
    assert!(
        edges
            .iter()
            .all(|&(i, j)| i != j && edges.contains(&(j, i)))
    );
}
