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
    cylinder().grow(&mut model, 42, &|| Ok(())).unwrap();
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
fn opposite_sides_of_the_seam_follow_the_same_grain() {
    let bed = cylinder();
    let cylinder = Cylinder {
        grid: Grid {
            columns: 192,
            rows: 384,
            tile: false,
        },
        id: 42,
    };
    for y in [0.25, 1., 35., 152., 288.] {
        let [u, v] = cylinder.warp([-0.5, y]);
        let [s, t] = cylinder.warp([191.5, y]);
        let a = bed.sample(u, v);
        let b = bed.sample(s, t);
        assert!(a.p.distance_squared(b.p) < 1e-10);
        assert!(a.n.dot(b.n) > 0.9999);
    }
    for x in 0..192 {
        assert!(cylinder.warp([x as f32, 0.51])[1] > 0.);
    }
}

#[test]
fn a_cracked_sheet_across_the_seam_is_closed_and_curls_from_its_last_bond() {
    let bed = cylinder();
    let grid = Grid {
        columns: 192,
        rows: 96,
        tile: false,
    };
    let cylinder = Cylinder { grid, id: 42 };
    let mut cells = vec![Cell::default(); grid.len()];
    let mut group = Vec::new();
    // The notch leaves solitary corners as well as quadrilaterals.
    for y in 50..59 {
        for x in [189, 190, 191, 0, 1, 2, 3] {
            if (y == 52 || y == 53) && (x == 1 || x == 2 || x == 3) {
                continue;
            }
            let i = y * grid.columns + x;
            group.push(i);
            cells[i].island = 1;
            cells[i].layer = 2;
            cells[i].loose = (1..=3).contains(&x);
        }
    }
    let plate = Plate::new(&cylinder, &bed, &group, &cells);
    let p = plate.anchors[0];
    assert_eq!(plate.lift(p), 0.);
    let h = plate.lift([193., 55.5]);
    assert!(h > 0. && plate.lift([195., 55.5]) > h);
    let mut model = Model::default();
    cylinder.emit(&bed, &cells, &mut model, &|| Ok(())).unwrap();
    assert_eq!(model.counts.bark_plates, 1);
    let mesh = &model.parts[0].mesh;
    let height = |v: &Vertex| v.position.x().hypot(v.position.z()) - 0.26;
    let mut lifted = 0;
    let mut seated = 0;
    for &[a, b] in mesh.vertices.as_chunks::<2>().0 {
        if a.position == b.position {
            if height(&a) > 0.001 {
                lifted += 1;
            }
        } else {
            assert!(height(&a) > height(&b));
            if height(&b) < 0. {
                seated += 1;
            }
        }
    }
    assert!(lifted > 0 && seated > 0);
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

#[test]
fn an_isolated_fragment_without_support_is_shed() {
    let grid = Grid {
        columns: 44,
        rows: 14,
        tile: false,
    };
    let mut cells = vec![Cell::default(); grid.len()];
    for c in &mut cells[50..76] {
        c.island = 2;
        c.loose = true;
    }
    let mut model = Model::default();
    Cylinder { grid, id: 48 }
        .emit(&cylinder(), &cells, &mut model, &|| Ok(()))
        .unwrap();
    assert!(model.parts.is_empty());
    assert_eq!(model.counts.bark_plates, 0);
}
