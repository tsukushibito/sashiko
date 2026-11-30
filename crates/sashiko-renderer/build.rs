use serde_json::Value;
use std::{collections::BTreeMap, env, fs, path::Path};

fn manifest(path: &str) -> Value {
    println!("cargo:rerun-if-changed={path}");
    serde_json::from_slice(&fs::read(path).expect(path)).expect(path)
}

fn main() {
    let modules: BTreeMap<String, [Value; 3]> =
        serde_json::from_value(manifest("src/shader_assets/digests.json")).unwrap();
    let mut code = String::from("match (name, format) {\n");
    for (name, hashes) in modules {
        for (variant, hash) in ["SpirV", "Dxil", "Wgsl"].into_iter().zip(hashes) {
            if let Some(hex) = hash.as_str() {
                assert_eq!(hex.len(), 64);
                let digest: Vec<_> = (0..64)
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect();
                code.push_str(&format!(
                    "({name:?}, ShaderFormat::{variant}) => Some({digest:?}),\n"
                ));
            }
        }
    }
    code.push_str("_ => None,\n}\n");
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("shader_digests.rs"),
        code,
    )
    .unwrap();
}
