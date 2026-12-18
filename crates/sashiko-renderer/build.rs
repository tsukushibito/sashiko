use serde_json::Value;
use std::{env, fs, path::Path};

fn manifest(path: &str) -> Value {
    println!("cargo:rerun-if-changed={path}");
    serde_json::from_slice(&fs::read(path).expect(path)).expect(path)
}

fn main() {
    shared_layout(
        "shaders/visibility/world_layout.hlsli",
        "WORLD",
        "world_layout.rs",
    );
    if env::var_os("CARGO_FEATURE_VULKAN").is_some()
        || env::var_os("CARGO_FEATURE_D3D12").is_some()
        || env::var_os("CARGO_FEATURE_WEBGPU").is_some()
    {
        shared_layout("shaders/ddgi/layout.glsl", "DDGI", "ddgi_layout.rs");
        ddgi_shaders();
    }
    // Only the reviewed inventories are build inputs. The standard shader
    // payloads are cooked separately and must never provide their own trust root.
    let native = manifest("src/shader_assets/standard-reviewed.json");
    let browser = manifest("src/shader_assets/webgpu-manifest.json");
    let modules = native["modules"].as_object().unwrap();
    let webgpu = browser["standard_modules"].as_object().unwrap();
    assert!(webgpu.keys().all(|name| modules.contains_key(name)));
    let mut code = String::from("match (name, format) {\n");
    let mut qa = String::from("match (name, format) {\n");
    let capture = env::var_os("CARGO_FEATURE_QUALITY_CAPTURE").is_some();
    // The offline cook needs QA digests for every target without linking a backend.
    let inventory = env::var_os("CARGO_FEATURE_SHADER_INVENTORY").is_some();
    for (name, record) in modules {
        let hashes = [
            Some(record["spv"].as_str().unwrap()),
            Some(record["dxil"].as_str().unwrap()),
            webgpu.get(name).map(|hash| hash.as_str().unwrap()),
        ];
        if name.starts_with("qa_") && !capture && !inventory {
            continue;
        }
        for (variant, hash) in ["SpirV", "Dxil", "Wgsl"].into_iter().zip(hashes) {
            if let Some(hex) = hash {
                if capture && name.starts_with("qa_") {
                    let (backend, extension) = match variant {
                        "SpirV" => ("vulkan", "spv"),
                        "Dxil" => ("d3d12", "dxil"),
                        _ => panic!("unsupported QA backend"),
                    };
                    if env::var_os(format!("CARGO_FEATURE_{}", backend.to_ascii_uppercase()))
                        .is_some()
                    {
                        let path = format!("quality-shaders/{backend}/{name}.{extension}");
                        assert!(
                            Path::new(&path).is_file(),
                            "missing {path}, run cargo xtask shaders cook --backend {backend} before building quality-capture"
                        );
                        qa.push_str(&format!("({name:?}, ShaderFormat::{variant}) => Some(include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/quality-shaders/{backend}/{name}.{extension}\")) as &[u8]),\n"));
                    }
                }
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
    if capture {
        qa.push_str("_ => None,\n}\n");
        fs::write(
            Path::new(&env::var_os("OUT_DIR").unwrap()).join("quality_shaders.rs"),
            qa,
        )
        .unwrap();
    }
    code.push_str("_ => None,\n}\n");
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("shader_digests.rs"),
        code,
    )
    .unwrap();
}

// Share literal constants without a shader compiler or a second preprocessor.
fn shared_layout(path: &str, namespace: &str, output: &str) {
    println!("cargo:rerun-if-changed={path}");
    let prefix = format!("#define {namespace}_");
    let mut code = String::new();
    for line in fs::read_to_string(path).unwrap().lines() {
        let Some(pair) = line.strip_prefix(&prefix) else {
            continue;
        };
        let (name, value) = pair.split_once(' ').expect("layout definition");
        let visibility = if namespace == "WORLD" && matches!(name, "CAPACITY" | "BLOCK_SIZE") {
            "pub"
        } else {
            "pub(super)"
        };
        if let Some(number) = value.strip_suffix('u') {
            let literal: u32 = number.parse().expect("unsigned layout constant");
            code.push_str(&format!("{visibility} const {name}: usize = {literal};\n"));
        } else {
            assert!(
                namespace == "WORLD"
                    && value.contains('.')
                    && value.parse::<f32>().is_ok_and(f32::is_finite)
            );
            code.push_str(&format!("{visibility} const {name}: f32 = {value};\n"));
        }
    }
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join(output),
        code,
    )
    .unwrap();
}

// Embed only shipped formats for enabled backends. Every binary is reviewed
// in ddgi-reviewed.json, and the normal build needs no shader toolchain.
fn ddgi_shaders() {
    let inventory = manifest("src/shader_assets/ddgi-reviewed.json");
    let mut code = String::from("match (name, ext) {\n");
    for file in inventory.as_object().expect("DDGI inventory").keys() {
        let (name, ext) = file.rsplit_once('.').expect("DDGI file extension");
        let enabled = match ext {
            "spv" => env::var_os("CARGO_FEATURE_VULKAN").is_some(),
            "dxil" => {
                env::var_os("CARGO_FEATURE_D3D12").is_some()
                    && env::var_os("CARGO_CFG_WINDOWS").is_some()
            }
            "wgsl" => env::var_os("CARGO_FEATURE_WEBGPU").is_some(),
            _ => false,
        };
        if name == "as-intersect"
            || !enabled
            || (name.contains("metrics-")
                && env::var_os("CARGO_FEATURE_VULKAN_DIAGNOSTICS").is_none())
        {
            continue;
        }
        let path = format!("/shaders/ddgi/{file}");
        code.push_str(&format!(
            "({name:?}, {ext:?}) => Some(include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {path:?})) as &'static [u8]),\n"
        ));
    }
    code.push_str("_ => None,\n}\n");
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("ddgi_shaders.rs"),
        code,
    )
    .unwrap();
}
