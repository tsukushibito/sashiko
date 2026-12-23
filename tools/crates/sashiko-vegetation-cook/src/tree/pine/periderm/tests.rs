use super::*;
use std::collections::BTreeSet;

fn cylinder() -> Bed {
    let mut bed = Bed::default();
    for row in 0..=12 {
        let y = row as f32 * 0.5;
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
fn fewer_weathered_faces_remain_high_on_a_stem_of_constant_radius() {
    let mut model = Model::default();
    cylinder().grow(&mut model, 42);
    // Integrate outward area so taper and the coarser tessellation at
    // height cannot stand in for a change in the amount of old bark.
    let band = |height: f32| {
        let mut area = 0.;
        let mut pigment = 0.;
        for part in &model.parts {
            let m = &part.mesh;
            for tri in m.indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| &m.vertices[i as usize]);
                let p = (a.position + b.position + c.position) / 3.;
                if (p.y() - height).abs() < 0.5 {
                    let face = (b.position - a.position).cross(c.position - a.position);
                    let radial = Vec3::new(p.x(), 0., p.z()).normalize_or_zero();
                    let weight = face.dot(radial).max(0.);
                    area += weight;
                    pigment += weight * (a.uv[0] + b.uv[0] + c.uv[0]) / 3.;
                }
            }
        }
        assert!(area > 0.);
        (area, pigment / area)
    };
    let (lower_area, lower_u) = band(1.);
    let (upper_area, upper_u) = band(5.);
    assert!(lower_area > upper_area * 1.5);
    assert!(lower_u < upper_u);
}

#[test]
fn only_local_sections_of_a_lip_separate_from_the_bed() {
    let bed = cylinder();
    let mut model = Model::default();
    bed.grow(&mut model, 42);
    let mut lips = 0;
    let mut lifted = 0;
    let mut seated = 0;
    let radius = |v: &Vertex| v.position.x().hypot(v.position.z());
    for part in &model.parts {
        // Each row is bounded by a duplicate at the hidden UV seam.
        for row in part.mesh.vertices.windows(SECTION as usize) {
            if row.first().unwrap().position != row.last().unwrap().position {
                continue;
            }
            let underside = [radius(&row[1]), radius(&row[7])];
            assert!(radius(&row[0]) < 0.26);
            assert!(underside.iter().any(|&r| r < 0.26));
            for r in underside {
                assert!(r < 0.265);
                lips += 1;
                seated += usize::from(r < 0.26);
                lifted += usize::from(r > 0.261);
            }
        }
    }
    assert!(lips > 1000);
    assert!(lifted > 0 && 10 * lifted < lips);
    assert!(5 * seated > 4 * lips);
}

#[test]
fn a_wide_face_follows_the_bed_across_the_seam_without_lifting_the_edges() {
    let bed = cylinder();
    let stride = SECTION as usize;
    let mut rows = Vec::new();
    let sites = [1., 1.01].map(|y| {
        let sites = [-0.03, 0., 0.03].map(|u| [u, y]);
        for j in 0..stride {
            let [u, arc] = sites[j.saturating_sub(3).min(2)];
            let p = bed.sample(u, arc);
            rows.push(vertex(p.p + p.n * 0.0002, p.n, p.du, [0.; 2], 1.));
        }
        sites
    });
    let before: Vec<_> = rows.iter().map(|v| v.position).collect();
    bed.fit_face(&mut rows, sites[0], sites[1]);
    for (i, v) in rows.iter().enumerate() {
        if !(3..=5).contains(&(i % stride)) {
            assert_eq!(v.position, before[i]);
        }
    }
    for i in [3, 4] {
        let j = i + stride;
        for tri in [[i, i + 1, j], [j, i + 1, j + 1]] {
            let radius = |[a, b, c]: [Vec3; 3]| {
                let q = (a + b + c) / 3.;
                q.x().hypot(q.z())
            };
            assert!(radius(tri.map(|i| before[i])) < 0.26);
            assert!(radius(tri.map(|i| rows[i].position)) > 0.26);
        }
    }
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
fn lowest_scale_cannot_sample_below_the_first_ring() {
    for columns in [16, 37, 55, 74] {
        let lattice = Lattice { columns, id: 42 };
        for i in 0..columns * 8 {
            let [_, arc] = lattice.warp(Vec3::new(i as f32 / 8., 0.12, 0.));
            assert!(arc > 0.);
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
