use super::*;
use std::collections::BTreeSet;

#[test]
fn basal_furrows_follow_the_seam_and_fade_before_the_crown() {
    let mut deepest = 0f32;
    for i in 0..512 {
        let u = i as f32 / 512.;
        let a = mantle(42, u, 0.7);
        let b = mantle(42, u + 1., 0.7);
        let depth = -a.rise;
        assert!((a.rise - b.rise).abs() < 0.00001);
        assert!((a.stain - b.stain).abs() < 0.00001);
        assert!((0.0..=0.015).contains(&depth));
        deepest = deepest.max(depth);
        let high = mantle(42, u, 3.6);
        assert_eq!(high.rise, 0.);
        assert_eq!(high.stain, 0.);
    }
    assert!(deepest > 0.009);
}

#[test]
fn old_bark_splits_across_the_grain_while_keeping_the_longer_axis() {
    // Sample at equal distances on a ~75 cm diameter lower bole.
    // Long parallel flutes change almost exclusively around the hoop.
    for id in [42, 85, 132] {
        let mut across = 0.;
        let mut along = 0.;
        for y in 0..60 {
            for x in 0..120 {
                let u = x as f32 / 120.;
                let arc = 0.3 + y as f32 * 0.02;
                let face = mantle(id, u, arc);
                let right = mantle(id, u + 1. / 120., arc);
                let up = mantle(id, u, arc + 0.02);
                across += (right.rise - face.rise).abs();
                along += (up.rise - face.rise).abs();
                assert!((-0.015..=0.).contains(&face.rise));
                assert!(face.stain.abs() <= 1.);
            }
        }
        let ratio = along / across;
        assert!((0.32..0.92).contains(&ratio), "id={id} ratio={ratio}");
    }
}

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
fn older_mantles_wrap_the_fork_and_leave_the_leader_exposed() {
    let mut bed = cylinder();
    let n = bed.sides;
    let sample = |bed: &Bed, u| bed.weather(42, u, 4.);
    let untouched = sample(&bed, 0.5);
    let centre = sample(&bed, 0.);
    bed.collars.resize(bed.points.len(), 0.);
    bed.collars[8 * n] = 1.;
    assert_eq!(sample(&bed, 0.5).stain, untouched.stain);
    assert!((sample(&bed, 0.).stain - centre.stain).abs() > 0.01);
    for u in [0., 0.25 / n as f32, -0.75 / n as f32] {
        let a = sample(&bed, u);
        let b = sample(&bed, u + 1.);
        assert!((a.grey - b.grey).abs() < 0.001);
        assert!((a.stain - b.stain).abs() < 0.001);
        assert!((a.rise - b.rise).abs() < 0.001);
    }
    let coverage = |h| {
        (0..1024)
            .map(|i| {
                let u = (i % 128) as f32 / 128.;
                bed.weather(42, u, h + (i / 128) as f32 * 0.10).grey
            })
            .sum::<f32>()
            / 1024.
    };
    let upper = coverage(4.9);
    assert!(upper > 0.02 && upper < coverage(0.4));
}

#[test]
fn clefts_narrow_and_deepen_toward_the_foot() {
    use game::Chart;
    let bed = cylinder();
    let mut chart = Chart::default();
    let ring = [Vec3::X, Vec3::Z].map(|n| vertex(n, n, Vec3::Y, [n.z(), 0.], 1.));
    chart.begin(&ring, [[0., 0.], [6., 6.]].into_iter());
    let mut model = Model::default();
    model.topology.chart = Some(chart);
    bed.grow(&mut model, 42, &|| Ok(())).unwrap();
    let chart = model.topology.chart.as_ref().unwrap();
    let band = |height: f32| {
        // Mean horizontal width of an exposed run in the baked chart.
        // Follow each row around the seam and count each gap exactly once.
        let mut gaps = 0;
        let mut bare = 0;
        let (rows, tail) = chart.plates.as_chunks::<{ Chart::WIDTH }>();
        assert!(tail.is_empty());
        for (y, row) in rows.iter().enumerate() {
            if (chart.base(0, y)[1] - height).abs() > 0.32 {
                continue;
            }
            for (x, v) in row.iter().enumerate() {
                if v.is_none() {
                    bare += 1;
                    gaps += usize::from(row[(x + 1) % row.len()].is_some());
                }
            }
        }
        // Measure the actual relief above the polygonal bed, excluding
        // folded rims. This is independent of the baked shading.
        let mut depth = Vec::new();
        for part in &model.parts {
            for [a, b] in part.mesh.vertices.as_chunks::<2>().0 {
                let p = a.position;
                if p != b.position && (p.y() - height).abs() < 0.32 {
                    let u = -p.z().atan2(p.x()) / TAU;
                    let surface = bed.sample(u, p.y());
                    depth.push((p - surface.p).dot(surface.n));
                }
            }
        }
        depth.sort_unstable_by(f32::total_cmp);
        let width = bare as f32 / gaps as f32 * (0.26 * TAU / Chart::WIDTH as f32);
        let relief = depth[depth.len() / 2];
        println!("{height:.2} m: exposed {width:.6} m, relief {relief:.6} m");
        (width, relief)
    };
    let [foot, eye, high] = [0.45, 1.55, 3.65].map(band);
    // Millimetre ranges also guard against closing the grooves or
    // applying the basal treatment to the upper crown.
    for ((width, depth), span, relief) in [
        (foot, 4.0..7.0, 4.5..6.5),
        (eye, 12.0..14.0, 2.8..4.0),
        (high, 90.0..130.0, 1.0..2.2),
    ] {
        let (width, depth) = (width * 1000., depth * 1000.);
        assert!(span.contains(&width), "exposed width {width} mm");
        assert!(relief.contains(&depth), "face relief {depth} mm");
    }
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
    // Some tips must turn out beyond the face, not just form a bevel.
    assert!(
        mesh.vertices
            .as_chunks::<2>()
            .0
            .iter()
            .any(|[a, b]| { a.position == b.position && height(a) > 0.008 })
    );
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

#[test]
fn a_plate_follows_the_actual_plane_of_a_swollen_collar() {
    let mut bed = cylinder();
    // Push a single corner out as a buttress would. The nominal radius
    // and axis stay unchanged, so their normal misses this steep plane.
    let i = bed.sides * 2;
    bed.points[i][0] += 0.024;
    let u = 0.20 / bed.sides as f32;
    let arc = 1.13;
    let hit = bed.sample(u, arc);
    assert!(hit.plane.dot(hit.n) < 0.7);
    let mut vertices = Vec::new();
    let sites = [
        [u - 0.0004, arc - 0.002],
        [u + 0.0004, arc - 0.002],
        [u, arc + 0.004],
    ];
    for [s, t] in sites {
        let p = bed.sample(s, t).p - hit.plane * 0.0003;
        for pos in [p, p - hit.plane * 0.001] {
            vertices.push(vertex(pos, hit.n, hit.du, [0.; 2], 1.));
        }
    }
    let front = |v: &[Vertex]| (v[0].position + v[2].position + v[4].position) / 3.;
    let back = vertices[1].position;
    assert!((front(&vertices) - hit.p).dot(hit.plane) < 0.);
    fit_face(&bed, &mut vertices, &[0, 2, 4, 1, 5, 3], 0, &sites);
    assert!((front(&vertices) - hit.p).dot(hit.plane) > 0.0008);
    assert_eq!(vertices[1].position, back);
}
