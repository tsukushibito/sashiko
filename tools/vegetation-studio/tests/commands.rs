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

#[test]
fn generated_gltf_and_wind_streams_agree_with_the_document() {
    let out = std::env::temp_dir().join(format!(
        "sashiko-vegetation-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&out).unwrap();
    for name in ["sugi_bark.png", "sugi_twigs.png"] {
        save_input(&out.join(name));
    }
    let result = veg()
        .args(["generate", "--age", "5", "--seed", "9", "--materials"])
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
    let doc = read("tree.json");
    let levels = doc["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 3);
    for level in levels {
        let gltf = read(level["file"].as_str().unwrap());
        let data = &gltf["buffers"][0];
        assert_eq!(
            fs::metadata(out.join(data["uri"].as_str().unwrap()))
                .unwrap()
                .len(),
            data["byteLength"].as_u64().unwrap()
        );
        let mut count = 0;
        for part in gltf["meshes"][0]["primitives"].as_array().unwrap() {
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
