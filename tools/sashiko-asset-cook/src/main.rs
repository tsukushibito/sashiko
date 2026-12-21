//! Offline import, conversion, and atomic catalog publication for static equipment.
mod cache;
mod development;
mod diffuse;
mod geometry;
mod gltf;
mod image;
mod image_update;
mod inputs;
mod lighting;
mod material;
mod pbrt;
mod retention;
mod scene;
mod setup;
mod shader;
mod store;
mod texture;
mod timing;
mod workspace;

use cache::{Cache, Report};
use sashiko_asset::{AssetId, Catalog, Digest, Equipment, Primitive};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

type Error = Box<dyn StdError>;
const PROFILE: &str = "pbr-textures-v2";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sidecar {
    schema: u32,
    asset_id: AssetId,
    profile: String,
}

fn sidecar(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".meta.json");
    PathBuf::from(name)
}

fn read_sidecar(path: &Path) -> Result<Sidecar, Error> {
    let bytes = fs::read(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let meta: Sidecar = serde_json::from_slice(&bytes)
        .map_err(|e| format!("invalid sidecar {}: {e}", path.display()))?;
    if meta.schema != 1 || meta.profile != PROFILE {
        return Err(format!(
            "unsupported sidecar schema {} or profile {:?} at {}",
            meta.schema,
            meta.profile,
            path.display()
        )
        .into());
    }
    Ok(meta)
}

fn import(source: &Path) -> Result<AssetId, Error> {
    if !is_gltf(source) || !source.is_file() {
        return Err(format!("expected a glTF file: {}", source.display()).into());
    }
    let path = sidecar(source);
    if !path.try_exists()? {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|e| format!("generating asset ID: {e}"))?;
        let id = AssetId::from_u128(u128::from_be_bytes(random));
        let meta = Sidecar {
            schema: 1,
            asset_id: id,
            profile: PROFILE.into(),
        };
        let mut bytes = serde_json::to_vec_pretty(&meta)?;
        bytes.push(b'\n');
        store::create_sidecar(&path, &bytes)?;
    }
    Ok(read_sidecar(&path)?.asset_id)
}

fn is_gltf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gltf"))
}

fn sidecar_source(path: &Path) -> Option<PathBuf> {
    if path.extension()? != "json" {
        return None;
    }
    let meta = path.with_extension("");
    if meta.extension()? != "meta" {
        return None;
    }
    let source = meta.with_extension("");
    is_gltf(&source).then_some(source)
}

fn discover(directory: &Path, sources: &mut BTreeMap<AssetId, PathBuf>) -> Result<(), Error> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let path = entry.path();
        if ty.is_dir() {
            discover(&path, sources)?;
        } else if ty.is_file()
            && let Some(original) = sidecar_source(&path)
            && !original.is_file()
        {
            return Err(format!(
                "missing source {} for {}",
                original.display(),
                path.display()
            )
            .into());
        } else if ty.is_file() && is_gltf(&path) {
            let meta = read_sidecar(&sidecar(&path))?;
            if let Some(other) = sources.insert(meta.asset_id, path.clone()) {
                return Err(format!(
                    "duplicate asset ID {} in {} and {}",
                    meta.asset_id,
                    other.display(),
                    path.display()
                )
                .into());
            }
        }
    }
    Ok(())
}

fn cook_equipment(
    id: AssetId,
    path: &Path,
    source_root: &Path,
    policy: &texture::TexturePolicy,
    output: &Path,
    cache: &mut Cache<'_>,
) -> Result<Equipment, Error> {
    let src = gltf::Source::open(path, source_root, policy)?;
    if src.len() == 0 {
        return Err("equipment has no triangle primitives".into());
    }
    let mut primitives = Vec::with_capacity(src.len());
    for i in 0..src.len() {
        let mesh = cache.convert(id, "mesh", "", &src.mesh_inputs(i)?, || src.cook_mesh(i))?;
        let images = src
            .images(i)
            .iter()
            .map(|&(index, role)| {
                cache.convert(id, "image", &role.key(), src.image_inputs(index)?, || {
                    src.cook_image(index, role)
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let material = cache.convert(
            id,
            "material",
            "",
            &src.material_inputs(i, &images)?,
            || src.cook_material(i, output, &images),
        )?;
        primitives.push(Primitive {
            mesh,
            material,
            images,
        });
    }
    Ok(Equipment { primitives })
}

fn cook(
    source: &Path,
    output: &Path,
    cache_dir: &Path,
    policy: Option<texture::TexturePolicy>,
) -> Result<Report, Error> {
    let report = cook_into(source, output, cache_dir, BTreeMap::new(), policy)?;
    let document = format!("{}\n", report.generation);
    let current = output.join("current");
    if store::read_if_present(&current)?.as_deref() != Some(document.as_bytes()) {
        store::publish(&current, document.as_bytes())?;
    }
    Ok(report)
}

fn cook_into(
    source: &Path,
    output: &Path,
    cache_dir: &Path,
    mut assets: BTreeMap<AssetId, Equipment>,
    policy: Option<texture::TexturePolicy>,
) -> Result<Report, Error> {
    let mut sources = BTreeMap::new();
    let source = source.canonicalize()?;
    discover(&source, &mut sources)?;
    let mut cache = Cache::new(cache_dir, output)?;
    let mut policy = match policy {
        Some(p) => p,
        None => texture::TexturePolicy::load(&source)?,
    };
    policy.diffuse = diffuse::Policy::load(&source)?;
    for (id, path) in sources {
        let asset = cook_equipment(id, &path, &source, &policy, output, &mut cache)
            .map_err(|e| format!("cooking {id} ({}): {e}", path.display()))?;
        assets.insert(id, asset);
    }
    publish_catalog(output, cache, Catalog { version: 2, assets })
}

fn publish_catalog(output: &Path, cache: Cache<'_>, catalog: Catalog) -> Result<Report, Error> {
    let bytes = serde_json::to_vec(&catalog)?;
    let generation = Digest::of(&bytes);
    let path = output.join("catalogs").join(generation.to_string());
    if store::read_if_present(&path)?.as_deref() != Some(bytes.as_slice()) {
        store::publish(&path, &bytes)?;
    }
    Ok(cache.report(generation))
}

fn run(args: &[OsString]) -> Result<(), Error> {
    let (args, policy) = match args {
        [cmd, .., flag, file] if cmd == "cook" && flag == "--texture-policy" => {
            let policy = serde_json::from_slice(&fs::read(file)?)?;
            (&args[..args.len() - 2], Some(policy))
        }
        _ => (args, None),
    };
    match args {
        [cmd, rest @ ..] if matches!(cmd.to_str(), Some("run" | "preview" | "export"))
            || (cmd == "gc" && rest.iter().any(|arg| arg == "--project")) => {
            workspace::project(args)?;
        }
        [cmd, directory] if cmd == "material-report" => {
            material::report(Path::new(directory))?;
        }
        [cmd, graph, textures, output] if cmd == "material" => {
            material::cook(Path::new(graph),Path::new(textures),Path::new(output))?;
        }
        [cmd, rest @ ..] if cmd == "shader" => shader::run(rest)?,
        [cmd, rest @ ..] if cmd == "vt" => texture::cook_virtual(rest)?,
        #[cfg(feature = "bake-vulkan")]
        [cmd, package, atlas] if cmd == "attach-budget" => {
            lighting::budget_attach::attach(Path::new(package),Path::new(atlas))?;
        }
        #[cfg(feature = "bake-vulkan")]
        [cmd, package, recipe, output] if cmd == "bake-budget" => {
            lighting::budget::run(Path::new(package),Path::new(recipe),Path::new(output))?;
        }
        [cmd, package, baseline, output, view @ ..] if cmd=="probe-reference" && view.len() <= 2 => lighting::probe_plan::references(Path::new(package), Path::new(baseline), Path::new(output), view.first().map(|v| v.to_str().ok_or("invalid view name")).transpose()?, view.get(1).map(Path::new))?,
        [cmd, package, recipe] if cmd=="bake-probes"=>lighting::probe_plan::refresh(Path::new(package),Path::new(recipe))?,
        #[cfg(feature = "bake-vulkan")]
        [cmd, package, recipe] if cmd == "bake-lighting" => {
            lighting::package(Path::new(package),Path::new(recipe))?;
        }
        #[cfg(not(feature = "bake-vulkan"))]
        [cmd, ..] if matches!(cmd.to_str(), Some("bake-lighting" | "bake-budget" | "attach-budget")) => {
            return Err(lighting::SURFACE_REQUIREMENTS.into());
        }
        [cmd] if cmd == "scene-texture-encoder" => println!("{}", texture::Encoder::select(Default::default())?.identity()),
        [cmd] if cmd == "setup" => setup::install()?,
        [cmd, source] if cmd == "dev" => development::serve(Path::new(source))?,
        [cmd, source] if cmd == "repair" => development::repair(Path::new(source))?,
        [cmd, source] if cmd == "gc" => development::gc(Path::new(source))?,
        [cmd, source] if cmd == "release" => development::release(Path::new(source), false)?,
        [cmd, source, opt] if cmd == "release" && opt == "--apply" => development::release(Path::new(source), true)?,
        [cmd, source] if cmd == "import" => println!("{}", import(Path::new(source))?),
        [cmd, source, output] if cmd == "tree" => gltf::tree::run(Path::new(source), Path::new(output))?,
        [cmd, source, settings, directory, options @ ..] if cmd == "scene" => {
            scene::run(Path::new(source), Path::new(settings), Path::new(directory), options)?;
        }
        [cmd, source, output, opt, cache] if cmd == "cook" && opt == "--cache" => {
            let report = cook(Path::new(source), Path::new(output), Path::new(cache), policy)?;
            println!("{}", serde_json::to_string(&report)?);
        }
        _ => return Err("usage: sashiko-asset-cook <run|preview|export|gc> --project MANIFEST [--local] [--target NAME] [--profile NAME] [--output DIR | -- COMMAND ...] | material-report <scene> | material <graph.material.json> <textures> <output.rmat> | shader <plan|cook|package> | vt <input> <output> <color|normal|orm> <auto|rgba8|bc1|bc3|bc5> <repeat|clamp> [--page-side 128|256] | setup | dev <source> | repair <source> | release <source> [--apply] | gc <source> | tree <source.gltf|source.glb> <output.tree> | import <source.gltf> | cook <source> <output> --cache <cache> [--texture-policy <json>] | scene <source> <settings.json> <output> [--texture-policy <json>] [--cache <dir>] [--timings <json>] [--image-workers <n>] [--gpu-batch-mib <MiB>] [--gpu-batch-images <n>] | bake-lighting <package> <recipe.json> | bake-budget <package> <recipe.json> <new-atlas-dir> | attach-budget <package> <atlas-dir> | bake-probes <package> <lighting-recipe> | probe-reference <package> <baseline-manifest> <new-output-dir> [view [pixel-list.json]]".into()),
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    if let Err(e) = run(&std::env::args_os().skip(1).collect::<Vec<_>>()) {
        eprintln!("{e}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sandbox(PathBuf);
    impl Sandbox {
        fn new() -> Result<Self, Error> {
            let mut bytes = [0u8; 16];
            getrandom::fill(&mut bytes).map_err(|e| format!("creating test directory: {e}"))?;
            let path = std::env::temp_dir().join(format!(
                "asset-cook-test-{:032x}",
                u128::from_le_bytes(bytes)
            ));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }
    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn static_tree_uses_resolved_mesh_and_material() -> Result<(), Error> {
        let tmp = Sandbox::new()?;
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/equipment/source/comparison.gltf");
        let output = tmp.0.join("comparison.tree");
        gltf::tree::run(&source, &output)?;
        let bytes = fs::read(&output)?;
        let tree = sashiko_vegetation::model::CookedTree::decode(&bytes)?;
        assert_eq!(tree.parts[0].levels[0].indices.len(), 6);
        assert!(tree.parts[0].surface.rgba.len() > 4);
        assert_eq!(tree.parts[0].surface.cutoff, Some(0.5));
        assert_eq!(tree.encode(), bytes);

        // The same scene packed into one GLB must produce the same tree.
        let mut scene: serde_json::Value = serde_json::from_slice(&fs::read(&source)?)?;
        let folder = source.parent().unwrap();
        let mut bin = fs::read(folder.join("comparison.bin"))?;
        for i in 0..scene["images"].as_array().unwrap().len() {
            let image = fs::read(folder.join(scene["images"][i]["uri"].as_str().unwrap()))?;
            bin.resize(bin.len().next_multiple_of(4), 0);
            let views = scene["bufferViews"].as_array_mut().unwrap();
            let index = views.len();
            views.push(serde_json::json!({
                "buffer": 0, "byteOffset": bin.len(), "byteLength": image.len()
            }));
            scene["images"][i] = serde_json::json!({"bufferView": index, "mimeType": "image/png"});
            bin.extend(image);
        }
        scene["buffers"][0] = serde_json::json!({"byteLength": bin.len()});
        let glb = tmp.0.join("embedded.glb");
        let write = |doc: &serde_json::Value| -> Result<(), Error> {
            let data = ::gltf::binary::Glb {
                header: ::gltf::binary::Header {
                    magic: *b"glTF",
                    version: 2,
                    length: 0,
                },
                json: serde_json::to_vec(doc)?.into(),
                bin: Some(bin.as_slice().into()),
            };
            fs::write(&glb, data.to_vec()?)?;
            Ok(())
        };
        write(&scene)?;
        gltf::tree::run(&glb, &output)?;
        assert_eq!(fs::read(&output)?, bytes);
        scene["materials"][0]["alphaMode"] = "BLEND".into();
        write(&scene)?;
        assert!(gltf::tree::run(&glb, &output).is_err());
        assert_eq!(fs::read(output)?, bytes);
        Ok(())
    }

    #[test]
    fn simultaneous_imports_keep_one_id() -> Result<(), Error> {
        let tmp = Sandbox::new()?;
        let path = tmp.0.join("armor.gltf");
        fs::write(&path, b"{}")?;
        std::thread::scope(|scope| {
            let gate = std::sync::Arc::new(std::sync::Barrier::new(4));
            let workers: Vec<_> = (0..4)
                .map(|_| {
                    let gate = gate.clone();
                    let file = &path;
                    scope.spawn(move || {
                        gate.wait();
                        import(file).unwrap()
                    })
                })
                .collect();
            let ids: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
            assert!(ids.iter().all(|id| *id == ids[0]));
        });
        assert_eq!(read_sidecar(&sidecar(&path))?.asset_id, import(&path)?);
        Ok(())
    }

    #[test]
    fn lost_source_does_not_publish_a_catalog_that_drops_its_id() -> Result<(), Error> {
        let tmp = Sandbox::new()?;
        let sources = tmp.0.join("sources");
        let output = tmp.0.join("dist");
        fs::create_dir(&sources)?;
        fs::create_dir(&output)?;
        fs::write(output.join("current"), b"previous-generation")?;
        let path = sources.join("armor.gltf");
        fs::write(&path, b"{}")?;
        import(&path)?;
        fs::remove_file(&path)?;
        let error = cook(&sources, &output, &tmp.0.join("cache"), None)
            .err()
            .unwrap();
        assert!(error.to_string().contains("missing source"));
        assert_eq!(fs::read(output.join("current"))?, b"previous-generation");
        Ok(())
    }

    #[test]
    fn repairs_damaged_cache_and_redelivers_from_verified_cache() -> Result<(), Error> {
        let tmp = Sandbox::new()?;
        let dir = tmp.0.join("cache");
        let dist = tmp.0.join("dist");
        let id = AssetId::from_u128(1);
        let bake = || Ok(b"expected".to_vec());
        let convert = |cache: &mut Cache<'_>| cache.convert(id, "mesh", "", b"input", bake);
        let reference = convert(&mut Cache::new(&dir, &dist)?)?;
        let object = Path::new("objects").join(reference.hash.to_string());
        fs::write(dir.join(&object), b"corrupt!")?;
        assert_eq!(convert(&mut Cache::new(&dir, &dist)?)?, reference);
        assert_eq!(fs::read(dir.join(&object))?, b"expected");
        fs::write(dist.join(&object), b"corrupt!")?;
        Cache::new(&dir, &dist)?.convert(id, "mesh", "", b"input", || {
            panic!("valid cached output must be reused")
        })?;
        assert_eq!(fs::read(dist.join(object))?, b"expected");
        Ok(())
    }
}
