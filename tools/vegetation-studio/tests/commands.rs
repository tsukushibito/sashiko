use std::{fs, path::Path, process::Command};

fn veg() -> Command {
    Command::new(env!("CARGO_BIN_EXE_vegetation"))
}

#[test]
fn validate_needs_no_sources_and_rejects_unbounded_ranges() {
    let ok = veg()
        .args(["validate", "--preset", "keyaki", "--seed", "0"])
        .output()
        .unwrap();
    assert!(ok.status.success(), "{:?}", ok.stderr);
    let bad = veg().args(["validate", "--age", "0"]).output().unwrap();
    assert!(!bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("age"));
    let bad = veg()
        .args([
            "batch",
            "--seed",
            "18446744073709551615",
            "--count",
            "2",
            "--out",
            "unreachable",
        ])
        .output()
        .unwrap();
    assert!(!bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("overflows"));
}

fn save_input(path: &Path) {
    let mut png = png::Encoder::new(fs::File::create(path).unwrap(), 128, 128);
    png.set_color(png::ColorType::Rgba);
    let mut w = png.write_header().unwrap();
    let mut data = vec![160; 128 * 128 * 4];
    for (i, c) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        c[3] = if i % 7 == 0 { 0 } else { 255 };
    }
    w.write_image_data(&data).unwrap();
}

fn temporary_dir() -> std::path::PathBuf {
    let out = std::env::temp_dir().join(format!(
        "sashiko-vegetation-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&out).unwrap();
    out
}

#[test]
fn generated_gltf_and_wind_streams_agree_with_the_document() {
    let out = temporary_dir();
    for name in ["sugi_bark.png", "sugi_twigs.png"] {
        save_input(&out.join(name));
    }
    let result = veg()
        .args([
            "generate",
            "--age",
            "5",
            "--seed",
            "9",
            "--leaf-normals",
            "branch",
            "--materials",
        ])
        .arg(&out)
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let read = |name: &str| {
        serde_json::from_slice::<serde_json::Value>(&fs::read(out.join(name)).unwrap()).unwrap()
    };
    assert_eq!(read("preset.json")["growth"]["seed"], 9);
    assert_eq!(read("preset.json")["species"]["leaf_normals"], "branch");
    let doc = read("tree.json");
    assert_eq!(doc["generator"], sashiko_vegetation::GENERATOR_VERSION);
    let levels = doc["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 3);
    for level in levels {
        let gltf = read(level["file"].as_str().unwrap());
        let leaves = &gltf["materials"][1];
        assert_eq!(leaves["doubleSided"], true);
        assert_eq!(leaves["alphaMode"], "MASK");
        assert_eq!(
            leaves["occlusionTexture"]["index"],
            leaves["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"]
        );
        for slot in ["normalTexture", "occlusionTexture"] {
            let i = leaves[slot]["index"].as_u64().unwrap() as usize;
            let source = gltf["textures"][i]["source"].as_u64().unwrap() as usize;
            assert!(
                out.join(gltf["images"][source]["uri"].as_str().unwrap())
                    .is_file()
            );
        }
        let data = &gltf["buffers"][0];
        assert_eq!(
            fs::metadata(out.join(data["uri"].as_str().unwrap()))
                .unwrap()
                .len(),
            data["byteLength"].as_u64().unwrap()
        );
        let mut count = 0;
        for part in gltf["meshes"][0]["primitives"].as_array().unwrap() {
            let t = part["attributes"]["TANGENT"].as_u64().unwrap() as usize;
            assert_eq!(gltf["accessors"][t]["type"], "VEC4");
            let pos = part["attributes"]["POSITION"].as_u64().unwrap() as usize;
            count += gltf["accessors"][pos]["count"].as_u64().unwrap();
        }
        assert_eq!(
            fs::metadata(out.join(level["weights"].as_str().unwrap()))
                .unwrap()
                .len(),
            count * 8
        );
    }
    fs::remove_dir_all(out).unwrap();
}

#[test]
fn valley_pack_matches_the_runtime_catalog_and_buffer_layouts() {
    use std::io::Read;
    let out = temporary_dir();
    let species = ["sugi", "keyaki", "akamatsu"];
    for name in species {
        for map in ["bark", "twigs"] {
            save_input(&out.join(format!("{name}_{map}.png")));
        }
    }
    let pack = out.join("game");
    let r = veg()
        .args(["valley", "--materials"])
        .arg(&out)
        .arg("--out")
        .arg(&pack)
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    use sashiko_vegetation::cooked::{self, Catalog, PrototypeId};
    let catalog: Catalog =
        serde_json::from_slice(&fs::read(pack.join("trees.json")).unwrap()).unwrap();
    // Exercise the actual consumer: it must accept every entry and its order.
    catalog.radii().unwrap();
    for (id, prototype) in PrototypeId::all().zip(&catalog.prototypes) {
        let key = id.key();
        let shadow = fs::read(pack.join(format!("{key}-shadow.mesh"))).unwrap();
        let indices = u32::from_le_bytes(shadow[4..8].try_into().unwrap()) as usize;
        assert_eq!(indices, 3 * prototype.shadow_triangles);
        assert!(indices <= 3 * sashiko_vegetation::SHADOW_TRIANGLES);
        let mut previous = u64::MAX;
        for lod in 0..3 {
            let mut triangles = 0;
            for part in ["wood", "leaves"] {
                let mut file =
                    fs::File::open(pack.join(format!("{key}-{lod}-{part}.mesh"))).unwrap();
                let mut header = [0; 8];
                file.read_exact(&mut header).unwrap();
                let count = |bytes: &[u8]| u64::from(u32::from_le_bytes(bytes.try_into().unwrap()));
                let (vertices, indices) = (count(&header[..4]), count(&header[4..]));
                assert!((1..=500_000).contains(&vertices));
                assert!((3..=1_500_000).contains(&indices) && indices.is_multiple_of(3));
                assert_eq!(
                    file.metadata().unwrap().len(),
                    8 + vertices * sashiko_vegetation::cooked::STRIDE as u64 + indices * 4
                );
                if lod == 0 && part == "wood" {
                    // Check the cooked vertex positions, not the design. A
                    // height-normalized forest would shrink to ornamental size.
                    let mut bytes = vec![0; vertices as usize * cooked::STRIDE];
                    file.read_exact(&mut bytes).unwrap();
                    let top = bytes
                        .as_chunks::<{ cooked::STRIDE }>()
                        .0
                        .iter()
                        .map(|v| cooked::decode(v).unwrap().position.y())
                        .fold(0., f32::max);
                    if id.stand().is_some() {
                        assert!(
                            (19.0..31.0).contains(&(top * cooked::STAND_SCALE)),
                            "{key} {top}"
                        );
                    } else {
                        assert!((2.8..3.0).contains(&top), "{key} {top}");
                    }
                }
                triangles += indices / 3;
            }
            assert!(triangles < previous);
            assert!(
                triangles <= sashiko_vegetation::TRIANGLE_BUDGETS[lod] as u64,
                "{key}, level {lod}"
            );
            assert_eq!(prototype.triangles[lod] as u64, triangles);
            previous = triangles;
        }
    }
    for name in species {
        for map in ["bark", "bark-normal", "bark-orm", "twigs", "twigs-detail"] {
            let data = fs::read(pack.join(format!("{name}-{map}.rgba"))).unwrap();
            let header = data[..12].as_chunks::<4>().0;
            let [w, h, n] = [0, 1, 2].map(|i| u32::from_le_bytes(header[i]));
            assert!(w.is_power_of_two() && w == h && n > 1 && n <= w.ilog2() + 1);
            let size = (0..n).map(|level| (w >> level).pow(2) * 4).sum::<u32>();
            assert_eq!(data.len(), 12 + size as usize);
        }
    }
    let meshes =
        cooked::COUNT * (sashiko_vegetation::TRIANGLE_BUDGETS.len() * cooked::PARTS.len() + 1);
    let images = species.len() * cooked::TreeMap::ALL.len();
    assert_eq!(fs::read_dir(&pack).unwrap().count(), 1 + meshes + images);
    fs::remove_dir_all(out).unwrap();
}
