use super::*;
use crate::{Vec3, Vertex, tree};

fn sheet() -> Arc<Mesh> {
    let mut mesh = Mesh::default();
    for y in 0..=8u32 {
        for x in 0..=8u32 {
            let u = x as f32 / 8.;
            let v = y as f32 / 8.;
            mesh.vertices.push(Vertex {
                position: Vec3::new(u - 0.5, v * 3., (u * 4.).sin() * 0.2),
                normal: Vec3::Z,
                tangent: [1., 0., 0., -1.],
                uv: [u, 1. - v],
                wind: [0.; 2],
            });
            if x > 0 && y > 0 {
                let i = y * 9 + x;
                mesh.indices.extend([i - 10, i - 9, i - 1, i - 9, i, i - 1]);
            }
        }
    }
    Arc::new(mesh)
}

#[test]
fn static_chain_preserves_material_and_roundtrips_deterministically() {
    let surface = Surface::solid([53, 182, 70, 255]);
    let build = || cook_tree(TreeSource::Static(vec![(sheet(), surface.clone())])).unwrap();
    let tree = build();
    let sizes = tree.parts[0].levels.each_ref().map(|m| m.indices.len());
    assert!(sizes[0] > sizes[1] && sizes[1] > sizes[2]);
    assert_eq!(tree.canopy.relief.indices.len(), 256 * 3);
    let encoded = tree.encode();
    assert_eq!(encoded, build().encode());
    assert_eq!(tree, CookedTree::decode(&encoded).unwrap());
    assert!(CookedTree::decode(&encoded[..encoded.len() - 1]).is_err());
    assert!(CookedTree::decode(b"STR0").is_err());
    let mut bad = encoded.clone();
    bad[4..8].fill(255);
    assert!(CookedTree::decode(&bad).is_err());
    assert_eq!(Canopy::view(Vec3::Y), 8);
    assert_eq!(Canopy::view(-Vec3::X), 6);
    assert_eq!(Canopy::view(Vec3::Z), 0);
    for view in 0..VIEW_COUNT {
        assert_eq!(Canopy::impostor(view).indices.len(), 6);
        for (width, members, count) in [
            (2., 4, 4),
            (4., 17, 16),
            (5., 50, 36),
            (10., 100, 81),
            (40., 7, 4),
        ] {
            let index = Canopy::stand_view(view, members, width, true);
            let stand = Canopy::stand(index);
            assert_eq!(stand.indices.len(), count * if view == 8 { 36 } else { 6 });
            assert!(stand.vertices.iter().all(|v| {
                v.position.y().abs() <= 0.5001 && v.position.x().hypot(v.position.z()) <= 0.71
            }));
            let other = Canopy::stand(Canopy::stand_view(0, members, width, true));
            for (i, reference) in other.vertices.as_chunks::<4>().0.iter().enumerate() {
                let first = i * if view == 8 { 17 } else { 4 };
                let root = stand.vertices[first + 2].position + stand.vertices[first + 3].position;
                assert!((root - reference[2].position - reference[3].position).length() < 1e-6);
                assert!((root.y() + 1.).abs() < 1e-6);
            }
            let thin = Canopy::stand_view(view, members, width, false);
            if view == 8 {
                assert_eq!(index, thin);
            } else {
                let strip = Canopy::stand(thin);
                assert!(strip.indices.len() <= members as usize * 6);
                assert!(strip.indices.len() <= 32 * 6);
                assert!(thin < index);
            }
        }
    }
}

#[test]
fn growth_captures_each_direction_with_alpha_normal_and_depth() -> Result<(), Error> {
    let growth = tree::grow(&tree::Design::preset("sugi")?)?;
    let asset = tree::build_asset(&growth)?;
    let tree = cook_tree(TreeSource::Generated(
        &asset,
        [
            Surface::solid([93, 55, 23, 255]),
            Surface::solid([10, 80, 22, 255]),
        ],
    ))?;
    let c = tree.canopy;
    assert_eq!(c.normal_depth.len(), Canopy::map_bytes());
    let mut offset = 0;
    for mip in 0..Canopy::MIPS {
        let side = Canopy::SIDE >> mip;
        let tile = side / 3;
        for view in 0..VIEW_COUNT {
            let mut filled = 0;
            for i in 0..tile * tile {
                let p =
                    offset + 4 * ((view / 3 * tile + i / tile) * side + view % 3 * tile + i % tile);
                if c.color[p + 3] > 84 {
                    assert!(c.normal_depth[p + 2] >= 127);
                    assert!(c.normal_depth[p + 3] > 0);
                    filled += 1;
                }
            }
            assert!(filled > 0 && filled < tile * tile);
        }
        offset += 4 * side * side;
    }
    Ok(())
}

#[test]
fn invalid_static_data_never_reaches_the_rasterizer() {
    let mut transparent = Surface::solid([255, 255, 255, 0]);
    transparent.cutoff = Some(0.5);
    assert!(cook_tree(TreeSource::Static(vec![(sheet(), transparent.clone())])).is_err());
    let mut input = sheet();
    Arc::make_mut(&mut input).indices[0] = u32::MAX;
    assert!(cook_tree(TreeSource::Static(vec![(input, transparent)])).is_err());
    assert!(cook_tree(TreeSource::Static(vec![])).is_err());
}
