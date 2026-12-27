use super::*;

#[test]
fn meadow_tree_preserves_the_stem_and_loses_detail_by_organ() {
    let design = Design::meadow();
    let tree = game::build(&design).unwrap();
    assert_eq!(tree.shoots.len() * 12, tree.levels[3][0].vertices.len());
    // The meadow preset uses one six-sided cutout per terminal fan.
    // Grouping by the parent bough again would give only 140 large cards.
    let far = &tree.levels[3][2];
    let fans = tree.shadow.faces.len() - tree.shadow.wood;
    let [reference, area] = game::projected_area(&tree);
    eprintln!(
        "fan area {reference} m², shadow {area} m², ratio {}",
        area / reference
    );
    assert!(reference > 0. && (0.96..1.04).contains(&(area / reference)));
    assert!((500..=800).contains(&fans));
    assert_eq!(far.vertices.len(), 6 * fans);
    assert_eq!(far.indices.len(), 12 * fans);
    let mut spans: Vec<_> = far
        .vertices
        .as_chunks::<6>()
        .0
        .iter()
        .map(|card| {
            card.iter()
                .flat_map(|a| card.iter().map(move |b| (a.position - b.position).length()))
                .fold(0.0, f32::max)
        })
        .collect();
    spans.sort_unstable_by(f32::total_cmp);
    assert!(spans[fans / 2] < 1.1 && spans[fans - 1] < 2.3);
    let mut min_width = f32::INFINITY;
    let mut max_width = 0_f32;
    for shoot in &tree.shoots {
        let mean_width = shoot.up[3] / (2. * shoot.bud[3] * shoot.base[3]);
        assert!((0.0003..0.0016).contains(&mean_width));
        assert!((0.04..0.16).contains(&shoot.base[3]));
        min_width = min_width.min(mean_width);
        max_width = max_width.max(mean_width);
    }
    assert!(max_width > min_width * 1.1);
    eprintln!(
        "{} shoots, mean width range {min_width}..{max_width} m",
        tree.shoots.len()
    );
    let triangles: [usize; 3] = std::array::from_fn(|i| {
        tree.levels
            .iter()
            .map(|part| part[i].indices.len() / 3)
            .sum()
    });
    assert!(triangles[0] * 50 < tree.original_triangles);
    assert!(triangles[1] * 3 < triangles[0] && triangles[2] * 3 < triangles[1]);
    assert!(tree.shadow.wood > 0 && tree.shadow.wood < tree.shadow.faces.len());
    assert!(tree.shadow.faces.len() < triangles[2]);
    assert!(tree.bark.pages.len() > 8);
    let end = tree.bark.pages.last().unwrap();
    assert_eq!(end.meshlets.end, tree.bark.meshlet_count());
    assert_eq!(end.indices.end as usize, tree.bark.mesh.indices.len());
    for levels in &tree.levels {
        for m in levels {
            assert!(!m.vertices.is_empty() && !m.indices.is_empty());
            assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        }
    }
    let trunk = &tree.trunk;
    check_root_charts(trunk, &tree.levels[0]);
    let count = trunk.plates.iter().flatten().count();
    assert!(count > trunk.plates.len() / 10 && count < trunk.plates.len() * 3 / 4);
    for x in [0, 120, 510] {
        for y in [40, 300, 700, 1900] {
            let [u, v] = trunk.uv(trunk.base(x, y));
            assert!((u * game::Chart::WIDTH as f32 - x as f32 - 0.5).abs() < 0.01);
            assert!((v * game::Chart::HEIGHT as f32 - y as f32 - 0.5).abs() < 0.01);
        }
    }
    let (anchor, axis, normal) = bark_view(&design);
    assert_eq!((tree.patch, tree.axis), (anchor, axis));
    let section = wood::stem(&design, 1.55 / design.height_m);
    assert!((anchor - section.p - normal * section.r).length() < 1e-5);
    assert!(normal.z() > 0.8 && normal.dot(axis).abs() < 1e-5);
}

fn check_root_charts(chart: &game::Chart, levels: &[Mesh; 3]) {
    use game::{Chart, RootChart};
    assert_eq!(chart.roots.len(), 8);
    let border = RootChart::BORDER;
    let mut seen = [false; 8];
    for root in &chart.roots {
        assert!(root.plates.iter().flatten().count() > 1000);
        let [x, y] = root.origin();
        let slot = y / (RootChart::HEIGHT + 2 * border) * 2 + x / (RootChart::WIDTH + 2 * border);
        assert!(!seen[slot]);
        seen[slot] = true;
        // Both the projection into the stem and independent outer root
        // must be present. No half-turn interpolations over the U seam.
        let mut weights = [0; 3];
        for j in 0..RootChart::HEIGHT {
            let p = root.sample(0, j, chart);
            let f = p.weight;
            assert!(
                p.wood
                    .iter()
                    .chain(&p.stem)
                    .chain(&p.turn)
                    .all(|x| x.is_finite())
            );
            weights[if f == 1. {
                0
            } else if f == 0. {
                2
            } else {
                1
            }] += 1;
        }
        assert!(weights.iter().all(|&n| n > 0), "{weights:?}");
        for mesh in levels {
            let in_slot = |v: &Vertex| {
                let u = v.uv[0] * Chart::WIDTH as f32;
                let v = v.uv[1] * Chart::HEIGHT as f32;
                ((x + border) as f32..=(x + border + RootChart::WIDTH) as f32).contains(&u)
                    && ((y + border) as f32..=(y + border + RootChart::HEIGHT) as f32).contains(&v)
            };
            assert!(mesh.vertices.iter().any(in_slot));
            for t in mesh.indices.as_chunks::<3>().0 {
                let corners = t.map(|k| in_slot(&mesh.vertices[k as usize]));
                assert!(corners == [true; 3] || corners == [false; 3]);
            }
        }
    }
}

#[test]
fn weather_tracks_girth_without_a_ring_or_an_angular_seam() {
    for mm in 260..=2340 {
        let girth = mm as f32 / 1000.;
        let (a, b, t) = bark::Weather::bands(girth);
        let width = girth / (a as f32 + (b - a) as f32 * t);
        assert!((0.238..0.284).contains(&width), "{girth} {width}");
    }
    for n in [1_f32, 2., 4., 6., 9.] {
        let f = |u, delta: f32| bark::Weather::stem([u, 0.51], n * 0.26 + delta, 0.68);
        let a = f(0., -0.0001);
        let b = f(1., 0.0001);
        assert!(
            (a.grey - b.grey).abs() + (a.stain - b.stain).abs() + (a.rise - b.rise).abs() < 0.001
        );
    }
}

#[test]
fn meadow_carries_weight_through_the_forks_and_tapers_at_the_leader() {
    let d = Design::meadow();
    let stem = |y| wood::stem(&d, y / d.height_m);
    let chest = stem(1.3);
    assert_eq!(d.diameter_cm, 75.);
    // The nominal radius excludes the small knot and root flare at 1.3 m.
    assert!((chest.r - 0.375).abs() < 0.015);
    assert!(stem(5.6).r > 0.58 * chest.r);
    assert!(stem(8.5).r < 0.15 * chest.r);
    let dx = |y| stem(y + 0.8).p.x() - stem(y).p.x();
    assert!(dx(3.8) > 0.45 && dx(4.7) < 0.2 && dx(5.5) > 0.4);
    for [x, y, z, r] in game::stem_profile(&d).unwrap() {
        let section = stem(y);
        assert!((section.p - Vec3::new(x, y, z)).length() < 1e-5);
        assert!(r >= section.r - 1e-5);
    }
}

#[test]
fn authoring_ranges_and_stale_requests_are_checked_before_growth() {
    let mut d = Design::default();
    let mut adjusted = Design::meadow();
    Parameter::Scaffold.set(&mut adjusted, 0.45).unwrap();
    for design in [&d, &Design::meadow(), &adjusted] {
        let bytes = serde_json::to_vec(design).unwrap();
        assert_eq!(design, &serde_json::from_slice::<Design>(&bytes).unwrap());
    }
    for &p in Parameter::ALL {
        assert!(p.set(&mut d, f32::NAN).is_err());
        assert!(p.set(&mut d, p.range()[1] + 1.).is_err());
    }
    assert!(matches!(generate(&d, || true), Err(Error::Cancelled)));
    d.density = f32::INFINITY;
    assert!(matches!(
        generate(&d, || false),
        Err(Error::Invalid("density"))
    ));
}

#[test]
fn bark_field_wraps_both_axes() {
    let tile = bark::CorkTile::grow(61);
    for uv in [[0., 0.], [0.25, 0.5], [0.8125, 0.125], [0.375, 0.625]] {
        let f = tile.sample(uv);
        for offset in [[1., 0.], [0., 1.]] {
            let other = [uv[0] + offset[0], uv[1] + offset[1]];
            let g = tile.sample(other);
            assert!((bark::relief(uv) - bark::relief(other)).abs() < 1e-5);
            assert!((f.height - g.height).abs() < 0.001);
            assert!((f.age - g.age).abs() < 0.001);
            assert!((f.recess - g.recess).abs() < 0.001);
        }
    }
}

fn check_bark_frames(m: &Mesh) {
    for tri in m.indices.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|i| &m.vertices[i as usize]);
        let face = (b.position - a.position).cross(c.position - a.position);
        assert!(face.dot(a.normal + b.normal + c.normal) > 0.);
        let [u, v] = [b, c].map(|p| [p.uv[0] - a.uv[0], p.uv[1] - a.uv[1]]);
        assert!(u[0] * v[1] > u[1] * v[0]);
    }
}

#[test]
fn slope_and_taper_change_smoothly_at_the_root_flare() {
    let d = Design::default();
    let stem = |y| wood::stem(&d, y / d.height_m);
    for h in [-0.06, 0., 0.06] {
        let [a, b, c] = [h - 0.001, h, h + 0.001].map(stem);
        // Compare the one-sided slopes across the joins, where an
        // abrupt bend used to break through the attached face.
        assert!(((c.p - b.p) - (b.p - a.p)).length() < 0.000025);
        assert!(((c.r - b.r) - (b.r - a.r)).abs() < 0.000025);
    }
}

#[test]
fn bark_frames_face_out_on_thin_folds_and_tight_bends() {
    // The folded returns near the root and the inside of a short,
    // leaning trunk each stress a different part of the normal fit.
    for d in [
        Design::meadow(),
        Design {
            seed: 5,
            ..Design::default()
        },
        Design {
            seed: 1,
            height_m: 6.,
            diameter_cm: 95.,
            lean_m: -3.,
            bend: 1.5,
            ..Design::default()
        },
    ] {
        let mut model = Model::default();
        wood::bole(&mut model, &d)
            .finish(&mut model, d.seed, &|| Ok(()))
            .unwrap();
        assert!(model.counts.bark_plates > 0);
        for part in &model.parts {
            check_bark_frames(&part.mesh);
        }
    }
}

#[test]
fn master_grows_paired_needles_on_real_shoots() {
    let start = std::time::Instant::now();
    let d = Design::default();
    let model = generate(&d, || false).unwrap();
    eprintln!(
        "growth {:?} {:?} tris {}, parts {} bounds {:?}..{:?}; bud {:?}, cone {:?}",
        start.elapsed(),
        model.counts,
        model.triangles(),
        model.parts.len(),
        model.min,
        model.max,
        model.bud,
        model.cone
    );
    assert!(model.counts.shoots > 1000 && model.counts.pairs > model.counts.shoots * 20);
    assert!(model.counts.bark_plates > 0);
    assert!(model.cone.is_some() && model.bud.z() > 1.);
    assert!(model.min.y() < 0. && model.height() > d.height_m);
    let mut needles = 0;
    let mut storage = 0;
    let mut expanded = 0;
    for (part, copies) in model.surfaces() {
        let m = &part.mesh;
        assert!(m.vertices.len() <= u16::MAX as usize);
        let bytes = m.vertices.len() * 48 + m.indices.len() * 4;
        storage += bytes;
        expanded += bytes * copies;
        assert!(!m.indices.is_empty());
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        assert_eq!(m.indices.len() % 3, 0);
        for v in &m.vertices {
            let t = Vec3::new(v.tangent[0], v.tangent[1], v.tangent[2]);
            assert!(v.position.length().is_finite());
            assert!((v.normal.dot(v.normal) - 1.).abs() < 1e-4);
            assert!((t.dot(t) - 1.).abs() < 1e-4 && v.normal.dot(t).abs() < 1e-3);
        }
        if matches!(part.surface, Surface::Bole | Surface::OuterBark) {
            assert_eq!(copies, 1);
            check_bark_frames(m);
        }
        if part.surface == Surface::Needle {
            assert_eq!(m.vertices.len() % 26, 0);
            for pair in m.vertices.as_chunks::<26>().0 {
                assert!(pair[0].position.distance_squared(pair[13].position) < 0.002_f32.powi(2));
                assert!(pair[0].position.distance_squared(pair[12].position) > 0.03_f32.powi(2));
            }
            needles += copies * m.vertices.len() / 13;
        }
    }
    assert_eq!(needles, model.counts.pairs * 2);
    assert!(storage * 20 < expanded);
    assert_eq!(model.shoots.len(), VARIANTS + CONE_VARIANTS);
    assert_eq!(
        model.counts.shoots,
        model
            .shoots
            .iter()
            .filter(|s| s.pairs > 0)
            .map(|s| s.placements.len())
            .sum::<usize>()
    );
    assert!(model.shoots.iter().all(|s| s.placements.len() > 1));
    eprintln!("shared geometry {storage} bytes");
    for shot in &model.shoots {
        for p in &shot.placements {
            let [x, y, z] = p.axes;
            assert!(x.cross(y).dot(z) > 0.);
            assert!(p.base.distance_squared(p.point(Vec3::ZERO)) == 0.);
        }
    }
}

#[test]
fn a_reopened_design_recreates_every_vertex_index_and_transform() {
    // Force the below-zero jitter at the bottom of the crown and exercise
    // the no-cone case. No stale prototype may survive in the export.
    let seed = (0..100).find(|&s| signed(seed(s, 31), 200) < 0.).unwrap();
    let d = Design {
        seed,
        ramification: 0.5,
        density: 0.4,
        cones: 0.,
        ..Design::default()
    };
    let first = generate(&d, || false).unwrap();
    let json = serde_json::to_vec(&d).unwrap();
    let loaded = generate(&serde_json::from_slice(&json).unwrap(), || false).unwrap();
    assert_eq!(first.counts, loaded.counts);
    assert_eq!(first.counts.cones, 0);
    assert!(first.cone.is_none() && first.bud.z() > 0.);
    assert!(
        first
            .shoots
            .iter()
            .all(|s| s.pairs > 0 && !s.placements.is_empty())
    );
    assert_eq!(first.shoots.len(), loaded.shoots.len());
    for (a, b) in first.shoots.iter().zip(&loaded.shoots) {
        assert_eq!(a.placements, b.placements);
    }
    assert_eq!(first.surfaces().count(), loaded.surfaces().count());
    for ((a, n), (b, m)) in first.surfaces().zip(loaded.surfaces()) {
        assert_eq!((a.surface, n), (b.surface, m));
        assert!(a.mesh == b.mesh);
    }
}

#[test]
fn maximum_ramification_retains_valid_positions_and_short_indices() {
    let d = Design {
        height_m: 17.,
        diameter_cm: 95.,
        bend: 1.5,
        lean_m: -3.,
        spread_m: 16.,
        density: 1.6,
        ramification: 1.35,
        cones: 2.,
        ..Design::default()
    };
    let model = generate(&d, || false).unwrap();
    for (part, _) in model.surfaces() {
        let mesh = &part.mesh;
        assert!(mesh.vertices.len() <= u16::MAX as usize);
        assert!(
            mesh.vertices
                .iter()
                .all(|v| v.position.length().is_finite() && v.normal.length() > 0.99)
        );
        assert!(
            mesh.indices
                .iter()
                .all(|&i| (i as usize) < mesh.vertices.len())
        );
    }
}
