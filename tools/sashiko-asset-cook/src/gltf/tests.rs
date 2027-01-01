use super::*;
use crate::{cache::Cache, tests::Sandbox};
use base64::{Engine, engine::general_purpose::STANDARD};
use glam::{DMat4, DQuat, DVec3};
use sashiko_asset::{
    BlobRef, Digest as Hash, Equipment, ImageBlob, MeshBlob, SkinBlob,
    motion::{LocalTracks, RestSkeleton, Trs},
};
use serde_json::{Value, json};

struct Model {
    json: Value,
    data: Vec<u8>,
}

impl Model {
    fn new() -> Self {
        Self {
            json: json!({
                "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
                "nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
                "bufferViews":[],"accessors":[]
            }),
            data: Vec::new(),
        }
    }
    fn view(&mut self, bytes: &[u8]) -> usize {
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        let views = self.json["bufferViews"].as_array_mut().unwrap();
        views.push(json!({"buffer":0,"byteOffset":self.data.len(),"byteLength":bytes.len()}));
        self.data.extend(bytes);
        views.len() - 1
    }
    fn add(&mut self, kind: &str, ty: u32, count: usize, bytes: &[u8]) -> usize {
        let view = self.view(bytes);
        let a = self.json["accessors"].as_array_mut().unwrap();
        a.push(json!({"bufferView":view,"componentType":ty,"type":kind,"count":count}));
        a.len() - 1
    }
    fn floats<const N: usize>(&mut self, kind: &str, values: &[[f32; N]]) -> usize {
        let bytes: Vec<_> = values
            .iter()
            .flatten()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        self.add(kind, 5126, values.len(), &bytes)
    }
    fn bytes(&self, packed: bool) -> Result<Vec<u8>> {
        let mut json = self.json.clone();
        json["buffers"] = json!([{"byteLength":self.data.len()}]);
        if !packed {
            json["buffers"][0]["uri"] = format!(
                "data:application/octet-stream;base64,{}",
                STANDARD.encode(&self.data)
            )
            .into();
            return Ok(serde_json::to_vec(&json)?);
        }
        Ok(gltf::binary::Glb {
            header: gltf::binary::Header {
                magic: *b"glTF",
                version: 2,
                length: 0,
            },
            json: serde_json::to_vec(&json)?.into(),
            bin: Some(self.data.as_slice().into()),
        }
        .to_vec()?)
    }
    fn cook(
        &self,
        tmp: &Path,
        packed: bool,
        scale: f64,
        loops: &[&str],
    ) -> Result<(Equipment, Value)> {
        let path = tmp.join(if packed { "model.GLB" } else { "model.gLtF" });
        fs::write(&path, self.bytes(packed)?)?;
        let id = crate::import(&path)?;
        let mut meta = crate::read_sidecar(&crate::sidecar(&path))?;
        meta.scale = scale;
        meta.loops = loops.iter().map(|s| s.to_string()).collect();
        fs::write(crate::sidecar(&path), serde_json::to_vec(&meta)?)?;
        let mut cache = Cache::with_converter(tmp, tmp, Hash::of(b"test"));
        let asset = equipment::cook(
            id,
            &path,
            &tmp.canonicalize()?,
            &Default::default(),
            tmp,
            &mut cache,
        )?;
        Ok((
            asset,
            serde_json::to_value(cache.report(Hash::of(b"test")))?,
        ))
    }
}
fn load(tmp: &Path, r: BlobRef) -> Result<Vec<u8>> {
    let bytes = fs::read(tmp.join("objects").join(r.hash.to_string()))?;
    assert_eq!(BlobRef::of(&bytes), r);
    Ok(bytes)
}

fn quad() -> Model {
    let mut m = Model::new();
    let i = m.view(&[1, 2, 3]);
    let v = m.view(&[2, 0, 0, 0, 2, 0, 2, 2, 0]);
    m.json["accessors"] = json!([{"count":4,"componentType":5120,"type":"VEC3","min":[0,0,0],"max":[2,2,0],
        "sparse":{"count":3,"indices":{"bufferView":i,"componentType":5121},"values":{"bufferView":v}}}]);
    m.json["extensionsRequired"] = json!(["KHR_mesh_quantization"]);
    m.json["meshes"][0]["primitives"][0]["mode"] = 5.into();
    m
}

fn character() -> Model {
    let mut m = quad();
    let j = m.add("VEC4", 5121, 4, &[0, 1, 2, 3].repeat(4));
    let w = m.floats("VEC4", &[[1., 4., 3., 2.]; 4]);
    let j1 = m.add("VEC4", 5121, 4, &[4, 0, 0, 0].repeat(4));
    let w1 = m.floats("VEC4", &[[2., 5., 0., 0.]; 4]);
    let ibm = m.floats(
        "MAT4",
        &std::array::from_fn::<_, 5, _>(|i| {
            Mat4::from_translation(glam::Vec3::Y * (i as f32 + 1.)).to_cols_array()
        }),
    );
    let times = m.floats("SCALAR", &[[0.], [0.5]]);
    let rotation = m.floats(
        "VEC4",
        &[[0., 0., 0., 1.], [0., 0., -0.70710677, -0.70710677]],
    );
    let translation = m.floats(
        "VEC3",
        &[
            [0.; 3],
            [1., 2., 0.],
            [4., 0., 0.],
            [0., 2., 0.],
            [3., 1., 0.],
            [0.; 3],
        ],
    );
    let scale = m.floats("VEC3", &[[2., 1., 1.], [1., 2., 1.]]);
    let d = &mut m.json;
    d["meshes"][0]["primitives"][0]["attributes"] =
        json!({"POSITION":0,"JOINTS_0":j,"WEIGHTS_0":w,"JOINTS_1":j1,"WEIGHTS_1":w1});
    d["meshes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"primitives":[{"attributes":{"POSITION":0},"mode":5}]}));
    d["scenes"][0]["nodes"] = json!([0, 7, 8, 9]);
    d["nodes"] = json!([
        {"name":"Arm","scale":[-0.01,0.01,0.01],"translation":[1,0,0],"children":[1,2,3,4,5]},
        {"name":"Hand","translation":[1,2,0],"scale":[2,1,1],"children":[6]},
        {"name":"Hand","matrix":[1,0,0,0,0,1,0,0,0,0,1,0,3,0,0,1]},
        {"translation":[4,0,0]},{"translation":[5,0,0]}, {},
        {"mesh":1,"translation":[4,1,0]},
        {"mesh":0,"skin":0,"translation":[99,0,0]},
        {"mesh":0,"skin":1},{"mesh":1}
    ]);
    d["skins"] = json!([{"joints":[1,2,3,4,5],"inverseBindMatrices":ibm},{"joints":[2,1,3,4,5]}]);
    d["animations"] = json!([{"name":"Wave","samplers":[
        {"input":times,"output":rotation},{"input":times,"output":translation,"interpolation":"CUBICSPLINE"},
        {"input":times,"output":scale,"interpolation":"STEP"}],
        "channels":[{"sampler":0,"target":{"node":0,"path":"rotation"}},
        {"sampler":1,"target":{"node":1,"path":"translation"}},
        {"sampler":2,"target":{"node":1,"path":"scale"}}]}]);
    m
}

mod positions;
mod tolerance;

fn png(width: u32, shade: u8) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, 2);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Sixteen);
    encoder
        .write_header()?
        .write_image_data(&[shade, 0, 125, 0, 255, 0].repeat(2 * width as usize))?;
    Ok(bytes)
}

pub(crate) fn external_glb() -> Result<Vec<u8>> {
    textured().bytes(true)
}

fn textured() -> Model {
    let mut m = character();
    let d = &mut m.json;
    d["images"] = json!([{"name":"Silk","uri":"silk.png"}]);
    d["textures"] = json!([{"source":0}]);
    d["materials"] = json!([{"name":"Cloth","pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicRoughnessTexture":{"index":0}},"normalTexture":{"index":0},"extensions":{"KHR_materials_transmission":{}}}]);
    d["meshes"][0]["primitives"][0]["material"] = 0.into();
    m
}
#[test]
fn native_images_keep_roles_and_embedded_forms_match() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let mut m = textured();
    let pixels = png(2048, 133)?;
    m.json["images"][0]["uri"] =
        format!("data:image/png;base64,{}", STANDARD.encode(&pixels)).into();
    let (asset, report) = m.cook(tmp, false, 1., &[])?;
    let p = &asset.primitives[1];
    assert!(p.skin.is_some());
    let mut unique = HashSet::new();
    for &image in &p.images {
        let data = ImageBlob::decode(&load(tmp, image)?)?;
        assert_eq!((data.width, data.height, data.mip_levels), (2048, 2, 12));
        unique.insert(image.hash);
    }
    assert_eq!(unique.len(), 3);
    let notes = report["notes"].to_string();
    for text in ["Cloth", "KHR_materials_transmission", "TEXCOORD_0"] {
        assert!(notes.contains(text), "{notes}");
    }
    let view = m.view(&pixels);
    m.json["images"][0] = json!({"bufferView":view,"mimeType":"image/png"});
    assert_eq!(m.cook(tmp, true, 1., &[])?.0, asset);
    Ok(())
}

#[test]
fn malformed_storage_is_rejected_before_indexing() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    for (key, value) in [
        ("/accessors/0/sparse/indices/bufferView", json!(50)),
        ("/accessors/0/sparse/values/bufferView", json!(40)),
        ("/accessors/0/sparse/count", json!(5)),
        ("/bufferViews/0/byteLength", json!(2)),
        ("/bufferViews/1/byteLength", json!(8)),
        ("/bufferViews/0/byteOffset", json!(u64::MAX)),
        ("/meshes/0/primitives/0/attributes/POSITION", json!(2)),
    ] {
        let mut m = quad();
        *m.json.pointer_mut(key).unwrap() = value;
        assert!(m.cook(tmp, false, 1., &[]).is_err(), "{key}");
    }
    for index in [0, 2, 4] {
        let mut m = quad();
        m.data[2] = index;
        assert!(m.cook(tmp, true, 1., &[]).is_err());
    }
    let mut m = character();
    m.json["nodes"][2]["matrix"][4] = 0.4.into();
    assert!(
        m.cook(tmp, true, 1., &[])
            .unwrap_err()
            .to_string()
            .contains("Hand")
    );
    m.json["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]);
    assert!(
        m.cook(tmp, true, 1., &[])
            .unwrap_err()
            .to_string()
            .contains("Export")
    );
    Ok(())
}

#[test]
fn reports_repairs_and_optional_channels_even_on_cache_hits() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let mut m = character();
    let normals = m.floats(
        "VEC3",
        &[[0., 0., 0.], [0., 0., 1.], [0., 0., 1.], [0., 0., 1.]],
    );
    let tangents = m.floats(
        "VEC4",
        &[
            [0., 0., 0., 1.],
            [1., 0., 0., 1.],
            [1., 0., 0., 1.],
            [1., 0., 0., 1.],
        ],
    );
    let colors = m.add("VEC4", 5121, 4, &[255, 0, 0, 255].repeat(4));
    let scale = m.floats("VEC3", &[[2., 1., 1.], [-1., 0., 1.]]);
    let weights = m.floats("VEC4", &[[0.; 4]; 4]);
    let d = &mut m.json;
    d["accessors"][colors]["normalized"] = true.into();
    d["animations"][0]["samplers"][2]["output"] = scale.into();
    d["animations"][0]["channels"].as_array_mut().unwrap().push(json!({"sampler":0,"target":{"path":"pointer","extensions":{"KHR_animation_pointer":{"pointer":"/materials/0"}}}}));
    d["animations"].as_array_mut().unwrap().push(json!({"name":"Smile","channels":[{"sampler":0,"target":{"node":7,"path":"weights"}}],"samplers":[{"input":6,"output":6}]}));
    let attrs = &mut d["meshes"][0]["primitives"][0]["attributes"];
    attrs["NORMAL"] = normals.into();
    attrs["TANGENT"] = tangents.into();
    attrs["COLOR_0"] = colors.into();
    attrs["WEIGHTS_0"] = weights.into();
    attrs["WEIGHTS_1"] = weights.into();
    d["meshes"][0]["primitives"][0]["targets"] = json!([{"POSITION":0}]);
    d["meshes"][1]["primitives"]
        .as_array_mut()
        .unwrap()
        .push(json!({"attributes":{"POSITION":0},"mode":1}));
    d["nodes"][9]["scale"] = json!([0, 1, 1]);
    d["cameras"] =
        json!([{"name":"Lens","type":"perspective","perspective":{"yfov":1,"znear":0.1}}]);
    d["extensions"] = json!({"KHR_lights_punctual":{"lights":[{"name":"Lamp","type":"point"}]}});
    let (asset, first) = m.cook(tmp, false, 1., &[])?;
    let (_, again) = m.cook(tmp, false, 1., &[])?;
    assert_eq!(first["notes"], again["notes"]);
    let notes = again["notes"].to_string();
    for text in [
        "Smile",
        "Lamp",
        "Lens",
        "pointer",
        "morph targets",
        "Lines",
        "singular",
        "COLOR_0",
        "degenerate normals",
        "tangents",
        "without weights",
        "Clamped animated scale",
    ] {
        assert!(notes.contains(text), "{text}: {notes}");
    }
    let rest = RestSkeleton::decode(&load(tmp, asset.rig.unwrap())?)?;
    let bytes = load(tmp, asset.clips["Wave"])?;
    let mut poses = vec![rest.joints[0].local; 31 * rest.joints.len()];
    LocalTracks::decode(&bytes)?.expand(&rest.joints, &mut poses, |p| p)?;
    assert!(poses.iter().all(|p| p.scale.iter().all(|&x| x > 0.)));
    Ok(())
}

#[test]
fn strided_quantized_fan_and_sparse_edits_change_only_geometry() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let mut m = quad();
    let view = m.view(&[0, 0, 0, 99, 127, 0, 0, 99, 127, 127, 0, 99, 0, 127, 0, 99]);
    m.json["bufferViews"][view]["byteStride"] = 4.into();
    let a = &mut m.json["accessors"][0];
    a["bufferView"] = view.into();
    a["normalized"] = true.into();
    a["sparse"]["count"] = 1.into();
    m.data[0] = 2;
    m.data[4..7].copy_from_slice(&[127, 127, 0]);
    let indices = m.add("SCALAR", 5121, 4, &[0, 1, 2, 3]);
    m.json["meshes"][0]["primitives"][0]["indices"] = indices.into();
    m.json["meshes"][0]["primitives"][0]["mode"] = 6.into();
    let (before, _) = m.cook(tmp, true, 1., &[])?;
    let mesh = MeshBlob::decode(&load(tmp, before.primitives[0].mesh)?)?;
    assert_eq!(mesh.indices, [0, 1, 2, 0, 2, 3]);
    assert_eq!(mesh.vertices[2].position, [1., 1., 0.]);
    m.data[6] = 127;
    let (after, report) = m.cook(tmp, true, 1., &[])?;
    assert_ne!(before.primitives[0].mesh, after.primitives[0].mesh);
    assert!(
        report["events"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["stage"] == "mesh" || e["action"] == "reused")
    );
    m.json["accessors"][0]["byteOffset"] = 99.into();
    assert!(m.cook(tmp, true, 1., &[]).is_err());
    Ok(())
}

#[test]
fn extra_uv_numbers_map_to_available_streams_and_bad_images_are_named() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let mut m = textured();
    let uv = m.floats("VEC2", &[[0.25, 0.75]; 4]);
    m.json["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_3"] = uv.into();
    m.json["materials"][0]["normalTexture"]["texCoord"] = 3.into();
    fs::write(tmp.join("silk.png"), b"unsupported")?;
    assert!(
        m.cook(tmp, false, 1., &[])
            .unwrap_err()
            .to_string()
            .contains("Silk")
    );
    fs::write(tmp.join("silk.png"), png(4, 42)?)?;
    let (asset, _) = m.cook(tmp, false, 1., &[])?;
    let mesh = MeshBlob::decode(&load(tmp, asset.primitives[1].mesh)?)?;
    assert!(mesh.vertices.iter().all(|v| v.uv1 == Some([0.25, 0.75])));
    Ok(())
}

#[test]
fn zero_filled_and_padded_accessors_use_their_logical_components() -> Result<()> {
    let mut m = quad();
    m.json["accessors"][0]
        .as_object_mut()
        .unwrap()
        .remove("sparse");
    let padded = m.add("MAT3", 5121, 1, &[1, 2, 3, 99, 4, 5, 6, 99, 7, 8, 9]);
    m.json["meshes"][0]["primitives"][0]["attributes"]["_PADDED"] = padded.into();
    let document = document::parse(&m.bytes(true)?, &mut Vec::new())?.document;
    let buffers = [m.data];
    let primitive = document
        .meshes()
        .next()
        .unwrap()
        .primitives()
        .next()
        .unwrap();
    use gltf::accessor::Dimensions;
    assert_eq!(
        accessor::read::<3>(
            primitive.get(&Semantic::Positions).unwrap(),
            &buffers,
            Dimensions::Vec3
        )?,
        vec![[0.; 3]; 4]
    );
    assert_eq!(
        accessor::read::<9>(
            primitive.get(&Semantic::Extras("PADDED".into())).unwrap(),
            &buffers,
            Dimensions::Mat3
        )?,
        [[1., 2., 3., 4., 5., 6., 7., 8., 9.]]
    );
    Ok(())
}

#[test]
fn lab_motion_uses_the_imported_rest_skeleton() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../verification/fixtures/characters")
        .canonicalize()?;
    for name in ["traveller", "primary", "fox", "shepherd"] {
        let path = root.join(format!("{name}.glb"));
        let meta = crate::read_sidecar(&crate::sidecar(&path))?;
        let source = Source::load(
            &path,
            &root,
            &Default::default(),
            &Default::default(),
            Some(meta.scale),
        )?;
        let rig = source.rig.rest.encode()?;
        let digest = Hash::of(&rig);
        let motion: Value = serde_json::from_slice(&fs::read(root.join(format!("{name}.json")))?)?;
        assert_eq!(motion["rig"], json!(digest), "{name}");
        assert_eq!(
            Hash::of(&fs::read(root.join(format!("{digest}.srig")))?),
            digest,
            "{name}"
        );
    }
    Ok(())
}
