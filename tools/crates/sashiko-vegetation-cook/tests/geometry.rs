use sashiko_vegetation_cook::Recipe;
use sashiko_vegetation_cook::{Vec3, cooked, tree::*};

#[test]
fn mesh_integrity_and_lod_reduction() {
    for preset in Preset::ALL {
        let species = preset.name();
        let mut d = preset.design().unwrap();
        for habitat in Habitat::ALL {
            d.environment.habitat = habitat;
            let tree = grow(&d).unwrap();
            let asset = build_asset(&tree).unwrap();
            let mut triangles = usize::MAX;
            assert!(asset.collider.top.y() > 0.);
            for (lod, budget) in asset.lods.iter().zip(TRIANGLE_BUDGETS) {
                let n = lod.triangles();
                assert!(n <= budget, "{species} {habitat:?} {n} > {budget}");
                assert!(n < triangles, "{species} {habitat:?} {n} >= {triangles}");
                triangles = n;
                for mesh in [&lod.wood, &lod.foliage] {
                    assert!(!mesh.indices.is_empty());
                    assert_eq!(mesh.indices.len() % 3, 0);
                    for v in &mesh.vertices {
                        assert!(v.position.length().is_finite());
                        assert!((v.normal.length() - 1.).abs() < 1e-4);
                        assert!(v.wind.into_iter().all(|x| (0.0..=1.0).contains(&x)));
                        assert!(v.uv.into_iter().all(f32::is_finite));
                        let [x, y, z, w] = v.tangent;
                        let tangent = Vec3::new(x, y, z);
                        assert!(tangent.dot(v.normal).abs() < 0.001);
                        assert!((tangent.length() - 1.).abs() < 0.001);
                        assert_eq!(w.abs(), 1.);
                        let packed = cooked::decode(&cooked::encode(v, 0.25)).unwrap();
                        assert_eq!(packed.position, v.position * 0.25);
                        assert_eq!(packed.uv, v.uv);
                        assert_eq!(packed.tangent[3], w);
                        assert!(packed.normal.dot(v.normal) > 0.99999);
                        let [x, y, z, _] = packed.tangent;
                        assert!(Vec3::new(x, y, z).dot(tangent) > 0.99999);
                    }
                    for tri in mesh.indices.as_chunks::<3>().0 {
                        let p = |i: usize| mesh.vertices[tri[i] as usize].position;
                        assert!((p(1) - p(0)).cross(p(2) - p(0)).length() > 0.);
                    }
                }
            }
        }
    }
}

#[test]
fn mature_trees_stay_within_the_combined_budget_as_leaf_density_changes() {
    for preset in Preset::ALL {
        let name = preset.name();
        for density in [0.1, 4.] {
            let mut design = preset.design().unwrap();
            design.growth.age = 80;
            design.growth.seed = 55773;
            design.species.leaf_density = density;
            design.species.lateral_buds = 2;
            design.species.ramification = 0.2;
            let tree = grow(&design).unwrap();
            let asset = build_asset(&tree).unwrap();
            let mut previous = usize::MAX;
            for (level, budget) in asset.lods.iter().zip(TRIANGLE_BUDGETS) {
                assert!(!level.wood.indices.is_empty());
                assert!(!level.foliage.indices.is_empty());
                let count = level.triangles();
                assert!(
                    count <= budget && count < previous,
                    "{name} {density} {count}"
                );
                previous = count;
            }
        }
    }
}

#[test]
fn canopy_transfer_changes_lighting_without_moving_the_tree() {
    let mut d = Design::preset("keyaki").unwrap();
    let reference = build_asset(&grow(&d).unwrap()).unwrap();
    assert_eq!(d.species.leaf_normals, LeafNormals::Hybrid);
    for mode in [LeafNormals::Face, LeafNormals::Crown, LeafNormals::Branch] {
        d.species.leaf_normals = mode;
        let result = build_asset(&grow(&d).unwrap()).unwrap();
        for (a, b) in result.lods.iter().zip(&reference.lods) {
            assert_eq!(a.wood, b.wood);
            assert_eq!(a.foliage.indices.len(), b.foliage.indices.len());
            assert_eq!(a.foliage.vertices.len(), b.foliage.vertices.len());
            let mut changed = 0;
            for (x, y) in a.foliage.vertices.iter().zip(&b.foliage.vertices) {
                assert_eq!((x.position, x.uv, x.wind), (y.position, y.uv, y.wind));
                assert!((x.normal.length() - 1.).abs() < 1e-4);
                changed += usize::from(x.normal.dot(y.normal) < 0.995);
            }
            assert!(changed > 0, "{mode:?} left all normals unchanged");
        }
    }
}

#[test]
fn a_single_live_tip_has_valid_normals_without_a_fitted_branch() {
    let mut d = Design::preset("sugi").unwrap();
    d.growth.age = 1;
    for mode in LeafNormals::ALL {
        d.species.leaf_normals = mode;
        for level in build_asset(&grow(&d).unwrap()).unwrap().lods {
            assert!(!level.foliage.vertices.is_empty());
            for v in &level.foliage.vertices {
                assert!((v.normal.length() - 1.).abs() < 1e-4);
            }
        }
    }
}

#[test]
fn a_dense_shoot_attaches_at_distinct_positions_and_keeps_distant_cards_flat() {
    let mut d = Design::preset("keyaki").unwrap();
    d.growth.age = 1;
    d.species.leaf_density = 4.;
    let tree = grow(&d).unwrap();
    let tip = tree.segments()[0].tip;
    let mut counts = Vec::new();
    for (i, level) in build_asset(&tree).unwrap().lods.into_iter().enumerate() {
        let mesh = &level.foliage;
        let mut offsets = Vec::new();
        for [a, b] in mesh.vertices.as_chunks::<2>().0 {
            if (a.uv[1] % 0.5 - STEM_V * 0.5).abs() > 1e-5 {
                continue;
            }
            let point = (a.position + b.position) * 0.5;
            let f = point.dot(tip) / tip.dot(tip);
            assert!(f > 0. && f <= 1.00001);
            assert!((point - tip * f).length() < 1e-5);
            offsets.push(f);
        }
        offsets.sort_by(f32::total_cmp);
        assert!(offsets.len() >= 3);
        assert!(offsets.windows(2).all(|p| p[1] - p[0] > 0.01));
        counts.push(offsets.len());
        let flat_budget = offsets.len() * 6;
        if i == 0 {
            assert_eq!(mesh.indices.len(), flat_budget + 6);
        } else {
            assert_eq!(mesh.indices.len(), flat_budget);
        }
    }
    assert!(counts.windows(2).all(|n| n[0] == n[1]));
}
