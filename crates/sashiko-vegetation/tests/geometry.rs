use sashiko_vegetation::*;

#[test]
fn mesh_integrity_and_lod_reduction() {
    for (species, source) in PRESETS {
        let mut d: Design = serde_json::from_str(source).unwrap();
        for habitat in Habitat::ALL {
            d.environment.habitat = habitat;
            let tree = grow(&d).unwrap();
            let asset = build_asset(&tree).unwrap();
            let mut triangles = usize::MAX;
            assert!(asset.collider.top.y() > 0.);
            for lod in &asset.lods {
                let n = (lod.wood.indices.len() + lod.foliage.indices.len()) / 3;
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
            for v in level.foliage.vertices {
                assert!((v.normal.length() - 1.).abs() < 1e-4);
            }
        }
    }
}
