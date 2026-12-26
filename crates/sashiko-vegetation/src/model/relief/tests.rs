use super::*;

fn triangle() -> Mesh {
    let vertices = [Vec3::new(-2.34567, 0.32, 1.24), Vec3::Y, Vec3::Z].map(|position| Vertex {
        position,
        normal: Vec3::Y,
        uv: [0.31, -0.184],
        tangent: [1., 0., 0., 1.],
        wind: [0.; 2],
    });
    Mesh {
        vertices: vertices.into(),
        indices: vec![0, 1, 2],
    }
}
fn model() -> TreeDetail {
    let mut bark = Bark::default();
    bark.push_page(&[triangle(), triangle()]).unwrap();
    bark.push_page(&[triangle()]).unwrap();
    let face = [Vec3::ZERO, Vec3::Y, Vec3::X];
    TreeDetail {
        shoots: vec![Shoot {
            base: [0., 0., 0., 0.096],
            bud: [0., 0., 0.1, 48.],
            up: [0., 1., 0., 0.009],
            variation: [0.03, 0.35, 0.65, 1.1],
        }],
        bark,
        plate_visibility: (0..9).map(|i| 255 - i).collect(),
        stem_visibility: vec![127; 512 + 128 + 32],
        wood_uv: vec![[0.1, 0.4]; 3],
        shadow: Shadow {
            faces: vec![face, face],
            wood: 1,
            crown_uv: vec![[[0.21, 0.12], [0.49, 0.12], [0.35, 0.72]]],
        },
        skins: std::array::from_fn(|_| Skin {
            extent: [32, 16],
            channels: std::array::from_fn(|_| vec![1; 512 + 128 + 32]),
        }),
    }
}

#[test]
fn packed_edges_meet_across_pages_and_indices_are_local() {
    let m = model();
    let bytes = m.encode([3; 32]).unwrap();
    let d = TreeDetail::decode(&bytes, [3; 32]).unwrap();
    assert_eq!(d.shoots, m.shoots);
    assert_eq!(d.stem_visibility, m.stem_visibility);
    assert_eq!(d.plate_visibility, m.plate_visibility);
    let mut stem = triangle();
    d.expose_wood(&mut stem).unwrap();
    assert_eq!(stem.vertices[0].uv, [0.1, 0.4]);
    stem.vertices.pop();
    assert!(d.expose_wood(&mut stem).is_err());
    assert_eq!(d.bark.meshlet_count(), 3);
    assert_eq!(d.bark.pages[0].indices, 0..6);
    assert_eq!(d.bark.pages[1].meshlets, 2..3);
    assert_eq!(d.bark.mesh.indices, [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(d.shadow.faces, m.shadow.faces);
    assert_eq!(d.shadow.crown_uv, m.shadow.crown_uv);
    let v = &d.bark.mesh.vertices;
    assert_eq!(v[0], v[6]);
    assert!((v[0].position - m.bark.mesh.vertices[0].position).length() < 0.000014);
    for p in d.bark.pages {
        for &index in &d.bark.mesh.indices[p.indices.start as usize..p.indices.end as usize] {
            assert!((v[index as usize].position - p.center).length() <= p.radius + 1e-6);
        }
    }
}

#[test]
fn reject_unpaired_truncated_or_malformed_detail() {
    let key = [4; 32];
    let mut mismatch = model();
    mismatch.shoots[0].variation[0] = f32::NAN;
    assert!(mismatch.encode(key).is_err());
    let mut mismatch = model();
    mismatch.stem_visibility.pop();
    assert!(mismatch.encode(key).is_err());
    let mut mismatch = model();
    mismatch.plate_visibility.pop();
    assert!(mismatch.encode(key).is_err());
    let mut bad = model();
    bad.shadow.crown_uv[0][1][0] = f32::NAN;
    assert!(bad.encode(key).is_err());
    bad.shadow.crown_uv.clear();
    assert!(bad.encode(key).is_err());
    let mut bytes = model().encode(key).unwrap();
    assert!(TreeDetail::decode(&bytes, [3; 32]).is_err());
    let mut corrupt = bytes.clone();
    corrupt[..4].copy_from_slice(b"SBD2");
    assert!(TreeDetail::decode(&corrupt, key).is_err());
    corrupt.copy_from_slice(&bytes);
    let uv = 44 + 2 * 36;
    let count = uv + 24;
    corrupt[count..count + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(TreeDetail::decode(&corrupt, key).is_err());
    corrupt.copy_from_slice(&bytes);
    corrupt[count + 4..count + 8].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(TreeDetail::decode(&corrupt, key).is_err());
    corrupt.copy_from_slice(&bytes);
    corrupt[uv..uv + 4].copy_from_slice(&1.1f32.to_le_bytes());
    assert!(TreeDetail::decode(&corrupt, key).is_err());
    corrupt.copy_from_slice(&bytes);
    corrupt[36..40].copy_from_slice(&3u32.to_le_bytes());
    assert!(TreeDetail::decode(&corrupt, key).is_err());
    for end in [0, 4, 35, 42, 56, 128, bytes.len() - 1] {
        assert!(TreeDetail::decode(&bytes[..end], key).is_err());
    }
    bytes.push(0);
    assert!(TreeDetail::decode(&bytes, key).is_err());
    bytes.pop();
    *bytes.last_mut().unwrap() = 3;
    assert!(TreeDetail::decode(&bytes, key).is_err());
    *bytes.last_mut().unwrap() = 2;
    let header = bytes.len() - 3 - 3 * VERTEX_BYTES - 2;
    bytes[header] = 65;
    assert!(TreeDetail::decode(&bytes, key).is_err());
    bytes[header] = 3;
    bytes[44..48].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(TreeDetail::decode(&bytes, key).is_err());
    assert!(Skin::mips([64, 3]).is_err());
}

#[test]
fn rejected_meshlets_cannot_corrupt_the_next_range() {
    let mut m = model();
    let mut bad = triangle();
    bad.indices = vec![0; 375];
    assert!(m.bark.push_page(&[triangle(), bad]).is_err());
    let mut bad = triangle();
    bad.vertices.resize(65, bad.vertices[0]);
    assert!(m.bark.push_page(&[bad]).is_err());
    assert_eq!(m.bark.meshlet_count(), 3);
    m.bark.push_page(&[triangle()]).unwrap();
    m.plate_visibility.extend([255; 3]);
    assert_eq!(m.bark.pages[2].indices, 9..12);
    assert!(m.encode([0; 32]).is_ok());
    m.bark.pages[0].indices.end = 3;
    assert!(m.encode([0; 32]).is_err());
}
