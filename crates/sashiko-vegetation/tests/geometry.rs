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
