use serde_json::Value;
use std::{collections::BTreeMap, env, fs, path::Path};

fn manifest(path: &str) -> Value {
    println!("cargo:rerun-if-changed={path}");
    serde_json::from_slice(&fs::read(path).expect(path)).expect(path)
}

fn main() {
    let mut modules = BTreeMap::new();
    for prefix in ["", "virtual_shadow/"] {
        let recipes = manifest(&format!("shaders/{prefix}manifest.json"));
        for (name, recipe) in recipes["artifacts"].as_object().unwrap() {
            modules.insert(
                format!("{prefix}{name}"),
                [recipe["spv"].clone(), recipe["dxil"].clone(), Value::Null],
            );
        }
    }
    let core = manifest("../sashiko-renderer-core/shaders/dxil/manifest.json");
    for (path, recipe) in core["artifacts"].as_object().unwrap() {
        if let Some(name) = path.strip_prefix("../../sashiko-renderer/shaders/output/") {
            modules.insert(
                format!("output/{name}"),
                [recipe["spirv"].clone(), recipe["dxil"].clone(), Value::Null],
            );
        }
    }
    let browser = manifest("../../tools/shaders/webgpu-manifest.json");
    for (name, digest) in browser["standard_modules"].as_object().unwrap() {
        modules.get_mut(name).expect("unknown WebGPU module")[2] = digest.clone();
    }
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
