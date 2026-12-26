//! Production window. Scripted checks and lab-specific cameras live in verification.
use super::{Args, lab};
use controls::Controls;
use geometry::Geometry;
use sashiko::{audio::ambience, terrain::TerrainDetail};
use sashiko::{
    environment::Environment,
    landscape::render::{
        self as camera, Lens, Light, TerrainRenderer, TerrainScene, TerrainSettings, geometry,
        textures,
    },
    math::Vec3,
    window::{KeyCode, WindowControls, WindowHost},
};
use sashiko_renderer_pbr::Frame;
use sashiko_renderer_pbr::{
    PipelineResult as Result, WindowRenderer,
    core::runtime::RuntimeConfig,
    ddgi::WindowProbes,
    passes::output::{OutputFragment, SdrOutput},
    pipeline::SceneAssets,
};
use sashiko_world_cook::terrain::{TerrainCook, TerrainDocument};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
#[path = "controls.rs"]
mod controls;
#[path = "studio.rs"]
mod studio;
#[path = "transaction.rs"]
mod transaction;
const WAIT: Duration = Duration::from_secs(60);
#[derive(clap::Args)]
pub(super) struct Options {
    #[arg(long)]
    vulkan: bool,
    #[arg(long)]
    ddgi: bool,
    #[arg(long)]
    mute: bool,
    #[arg(long)]
    bare_ground: bool,
    #[arg(long)]
    night: bool,
    #[arg(long)]
    downpour: bool,
    #[arg(long)]
    camera: Option<usize>,
    #[arg(long, default_value_t = 1280)]
    width: u32,
    #[arg(long, default_value = "system")]
    frame_thread: String,
    #[arg(long)]
    frames: Option<u32>,
}
struct Stage {
    rt: TerrainRenderer,
    map_root: PathBuf,
    feet: Vec3,
    previous_bed: Option<(TerrainCook, lab::Ground)>,
    cook: Option<TerrainCook>,
    env: Environment,
    panel: Option<studio::Panel>,
}
pub(super) fn run(args: Args, source: TerrainDocument) -> Result<()> {
    let assets = args.assets.as_deref().ok_or("required --assets DIR")?;
    let folder = args
        .workspace
        .as_deref()
        .ok_or("required --workspace DIR")?;
    let options = &args.options;
    let mut policy = sashiko::window::FrameThread::default();
    policy.set(serde_json::from_value(serde_json::json!(
        options.frame_thread
    ))?)?;
    let backend = if options.vulkan {
        RuntimeConfig::Vulkan(sashiko_renderer_pbr::core::runtime::VulkanConfig {
            window_ray_query: true,
            ..Default::default()
        })
    } else {
        RuntimeConfig::D3D12(Default::default())
    };
    let light = if options.ddgi || args.scene.as_deref() == Some("terrain-rain-gi") {
        Light::Dynamic
    } else {
        Light::Ibl
    };
    studio::run(assets, backend, light, options, folder, source)
}
fn camera_at(n: usize, ground: &lab::Ground) -> Lens {
    let grid = ground.detail.base().grid();
    let [x, z] = ground.scene.spawn(grid);
    let y = ground.detail.height([x, z]).unwrap_or_default();
    if let Some(c) = ground.scene.cameras.get(n) {
        return Lens::look(c.eye, c.target);
    }
    let [a, b] = grid.bounds();
    let size = (b[0] - a[0]).min(b[1] - a[1]);
    let [dx, dy, dz] = match n {
        1 => [0., size * 0.33, size * 0.22],
        2 => [1., 1.6, 2.],
        3 => [-4., 2., -1.],
        4 => [0., 8., 1.],
        5 => [size * 0.2, size * 0.65, size * 0.2],
        _ => [0., 3.9, 6.],
    };
    Lens::look([x + dx, y + dy, z + dz], [x, y, z - 1.])
}
fn open(
    assets: &Path,
    backend: RuntimeConfig,
    light: Light,
    options: &Options,
    cook: TerrainCook,
    env: Environment,
) -> Result<(WindowHost<Controls>, WindowRenderer, Stage)> {
    let ground = lab::prepare(&cook)?;
    let feet = ground.feet(ground.scene.spawn(ground.detail.base().grid()))?;
    let lens = camera_at(options.camera.unwrap_or(0), &ground);
    let models = if options.bare_ground {
        None
    } else {
        Some(geometry::Models::project(&ground, assets, None)?)
    };
    let extent = studio::extent(options.width)?;
    let host = WindowHost::open(
        "Sashiko • Terrain Editor",
        extent,
        Controls {
            interactive: true,
            ..Default::default()
        },
        WAIT,
    )?;
    let window = host.window();
    window.set_resizable(false);
    let fmt = backend.shader_format();
    let shaders = assets.join("shaders");
    let root = shaders.join(fmt.asset_directory());
    let read = |name: &str| -> Result<Vec<u8>> {
        let path = root.join(format!("{name}.{}", fmt.extension()));
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()).into())
    };
    let overlay = {
        let output = SdrOutput::display(false);
        use sashiko_renderer_pbr::canvas::{CanvasFragment, FrameCanvas};
        let ui = sashiko_ui_renderer::surface::native_program(
            fmt,
            false,
            &read(OutputFragment::Sdr(output).module())?,
            studio::LIMIT,
        )?;
        let canvas = FrameCanvas::import(
            fmt,
            Some(&read(CanvasFragment::Image.module())?),
            Some(&read(CanvasFragment::Fill.module())?),
        )?;
        Some(canvas.with_surface(ui))
    };

    let snapshot = env.snapshot(Default::default());
    let water = lab::water(&cook, &ground)?;
    let settings = TerrainSettings {
        extent,
        light,
        overlay,
        audio: !options.mute,
        ..Default::default()
    };
    let (renderer, rt) = TerrainRenderer::open(
        window,
        assets,
        backend,
        settings,
        TerrainScene {
            package: None,
            ground,
            water,
            lens,
            snapshot,
            models,
        },
    )?;
    Ok((
        host,
        renderer,
        Stage {
            rt,
            map_root: assets.to_owned(),
            feet,
            previous_bed: None,
            cook: Some(cook),
            env,
            panel: Some(studio::Panel::new()?),
        },
    ))
}
