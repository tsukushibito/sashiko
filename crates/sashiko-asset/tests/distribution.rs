use sashiko_asset::{
    AssetId, BlobRef, Catalog, Digest, Equipment, Generation, ImageBlob, MeshBlob, ObjectStore,
    Primitive,
};
use std::{
    fs, io,
    sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

#[test]
fn streamed_images_require_an_explicit_format() {
    use sashiko_asset::{ImageBlobFormat, scene::StreamImage};
    let image = StreamImage {
        width: 16,
        height: 8,
        levels: 4,
        format: ImageBlobFormat::Rgba8Srgb,
    };
    let mut value = serde_json::to_value(image).unwrap();
    let restored: StreamImage = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(restored.format, ImageBlobFormat::Rgba8Srgb);
    value["format"] = serde_json::json!(true);
    assert!(serde_json::from_value::<StreamImage>(value.clone()).is_err());
    value.as_object_mut().unwrap().remove("format");
    assert!(serde_json::from_value::<StreamImage>(value.clone()).is_err());
    value["srgb"] = serde_json::json!(true);
    assert!(serde_json::from_value::<StreamImage>(value).is_err());
}

fn image(value: u8) -> ImageBlob {
    ImageBlob {
        width: 1,
        height: 1,
        mip_levels: 1,
        format: sashiko_asset::ImageBlobFormat::Rgba8Srgb,
        pixels: vec![value; 4],
    }
}

#[test]
fn concurrent_requests_share_bytes_and_decode_until_last_owner() -> io::Result<()> {
    let source = image(17).encode()?;
    let object = BlobRef::of(&source);
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = reads.clone();
    let store = ObjectStore::with_reader(".", move |path, size| {
        assert!(path.ends_with(object.hash.to_string()));
        assert_eq!(size, object.size);
        counter.fetch_add(1, Relaxed);
        Ok(source.clone())
    });
    let start = Barrier::new(4);
    let owners = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    let bytes = store.load(&object)?;
                    assert_eq!(bytes.image()?, &image(17));
                    Ok(bytes)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<io::Result<Vec<_>>>()
    })?;
    assert_eq!(reads.load(Relaxed), 1);
    for other in &owners[1..] {
        assert!(Arc::ptr_eq(&owners[0], other));
        assert!(std::ptr::eq(owners[0].image()?, other.image()?));
    }
    assert!(
        store
            .load(&BlobRef {
                size: object.size + 1,
                ..object
            })
            .is_err()
    );
    assert!(owners[0].mesh().is_err());
    #[cfg(feature = "metrics")]
    assert_eq!(store.stats().live_bytes, object.size + 4);
    drop(owners);
    #[cfg(feature = "metrics")]
    assert_eq!(store.stats().live_bytes, 0);
    drop(store.load(&object)?);
    assert_eq!(reads.load(Relaxed), 2);
    Ok(())
}

#[test]
fn rejected_contents_are_retried_for_the_same_digest() -> io::Result<()> {
    let source = image(7).encode()?;
    let object = BlobRef::of(&source);
    let reads = AtomicUsize::new(0);
    let store = ObjectStore::with_reader(".", move |_, _| {
        let mut bytes = source.clone();
        if reads.fetch_add(1, Relaxed) == 0 {
            *bytes.last_mut().unwrap() ^= 1;
        }
        Ok(bytes)
    });
    assert!(store.load(&object).is_err());
    assert_eq!(store.load(&object)?.image()?, &image(7));
    Ok(())
}

#[test]
fn rmesh001_keeps_its_little_endian_attribute_order() -> io::Result<()> {
    let mut bytes = b"RMESH001".to_vec();
    bytes.extend(1_u32.to_le_bytes());
    bytes.extend(3_u32.to_le_bytes());
    bytes.extend((1..=12).flat_map(|n| (n as f32).to_le_bytes()));
    bytes.extend([0; 12]);
    let mesh = MeshBlob::decode(&bytes)?;
    let vertex = mesh.vertices[0];
    assert_eq!(vertex.position, [1., 2., 3.]);
    assert_eq!(vertex.normal, [4., 5., 6.]);
    assert_eq!(vertex.tangent, [7., 8., 9., 10.]);
    assert_eq!(vertex.uv, [11., 12.]);
    assert_eq!(mesh.encode()?, bytes);
    Ok(())
}

#[test]
fn second_uv_requires_a_complete_finite_stream() -> io::Result<()> {
    let mut bytes = b"RMESH002".to_vec();
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(3u32.to_le_bytes());
    bytes.extend((1..=14).flat_map(|n| (n as f32).to_le_bytes()));
    bytes.extend([0; 12]);
    let mut mesh = MeshBlob::decode(&bytes)?;
    assert_eq!(mesh.vertices[0].uv1, Some([13., 14.]));
    assert_eq!(mesh.encode()?, bytes);
    mesh.vertices.push(mesh.vertices[0]);
    mesh.vertices[1].uv1 = None;
    assert!(mesh.encode().is_err());
    bytes[64..68].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(MeshBlob::decode(&bytes).is_err());
    Ok(())
}

#[cfg(feature = "material")]
#[test]
fn runtime_retains_each_lowered_level_once_and_rejects_legacy_blobs() -> io::Result<()> {
    use sashiko_asset::MaterialBlob;
    use sashiko_material::{Material, MaterialGraph};
    let graph = MaterialGraph::from(Material::metal()).mix(Material::metal(), 0.5);
    let graph = graph.with_lod(sashiko_material::LodPolicy::manual(Material::metal()));
    let plan = sashiko_material::LodPlan::authored(graph).map_err(io::Error::other)?;
    let blob = MaterialBlob::from_plan(plan)?;
    let raw = blob.encode()?;
    assert!(raw.starts_with(b"RMATL003"));
    assert!(MaterialBlob::decode(b"RMATL002").is_err());
    assert!(MaterialBlob::decode(b"RMATL001").is_err());
    let object = BlobRef::of(&raw);
    let store = ObjectStore::with_reader(".", move |_, _| Ok(raw.clone()));
    let owner = store.load(&object)?;
    let template = owner.material()?;
    assert_eq!(template.shader_key(), blob.template().shader_key());
    assert!(std::ptr::eq(template, owner.material()?));
    let lods = owner.material_lods()?;
    assert!(std::ptr::eq(template, lods.full()));
    assert_eq!(lods.templates().count(), 2);
    assert_eq!(lods.report(), blob.lods().report());
    #[cfg(feature = "metrics")]
    assert_eq!(
        store.stats().live_bytes,
        object.size + lods.retained_bytes() as u64
    );
    drop(owner);
    #[cfg(feature = "metrics")]
    assert_eq!(store.stats().live_bytes, 0);
    Ok(())
}

#[test]
fn rejects_truncated_overflowing_and_invalid_payloads() -> io::Result<()> {
    let mut bytes = image(9).encode()?;
    bytes.pop();
    assert!(ImageBlob::decode(&bytes).is_err());
    bytes[8..16].fill(255);
    assert!(ImageBlob::decode(&bytes).is_err());
    let mesh = MeshBlob {
        vertices: vec![sashiko_asset::MeshVertex::default(); 3],
        indices: vec![0, 1, 2],
    };
    let mut data = mesh.encode()?;
    assert_eq!(MeshBlob::decode(&data)?, mesh);
    let idx = data.len() - 4;
    data[idx..].copy_from_slice(&3u32.to_le_bytes());
    assert!(MeshBlob::decode(&data).is_err());
    Ok(())
}

#[test]
fn rejected_generation_preserves_a_pinned_equipment_selection() -> io::Result<()> {
    let root = std::env::temp_dir().join(format!(
        "renderer-asset-generation-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root)?;
    fs::create_dir(root.join("catalogs"))?;
    let id = AssetId::from_u128(12);
    let obj = BlobRef::of(b"sample");
    let equipment = Equipment {
        primitives: vec![Primitive {
            mesh: obj,
            material: obj,
            images: vec![],
            skin: None,
        }],
        ..Default::default()
    };
    let mut catalog = Catalog::new([(id, equipment.clone())].into());
    let publish = |bytes: Vec<u8>| -> io::Result<Digest> {
        let digest = Digest::of(&bytes);
        fs::write(root.join("catalogs").join(digest.to_string()), bytes)?;
        fs::write(root.join("current"), digest.to_string())?;
        Ok(digest)
    };
    let before = publish(serde_json::to_vec(&catalog)?)?;
    let pinned = Generation::open(&root)?;
    catalog.version += 1;
    let unknown = publish(serde_json::to_vec(&catalog)?)?;
    assert!(Generation::open(&root).is_err());
    fs::write(root.join("catalogs").join(unknown.to_string()), b"other")?;
    assert!(Generation::open(&root).is_err());
    let e = serde_json::to_string(&equipment)?;
    let current = Catalog::VERSION;
    let publish_assets = |assets: String| {
        publish(format!(r#"{{"version":{current},"assets":{assets}}}"#).into_bytes())
    };
    publish_assets(format!(r#"{{"{id}":{e},"{id}":{e}}}"#))?;
    assert!(Generation::open(&root).is_err());
    // A skin or clip is meaningless without the skeleton that numbers its joints.
    let mut rigged = equipment.clone();
    rigged.primitives[0].skin = Some(obj);
    publish_assets(format!(r#"{{"{id}":{}}}"#, serde_json::to_string(&rigged)?))?;
    assert!(Generation::open(&root).is_err());
    rigged.rig = Some(BlobRef::of(b"rig"));
    rigged.clips.insert("walk".into(), BlobRef::of(b"walk"));
    publish_assets(format!(r#"{{"{id}":{}}}"#, serde_json::to_string(&rigged)?))?;
    assert_eq!(Generation::open(&root)?.equipment(&id)?, &rigged);
    let all = Catalog::new([(id, rigged)].into());
    assert_eq!(all.objects().count(), 5);
    assert_eq!(pinned.id(), &before);
    assert_eq!(pinned.equipment(&id)?, &equipment);
    assert_eq!(
        Generation::open_id(&root, before)?.equipment(&id)?,
        &equipment
    );
    fs::remove_dir_all(root)?;
    Ok(())
}
