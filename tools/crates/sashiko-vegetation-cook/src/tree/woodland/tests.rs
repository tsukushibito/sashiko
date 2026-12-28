use super::*;

#[test]
fn each_reduced_blade_starts_on_a_distinct_original_node() {
    for species in [Species::Konara, Species::Arakashi, Species::Yamatsutsuji] {
        for id in 0..flush::FORMS {
            let d = species.design();
            let form = flush::form(&d, id);
            for (lod, stride) in [(0, 7), (1, 4)] {
                let mesh = mesh::reduced(&form, false, lod, &mut Vec::new());
                let mut vertices = mesh.vertices.chunks_exact(stride);
                let mut original = Vec::new();
                for twig in &form.twigs {
                    let n = twig.leaves.len();
                    let mut kept = Vec::new();
                    let count = if lod == 0 { n } else { n.div_ceil(2) };
                    for _ in 0..count {
                        let row = vertices.next().unwrap();
                        let u = ((4. * row[0].uv[0]).floor() + 0.5) * 0.25;
                        let t = (u - row[0].uv[0]) / (row[1].uv[0] - row[0].uv[0]);
                        let mid = row[0].position + (row[1].position - row[0].position) * t;
                        let index = twig
                            .leaves
                            .iter()
                            .position(|b| (b.base - mid).length() < 1e-6)
                            .unwrap();
                        kept.push(index);
                        original.push(&twig.leaves[index]);
                    }
                    assert_eq!(kept[0], 0, "missing terminal bud");
                    assert!(kept.windows(2).all(|w| w[0] < w[1]));
                    // Phyllotaxis alternates sides after the terminal blade.
                    assert!(kept[1..].windows(2).all(|w| w[0] % 2 != w[1] % 2));
                }
                assert!(vertices.next().is_none() && vertices.remainder().is_empty());
                if lod == 1 {
                    // Counts of retained leaves on a twig are three or four.
                    for start in 0..12 {
                        let group: Vec<_> = mesh::small_leaves(&form, id, start, species).collect();
                        assert_eq!(
                            group.len(),
                            if species == Species::Yamatsutsuji {
                                8
                            } else {
                                12
                            }
                        );
                        for (j, blade) in group.iter().copied().enumerate() {
                            assert!(original.iter().any(|&b| std::ptr::eq(b, blade)));
                            assert!(group[..j].iter().all(|&b| !std::ptr::eq(b, blade)));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn shadow_leader_spans_the_reduced_tree_without_the_crown() {
    use sashiko_vegetation::{cooked::woodland::facets, model::validate};
    for species in Species::ALL {
        let tree = grow(&species.design(), || false).unwrap();
        let wood = &tree.asset.lods[2].wood;
        let stem = facets::stem(wood);
        validate(&stem).unwrap();
        assert!(stem.indices.len() <= wood.indices.len());
        assert!(
            wood.indices[stem.indices.len()..]
                .iter()
                .all(|&v| v as usize >= stem.vertices.len())
        );
        let y = stem.vertices.iter().map(|v| v.position.y());
        assert!(y.clone().fold(f32::INFINITY, f32::min) < tree.asset.height * 0.07);
        assert!(y.fold(0., f32::max) > tree.asset.height * 0.36);
    }
}

#[test]
fn crowns_share_a_skeleton_across_all_lods() {
    for species in Species::ALL {
        let d = species.design();
        let tree = grow(&d, || false).unwrap();
        assert_eq!(tree.asset, grow(&d, || false).unwrap().asset);
        assert!(
            tree.skeleton
                .iter()
                .enumerate()
                .all(|(i, s)| s.radius > 0. && s.parent.is_none_or(|p| p < i))
        );
        let levels = tree.asset.lods.each_ref().map(Level::triangles);
        eprintln!("{species:?} {levels:?} h={}", tree.asset.height);
        assert!(levels[0] > levels[1] && levels[1] > levels[2]);
        assert!(levels[0] < 1_400_000 && levels[1] < 300_000);
        let limit = match species {
            Species::Konara => 54_000,
            Species::Arakashi => 68_000,
            Species::Sugi => 26_000,
            Species::Yamatsutsuji => 14_500,
        };
        assert!(levels[2] < limit);
        let top = tree.asset.lods[0]
            .foliage
            .vertices
            .iter()
            .map(|v| v.position.y())
            .fold(0., f32::max);
        let master = tree.specimen.top() * tree.specimen.library.scale_y;
        assert!((master - d.height_m).abs() < 0.001);
        assert!((top - master).abs() < 0.06, "{species:?}: {top}/{master}");
        assert!(tree.specimen.triangles() > levels[0]);
        assert!(tree.specimen.leaves > 1000);
        assert!(tree.specimen.detail.len() <= flush::FORMS);
        assert_ne!(
            tree.skeleton,
            grow(&Design { seed: 43, ..d }, || false).unwrap().skeleton
        );
        for l in tree.asset.lods {
            assert!(
                l.foliage
                    .vertices
                    .iter()
                    .all(|v| v.uv.iter().all(|x| (0.0..=1.).contains(x)))
            );
            for mesh in [&l.wood, &l.foliage] {
                assert!(mesh.vertices.iter().all(|v| {
                    let [x, y, z, s] = v.tangent;
                    v.normal.dot(Vec3::new(x, y, z)).abs() < 0.001 && s.abs() == 1.
                }));
            }
        }
    }
}

#[test]
fn finite_recipe_limits_and_cancel() {
    let mut d = Species::Konara.design();
    assert!(matches!(grow(&d, || true), Err(Error::Cancelled)));
    for c in Control::ALL {
        let old = *c.slot(&mut d);
        *c.slot(&mut d) = f32::NAN;
        assert!(d.validate().is_err());
        *c.slot(&mut d) = old;
    }
    for species in Species::ALL {
        for edge in 0..=1 {
            let mut d = species.design();
            for c in Control::ALL {
                *c.slot(&mut d) = c.range(species).1[edge];
            }
            grow(&d, || false).unwrap();
        }
    }
}
#[test]
fn forest_forms_preserve_caliper_while_laterals_turn_towards_daylight() {
    for species in Species::ALL {
        let [open, edge, inside] = species.design().habitats();
        for d in [&open, &edge, &inside] {
            d.validate().unwrap();
            assert_eq!(d.diameter_cm, open.diameter_cm);
        }
        assert!(inside.clear > open.clear && inside.crown_m < open.crown_m);
        let centroid = |design: &Design| {
            let tree = branches::grow(design);
            tree.fans.iter().map(|f| f.tip.x()).sum::<f32>() / tree.fans.len() as f32
        };
        assert!(
            centroid(&edge) > centroid(&open) + open.crown_m * 0.025,
            "{species:?}"
        );
    }
}
#[test]
fn every_terminal_branch_carries_a_continuous_leader() {
    for species in Species::ALL {
        let d = species.design();
        let plant = Original::generate(&d, || false).unwrap();
        for limb in &plant.tree.limbs {
            if !limb.root && limb.order > 0 {
                assert!(
                    plant
                        .clusters
                        .iter()
                        .any(|f| f.fan.anchor == limb.start + limb.count - 1)
                );
            }
        }
        for cluster in &plant.clusters {
            let fan = cluster.fan;
            assert_eq!(fan.base, plant.tree.bones[fan.anchor].tip);
            assert_eq!(cluster.shoots[0].node, 1.);
            for shoot in &cluster.shoots {
                let a = fan.base + (fan.tip - fan.base) * shoot.node;
                assert!((0.0..=1.0).contains(&shoot.node));
                let v = shoot.tip - a;
                assert!(v.cross(shoot.base - a).length() < 0.00001);
                assert!(
                    (shoot.pose.point(Vec3::Y * d.shoot_span()) - shoot.tip).length() < 0.00001
                );
            }
        }
    }
}

#[test]
fn roots_with_the_same_seed_have_species_specific_forks() {
    let mut patterns = Vec::new();
    for kind in Species::ALL {
        let design = kind.design();
        let tree = branches::grow(&design);
        let mut ends = Vec::new();
        let mut secondary = 0;
        for root in tree.limbs.iter().filter(|l| l.root) {
            let end = &tree.bones[root.start + root.count - 1];
            assert!(end.tip.y() < 0.);
            if root.order == 1 {
                ends.push(end.tip.normalize_or_zero());
            } else {
                let branch = tree.bones[root.start].parent.unwrap();
                assert_eq!(tree.bones[branch].tip, root.base);
                assert!(tree.bones[branch].radius > root.radius);
                secondary += 1;
            }
        }
        if kind != Species::Yamatsutsuji {
            assert!(secondary >= 2);
        }
        for previous in &patterns {
            assert_ne!(previous, &ends);
        }
        patterns.push(ends);
    }
}

#[test]
fn stem_and_root_share_the_ring_and_the_uv_seam() {
    for species in Species::ALL {
        let tree = Original::generate(&species.design(), || false).unwrap();
        for (lod, sides) in [(0, 160), (1, 40)] {
            let stem = mesh::build(&tree, lod).unwrap().wood;
            let first = &stem.vertices[0];
            let seam = &stem.vertices[sides];
            assert_eq!(first.position, seam.position);
            assert_eq!(first.normal, seam.normal);
            assert_eq!(first.tangent, seam.tangent);
            assert_eq!(first.uv[1], seam.uv[1]);
            let advance = seam.uv[0] - first.uv[0];
            assert!(advance > 0.9 && (advance.round() - advance).abs() < 1e-5);
            let neighbours = stem
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|tri| tri.contains(&0))
                .flatten()
                .map(|i| stem.vertices[*i as usize].position.y() - first.position.y())
                .collect::<Vec<_>>();
            assert!(neighbours.iter().any(|v| *v > 0.) && neighbours.iter().any(|v| *v < 0.));
        }
    }
}
