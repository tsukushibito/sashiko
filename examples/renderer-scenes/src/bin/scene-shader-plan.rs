use sashiko_renderer::{
    passes::output::{DisplayPrograms, FilmProgram, OutputFragment, SdrOutput, ToneCurve},
    pbr_deferred::passes::DeferredPrograms,
    pbr_forward_plus::TileCulling,
    shader_assets::{ShaderFormat, verify},
};
use std::{collections::BTreeMap, error::Error, path::Path};

type ModuleMap = BTreeMap<&'static str, String>;

fn plan(
    scene: &str,
    backend: &str,
    curve: ToneCurve,
    fxaa: bool,
    virtual_shadows: bool,
) -> Result<(ShaderFormat, ModuleMap), Box<dyn Error>> {
    let format = match backend {
        "vulkan" => ShaderFormat::SpirV,
        "d3d12" => ShaderFormat::Dxil,
        "webgpu" => ShaderFormat::Wgsl,
        _ => return Err(format!("unknown backend {backend}").into()),
    };
    let web = format == ShaderFormat::Wgsl;
    match scene {
        "bistro" | "sponza" => {}
        "namaqualand" if !web => {}
        _ => return Err(format!("unsupported scene {scene} for {backend}").into()),
    }
    // The native profiling route exposes deferred without runtime point lights.
    // The browser supports technique switching and the atrium's local lights.
    let mut modules = DeferredPrograms::modules(web && scene == "sponza").to_vec();
    if web && curve == ToneCurve::AgX {
        return Err("web viewer does not use the AgX camera display".into());
    }
    if web {
        modules.extend([
            OutputFragment::ToneNeutral.module(),
            OutputFragment::Sdr(SdrOutput::capture(true)).module(),
            TileCulling::MODULE,
        ]);
    }
    if !web {
        modules.extend([
            OutputFragment::ToneNeutral.module(),
            OutputFragment::Sdr(SdrOutput::display(fxaa)).module(),
            OutputFragment::Sdr(SdrOutput::capture(fxaa)).module(),
        ]);
        if virtual_shadows {
            modules.extend(
                sashiko_renderer::passes::virtual_shadow::VirtualShadowPrograms::modules(
                    format, false,
                ),
            );
        }
        modules.push(FilmProgram::MODULE);
        modules.extend(DisplayPrograms::modules(curve));
    }
    Ok((
        format,
        modules
            .into_iter()
            .map(|name| (name, format!("{name}.{}", format.extension())))
            .collect(),
    ))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [scene, backend, rest @ ..] = args.as_slice() else {
        return Err("expected SCENE BACKEND [--agx] [--fxaa true|false] [--virtual-shadows true|false] [--package SOURCE_ROOT OUTPUT_ROOT]".into());
    };
    let (curve, rest) = match rest {
        [option, rest @ ..] if option == "--agx" => (ToneCurve::AgX, rest),
        _ => (ToneCurve::Neutral, rest),
    };
    let (fxaa, rest) = match rest {
        [option, value, rest @ ..] if option == "--fxaa" => (value.parse::<bool>()?, rest),
        _ => (scene != "namaqualand", rest),
    };
    if backend == "webgpu" && !fxaa {
        return Err("the browser viewer uses FXAA".into());
    }
    let (virtual_shadows, rest) = match rest {
        [option, value, rest @ ..] if option == "--virtual-shadows" => {
            (value.parse::<bool>()?, rest)
        }
        _ => (backend != "webgpu" && scene != "namaqualand", rest),
    };
    if backend == "webgpu" && virtual_shadows {
        return Err("virtual shadows require a native backend".into());
    }
    let (format, manifest) = plan(scene, backend, curve, fxaa, virtual_shadows)?;
    let json = serde_json::to_vec_pretty(&manifest)?;
    match rest {
        [] => println!("{}", std::str::from_utf8(&json)?),
        [op, source, output] if op == "--package" => {
            let root = Path::new(output).join(backend);
            for (module, relative) in manifest {
                let path = Path::new(source).join(backend).join(&relative);
                let bytes = std::fs::read(&path)
                    .map_err(|e| format!("{scene} {backend} {module} ({}): {e}", path.display()))?;
                verify(format, module, &bytes)
                    .map_err(|e| format!("{scene} {backend} {module}: {e}"))?;
                let dest = root.join(relative);
                std::fs::create_dir_all(dest.parent().unwrap())?;
                std::fs::write(dest, bytes)?;
            }
            std::fs::write(root.join("manifest.json"), json)?;
        }
        _ => return Err("expected --package SOURCE_ROOT OUTPUT_ROOT".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_atrium_includes_the_local_light_stage() {
        let (_, bistro) = plan("bistro", "webgpu", ToneCurve::Neutral, true, false).unwrap();
        let (_, sponza) = plan("sponza", "webgpu", ToneCurve::Neutral, true, false).unwrap();
        assert!(bistro.keys().all(|module| sponza.contains_key(module)));
        assert!(!bistro.contains_key("deferred_local_lights.frag"));
        assert!(sponza.contains_key("deferred_local_lights.frag"));
        assert!(bistro.contains_key(TileCulling::MODULE));
        assert!(plan("namaqualand", "webgpu", ToneCurve::Neutral, true, false).is_err());
    }

    #[test]
    fn native_capture_has_only_its_selected_backend_and_directional_passes() {
        for scene in ["bistro", "sponza", "namaqualand"] {
            for backend in ["vulkan", "d3d12"] {
                let (format, modules) =
                    plan(scene, backend, ToneCurve::Neutral, true, false).unwrap();
                assert_eq!(modules.len(), DeferredPrograms::modules(false).len() + 7);
                assert!(modules.contains_key(FilmProgram::MODULE));
                let (_, paged) = plan(scene, backend, ToneCurve::Neutral, true, true).unwrap();
                assert!(paged.contains_key("virtual_shadow/caster.vert"));
                assert!(!modules.contains_key("virtual_shadow/caster.vert"));
                assert!(!paged.contains_key("virtual_shadow/resolve.comp"));
                assert_eq!(
                    paged.contains_key("virtual_shadow/caster_clipped.vert"),
                    backend == "vulkan"
                );
                assert!(modules.contains_key("display_curve.frag"));
                assert!(!modules.contains_key("display_agx.frag"));
                let (_, agx) = plan(scene, backend, ToneCurve::AgX, false, false).unwrap();
                assert!(agx.contains_key("display_agx.frag"));
                assert!(!agx.contains_key("display_curve.frag"));
                for module in DeferredPrograms::modules(false) {
                    assert_eq!(modules[module], format!("{module}.{}", format.extension()));
                }
            }
        }
    }
}
