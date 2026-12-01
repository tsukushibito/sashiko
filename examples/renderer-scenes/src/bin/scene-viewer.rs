use sashiko_asset::scene::DisplayScene;
use sashiko_renderer::{
    core::{
        runtime::{RuntimeConfig, VulkanConfig},
        vulkan::ValidationMode,
    },
    pipeline::PipelineResult,
};
use std::{fs::File, io::BufWriter, path::Path, time::Duration};

#[cfg(windows)]
#[path = "scene_viewer/window.rs"]
mod window;

#[path = "scene_viewer/route.rs"]
mod route;

#[path = "scene_viewer/film.rs"]
mod film;

#[cfg(feature = "scene-film")]
#[path = "scene_viewer/tracing.rs"]
mod tracing;

#[path = "scene_viewer/meter.rs"]
mod meter;

fn capture_programs(
    package: &std::path::Path,
    technique: sashiko_renderer::pipeline::Technique,
    backend: sashiko_renderer::core::runtime::RuntimeConfig,
) -> Result<sashiko_renderer::pipeline::GeometryPrograms, Box<dyn std::error::Error>> {
    let format = backend.shader_format();
    // DisplayScene supplies sunlight and baked lighting with no runtime local lights.
    if technique != sashiko_renderer::pipeline::Technique::Deferred {
        return Ok(sashiko_renderer::pipeline::GeometryPrograms::metadata(
            technique, false,
        ));
    }
    let root = std::env::var_os("SASHIKO_EXAMPLE_SHADER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| package.join("shaders"));
    let library = sashiko_asset::scene::SceneShaders::open(&root, format)?;
    sashiko_renderer::pipeline::GeometryPrograms::import(technique, format, false, |name| {
        library.read(name)
    })
}

static BACKEND: std::sync::OnceLock<RuntimeConfig> = std::sync::OnceLock::new();

fn backend() -> RuntimeConfig {
    *BACKEND.get().expect("viewer backend selected at startup")
}

fn select_backend(name: &std::ffi::OsStr) -> PipelineResult<RuntimeConfig> {
    if name == "vulkan" {
        return Ok(RuntimeConfig::Vulkan(VulkanConfig {
            validation: if cfg!(feature = "development-validation") {
                ValidationMode::Required
            } else {
                ValidationMode::Disabled
            },
            ..Default::default()
        }));
    }
    #[cfg(all(windows, feature = "d3d12"))]
    if name == "d3d12" {
        return Ok(RuntimeConfig::D3D12(Default::default()));
    }
    Err(format!("unavailable scene-viewer API: {name:?}").into())
}

fn finish(
    scene: DisplayScene,
    mut runtime: sashiko_renderer::core::runtime::Runtime,
) -> PipelineResult<()> {
    scene.release(&mut runtime)?;
    #[cfg(all(windows, feature = "d3d12"))]
    if let Some(native) = runtime.as_d3d12() {
        let monitor = native.validation_monitor();
        drop(runtime);
        let report = monitor.snapshot();
        let strict = cfg!(feature = "development-validation");
        if !report.is_clean()
            || (strict
                && !(report.debug_layer_enabled
                    && report.gpu_based_validation_enabled
                    && report.teardown_checked))
        {
            return Err(format!("D3D12 validation: {report:?}").into());
        }
        return Ok(());
    }
    let monitor = runtime
        .as_vulkan()
        .ok_or("expected Vulkan")?
        .validation_monitor();
    drop(runtime);
    let report = monitor.report();
    if !report.is_clean()
        || (cfg!(feature = "development-validation")
            && (report.core_validation != Some(true)
                || report.synchronization_validation != Some(true)))
    {
        return Err(format!("{report:?}").into());
    }
    Ok(())
}

enum StillDisplay<'a> {
    Reference,
    Game(Option<&'a Path>),
}

fn capture(
    package: &Path,
    view: &str,
    extent: [u32; 2],
    output: &Path,
    display: StillDisplay<'_>,
) -> PipelineResult<()> {
    let (mut scene, mut renderer) = if let StillDisplay::Game(recipe) = display {
        DisplayScene::headless_display(
            package,
            view,
            extent,
            backend(),
            Default::default(),
            recipe,
        )?
    } else {
        DisplayScene::headless(package, view, extent, backend())?
    };
    let mut surface_bytes = 0_u64;
    let mut bc6h_pages = 0;
    for image in scene.surface_lightmap_images() {
        surface_bytes += image.byte_len().ok_or("invalid lightmap image extent")?;
        bc6h_pages +=
            usize::from(image.format == sashiko_renderer::core::ImageFormat::Bc6hRgbUfloat);
    }
    eprintln!("Surface lightmap images: {surface_bytes} bytes, {bc6h_pages} BC6H pages");
    let pose = scene.settings.views[view];
    let start = std::time::Instant::now();
    loop {
        scene.advance_streaming(&mut renderer, &pose, extent, false)?;
        if scene.streaming_settled() {
            break;
        }
        if start.elapsed() >= Duration::from_secs(120) {
            return Err("static view streaming timed out".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    scene.select_lods(&pose, extent[1]);
    let mut frame = renderer.begin_frame()?;
    scene.draw(&mut frame)?;
    let ticket = frame.capture_with_exposure()?;
    let mut rgba = vec![0; extent[0] as usize * extent[1] as usize * 4];
    if !renderer.read_capture(&ticket, &mut rgba, Duration::from_secs(120))? {
        return Err("scene capture timed out".into());
    }
    if let Some(exposure) = renderer.last_capture_exposure() {
        write_display_settings(output, exposure)?;
    }
    finish(scene, renderer.into_runtime()?)?;
    write_capture(File::create(output)?, extent, &rgba)
}

fn write_display_settings(
    path: &Path,
    exposure: sashiko_renderer::DisplayExposure,
) -> PipelineResult<()> {
    use sashiko_renderer::passes::output::{ExposureMode, ToneCurve};
    let settings = exposure.settings;
    let data = serde_json::json!({
        "curve":match settings.curve{ToneCurve::Neutral=>"neutral",ToneCurve::AgX=>"agx"},
        "fixed_ev":exposure.base_ev,
        "compensation_ev":settings.compensation_ev,
        "capture":{"mode":if settings.mode==ExposureMode::Auto{"auto"}else{"fixed"},
            "locked":exposure.locked,"base_ev":exposure.base_ev,"effective_scale":exposure.effective_scale}
    });
    std::fs::write(
        path.with_extension("display.json"),
        serde_json::to_vec_pretty(&data)?,
    )?;
    Ok(())
}

fn write_capture(file: File, extent: [u32; 2], rgba: &[u8]) -> PipelineResult<()> {
    let mut encoder = png::Encoder::new(BufWriter::new(file), extent[0], extent[1]);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(())
}

fn visibility(package: &Path, name: &str) -> PipelineResult<()> {
    use sashiko_asset::{
        ObjectStore,
        scene::{ScenePackage, SceneSpatialIndex},
    };
    use sashiko_renderer::pbr::{ShadowSettings, Sun};
    let scene = ScenePackage::open(package)?;
    let index = SceneSpatialIndex::new(&scene, &ObjectStore::new(package), 8.)?;
    let pose = scene.view(name)?.camera([3840, 2160], [0.02, 1500.])?;
    let s = &scene.settings;
    let sun = Sun::from_lux(s.sun_direction, s.sun_color, s.sun_lux)?;
    // Count directional candidates even for an IBL-only authoring recipe, so
    // switching the sun on can be compared with exactly the same spatial bins.
    let view = pose.camera.culling(
        index.bounds(),
        sun,
        Some(ShadowSettings {
            resolution: s.shadow_resolution,
            distance: s.shadow_distance,
            split_lambda: s
                .shadow_split_lambda
                .unwrap_or(ShadowSettings::default().split_lambda),
            ..Default::default()
        }),
    )?;
    let mut camera = [0u64; 2];
    let mut cascades = [[0u64; 2]; 4];
    let mut offscreen_casters = 0;
    index.visit(&view, |p| {
        if p.camera {
            camera[0] += 1;
            camera[1] += u64::from(p.triangles);
        } else {
            offscreen_casters += 1;
        }
        for (sum, inside) in cascades.iter_mut().zip(p.cascades) {
            if inside {
                sum[0] += 1;
                sum[1] += u64::from(p.triangles);
            }
        }
    });
    println!(
        "{}",
        serde_json::json!({
            "unique_meshes":index.unique_meshes,"unique_triangles":index.unique_triangles,
            "placements":scene.placements.len(),"placed_triangles":index.placed_triangles,
            "cells":index.cell_count(),"cell_metres":8,"camera_placements_triangles":camera,
            "cascade_placements_triangles":cascades,"offscreen_caster_candidates":offscreen_casters,
        })
    );
    Ok(())
}

fn film_rect(arg: &std::ffi::OsStr) -> PipelineResult<[u32; 4]> {
    let values: Vec<u32> = arg
        .to_str()
        .ok_or("invalid film rectangle")?
        .split(',')
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    values
        .try_into()
        .map_err(|_| "expected x,y,width,height".into())
}

fn main() -> PipelineResult<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (api, positional) = match args.as_slice() {
        [flag, api, rest @ ..] if flag == "--api" => (api.as_os_str(), rest),
        rest => (std::ffi::OsStr::new("vulkan"), rest),
    };
    BACKEND.set(select_backend(api)?).expect("single startup");
    let mut args = positional.to_vec();
    let _package = if let Some(path) = args.first() {
        let package = if path == "--package-from-env" {
            sashiko_asset::AssetPackage::from_env()?
        } else {
            sashiko_asset::AssetPackage::open(path)?
        };
        args[0] = package.root().as_os_str().to_owned();
        Some(package)
    } else {
        None
    };
    let args = args.as_slice();
    if let [
        package,
        view,
        flag,
        width,
        height,
        output,
        technique,
        rest @ ..,
    ] = args
        && flag == "--meter"
    {
        return meter::capture(
            Path::new(package),
            view.to_str().ok_or("invalid view")?,
            [
                width.to_str().ok_or("invalid width")?.parse()?,
                height.to_str().ok_or("invalid height")?.parse()?,
            ],
            Path::new(output),
            technique.to_str().ok_or("invalid technique")?,
            rest,
        );
    }
    if let [package, view, flag, recipe, rest @ ..] = args
        && (flag == "--edit-lighting" || flag == "--preview-lighting")
    {
        let export = flag == "--preview-lighting";
        if rest.len() != usize::from(export) {
            return Err(
                "expected --edit-lighting recipe.json or --preview-lighting recipe.json output.png"
                    .into(),
            );
        }
        let viewer = std::env::current_exe()?;
        let cook = viewer.with_file_name(format!(
            "sashiko-asset-cook{}",
            std::env::consts::EXE_SUFFIX
        ));
        let mut process = std::process::Command::new("python");
        process
            .arg("-c")
            .arg(include_str!("../../../../tools/editor/lighting.py"))
            .arg(&viewer)
            .arg(cook)
            .arg(package)
            .arg(recipe)
            .arg(view)
            .arg("--api")
            .arg(api);
        if export {
            process.arg("--output").arg(&rest[0]);
        }
        if !process.status()?.success() {
            return Err("lighting authoring tool failed".into());
        }
        return Ok(());
    }
    match args {
        #[cfg(feature = "scene-film")]
        [package, view, flag, samples, rect, png] if flag == "--coverage" => {
            tracing::capture(Path::new(package),view.to_str().ok_or("invalid view name")?,
                samples.to_str().ok_or("invalid sample count")?.parse()?,
                film_rect(rect)?, tracing::Output::Coverage(Path::new(png)))
        },
        #[cfg(feature = "scene-film")]
        [package, view, flag, samples, rect, exr, png] if matches!(flag.to_str(), Some("--radiance" | "--direct" | "--indirect" | "--unshadowed")) => {
            use sashiko_lighting_bake::FilmLighting;
            let lighting = match flag.to_str() {
                Some("--direct") => FilmLighting::Direct,
                Some("--indirect") => FilmLighting::Indirect,
                Some("--unshadowed") => FilmLighting::Unshadowed,
                _ => FilmLighting::Combined,
            };
            tracing::capture(Path::new(package),view.to_str().ok_or("invalid view name")?,
                samples.to_str().ok_or("invalid sample count")?.parse()?,
                film_rect(rect)?, tracing::Output::Radiance {lighting, exr: Path::new(exr), png: Path::new(png)})
        },
        [package, view, flag, samples, rect, exr, png] if flag == "--film-crop" => {
            film::capture(Path::new(package),view.to_str().ok_or("invalid view name")?,
                samples.to_str().ok_or("invalid film sample count")?.parse()?,
                Some(film_rect(rect)?),
                Path::new(exr),Path::new(png))
        },
        [package, view, flag] if flag == "--visibility" => visibility(Path::new(package), view.to_str().ok_or("invalid view name")?),
        [package, view, flag, samples, exr, png] if flag == "--film" => film::capture(
            Path::new(package), view.to_str().ok_or("invalid view name")?,
            samples.to_str().ok_or("invalid film sample count")?.parse()?, None,
            Path::new(exr), Path::new(png),
        ),
        [package, view, flag, exr, png] if flag == "--sky" => film::sky(Path::new(package),view.to_str().ok_or("invalid view name")?,Path::new(exr),Path::new(png)),
        [package, view, flag, png] if flag == "--capture" || flag == "--capture-1080p" => {
            let extent = if flag == "--capture" { [3840,2160] } else { [1920,1080] };
            capture(Path::new(package), view.to_str().ok_or("invalid view name")?, extent,
                Path::new(png), StillDisplay::Reference)
        }
        [package, view, flag, tail @ ..] if flag == "--display-capture" => {
            let (recipe, png) = match tail {
                [png] => (None, png),
                [recipe, png] => (Some(Path::new(recipe)), png),
                _ => return Err("expected --display-capture [recipe.json] output.png".into()),
            };
            capture(Path::new(package), view.to_str().ok_or("invalid view name")?, [1920,1080],
                Path::new(png), StillDisplay::Game(recipe))
        }
        [package, view, flag, path, fps] if flag == "--route-rgba" || flag == "--display-route-rgba" => {
            let output = if flag == "--display-route-rgba" { route::Output::Display } else { route::Output::Reference };
            route::record(Path::new(package), view.to_str().ok_or("invalid view name")?,
                Path::new(path), fps.to_str().ok_or("invalid frame rate")?.parse()?, output)
        }
        [package, view, flag, path, fps, technique, recipe, report]
            if flag == "--display-route" || flag == "--timing-route" => {
            let output = route::Output::Profile {
                technique: technique.to_str().ok_or("invalid technique")?,
                recipe: Path::new(recipe),
                report: Path::new(report),
                exposure: flag == "--display-route",
            };
            route::record(Path::new(package), view.to_str().ok_or("invalid view name")?,
                Path::new(path), fps.to_str().ok_or("invalid frame rate")?.parse()?, output)
        }
        #[cfg(windows)]
        [package, view, flag, route_path] if flag == "--walk-route" => window::walk(
            package.into(), view.to_str().ok_or("invalid view name")?.to_owned(), route::Route::load(Path::new(route_path))?),
        #[cfg(windows)]
        [package, view, flag, route_path, report] if flag == "--benchmark-route" => window::benchmark(
            package.into(),view.to_str().ok_or("invalid view name")?.to_owned(),
            route::Route::load(Path::new(route_path))?,report.into()),
        #[cfg(windows)]
        [package, view, flag, n] if flag == "--present-frames" => window::run(
            package.into(),
            view.to_str().ok_or("invalid view name")?.to_owned(),
            Some(
                n.to_str()
                    .ok_or("invalid frame count")?
                    .parse::<std::num::NonZeroUsize>()?
                    .get(),
            ),
        ),
        #[cfg(windows)]
        [package, view] => window::run(
            package.into(),
            view.to_str().ok_or("invalid view name")?.to_owned(),
            None,
        ),
        _ => Err(
            "usage: scene-viewer [--api vulkan|d3d12] <package> <view> [--display-capture [recipe.json] output.png | --display-route-rgba route.json fps | --display-route/--timing-route route.json fps forward|deferred recipe.json|reference report.json | --capture output.png | --capture-1080p output.png | --walk-route route.json | --benchmark-route route.json report.json | --route-rgba route.json fps | --film N linear.exr display.png | --film-crop N x,y,width,height linear.exr display.png | --sky linear.exr display.png | --visibility | --edit-lighting recipe.json | --preview-lighting recipe.json preview.png | --present-frames N]; scene-film also supports --coverage N x,y,width,height mask.png and --radiance N x,y,width,height linear.exr display.png"
                .into(),
        ),
    }
}
