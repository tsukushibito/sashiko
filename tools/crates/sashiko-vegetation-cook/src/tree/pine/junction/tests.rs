use super::*;

#[test]
fn both_skins_meet_at_the_same_crest_and_retain_their_own_uvs() {
    let x = Vec3::new(1., 0., 0.);
    let y = Vec3::Y;
    let p = Vec3::new(0.19, 0.45, 0.24);
    let join = |a: Vec3, b: Vec3, distance: f32| {
        let mut v = vertex(p, a, a.cross(b), [0.4, 0.55], 1.);
        let mut patch = Fillet::default();
        patch.meet(
            &v,
            Contact {
                distance,
                normal: b,
                radius: 0.12,
                site: [0.; 2],
                tangent: Vec3::X,
            },
            0.12,
        );
        patch.apply(&mut v);
        assert_eq!(v.uv, [0.4, 0.55]);
        v
    };
    let a = join(x, y, 0.);
    let b = join(y, x, 0.);
    assert_eq!(a.position, b.position);
    assert_eq!(a.normal, b.normal);
    assert_eq!(a.wind, b.wind);
    assert!(a.position.x() > p.x() + 0.01 && a.position.y() > p.y() + 0.01);
    assert!(a.normal.dot((x + y).normalize_or_zero()) > 0.999);
    for d in [-0.30, 0.30] {
        let far = join(x, y, d);
        assert_eq!(far.position, p);
        assert_eq!(far.normal, x);
    }
}

#[test]
fn grain_keeps_its_aspect_along_long_nonuniform_tapers() {
    // Sampled at deliberately unequal intervals. A linear progression by
    // row or by distance alone would stretch the thin end of this shaft.
    let sides = 24;
    for kind in [Surface::Limb, Surface::Root] {
        for (exit, start) in [(0, bark::DISTAL_START), (28, bark::COLLAR_END)] {
            let path: Vec<_> = (0..=240)
                .map(|i| {
                    let x = i as f32 / 240.;
                    let t = 0.3 * x + 0.7 * x * x;
                    let r = 0.14 * (1. - 0.94 * t) * (1. + 0.08 * (17. * t).sin());
                    Ring::new(Vec3::new(0., 0., t * 4.8), r)
                })
                .collect();
            let mut model = Model::default();
            let points = wood::sweep(&mut model, kind, &path, sides, 57);
            let collar = (exit > 0).then_some(exit);
            wood::map_grain(kind, points, sides + 1, &path, collar);
            let (rings, tip) = points.as_chunks::<25>();
            assert_eq!(tip.len(), 1);
            let dv = tip[0].uv[1] - rings.last().unwrap()[0].uv[1];
            assert!(dv > 0. && dv < 0.01 && tip[0].uv[1] < 1.);
            assert!((rings[exit][0].uv[1] - start).abs() < 1e-6);
            let perimeter = |ring: &[Vertex]| {
                ring.windows(2)
                    .map(|p| (p[1].position - p[0].position).length())
                    .sum::<f32>()
            };
            let mut low = f32::MAX;
            let mut high = 0_f32;
            for i in exit..path.len() - 1 {
                let [a, b] = [&rings[i], &rings[i + 1]];
                let [v0, v1] = [a, b].map(|row| row[0].uv[1]);
                let arc = (path[i + 1].p - path[i].p).length();
                let circum = (perimeter(a) + perimeter(b)) * 0.5;
                let aspect = arc * bark::shaft_width(kind, (v0 + v1) * 0.5) / ((v1 - v0) * circum);
                assert!(aspect.is_finite() && aspect > 0.);
                low = low.min(aspect);
                high = high.max(aspect);
            }
            assert!(high < 1.02 * low, "{kind:?}: {low}..{high}");
        }
    }
}

#[test]
fn scale_beds_follow_the_rounded_sides_through_chart_and_mesh_seams() {
    let d = Design::default();
    let mut m = Model::default();
    let mut collars = wood::bole(&mut m, &d);
    ground::build(&mut m, &d, &mut collars);
    assert!(!collars.roots.is_empty());
    let original: Vec<_> = collars.points.iter().map(|v| v.position).collect();
    let stride = collars.stride;
    collars.finish(&mut m, d.seed, &|| Ok(())).unwrap();
    let mut previous: Option<&[Vertex]> = None;
    let mut moved = 0.;
    let mut offset = 0;
    for part in m.parts.iter().filter(|p| p.surface == Surface::Bole) {
        let mut rows = part.mesh.vertices.chunks_exact(stride);
        if let Some(last) = previous {
            let first = rows.next().unwrap();
            for (a, b) in first.iter().zip(last) {
                assert_eq!(a.position, b.position);
                assert_eq!(a.normal, b.normal);
                assert_eq!(a.uv, b.uv);
            }
        }
        for row in rows {
            if offset == original.len() {
                break;
            }
            assert_eq!(row[0].position, row[stride - 1].position);
            assert_eq!(row[0].normal, row[stride - 1].normal);
            for v in row {
                let change = v.position.distance_squared(original[offset]);
                if v.position.y() > 1.6 {
                    assert_eq!(change, 0.);
                }
                moved += change;
                offset += 1;
            }
            previous = Some(row);
        }
    }
    assert_eq!(offset, original.len());
    assert!(moved > 0.01);
    // A point on the trunk's radial envelope cannot reach this far down
    // the buttress. Require actual scale geometry out on the root.
    assert!(
        m.parts
            .iter()
            .filter(|p| p.surface == Surface::OuterBark)
            .flat_map(|p| &p.mesh.vertices)
            .any(|v| {
                let p = v.position;
                let center = wood::stem(&d, p.y() / d.height_m).p;
                p.y() < 0.55 && p.distance_squared(center) > 0.85_f32.powi(2)
            })
    );
}

#[test]
fn wood_grain_turns_without_folding_or_repeating_the_age_ramp() {
    let d = Design::default();
    let mut model = Model::default();
    let mut collars = wood::bole(&mut model, &d);
    for (kind, height) in [(Surface::Root, 0.5), (Surface::Limb, 4.2)] {
        let start = wood::stem(&d, height / d.height_m);
        let path: Vec<_> = (0..=70)
            .map(|i| {
                let t = i as f32 / 70.;
                Ring::new(start.p + Vec3::new(0., 0., 1.4 * t), 0.14 - 0.08 * t)
            })
            .collect();
        collars.attach(&mut model, kind, &path, 24, 73);
        let m = &model.parts.last().unwrap().mesh;
        let mut v = 0.;
        let mut shared = false;
        let mut turned = false;
        for row in m.vertices.as_chunks::<25>().0 {
            let first = row[0];
            let last = row[24];
            assert_eq!(first.position, last.position);
            assert_eq!(first.normal, last.normal);
            let periods = last.uv[0] - first.uv[0];
            assert!((periods - periods.round()).abs() < 1e-5);
            assert!(
                row.windows(2)
                    .all(|p| p[0].uv[0] < p[1].uv[0] && p[0].uv[1] == p[1].uv[1])
            );
            assert!(first.uv[1] > v && first.uv[1] < 1.);
            v = first.uv[1];
            shared |= (v - bark::COLLAR_END).abs() < 1e-5;
            turned |= v > 0.2 && (row[12].uv[0] - first.uv[0] - periods * 0.5).abs() > 0.01;
        }
        assert!(shared && turned && v > bark::DISTAL_START);
    }
}
