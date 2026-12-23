use sashiko_vegetation_cook::Recipe;
use sashiko_vegetation_cook::{
    cooked::{
        self, herb as herbs,
        tree::{Catalog, PrototypeId},
    },
    herb::{self, HerbDesign, HerbKind},
    tree,
};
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
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let out = std::env::temp_dir().join(format!(
        "sashiko-vegetation-test-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&out).unwrap();
    out
}

#[test]
fn game_recipe_reopens_as_a_meadow_pine_and_requires_a_pine() {
    let out = temporary_dir();
    let design = veg()
        .args(["design", "--preset", tree::pine::MEADOW, "--out"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(design.status.success(), "{:?}", design.stderr);
    let bytes = fs::read(out.join("design.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<tree::pine::Design>(&bytes).unwrap(),
        tree::pine::Design::meadow()
    );
    let other = veg()
        .args(["game", "--preset", "keyaki", "--out"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        !other.status.success() && String::from_utf8_lossy(&other.stderr).contains("game requires")
    );
    assert!(!out.join("model.tree").exists() && !out.join("model.bark").exists());
    fs::remove_dir_all(out).unwrap();
}

#[test]
fn pine_recipe_needs_no_images_and_preserves_exact_seed() {
    let out = temporary_dir();
    let master = tree::pine::PRESET;
    let written = veg()
        .args([
            "design",
            "--preset",
            master,
            "--seed",
            &u64::MAX.to_string(),
            "--out",
        ])
        .arg(&out)
        .output()
        .unwrap();
    assert!(written.status.success(), "{:?}", written.stderr);
    let file = out.join("design.json");
    let bytes = fs::read(&file).unwrap();
    let design: tree::pine::Design = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        design,
        tree::pine::Design {
            seed: u64::MAX,
            ..Default::default()
        }
    );
    assert!(bytes.len() < 512);
    let check = || {
        veg()
            .args(["validate", "--preset"])
            .arg(&file)
            .output()
            .unwrap()
            .status
    };
    assert!(check().success());
    fs::write(
        &file,
        serde_json::to_vec(&tree::pine::Design {
            akamatsu_version: 0,
            ..design
        })
        .unwrap(),
    )
    .unwrap();
    assert!(!check().success());
    assert!(
        !veg()
            .args(["validate", "--preset", master, "--age", "4"])
            .output()
            .unwrap()
            .status
            .success()
    );
    fs::remove_dir_all(out).unwrap();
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
    let data = fs::read(out.join(doc["cooked"].as_str().unwrap())).unwrap();
    let model = sashiko_vegetation_cook::cook::CookedTree::decode(&data).unwrap();
    assert_eq!(model.canopy.relief.indices.len(), 256 * 3);
    assert_eq!(doc["generator"], tree::GENERATOR_VERSION);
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
    let design = out.join("fern.json");
    let mut fern = HerbKind::Fern.design().unwrap();
    fern.shoots = 5;
    fern.seed = 99;
    fs::write(&design, serde_json::to_vec(&fern).unwrap()).unwrap();
    let failed = veg()
        .arg("valley")
        .arg("--herb-design")
        .arg(&design)
        .arg("--herb-design")
        .arg(&design)
        .arg("--out")
        .arg(&pack)
        .output()
        .unwrap();
    assert!(!failed.status.success() && !pack.exists());
    let r = veg()
        .args(["valley", "--herb-design"])
        .arg(&design)
        .arg("--materials")
        .arg(&out)
        .arg("--out")
        .arg(&pack)
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let catalog: Catalog =
        serde_json::from_slice(&fs::read(pack.join("trees.json")).unwrap()).unwrap();
    // Exercise the actual consumer: it must accept every entry and its order.
    catalog.radii().unwrap();
    for (id, prototype) in PrototypeId::all().zip(&catalog.prototypes) {
        let key = id.key();
        let canopy = fs::read(pack.join(format!("{key}.canopy"))).unwrap();
        let canopy = sashiko_vegetation_cook::cook::Canopy::decode(&canopy).unwrap();
        assert_eq!(canopy.relief.indices.len(), 256 * 3);
        let shadow = fs::read(pack.join(format!("{key}-shadow.mesh"))).unwrap();
        let indices = u32::from_le_bytes(shadow[4..8].try_into().unwrap()) as usize;
        assert_eq!(indices, 3 * prototype.shadow_triangles);
        assert!(indices <= 3 * tree::SHADOW_TRIANGLES);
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
                    8 + vertices * cooked::STRIDE as u64 + indices * 4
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
                            (19.0..31.0).contains(&(top * cooked::tree::STAND_SCALE)),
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
                triangles <= tree::TRIANGLE_BUDGETS[lod] as u64,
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
        cooked::tree::COUNT * (tree::TRIANGLE_BUDGETS.len() * cooked::tree::PARTS.len() + 1);
    let images = species.len() * cooked::TreeMap::ALL.len();
    let ground: herbs::Catalog =
        serde_json::from_slice(&fs::read(pack.join("herbs.json")).unwrap()).unwrap();
    ground.validate().unwrap();
    // Valley retains the edited shape and supplies the patch layout and seed.
    fern.seed = cooked::SEEDS[0];
    fern.patch = true;
    let model = herb::build_asset(&herb::grow(&fern).unwrap()).unwrap();
    let entry = &ground.prototypes[cooked::VARIANTS * fern.herb as usize];
    assert_eq!(entry.sizes, herb::catalog_entry(&model, 0).unwrap().sizes);
    assert_eq!(entry.radius, model.radius);
    let mut plant_meshes = 0;
    for plant in ground.prototypes {
        for (level, [v, i]) in plant.sizes.into_iter().enumerate() {
            if v == 0 {
                continue;
            }
            let bytes = fs::read(pack.join(format!("{}-{level}.mesh", plant.key))).unwrap();
            assert_eq!(
                &bytes[..8],
                [v as u32, i as u32].map(u32::to_le_bytes).as_flattened()
            );
            assert_eq!(bytes.len(), 8 + v * cooked::STRIDE + i * 4);
            for vertex in bytes[8..8 + v * cooked::STRIDE]
                .as_chunks::<{ cooked::STRIDE }>()
                .0
            {
                let vertex = cooked::decode(vertex).unwrap();
                assert!(vertex.position.length() <= plant.radius);
            }
            plant_meshes += 1;
        }
    }
    for (name, map) in herbs::MAPS
        .into_iter()
        .zip(cooked::TreeMap::FOLIAGE.into_iter().cycle())
    {
        let side = map.side() as u32;
        let pixels = fs::read(pack.join(format!("{name}.rgba"))).unwrap();
        let header = [side, side, side.ilog2() + 1].map(u32::to_le_bytes);
        assert_eq!(&pixels[..12], header.as_flattened());
        assert_eq!(pixels.len(), 12 + map.mip_bytes());
    }
    assert_eq!(
        fs::read_dir(&pack).unwrap().count(),
        2 + meshes + images + catalog.prototypes.len() + plant_meshes + herbs::MAPS.len()
    );
    fs::remove_dir_all(out).unwrap();
}

#[test]
fn herb_options_affect_the_saved_recipe_and_only_accept_supported_organs() {
    let out = temporary_dir();
    let result = veg()
        .args([
            "generate",
            "--preset",
            "blue-flower",
            "--patch",
            "--height",
            "0.272",
            "--petals",
            "5",
            "--bloom",
            "0.83",
            "--out",
        ])
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let preset = out.join("preset.json");
    let d: HerbDesign = serde_json::from_slice(&fs::read(&preset).unwrap()).unwrap();
    assert_eq!(
        (d.herb, d.patch, d.height, d.petals, d.bloom),
        (HerbKind::BlueFlower, true, 0.272, 5, 0.83)
    );
    assert!(
        veg()
            .args(["validate", "--preset"])
            .arg(&preset)
            .output()
            .unwrap()
            .status
            .success()
    );
    let metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("herb.json")).unwrap()).unwrap();
    let levels = metadata["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 3);
    for level in levels {
        let mesh = out.join(level["file"].as_str().unwrap());
        let doc: serde_json::Value = serde_json::from_slice(&fs::read(mesh).unwrap()).unwrap();
        assert_eq!(doc["materials"][0]["alphaMode"], "MASK");
        assert_eq!(doc["materials"][0]["doubleSided"], true);
        assert_eq!(doc["accessors"][0]["count"], level["vertices"][0]);
        assert_eq!(
            fs::metadata(out.join(level["weights"].as_str().unwrap()))
                .unwrap()
                .len(),
            level["vertices"][0].as_u64().unwrap() * 8
        );
    }
    for (kind, option, value) in [
        ("fern", "--petals", "4"),
        ("sasa", "--height", "NaN"),
        ("blue-flower", "--petals", "3.5"),
        ("sugi", "--bloom", "1"),
        ("grass", "--age", "2"),
    ] {
        assert!(
            !veg()
                .args(["validate", "--preset", kind, option, value])
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    assert!(metadata["shadow"].is_null());
    let result = veg()
        .args(["generate", "--preset", "fern", "--out"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(result.status.success());
    let meta: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("herb.json")).unwrap()).unwrap();
    let proxy = out.join(meta["shadow"]["file"].as_str().unwrap());
    let doc: serde_json::Value = serde_json::from_slice(&fs::read(proxy).unwrap()).unwrap();
    assert_eq!(doc["materials"][0]["alphaMode"], "OPAQUE");
    assert!(doc.get("textures").is_none());
    fs::remove_dir_all(out).unwrap();
}
