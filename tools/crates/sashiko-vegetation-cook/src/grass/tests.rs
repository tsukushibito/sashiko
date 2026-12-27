use super::*;
#[test]
fn spring_colour_leaves_support_and_seed_heads_alone() {
    let mut d = GrassDesign::preset("cogon").unwrap();
    let p = &mut d.plants[1];
    let before = p.clone();
    p.fresh = 1.;
    for tile in 8..16 {
        let sample = |plant: &Plant, v| leaf::texel(plant, tile, 0.36, v, [112, 128, 85, 255]);
        assert_eq!(sample(&before, 0.), sample(p, 0.));
        let a = sample(&before, 0.67);
        let b = sample(p, 0.67);
        if tile < 13 {
            assert!(b[0][0] > a[0][0] && b[0][1] > a[0][1] && b[0][2] < a[0][2]);
            assert_eq!(a[0][3], b[0][3]);
            assert_eq!(a[1..], b[1..]);
        } else {
            assert_eq!(a, b);
        }
    }
}
#[test]
fn opening_cogon_silk_retains_the_support_and_widens_only_the_head() {
    let mut d = GrassDesign::preset("cogon").unwrap();
    d.plants[1].bloom = 1.;
    let dense = grow(&d).unwrap();
    d.plants[1].loft = 1.;
    let opened = grow(&d).unwrap();
    let mut count = 0;
    for (a, b) in dense.axes.iter().zip(&opened.axes) {
        assert_eq!(a.part, b.part);
        if b.part == Part::Silk && b.width >= 0.0029 {
            let culm = opened
                .axes
                .iter()
                .find(|s| s.plant == b.plant && s.part == Part::Culm)
                .unwrap();
            assert_eq!(b.curve[0], culm.curve[2]);
            assert!((b.curve[1] - (b.curve[0] + b.curve[2]) * 0.5).length() > 0.0001);
            let (head, _) = lod::strip(&d, b, 2).unwrap();
            assert!(head.width > 0.024 && head.width < 0.036);
            count += 1;
        } else if b.part == Part::Leaf {
            assert_eq!(a.curve, b.curve);
        }
    }
    assert!(count > 0);
}
#[test]
fn automatic_distances_follow_height_and_respect_local_overrides() {
    use lod::Knob::{End, Fade};
    let cogon = GrassDesign::preset("cogon").unwrap();
    let mut reed = GrassDesign::preset("susuki-summer").unwrap();
    let autumn = GrassDesign::preset("susuki-autumn").unwrap();
    for level in 0..5 {
        for k in [End, Fade] {
            let v = k.for_design(&reed, level);
            let (_, min, max, _) = k.range(level);
            assert!((min..=max).contains(&v));
            assert_eq!(v, k.for_design(&autumn, level));
        }
    }
    assert_eq!(End.for_design(&cogon, 4), 64.);
    assert_eq!(End.for_design(&reed, 4), 84.);
    reed.lod[3].end = Some(31.);
    reed.lod[4].fade = Some(0.21);
    assert_eq!(End.for_design(&reed, 3), 31.);
    assert_eq!(Fade.for_design(&reed, 4), 0.21);
    reed.plants[1].length = 0.40;
    assert!(End.for_design(&reed, 4) < 84.);
    assert_eq!(End.for_design(&reed, 3), 31.);
}
#[test]
fn botanical_references_are_repeatable_and_well_formed() {
    for (i, name) in [(0, "noshiba"), (1, "chigaya"), (1, "susuki")] {
        let mut d = GrassDesign::preset(name).unwrap();
        let first = grow(&d).unwrap();
        assert_eq!(first, grow(&d).unwrap());
        d.seed += 1;
        assert_ne!(first, grow(&d).unwrap());
        let mesh = tessellate(&first, || false).unwrap();
        assert!(mesh.triangles > 4000);
        assert_eq!(mesh.count[i], 1);
        for section in mesh.sections {
            let m = &section.mesh;
            assert_eq!(m.vertices.len(), section.joint.len());
            assert!(
                section
                    .joint
                    .iter()
                    .all(|&id| usize::from(id) <= section.joints.len())
            );
            for v in &m.vertices {
                assert!((v.normal.length() - 1.).abs() < 0.001);
                assert!(v.position.length().is_finite());
                assert!(v.uv.into_iter().all(|n| (0.0..=1.).contains(&n)));
            }
            for [a, b, c] in m.indices.as_chunks::<3>().0 {
                let p = |idx: u32| m.vertices[idx as usize].position;
                assert!((p(*b) - p(*a)).cross(p(*c) - p(*a)).length() > 0.);
            }
        }
        let mut json = serde_json::to_value(&d).unwrap();
        assert_eq!(
            serde_json::from_value::<GrassDesign>(json.clone()).unwrap(),
            d
        );
        json["plants"][0]["fibre"] = "unexpected".into();
        assert!(
            serde_json::from_value::<GrassDesign>(json)
                .unwrap()
                .validate()
                .is_err()
        );
    }
}
#[test]
fn each_leaf_shares_its_sheath_anchor_and_bend_inputs() {
    // The GPU distinguishes ground runners by equal source heights. It
    // samples the wind and contact field independently for every axis.
    for name in [
        "noshiba",
        "chigaya",
        "susuki",
        "mixed-grass",
        "susuki-autumn",
    ] {
        let mut d = GrassDesign::preset(name).unwrap();
        d.stand.side = 1.;
        let g = grow(&d).unwrap();
        let mut sheath: Option<&Axis> = None;
        let mut runner_end = None;
        let mut leaves = 0;
        for a in &g.axes {
            match a.part {
                Part::Stem if a.curve[0].y() == a.curve[2].y() => {
                    assert_eq!(a.curve[0], sheath.unwrap().root);
                    runner_end = Some(a.curve[2]);
                }
                Part::Stem => {
                    assert_eq!(a.curve[0], a.root);
                    assert!(a.curve[2].y() > a.root.y());
                    if let Some(end) = runner_end.take() {
                        assert_eq!(end, a.root);
                    }
                    sheath = Some(a);
                }
                Part::Leaf => {
                    let stem = sheath.unwrap();
                    assert_eq!(a.root, stem.root);
                    assert_eq!(a.plant, stem.plant);
                    assert_eq!(a.tile / 8, stem.tile / 8);
                    assert_eq!(a.stiffness, stem.stiffness);
                    let t = (a.curve[0].y() - a.root.y()) / (stem.curve[2].y() - a.root.y());
                    assert!((0.0..=1.0).contains(&t));
                    assert!((a.curve[0] - stem.point(t)).length() < 1e-6);
                    leaves += 1;
                }
                Part::Culm | Part::Silk => {}
            }
        }
        assert!(leaves > 0 && runner_end.is_none());
    }
}

#[test]
fn blade_edges_match_the_bent_sheath_surface() {
    use crate::{Mesh, Vec3};
    let mut blade = Mesh::default();
    let mut tube = Mesh::default();
    let mut count = 0;
    for name in [
        "noshiba",
        "chigaya",
        "turf",
        "cogon",
        "mixed-grass",
        "susuki",
        "susuki-autumn",
    ] {
        let g = grow(&GrassDesign::preset(name).unwrap()).unwrap();
        // Cover standing, wind, wet, trampled and partially recovered poses.
        for (turn, push, sag) in [
            (0, 0., 0.),
            (1, 0.16, 0.),
            (2, -0.16, 0.11),
            (3, 1., 0.94),
            (0, -0.45, 0.4),
        ] {
            let mut width = 0;
            let anchor = Vec3::new(0., 0.035, -0.015);
            for mut a in g.axes.iter().copied() {
                if !a.sheath() && a.part != Part::Leaf {
                    continue;
                }
                let pivot = a.root;
                let mirror = push < 0.;
                let transform = |p: Vec3| {
                    let v = p - pivot;
                    let (x, y, z) = (
                        v.x() * 0.78,
                        v.y() * 1.17,
                        v.z() * if mirror { -0.78 } else { 0.78 },
                    );
                    let (x, z) = [(x, z), (z, -x), (-x, -z), (-z, x)][turn];
                    let moved = Vec3::new(x + push * y, y * (1. - sag), z - 0.6 * push * y);
                    anchor + moved.normalize_or_zero() * Vec3::new(x, y, z).length()
                };
                a.curve = a.curve.map(transform);
                a.root = anchor;
                a.width *= 0.78;
                if a.sheath() {
                    tube.vertices.clear();
                    tube.indices.clear();
                    let grid = mesh::divisions(&a, g.stand);
                    width = grid.1;
                    a.emit(&mut tube, grid);
                    continue;
                }
                let collar = a.collar.as_mut().unwrap();
                collar.diameter *= 0.78;
                collar.tip = transform(collar.tip);
                if mirror {
                    collar.sector = (6 - collar.sector) % 6;
                }
                let c = *collar;
                blade.vertices.clear();
                blade.indices.clear();
                let w = width / 3;
                a.emit(&mut blade, (3, w));
                for j in 0..=w {
                    let k = (usize::from(c.sector) * (w / 2) + w / 2 + width - j) % width;
                    let b = tube.vertices[usize::from(c.ring) * (width + 1) + k];
                    let l = blade.vertices[j];
                    assert!((b.position - l.position).length() <= 0.00001);
                    assert_eq!(b.wind[0], l.wind[0]);
                    assert!((-b.normal).dot(l.normal) > 0.99999);
                    // Compare both actual polygon edges at the seam, not just the shading frame.
                    let below = tube.vertices[(usize::from(c.ring) - 1) * (width + 1) + k];
                    let tangent = (b.position - below.position).normalize_or_zero();
                    assert!((l.uv[1] - b.uv[1]).abs() < 1e-6);
                    let edge = blade.vertices[j + w + 1].position - l.position;
                    assert!(edge.normalize_or_zero().dot(tangent) > 1f32.to_radians().cos());
                }
                count += 1;
            }
        }
    }
    assert!(count > 400_000);
}

#[test]
fn distribution_is_stable_under_material_edits_and_tracks_clear_the_ground() {
    let mut d = GrassDesign::preset("mixed-grass").unwrap();
    let sites = distribute(&d);
    let counts = grow_sites(&d, &sites, || false).unwrap().count;
    assert!(counts.iter().all(|n| *n > 100));
    d.plants[0].pigment = 1.2;
    assert_eq!(grow(&d).unwrap().count, counts);
    d.stand.track = 1.;
    assert!(distribute(&d).len() < sites.len());
    for (name, k) in [("turf", 1), ("cogon", 0)] {
        assert_eq!(
            grow(&GrassDesign::preset(name).unwrap()).unwrap().count[k],
            0
        );
    }
    d.stand.density = f32::NAN;
    assert!(grow(&d).is_err());
}
#[test]
fn plume_attaches_and_straw_transmits_less() {
    let mut d = GrassDesign::preset("chigaya").unwrap();
    d.plants[1].bloom = 1.;
    let sk = grow(&d).unwrap();
    let spike = sk.axes.iter().position(|a| a.part == Part::Silk).unwrap();
    assert_eq!(sk.axes[spike].curve[0], sk.axes[spike - 1].curve[2]);
    let mesh = tessellate(&sk, || false).unwrap();
    let section = &mesh.sections[0];
    let head = section.joints.len() as u16;
    let weights = section
        .mesh
        .vertices
        .iter()
        .zip(&section.joint)
        .filter(|(_, j)| **j == head)
        .map(|(v, _)| v.wind[0])
        .collect::<Vec<_>>();
    assert!(weights.len() > 100);
    assert!(weights[..4].iter().all(|w| *w == 0.));
    assert!(weights[4..].iter().all(|w| *w == 1.));
    let sample = |tile| leaf::texel(&d.plants[1], tile, 0.43, 0.65, [110, 125, 67, 255]);
    assert!(sample(10)[1][3] > sample(13)[1][3]);
    assert!(tessellate(&sk, || true).is_err());
}
#[test]
fn every_default_plot_fits_in_the_editor() {
    for name in &PRESETS[2..] {
        let d = GrassDesign::preset(name).unwrap();
        let g = grow(&d).unwrap();
        let mesh = tessellate(&g, || false).unwrap();
        assert!(mesh.sections.iter().all(|s| s.joints.len() <= 127));
    }
}

#[test]
fn lod_derivatives_keep_population_and_reduce_draw_size() {
    let mut d = GrassDesign::preset("plumes").unwrap();
    d.stand.side = 2.;
    let sk = grow(&d).unwrap();
    let reference = tessellate(&sk, || false).unwrap();
    let build = |d: &GrassDesign, l| {
        if l < 5 {
            lod::blades(d, &sk, l, || false)
        } else {
            lod::projection::ground(d)
        }
    };
    let mut last = usize::MAX;
    for l in 0..6 {
        let level = build(&d, l).unwrap();
        assert_eq!(build(&d, l).unwrap(), level);
        if l == 0 {
            assert_eq!(level.triangles(), reference.triangles);
        }
        assert!(level.triangles() < last, "level {l}");
        last = level.triangles();
        for patch in level.cells {
            let m = &patch.mesh;
            assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
            for v in &m.vertices {
                assert!(v.position.length().is_finite());
                assert!(v.uv.iter().all(|c| (0.0..=1.0).contains(c)));
            }
        }
    }
    assert_eq!(last, 2);
    let saved = build(&d, 2).unwrap();
    d.lod[1].retention = Some(0.25);
    d.lod[3].plumes = Some(0.);
    assert_eq!(grow(&d).unwrap(), sk);
    assert_eq!(build(&d, 2).unwrap(), saved);
    assert_eq!(
        serde_json::from_value::<GrassDesign>(serde_json::to_value(&d).unwrap()).unwrap(),
        d
    );
    assert!(lod::blades(&d, &sk, 2, || true).is_err());
    d.lod[3].end = Some(1.);
    assert!(d.validate().is_err());
    d.lod[3] = Default::default();
    d.lod[5].end = Some(50.);
    assert!(d.validate().is_err());
}
#[test]
fn atlas_samples_masks_and_can_remove_only_middle_plumes() {
    let mut d = GrassDesign::preset("plumes").unwrap();
    d.stand.side = 1.;
    d.plants[1].bloom = 1.;
    d.lod[3].plumes = Some(0.);
    let sk = grow(&d).unwrap();
    let tex = |tile: usize, _u: f32, _v: f32| {
        [
            [if tile == 15 { 225 } else { 88 }, 205, 30, 255],
            [128, 128, 204, 119],
            [222, 161, 156, 255],
        ]
    };
    let a = lod::projection::bake(&d, &sk, tex, || false).unwrap();
    assert!(a.white > 0.);
    assert!((0.0..1.0).contains(&a.coverage));
    let plume_count = |l: usize| {
        sk.axes
            .iter()
            .filter(|a| a.part == Part::Silk && lod::strip(&d, a, l).is_some())
            .count()
    };
    assert_eq!(plume_count(3), 0);
    assert!(plume_count(4) > 0);
    assert!(a.maps[0].iter().any(|p| p[3] == 0));
    assert!(a.maps[2].iter().any(|p| p[1] == 161));
    assert!(lod::projection::bake(&d, &sk, tex, || true).is_err());
}

#[test]
fn distant_blades_reuse_seeded_curves_and_only_reduce_density() {
    for preset in [
        "turf",
        "cogon",
        "mixed-grass",
        "trail",
        "susuki-summer",
        "susuki-autumn",
    ] {
        let d = GrassDesign::preset(preset).unwrap();
        let sk = grow(&d).unwrap();
        let mut counts = [0; 3];
        let mut triangles = [0; 3];
        for a in sk.axes.iter().filter(|a| a.part == Part::Leaf) {
            let mut retained = true;
            for l in 2..=4 {
                if let Some((b, grid)) = lod::strip(&d, a, l) {
                    assert!(retained);
                    assert_eq!(a.curve, b.curve);
                    assert_eq!(a.tile, b.tile);
                    assert_eq!(a.root, b.root);
                    if l >= 3 {
                        assert_eq!(grid, (6 - l, 1));
                        let (nearer, _) = lod::strip(&d, a, l - 1).unwrap();
                        // Never get wider as an automatic stand recedes.
                        assert!(b.width <= nearer.width.max(0.002));
                        if l == 4 {
                            assert_eq!(b.width, nearer.width);
                        }
                    }
                    counts[l - 2] += 1;
                    triangles[l - 2] += grid.0 * grid.1 * 2;
                } else {
                    retained = false;
                }
            }
        }
        assert!(
            counts[0] > counts[1] && counts[1] > counts[2] && counts[2] > 0,
            "{preset}: {counts:?}"
        );
        // In particular the short turf goes from a one-segment strip
        // to a three-segment template. Fewer leaves alone is insufficient.
        assert!(
            triangles.windows(2).all(|pair| pair[0] > pair[1]),
            "{preset}: {triangles:?}"
        );
        if d.stand.ratio == 1. {
            assert!(counts[1] * 5 >= counts[0] * 4, "{preset}: {counts:?}");
            assert!(counts[2] * 2 >= counts[0], "{preset}: {counts:?}");
        }
    }
}

#[test]
fn distant_width_and_density_controls_are_independent() {
    let mut design = GrassDesign::preset("susuki-autumn").unwrap();
    let skeleton = grow(&design).unwrap();
    for level in [3, 4] {
        let selected = |d: &GrassDesign| {
            skeleton
                .axes
                .iter()
                .filter(|a| a.part == Part::Leaf)
                .filter_map(|a| lod::strip(d, a, level).map(|(b, _)| (a.seed, b.width)))
                .collect::<Vec<_>>()
        };
        let baseline = selected(&design);
        design.lod[level].detail = Some(0.25);
        let thin = selected(&design);
        assert!(!thin.is_empty() && thin.len() < baseline.len());
        assert!(thin.iter().all(|leaf| baseline.contains(leaf)));
        design.lod[level].retention = Some(0.75);
        let narrow = selected(&design);
        assert_eq!(narrow.len(), thin.len());
        for ((id, width), (same, reduced)) in thin.into_iter().zip(narrow) {
            assert_eq!(id, same);
            assert_eq!(reduced, width * 0.75);
        }
    }
}

#[test]
fn ground_keeps_a_pressed_path_open() {
    use lod::projection::{SIDE, bake};
    let mut d = GrassDesign::preset("trail").unwrap();
    d.stand.direction = 0.;
    d.stand.pressure = 1.;
    d.stand.track = 0.8;
    let sk = grow(&d).unwrap();
    let atlas = bake(&d, &sk, |_, _, _| [[40, 180, 40, 255]; 3], || false).unwrap();
    let path = atlas.maps[0][(SIDE * 3 / 4) * SIDE + SIDE * 3 / 4];
    assert_eq!(path[3], 255);
    assert!(path[0] > path[1]);
}

#[test]
fn silvergrass_seasons_share_the_crown_and_retain_attached_panicles() {
    let mut d = GrassDesign::preset("susuki-summer").unwrap();
    let summer = grow(&d).unwrap();
    let foliage = |a: &&Axis| matches!(a.part, Part::Leaf | Part::Stem);
    assert!(summer.axes.iter().all(|a| foliage(&a)));
    assert_eq!(summer.count[0], 0);
    assert_eq!(
        summer.axes.len(),
        summer.count[1] * d.plants[1].nodes as usize * 12
    );
    d.set_season(Season::Autumn).unwrap();
    assert_eq!(d, GrassDesign::preset("susuki-autumn").unwrap());
    let autumn = grow(&d).unwrap();
    assert_eq!(autumn.count, summer.count);
    assert!(summer.axes.iter().eq(autumn.axes.iter().filter(foliage)));
    for level in 0..5 {
        let mut stalks = 0;
        let mut rays = 0;
        let mut tip = None;
        for a in &autumn.axes {
            if lod::strip(&d, a, level).is_none() {
                continue;
            }
            if a.part == Part::Culm {
                tip = Some((a.plant, a.root, a.curve[2]));
                stalks += 1;
            } else if a.part == Part::Silk && a.tile == growth::susuki::RACEME_TILE {
                assert_eq!(Some((a.plant, a.root, a.curve[0])), tip);
                rays += 1;
            }
        }
        assert!(stalks > 0 && rays >= stalks);
        if level < 2 {
            assert!(rays >= 10 * stalks);
        }
    }
    d.plants[1].bloom = 0.;
    assert_eq!(grow(&d).unwrap(), summer);
    d.plants[1].bloom = 1.;
    d.set_season(Season::Summer).unwrap();
    assert_eq!(grow(&d).unwrap(), summer);
    let mut cogon = GrassDesign::preset("chigaya").unwrap();
    assert!(cogon.set_season(Season::Summer).is_err());
    cogon.plants[1].susuki = Some(Season::Summer);
    assert!(cogon.validate().is_err());
    d.plants[0].susuki = Some(Season::Summer);
    assert!(d.validate().is_err());
}

#[test]
fn silvergrass_leaf_ages_without_baking_the_hairs_into_the_green_blades() {
    let mut d = GrassDesign::preset("susuki").unwrap();
    let ink = |d: &GrassDesign, tile, u| leaf::texel(&d.plants[1], tile, u, 0.54, [120; 4])[0];
    let green = ink(&d, 10, 0.7);
    assert!(green[1] > green[0] && ink(&d, 10, 0.5)[0] > green[0]);
    d.set_season(Season::Autumn).unwrap();
    assert!(ink(&d, 10, 0.7)[0] > green[0]);
    let tile = growth::susuki::RACEME_TILE as usize;
    assert_eq!(ink(&d, tile, 0.5)[3], 255);
    assert!(ink(&d, tile, 0.)[3] < 128);
    for stand in [false, true] {
        if stand {
            d.plot = Plot::Stand;
        }
        let g = grow(&d).unwrap();
        let mut branch = None;
        for a in &g.axes {
            if a.part != Part::Silk {
                continue;
            }
            if a.tile as usize == tile {
                branch = Some(a);
                continue;
            }
            let ray = branch.unwrap();
            let n = mesh::divisions(ray, stand).0;
            assert_eq!(a.plant, ray.plant);
            assert!((0..n).any(|i| {
                let p = ray.point(i as f32 / n as f32);
                let step = ray.point((i + 1) as f32 / n as f32) - p;
                let t = (a.curve[0] - p).dot(step) / step.dot(step);
                (a.curve[0] - p - step * t.clamp(0., 1.)).length() < 1e-6
            }));
        }
    }
}
