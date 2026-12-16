//! Share the baked traveller between play and replay. Only the desktop
//! and skin regression tests need to embed the mesh as well.
use std::{env, fmt::Write, fs, path::PathBuf};

fn main() {
    let path = "../characters/valley.json";
    println!("cargo:rerun-if-changed={path}");
    let set: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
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
    for (id, kind) in clips.chain([(&set["rig"], "srig"), (&set["mesh"], "smesh")]) {
        let id = id.as_str().unwrap();
        assert!(id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()));
        let key = format!("{id}.{kind}");
        if keys.insert(key.clone()) {
            if kind == "smesh" {
                source.push_str("#[cfg(any(test, all(windows, feature = \"desktop\")))]\n");
            }
            writeln!(source, r#""{key}" => Ok(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/../characters/{key}"))),"#).unwrap();
        }
    }
    source.push_str("_=> Err(std::io::ErrorKind::NotFound.into())} }");
    fs::write(out.join("traveller.rs"), source).unwrap();
}
