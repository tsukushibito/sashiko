//! Embed only the immutable simulation inputs. No asset tools or network
//! are required for a clean checkout or headless replay.
use std::{env, fmt::Write, fs, path::PathBuf};

fn main() {
    let path = "../characters/traveller.json";
    println!("cargo:rerun-if-changed={path}");
    let mut set: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    // Keep lab-only takes out of the simulation binary and sample budget.
    let used = [
        "idle", "walk", "run", "left", "right", "back", "takeoff", "air", "land", "roll",
        "resonate",
    ];
    let clips = set["clips"].as_object_mut().expect("traveller clip table");
    clips.retain(|name, _| used.contains(&name.as_str()));
    assert_eq!(
        clips.len(),
        used.len(),
        "incomplete traveller clip selection"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(
        out.join("traveller.json"),
        serde_json::to_vec(&set).unwrap(),
    )
    .unwrap();
    let clips = set["clips"]
        .as_object()
        .unwrap()
        .values()
        .map(|value| (value, "sclip"));
    let mut keys = std::collections::BTreeSet::new();
    let mut source =
        String::from("fn embedded(key:&str)->std::io::Result<&'static [u8]>{ match key {\n");
    for (id, kind) in clips.chain([(&set["rig"], "srig")]) {
        let id = id.as_str().unwrap();
        assert!(id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()));
        let key = format!("{id}.{kind}");
        if keys.insert(key.clone()) {
            writeln!(source, r#""{key}" => Ok(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/../characters/{key}"))),"#).unwrap();
        }
    }
    source.push_str("_=> Err(std::io::ErrorKind::NotFound.into())} }");
    fs::write(out.join("traveller.rs"), source).unwrap();
}
