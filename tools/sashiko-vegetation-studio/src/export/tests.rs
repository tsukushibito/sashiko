use super::*;
use sashiko_vegetation_cook::{
    Vec3, Vertex,
    tree::pine::{Part, Placement, Shoot, Surface},
};

#[test]
fn master_shares_mesh_indices_between_nodes_and_aligns_the_next_primitive() -> Result<()> {
    let out = std::env::temp_dir().join(format!(
        "pine-gltf-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&out)?;
    let mesh = Mesh {
        vertices: [Vec3::ZERO, Vec3::X, Vec3::Y]
            .map(|position| Vertex {
                position,
                normal: Vec3::Z,
                tangent: [1., 0., 0., 1.],
                uv: [0., 0.],
                wind: [0., 0.],
            })
            .to_vec(),
        indices: vec![0, 1, 2],
    };
    let shoot = Shoot {
        parts: vec![Part {
            surface: Surface::Needle,
            mesh: mesh.clone(),
        }],
        pairs: 1,
        bud: Vec3::ZERO,
        placements: [Vec3::X, Vec3::Y]
            .map(|base| Placement {
                axes: [Vec3::X, Vec3::Y, Vec3::Z],
                base,
            })
            .to_vec(),
    };
    let parts = [(0, &mesh), (0, &shoot.parts[0].mesh)];
    write_primitives(
        &out,
        "pine",
        parts.into_iter(),
        &[],
        &json!([{}]),
        std::slice::from_ref(&shoot),
    )?;
    let json: serde_json::Value = serde_json::from_slice(&fs::read(out.join("pine.gltf"))?)?;
    let bin = fs::read(out.join("pine.bin"))?;
    assert!(!out.join("pine.wind").exists());
    fs::remove_dir_all(out)?;
    assert_eq!(json["meshes"].as_array().unwrap().len(), 2);
    assert_eq!(json["scenes"][0]["nodes"], json!([0, 1, 2]));
    for (i, placement) in shoot.placements.iter().enumerate() {
        let node = &json["nodes"][i + 1];
        assert_eq!(node["mesh"], 1);
        assert_eq!(node["matrix"], json!(placement.columns().as_flattened()));
    }
    assert_eq!(bin.len(), 2 * (3 * 48 + 8));
    for i in 0..2 {
        let start = i * (3 * 48 + 8);
        assert_eq!(json["bufferViews"][i * 2]["byteOffset"], start);
        assert_eq!(json["bufferViews"][i * 2 + 1]["byteLength"], 6);
        assert_eq!(json["accessors"][i * 5 + 4]["componentType"], 5123);
        assert_eq!(&bin[start + 144..start + 152], &[0, 0, 1, 0, 2, 0, 0, 0]);
    }
    Ok(())
}
