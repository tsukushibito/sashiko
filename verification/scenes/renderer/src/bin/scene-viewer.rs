use sashiko_asset_renderer::scene::SceneLoad;
use sashiko_asset_renderer::scene::{RenderCamera, RenderSettings};
use sashiko_renderer_pbr::model::MaterialLodMode;
use sashiko_renderer_pbr::{PipelineResult, core::runtime::RuntimeConfig, techniques::Technique};
use setup::Display;

#[derive(Clone, Copy)]
struct Viewer {
    backend: RuntimeConfig,
    material_lod: MaterialLodMode,
}
use std::{fs::File, io::BufWriter, path::Path, time::Duration};

#[cfg(all(windows, any(feature = "vulkan", feature = "d3d12")))]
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

#[path = "shared/backend.rs"]
mod backend;

#[path = "scene_viewer/setup.rs"]
mod setup;

fn capture(
    viewer: Viewer,
    package: &Path,
    view: &str,
    extent: [u32; 2],
    output: &Path,
    display: Display<'_>,
    technique: Option<Technique>,
) -> PipelineResult<()> {
    let load = SceneLoad::open(package, view, extent)?;
    let camera = load.camera();
    let (mut scene, mut renderer) = setup::headless(viewer, package, load, display, technique)?;
    let mut surface_bytes = 0_u64;
    let mut bc6h_pages = 0;
    for image in scene.surface_lightmap_images() {
        surface_bytes += image.byte_len().ok_or("invalid lightmap image extent")?;
        bc6h_pages +=
            usize::from(image.format == sashiko_renderer_pbr::core::ImageFormat::Bc6hRgbUfloat);
    }
    eprintln!("Surface lightmap images: {surface_bytes} bytes, {bc6h_pages} BC6H pages");
    let pose = scene.named_view();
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
    scene.select_lods(&pose, &camera);
    eprintln!(
        "Material LOD {:?} {:?}",
        viewer.material_lod,
        scene.material_lod_stats()
    );
    let mut frame = renderer.begin_frame()?;
    setup::draw(&scene, &mut frame)?;
    let ticket = frame.capture_with_exposure()?;
    let mut rgba = vec![0; extent[0] as usize * extent[1] as usize * 4];
    if !renderer.read_capture(&ticket, &mut rgba, Duration::from_secs(120))? {
        return Err("scene capture timed out".into());
    }
    if let Some(exposure) = renderer.last_capture_exposure() {
        write_display_settings(output, exposure)?;
    }
    setup::finish(scene, renderer.into_runtime()?)?;
    write_capture(File::create(output)?, extent, &rgba)
}

fn write_display_settings(
    path: &Path,
    exposure: sashiko_renderer_pbr::DisplayExposure,
) -> PipelineResult<()> {
    use sashiko_renderer_pbr::passes::output::{ExposureMode, ToneCurve};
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
    use sashiko_asset::{ObjectStore, scene::ScenePackage};
    use sashiko_asset_renderer::scene::SceneSpatialIndex;
    let scene = ScenePackage::open(package)?;
    let index = SceneSpatialIndex::new(&scene, &ObjectStore::new(package), 8.)?;
    let pose = scene.view(name)?.camera([3840, 2160], [0.02, 1500.])?;
    let s = &scene.settings;
    // Count directional candidates even for an IBL-only authoring recipe, so
    // switching the sun on can be compared with exactly the same spatial bins.
    let view = pose
        .camera
        .culling(index.bounds(), s.sun()?, Some(s.shadow_settings()))?;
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

fn parse_technique(arg: &std::ffi::OsStr) -> PipelineResult<Technique> {
    Ok(arg.to_str().ok_or("invalid technique name")?.parse()?)
}

fn main() -> PipelineResult<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (api, positional) = match args.as_slice() {
        [flag, api, rest @ ..] if flag == "--api" => (api.as_os_str(), rest),
        rest => (std::ffi::OsStr::new(backend::DEFAULT), rest),
    };
    let api = backend::select(api)?;
    let mut positional = positional;
    let mut technique = None;
    let mut material_lod = None;
    while let [flag, rest @ ..] = positional {
        if flag != "--technique" && flag != "--material-lod" {
            break;
        }
        let [value, tail @ ..] = rest else {
            return Err("missing rendering option value".into());
        };
        if flag == "--technique" && technique.is_none() {
            technique = Some(parse_technique(value)?);
        } else if flag == "--material-lod" && material_lod.is_none() {
            material_lod = Some(value.to_str().ok_or("invalid material LOD")?.parse()?);
        } else {
            return Err("duplicate rendering option".into());
        }
        positional = tail;
    }
    if positional.len() > 2 && (technique.is_some() || material_lod.is_some()) {
        match positional[2].to_str() {
            Some("--present-frames" | "--walk-route" | "--benchmark-route" | "--capture" | "--capture-1080p" | "--display-capture" | "--route-rgba" | "--display-route-rgba") => {}
            Some("--meter" | "--timing-route" | "--display-route") if technique.is_none() => {}
            _ => return Err("rendering overrides require a real-time view. Use the positional technique for metering and timing routes.".into()),
        }
    }
    let viewer = Viewer {
        backend: api,
        material_lod: material_lod.unwrap_or_default(),
    };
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
            viewer,
            Path::new(package),
            view.to_str().ok_or("invalid view")?,
            [
                width.to_str().ok_or("invalid width")?.parse()?,
                height.to_str().ok_or("invalid height")?.parse()?,
            ],
            Path::new(output),
            parse_technique(technique)?,
            rest,
        );
    }
    match args {
        #[cfg(feature = "scene-film")]
        [package, view, flag, samples, rect, png] if flag == "--coverage" => {
            tracing::capture(api, Path::new(package),view.to_str().ok_or("invalid view name")?,
                samples.to_str().ok_or("invalid sample count")?.parse()?,
                film_rect(rect)?, tracing::Output::Coverage(Path::new(png)))
        },
        #[cfg(feature = "scene-film")]
        [package, view, flag, samples, rect, exr, png] if matches!(flag.to_str(), Some("--radiance" | "--direct" | "--indirect" | "--unshadowed")) => {
            use sashiko_lighting::FilmLighting;
            let lighting = match flag.to_str() {
                Some("--direct") => FilmLighting::Direct,
                Some("--indirect") => FilmLighting::Indirect,
                Some("--unshadowed") => FilmLighting::Unshadowed,
                _ => FilmLighting::Combined,
            };
            tracing::capture(api, Path::new(package),view.to_str().ok_or("invalid view name")?,
                samples.to_str().ok_or("invalid sample count")?.parse()?,
                film_rect(rect)?, tracing::Output::Radiance {lighting, exr: Path::new(exr), png: Path::new(png)})
        },
        [package, view, flag, samples, rect, exr, png] if flag == "--film-crop" => {
            film::capture(api, Path::new(package),view.to_str().ok_or("invalid view name")?,
                samples.to_str().ok_or("invalid film sample count")?.parse()?,
                Some(film_rect(rect)?),
                Path::new(exr),Path::new(png))
        },
        [package, view, flag] if flag == "--visibility" => visibility(Path::new(package), view.to_str().ok_or("invalid view name")?),
        [package, view, flag, samples, exr, png] if flag == "--film" => film::capture(
            api, Path::new(package), view.to_str().ok_or("invalid view name")?,
            samples.to_str().ok_or("invalid film sample count")?.parse()?, None,
            Path::new(exr), Path::new(png),
        ),
        [package, view, flag, exr, png] if flag == "--sky" => film::sky(Path::new(package),view.to_str().ok_or("invalid view name")?,Path::new(exr),Path::new(png)),
        [package, view, flag, png] if flag == "--capture" || flag == "--capture-1080p" => {
            let extent = if flag == "--capture" { [3840,2160] } else { [1920,1080] };
            capture(viewer, Path::new(package), view.to_str().ok_or("invalid view name")?, extent,
                Path::new(png), Display::Reference, technique)
        }
        [package, view, flag, tail @ ..] if flag == "--display-capture" => {
            let (recipe, png) = match tail {
                [png] => (None, png),
                [recipe, png] => (Some(Path::new(recipe)), png),
                _ => return Err("expected --display-capture [recipe.json] output.png".into()),
            };
            capture(viewer, Path::new(package), view.to_str().ok_or("invalid view name")?, [1920,1080],
                Path::new(png), Display::Game(recipe), technique)
        }
        [package, view, flag, path, fps] if flag == "--route-rgba" || flag == "--display-route-rgba" => {
            let output = if flag == "--display-route-rgba" { route::Output::Display(technique) } else { route::Output::Reference(technique) };
            route::record(viewer, Path::new(package), view.to_str().ok_or("invalid view name")?,
                Path::new(path), fps.to_str().ok_or("invalid frame rate")?.parse()?, output)
        }
        [package, view, flag, path, fps, technique, recipe, report]
            if flag == "--display-route" || flag == "--timing-route" => {
            let output = route::Output::Profile {
                technique: parse_technique(technique)?,
                recipe: Path::new(recipe),
                report: Path::new(report),
                exposure: flag == "--display-route",
            };
            route::record(viewer, Path::new(package), view.to_str().ok_or("invalid view name")?,
                Path::new(path), fps.to_str().ok_or("invalid frame rate")?.parse()?, output)
        }
        #[cfg(all(windows, any(feature = "vulkan", feature = "d3d12")))]
        [package, view, flag, route_path] if flag == "--walk-route" => window::walk(
            viewer,
            technique.unwrap_or_default(),
            package.into(), view.to_str().ok_or("invalid view name")?.to_owned(), route::Route::load(Path::new(route_path))?),
        #[cfg(all(windows, any(feature = "vulkan", feature = "d3d12")))]
        [package, view, flag, route_path, report] if flag == "--benchmark-route" => window::benchmark(
            viewer,
            technique.unwrap_or_default(),
            package.into(),view.to_str().ok_or("invalid view name")?.to_owned(),
            route::Route::load(Path::new(route_path))?,report.into()),
        #[cfg(all(windows, any(feature = "vulkan", feature = "d3d12")))]
        [package, view, flag, n] if flag == "--present-frames" => window::run(
            viewer,
            technique.unwrap_or_default(),
            package.into(),
            view.to_str().ok_or("invalid view name")?.to_owned(),
            Some(
                n.to_str()
                    .ok_or("invalid frame count")?
                    .parse::<std::num::NonZeroUsize>()?
                    .get(),
            ),
        ),
        #[cfg(all(windows, any(feature = "vulkan", feature = "d3d12")))]
        [package, view] => window::run(
            viewer,
            technique.unwrap_or_default(),
            package.into(),
            view.to_str().ok_or("invalid view name")?.to_owned(),
            None,
        ),
        _ => Err(
            "usage: scene-viewer [--api vulkan|d3d12] [--material-lod auto|full|distant] [--technique forward-plus|visibility-buffer] <package> <view> [--display-capture [recipe.json] output.png | --display-route-rgba route.json fps | --display-route/--timing-route route.json fps forward-plus|visibility-buffer recipe.json|reference report.json | --capture output.png | --capture-1080p output.png | --walk-route route.json | --benchmark-route route.json report.json | --route-rgba route.json fps | --film N linear.exr display.png | --film-crop N x,y,width,height linear.exr display.png | --sky linear.exr display.png | --visibility | --present-frames N]; scene-film also supports --coverage N x,y,width,height mask.png and --radiance N x,y,width,height linear.exr display.png"
                .into(),
        ),
    }
}
