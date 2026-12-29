use sashiko::window::{KeyCode, WindowControls, WindowHost};
use sashiko_renderer_pbr::{
    CapturePlane, Frame, PipelineResult as Result, WindowRenderer,
    core::runtime::RuntimeConfig,
    ddgi::WindowProbes,
    passes::{
        output::{OutputFragment, SdrOutput},
        water::WaterView,
    },
    pbr::{LocalLight, PointLight},
    pipeline::SceneAssets,
};
#[cfg(test)]
use sashiko_renderer_pbr::{material::graph as ir, pbr::Bounds};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{
    Args,
    lab::{self, Ground, Scene},
};
use camera::Lens;
use geometry::{Geometry, Models};
use sashiko::{
    environment::Environment,
    math::{Vec2, Vec3},
    terrain::TerrainDetail,
};
use sashiko_world_cook::terrain::TerrainCook;
#[path = "../../support/ambience.rs"]
mod ambience;
mod camera;
mod capture;
#[cfg(test)]
#[path = "desktop/geometry.rs"]
mod geometry_tests;
mod pine;
#[path = "../../support/profile.rs"]
mod profile;
mod route;
mod satoyama;
use route::WideRoute;
#[path = "../../support/quality.rs"]
mod support;
#[cfg(test)]
#[path = "desktop/textures.rs"]
mod texture_tests;
use camera::{GrassRoute, Presets};
use sashiko::landscape::render::{
    Light, ShadowQuality, TerrainRenderer, TerrainScene, TerrainSettings, geometry, textures,
};

const WAIT: Duration = Duration::from_secs(if cfg!(feature = "development-validation") {
    300
} else {
    60
});

#[derive(Clone, Copy, Debug, PartialEq, clap::ValueEnum)]
enum Shadows {
    Vsm,
    Off,
}

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
enum ShadowBudget {
    Standard,
    Lightweight,
}

#[derive(clap::Args)]
#[command(group = clap::ArgGroup::new("water_camera").args(["survey", "satoyama"]))]
#[command(group = clap::ArgGroup::new("solar_clock").args(["shots", "satoyama"]).multiple(true))]
#[command(group = clap::ArgGroup::new("cloud_setting").args(["dry", "satoyama"]).multiple(true))]
pub(super) struct Options {
    /// Skip the logo and show loading progress immediately.
    #[arg(long)]
    no_splash: bool,
    #[arg(skip)]
    pub(super) startup: Option<sashiko::window::Startup>,
    #[arg(long)]
    vulkan: bool,
    /// Show and request focus once after loading. Frame diagnostics still measure actual focus.
    #[arg(long, requires = "frames")]
    foreground: bool,
    #[arg(skip)]
    initial: Option<sashiko_world_cook::terrain::TerrainDocument>,
    /// Inspect the fixed, open-grown red pine plot. Omit shots and frames for free flight.
    #[arg(long, value_enum, group="weather_route", conflicts_with_all=["grass_route","grass_demo","camera","bare_ground","visual_qa","studio_check","workspace","atlas","source","night","downpour","terrain_only"])]
    pine: Option<pine::View>,
    /// Walk or photograph the mixed woodland. Supply --source to use an edited copy.
    #[arg(long,value_enum,group="weather_route",conflicts_with_all=["grass_route","grass_demo","camera","bare_ground","visual_qa","studio_check","workspace","atlas","night","downpour","terrain_only"])]
    satoyama: Option<satoyama::View>,
    /// Compare identical grass and lighting without trees, with cards, or with GPU foliage and optional close bark.
    #[arg(long, value_enum, requires = "pine")]
    pine_mode: Option<pine::Mode>,
    /// Exercise free flight, bark and needle comparisons, then exit.
    #[arg(long, requires="pine",conflicts_with_all=["pine_mode","shots","frames"])]
    pine_check: bool,
    /// Exercise the woodland and available valley cameras, detail changes and free flight.
    #[arg(long,requires="satoyama",conflicts_with_all=["shots","frames"])]
    satoyama_check: bool,
    #[arg(long)]
    no_ssr: bool,
    /// Omit the full moon from both lighting and sky. Same exposure limit.
    #[arg(long)]
    moonless: bool,
    /// Start at 22:00 in clear weather, looking along the stream unless --camera is set.
    #[arg(long, conflicts_with_all = ["shots", "frames", "visual_qa"])]
    night: bool,
    #[arg(long)]
    mute: bool,
    #[arg(long, group = "capture_output")]
    shots: Option<PathBuf>,
    /// Capture every scene or studio frame, including all 120 updates after --settle-at.
    #[arg(long, requires = "capture_output")]
    all_frames: bool,
    /// Run the native editing workflow in a new, isolated workspace.
    #[arg(long, group = "capture_output", conflicts_with_all = ["visual_qa", "frames", "workspace"])]
    studio_check: Option<PathBuf>,
    /// Test editing and republishing outcrops in an isolated valley case.
    #[arg(long, requires = "studio_check", conflicts_with = "edit_samples")]
    rock_edits: bool,
    /// Repeat a raise, grass paint and their undos instead of the full studio workflow.
    #[arg(long, requires = "studio_check", conflicts_with = "all_frames", value_parser = clap::value_parser!(u32).range(1..=200))]
    edit_samples: Option<u32>,
    /// Move each repeat to a different point on the road before undoing it.
    #[arg(long, requires = "edit_samples")]
    vary_brush: bool,
    /// Window width (16:9). Defaults to 1920 for frame profiling and 1280 for editing and shots.
    #[arg(long)]
    width: Option<u32>,
    /// Presets 18 (plumes) and 20 (verge shadow) open a new interactive case at 15:10.
    #[arg(long)]
    camera: Option<usize>,
    #[arg(long)]
    indirect: bool,
    /// Isolate the grid's raster passes, keeping weather and GI updates intact.
    #[arg(long, requires = "frames")]
    terrain_only: bool,
    /// Compose static ground cover on the GPU at this many texels per metre.
    #[arg(long,value_name="TEXELS_PER_METRE",value_parser=clap::value_parser!(u32).range(1..),conflicts_with="studio_check")]
    ground_vt: Option<u32>,
    /// Stream 64 m ground inputs from a content-addressed directory.
    #[arg(long, requires = "ground_vt", conflicts_with = "ground_hybrid")]
    ground_source_cache: Option<PathBuf>,
    /// Open a published sector atlas. Use the source document only for layout and palette.
    #[arg(long,requires="ground_source_cache",conflicts_with_all=["studio_check","ground_style","visual_qa","workspace"])]
    atlas: Option<PathBuf>,
    /// Stream the 50 cm surface and rock meshes of this solved landscape.
    #[arg(long,requires_all=["satoyama","source"], conflicts_with_all=["atlas","ground_source_cache","ground_hybrid"])]
    landscape_sectors: Option<PathBuf>,
    /// Evaluate the finest visible ground material directly, transitioning to VT.
    #[arg(long, requires = "ground_vt")]
    ground_hybrid: bool,
    /// Inspect the terrain, river and pools without props or their GI proxies.
    #[arg(long, conflicts_with = "terrain_only")]
    bare_ground: bool,
    /// Keep the same props and lighting but omit all grass stand levels.
    #[arg(long, conflicts_with = "bare_ground")]
    without_grass: bool,
    /// Select the primary silvergrass stand for a new workspace or capture.
    /// Stage both seasonal stands plus turf and cogon in assets/plants.
    #[arg(long, value_parser = ["summer", "autumn"], conflicts_with_all = ["bare_ground", "without_grass", "terrain_only"])]
    susuki: Option<String>,
    /// Repeat the diagonal grass route, follow the verge, or inspect a transition.
    #[arg(long, value_enum, num_args=0..=1, default_missing_value="diagonal", conflicts_with_all=["camera","survey"])]
    grass_route: Option<GrassRoute>,
    /// Extend the ground-relative route. With no name, repeat the diagonal sweep.
    #[arg(long, value_enum, num_args=0..=1, default_missing_value="sweep",
          requires = "grass_route", conflicts_with = "grass_demo", group = "weather_route")]
    wide_route: Option<WideRoute>,
    /// End the route on this shot and render 120 more frames with frozen weather and camera.
    #[arg(long, requires_all = ["shots", "grass_route"], conflicts_with_all = ["grass_demo","still"], value_parser=clap::value_parser!(u32).range(1..))]
    settle_at: Option<u32>,
    /// Observe two crossings through the meadow followed by recovery.
    #[arg(long,conflicts_with_all=["camera","survey","studio_check"])]
    grass_demo: bool,
    /// Force one mesh level within the closest two metres for a diagnostic capture.
    #[arg(long,requires="shots",value_parser=clap::value_parser!(u8).range(0..5),conflicts_with_all=["without_grass","bare_ground"])]
    grass_level: Option<u8>,
    /// Seed a new comparison workspace or survey. Never overwrites an existing case.
    #[arg(long, value_parser=["meadow","green","dry","moss","litter","strip"],requires="bare_ground",conflicts_with_all=["studio_check","visual_qa"])]
    ground_style: Option<String>,
    /// Repeatable ground comparison with light-based exposure and a fixed camera path.
    #[arg(
        long,
        value_enum,
        requires = "bare_ground",
        conflicts_with = "camera",
        group = "weather_route"
    )]
    survey: Option<camera::Survey>,
    /// Force one prepared silhouette in a survey without changing the physics or probe proxies.
    #[arg(long, requires = "survey", value_parser = clap::value_parser!(u8).range(0..=3))]
    rock_lod: Option<u8>,
    /// Use the studio meter and record the completed EV instead of metering the light.
    #[arg(long, requires = "survey")]
    auto_exposure: bool,
    /// Meter the same neutral surface under the sky, independent of frame contents.
    #[arg(long, requires = "shots", conflicts_with = "auto_exposure")]
    sky_exposure: bool,
    /// Inspect one water channel during a survey or a Satoyama visit.
    #[arg(long, requires = "water_camera", value_enum)]
    water_view: Option<WaterChannel>,
    /// Hold dry weather during capture, including on a GI route.
    #[arg(long, requires = "shots")]
    dry: bool,
    /// Set cloud cover in percent for a dry capture or a Satoyama view.
    #[arg(long, requires = "cloud_setting", value_parser = clap::value_parser!(u8).range(0..=100))]
    cloud_cover: Option<u8>,
    /// Hold rainfall and cloud cover constant for a survey or wide route.
    #[arg(long, requires="weather_route", conflicts_with="dry",value_parser=clap::value_parser!(u8).range(0..=90))]
    rain_mm_h: Option<u8>,
    #[arg(long,requires="rain_mm_h",value_parser=clap::value_parser!(u8).range(0..=15))]
    wind_mps: Option<u8>,
    /// Presentation frequency for a fixed-rate survey. Rain ticks stay at 60 Hz.
    #[arg(long,requires_all=["rain_mm_h","survey","shots"],value_parser=["30","60","120"])]
    rain_hz: Option<String>,
    /// Launch the interactive editor in heavy rain.
    #[arg(long,conflicts_with_all=["shots","visual_qa","frames","studio_check"])]
    downpour: bool,
    /// Set solar time in minutes after midnight for captures or Satoyama.
    #[arg(long, requires = "solar_clock", value_parser = clap::value_parser!(u16).range(0..1440))]
    sun_minute: Option<u16>,
    /// Compare real sun shadows under identical lighting. Only for ground surveys.
    #[arg(long, requires = "survey", value_enum)]
    shadows: Option<Shadows>,
    /// VSM quality. Satoyama defaults to lightweight and other scenes to standard.
    #[arg(long, value_enum)]
    shadow_quality: Option<ShadowBudget>,
    /// Follow the camera with a warm point light for foliage and shadow QA.
    #[arg(long)]
    local_light: bool,
    /// Override just the VSM level offset. Zero restores the finest default grid.
    #[arg(long, allow_negative_numbers = true, value_parser = clap::value_parser!(i8).range(-7..=7))]
    virtual_lod_bias: Option<i8>,
    /// Capture a settled dry frame or one frame after two seconds of steady weather.
    #[arg(long, requires = "shots", conflicts_with_all = ["all_frames", "grass_demo"])]
    still: bool,
    #[arg(long, requires = "inspect_stdio", conflicts_with = "scene")]
    visual_qa: Option<PathBuf>,
    #[arg(long, requires = "visual_qa")]
    inspect_stdio: bool,
    #[command(flatten)]
    profile: profile::Options,
}
#[path = "../../../../tools/sashiko-terrain-editor/src/controls.rs"]
mod controls;
mod studio;
#[cfg(test)]
mod tests;
#[path = "../../../../tools/sashiko-terrain-editor/src/transaction.rs"]
mod transaction;
use controls::Controls;

trait Lighting {
    fn for_scene(scene: Scene) -> Self;
}
impl Lighting for Light {
    fn for_scene(scene: Scene) -> Self {
        match scene {
            Scene::Gi => Self::Dynamic,
            Scene::Fixed => Self::Fixed,
            _ => Self::Ibl,
        }
    }
}

impl Options {
    fn shadow_budget(&self) -> Option<ShadowQuality> {
        if self.shadows == Some(Shadows::Off) {
            return None;
        }
        Some(match self.shadow_quality {
            Some(ShadowBudget::Lightweight) => ShadowQuality::Lightweight,
            Some(ShadowBudget::Standard) => ShadowQuality::Standard,
            None if self.satoyama.is_some() => ShadowQuality::Lightweight,
            None => ShadowQuality::Standard,
        })
    }

    pub(super) fn begin(&self) -> Result<Option<sashiko::window::Startup>> {
        use sashiko::window::{LoadingScreen, Startup, StartupOptions};
        if self.shots.is_some()
            || self.profile.frames.is_some()
            || self.visual_qa.is_some()
            || self.studio_check.is_some()
            || self.pine_check
            || self.satoyama_check
        {
            return Ok(None);
        }
        let startup = Startup::begin(
            "Sashiko • Terrain Lab",
            self.extent()?,
            StartupOptions {
                intro: !self.no_splash,
                sound: !self.mute,
                skippable: true,
                loading: LoadingScreen {
                    title: "Terrain Lab",
                    background: 0x091824,
                    accent: 0xff7540,
                },
            },
        )?;
        startup.stage("地形データを読み込んでいます")?;
        Ok(Some(startup))
    }
}

pub(super) fn run(
    mut args: Args,
    source: Option<sashiko_world_cook::terrain::TerrainDocument>,
) -> Result<()> {
    args.options.initial = source;
    if let Some(view) = args.options.satoyama {
        if args.options.initial.is_none() {
            args.options.initial = Some(if view.valley() {
                lab::satoyama::valley::document()?
            } else {
                lab::satoyama::document()?
            });
        }
        let doc = args
            .options
            .initial
            .as_ref()
            .ok_or("missing woodland source")?;
        if doc.scene.woodland.is_empty() {
            return Err("--satoyama requires a woodland document".into());
        }
        if view.valley() && lab::satoyama::valley::views(&doc.scene).is_none() {
            return Err("use satoyama-source --valley for valley cameras".into());
        }
        args.options.pine = Some(pine::View::Woodland(view));
        args.options
            .sun_minute
            .get_or_insert(doc.scene.daylight.map_or(552, |d| d.minute));
        args.options.rain_mm_h.get_or_insert(0);
        args.options.ground_vt.get_or_insert(960);
    }
    let assets = args.assets.as_deref().ok_or("required --assets DIR")?;
    if args.options.pine.is_some()
        && args.options.satoyama.is_none()
        && !args.options.dry
        && *args.options.rain_mm_h.get_or_insert(0) == 0
    {
        // Match the meadow reference capture in the interactive viewer.
        args.options.sun_minute.get_or_insert(926);
        args.options.cloud_cover.get_or_insert(40);
    }
    let options = &args.options;
    let scene = Scene::parse(args.scene.as_deref().unwrap_or("terrain-rain"))?;
    if options.pine.is_some() && !scene.storm() {
        return Err("--pine needs a water or rain scene".into());
    }
    if options.atlas.is_some()
        && (options.shots.is_none() && options.profile.frames.is_none()
            || matches!(scene, Scene::Edit | Scene::Erosion)
            || options.ground_vt != Some(960))
    {
        return Err("--atlas requires a static capture or profile with --ground-vt 960".into());
    }
    let backend = if options.vulkan {
        RuntimeConfig::Vulkan(sashiko_renderer_pbr::core::runtime::VulkanConfig {
            window_ray_query: Light::for_scene(scene) != Light::Ibl
                || (options.shots.is_none() && options.profile.frames.is_none()),
            ..Default::default()
        })
    } else {
        RuntimeConfig::D3D12(Default::default())
    };
    if options.ground_style.is_some() && options.shots.is_none() && args.workspace.is_none() {
        return Err("select a separate --workspace for the comparison strip".into());
    }
    if let Some(root) = &options.visual_qa {
        return capture::qa(root, assets, backend, options);
    }
    if options.survey.is_some()
        && (!scene.storm() || (options.shots.is_none() && options.profile.frames.is_none()))
    {
        return Err("ground survey needs a water or rain route with --shots or --frames".into());
    }
    if options.still && !options.dry && options.rain_mm_h.is_none() {
        return Err("--still requires --dry or --rain-mm-h".into());
    }
    if let Some(folder) = &options.shots {
        return capture::shots(folder, assets, backend, scene, options);
    }
    if options.profile.frames.is_some() {
        let extent = options.extent()?;
        return profile::run(
            &options.profile,
            extent,
            !matches!(scene, Scene::Edit | Scene::Erosion),
            |stage, renderer| stage.rt.drain_ground_pages(renderer),
            || open(assets, backend, scene, extent, false, options, None),
        );
    }
    // Keep the thread preference alive for either interactive viewer.
    // The timed loop applies and reports its own policy above.
    let mut policy = sashiko::window::FrameThread::default();
    let status = policy.set(serde_json::from_value(serde_json::json!(
        &options.profile.frame_thread
    ))?)?;
    if let Some(reason) = status.fallback {
        eprintln!("Frame thread: {reason}");
    }
    if options.pine.is_some() {
        return pine::run(assets, backend, scene, options);
    }
    studio::run(assets, backend, scene, options, args.workspace.as_deref())
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum WaterChannel {
    Depth,
    Moisture,
    Film,
    Turbidity,
    Reflection,
    Transmission,
    Refraction,
    Shore,
    Contact,
}
impl From<WaterChannel> for WaterView {
    fn from(c: WaterChannel) -> Self {
        match c {
            WaterChannel::Depth => Self::Depth,
            WaterChannel::Moisture => Self::Moisture,
            WaterChannel::Film => Self::Film,
            WaterChannel::Turbidity => Self::Turbidity,
            WaterChannel::Reflection => Self::Reflection,
            WaterChannel::Transmission => Self::Transmission,
            WaterChannel::Refraction => Self::Refraction,
            WaterChannel::Shore => Self::Shore,
            WaterChannel::Contact => Self::Contact,
        }
    }
}
#[cfg(test)]
const MAX_EXPOSURE_EV: f32 = 4.;

fn lantern(lens: Lens) -> Result<LocalLight> {
    let [right, _, forward] = lens.axes();
    let at = lens.eye + right * 0.34 + forward * 0.32 - Vec3::new(0., 0.18, 0.);
    Ok(LocalLight::Point(PointLight::from_candela(
        at.to_array(),
        5.,
        [1., 0.48, 0.18],
        80.,
    )?))
}

struct Stage {
    rt: TerrainRenderer,
    map_root: PathBuf,
    scene: Scene,
    choice: Option<usize>,
    grass_route: Option<GrassRoute>,
    wide_route: Option<WideRoute>,
    grass_demo: bool,
    pine: Option<pine::View>,
    free: Option<Lens>,
    survey: Option<camera::Survey>,
    sun_minute: Option<u16>,
    steady: bool,
    feet: Vec3,
    previous_bed: Option<(TerrainCook, lab::Ground)>,
    cook: Option<TerrainCook>,
    base: Option<TerrainCook>,
    env: Environment,
    panel: Option<studio::Panel>,
}
impl std::ops::Deref for Stage {
    type Target = TerrainRenderer;
    fn deref(&self) -> &TerrainRenderer {
        &self.rt
    }
}
impl std::ops::DerefMut for Stage {
    fn deref_mut(&mut self) -> &mut TerrainRenderer {
        &mut self.rt
    }
}
fn open(
    assets: &Path,
    backend: RuntimeConfig,
    scene: Scene,
    extent: [u32; 2],
    quality: bool,
    options: &Options,
    source: Option<TerrainCook>,
) -> Result<(WindowHost<Controls>, WindowRenderer, Stage)> {
    let interactive = source.is_some();
    if options
        .grass_route
        .is_some_and(|r| r != GrassRoute::Diagonal)
        && (options.wide_route.is_some() || options.grass_demo || interactive)
    {
        return Err("the selected grass route requires a standalone capture or profile".into());
    }
    let light = Light::for_scene(scene);
    if options.ground_vt.is_some() && (interactive || matches!(scene, Scene::Edit | Scene::Erosion))
    {
        return Err(
            "--ground-vt requires a static terrain scene and shots, QA or a profile".into(),
        );
    }
    if let Some(startup) = &options.startup {
        startup.stage("地形を生成しています")?;
    }
    let (base, cook, mut ground) = if let Some(root) = &options.atlas {
        let atlas = sashiko::landscape::TerrainAtlas::open(root)?;
        let mut doc = options.document();
        if options.bare_ground || options.without_grass {
            doc.scene.meadow = None;
        }
        let ground = Ground::from_atlas(atlas, &doc.scene, &doc.palette)?;
        // The lab is also a cooker. Shipping consumers open the prepared
        // file directly and can operate with a read-only content volume.
        let start = std::time::Instant::now();
        let cached = ground.bake_ground_sources(
            options
                .ground_source_cache
                .as_deref()
                .ok_or("missing terrain cache")?,
        )?;
        eprintln!(
            "terrain source preparation {} {:.3} ms",
            cached.display(),
            start.elapsed().as_secs_f64() * 1000.
        );
        (None, None, ground)
    } else {
        let base = match source {
            Some(cook) => cook,
            None => TerrainCook::new(options.document())?,
        };
        let cook = if scene == Scene::Erosion && !interactive {
            let mut raw = base.document().clone();
            raw.recipe.erosion.steps = 0;
            TerrainCook::new(raw)?
        } else {
            base.clone()
        };
        let mut ground = crate::lab::prepare(&cook)?;
        if let Some(root) = &options.landscape_sectors {
            let document = sashiko::asset::Digest::of(&serde_json::to_vec(cook.document())?);
            ground =
                ground.with_sectors(sashiko::landscape::TerrainAtlas::open(root)?, document)?;
        }
        (Some(base), Some(cook), ground)
    };
    if options.rock_lod.is_some() && ground.rocks.is_none() {
        return Err("--rock-lod requires a rock library".into());
    }
    if let Some(startup) = &options.startup {
        startup.stage("植生と岩を読み込んでいます")?;
    }
    let models = if options.bare_ground {
        None
    } else if ground.scene.meadow.is_some()
        || !ground.scene.plants.is_empty()
        || !ground.scene.rocks.is_empty()
    {
        Some(Models::project(&ground, assets, None)?)
    } else {
        Some(Models::read(assets)?)
    };
    if options.without_grass {
        if interactive {
            return Err("--without-grass is for capture and profiling".into());
        }
        ground.scene.meadow = None;
    }
    let start = ground.scene.spawn(ground.detail.base().grid());
    let feet = ground.feet(start)?;
    let initial = || {
        if options.night {
            camera::Survey::Grazing.lens(1)
        } else {
            Lens::scripted(scene, 1, feet)
        }
    };
    let lens = if let Some(view) = options.pine {
        view.lens(&ground, 1)?
    } else if interactive {
        let mut lens = options.camera.map(Lens::preset).unwrap_or_else(initial);
        if !matches!(scene, Scene::Walk) {
            lens.place_on(&ground);
        }
        lens.set_preset_height(&ground, options.camera);
        lens
    } else {
        // Warm the same initial view used for the first draw on both paths.
        capture_lens(
            &ground,
            options.survey,
            options.camera,
            options.grass_route,
            options.wide_route,
            1,
            1,
        )?
        .unwrap_or_else(initial)
    };
    let controls = Controls {
        interactive: interactive
            || options.pine.is_some()
                && options.shots.is_none()
                && options.profile.frames.is_none(),
        ..Controls::default()
    };
    let host = WindowHost::attach(
        options.startup.as_ref(),
        "Sashiko  •  Terrain Lab",
        extent,
        controls,
        WAIT,
    )?;
    let window = host.window();
    if <[u32; 2]>::from(window.inner_size()) != extent {
        return Err("terrain window extent changed".into());
    }
    window.set_resizable(false);
    if options.foreground {
        window.set_visible(false);
    }
    let fmt = backend.shader_format();
    let shaders = assets.join("shaders");
    let root = shaders.join(fmt.asset_directory());
    let read = |name: &str| -> Result<Vec<u8>> {
        let path = root.join(format!("{name}.{}", fmt.extension()));
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()).into())
    };
    let overlay = if interactive {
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
    } else {
        None
    };
    let climate = sashiko::landscape::Climate(ground.scene.daylight);
    let env = if options.rain_mm_h.is_some() || options.cloud_cover.is_some() {
        let mut weather = lab::weather(
            options.rain_mm_h.unwrap_or(0).into(),
            if options.dry {
                1.
            } else {
                options
                    .wind_mps
                    .map_or_else(|| climate.0.map_or(3., |d| d.wind_mps), f32::from)
            },
        );
        weather = climate.weather(weather);
        let clouds = if options.pine.is_some() {
            weather.cloud_cover
        } else {
            0.89
        };
        weather.cloud_cover = options.cloud_cover.map_or(clouds, |c| f32::from(c) / 100.);
        Environment::new(
            climate.settings(),
            [sashiko::environment::Keyframe { at: 0, weather }],
        )?
    } else {
        lab::timeline(scene.storm() && !options.dry)?
    };
    let snapshot = env.snapshot(climate.on_date(lab::instant_at(0, 0, options.sun_minute)));
    let water = if let Some(atlas) = &ground.atlas {
        ground.water(atlas.source().index().revision().to_bytes(), lab::STEP)?
    } else {
        lab::water(cook.as_ref().ok_or("missing terrain source")?, &ground)?
    };
    // The free-flight viewer has no editor overlay. Captures, timing
    // and scripted acceptance keep the deterministic offline mixer.
    let listen_at_stream = ground.scene.stream.is_some()
        && options.satoyama.is_some()
        && !options.satoyama_check
        && options.shots.is_none()
        && options.profile.frames.is_none()
        && !quality;
    let settings = TerrainSettings {
        ground_texels_per_metre: options.ground_vt,
        ground_hybrid: options.ground_hybrid,
        ground_source_cache: options.ground_source_cache.clone(),
        extent,
        light,
        shadow_quality: options.shadow_budget(),
        virtual_lod_bias: options.virtual_lod_bias,
        local_lights: if options.local_light {
            vec![lantern(lens)?]
        } else {
            Vec::new()
        },
        automatic_exposure: !options.sky_exposure
            && (options.survey.is_none() || options.auto_exposure),
        screen_reflections: !options.no_ssr,
        moonlit: !options.moonless,
        audio: (interactive || listen_at_stream) && !options.mute && options.studio_check.is_none(),
        indirect: options.indirect,
        terrain_only: options.terrain_only,
        overlay,
        capture: if options.shots.is_some() || options.studio_check.is_some() {
            Some(CapturePlane::DisplayColor)
        } else {
            quality.then_some(CapturePlane::Quality)
        },
    };
    let opening = std::time::Instant::now();
    let (renderer, mut rt) = TerrainRenderer::open(
        &host,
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
    if !interactive {
        // The QA host reads JSON on stdout, including during startup
        // and shutdown. Keep renderer diagnostics in the host log.
        eprintln!(
            "terrain renderer open {:.3} ms",
            opening.elapsed().as_secs_f64() * 1000.
        );
    }
    rt.grass.close_level = options.grass_level;
    rt.grove.cards_only = options.pine_mode == Some(pine::Mode::Cards);
    rt.grove.hide_relief = options.pine_mode == Some(pine::Mode::Normal);
    rt.rocks.force_lod(options.rock_lod)?;
    if let Some(pages) = rt.ground_page_stats() {
        eprintln!("ground VT loaded {pages:?}");
    }
    rt.display_hz = options.rain_hz.as_deref().unwrap_or("60").parse()?;
    rt.water_view = options.water_view.map(Into::into).unwrap_or_default();
    let stage = Stage {
        rt,
        map_root: assets.to_path_buf(),
        scene,
        choice: options.camera,
        grass_route: options.grass_route,
        wide_route: options.wide_route,
        grass_demo: options.grass_demo,
        pine: options.pine,
        free: None,
        survey: options.survey,
        sun_minute: options.sun_minute,
        steady: options.rain_mm_h.is_some(),
        feet,
        previous_bed: None,
        cook,
        base,
        env,
        panel: if interactive {
            Some(studio::Panel::new()?)
        } else {
            None
        },
    };
    if options.foreground {
        let window = host.window();
        window.set_visible(true);
        window.focus_window();
    }
    Ok((host, renderer, stage))
}
fn capture_lens(
    ground: &Ground,
    survey: Option<camera::Survey>,
    choice: Option<usize>,
    grass_route: Option<GrassRoute>,
    wide_route: Option<WideRoute>,
    tick: u32,
    n: u32,
) -> Result<Option<Lens>> {
    let Some(route) = grass_route else {
        let Some(mut lens) = survey
            .map(|s| {
                s.lens(if matches!(s, camera::Survey::RavineLoop) {
                    tick
                } else {
                    n
                })
            })
            .or_else(|| choice.map(Lens::preset))
        else {
            return Ok(None);
        };
        if matches!(survey, Some(camera::Survey::Meadow)) || matches!(choice, Some(6..=9)) {
            lens.close_to(ground, 0.4);
        } else if survey.is_none() {
            lens.set_preset_height(ground, choice);
        }
        return Ok(Some(lens));
    };
    if route != GrassRoute::Diagonal {
        return Ok(Some(route.verge(ground, tick)?));
    }
    let ([x, z], yaw, pitch, height) = if let Some(route) = wide_route {
        let [min, max] = ground.detail.base().grid().bounds();
        let size = (max[0] - min[0]).min(max[1] - min[1]);
        let (offset, yaw, pitch) = route.pose(tick, size);
        let xz = std::array::from_fn(|i| (min[i] + max[i]) * 0.5 + offset[i]);
        (xz, yaw, pitch, 2.)
    } else {
        let f = 0.5 - 0.5 * ((tick - 1) as f32 * std::f32::consts::TAU / 240.).cos();
        (
            [-9.5 + 5. * f, 3.5 - 6. * f],
            0.27 - 0.6 * f,
            -0.32 - 0.2 * f,
            0.40 + 1.2 * f,
        )
    };
    let h = ground
        .bed_height([x, z])
        .ok_or("meadow route outside terrain")?;
    Ok(Some(Lens::new(Vec3::new(x, h + height, z), yaw, pitch)))
}
impl Stage {
    fn replace(&mut self, renderer: &mut WindowRenderer, cook: TerrainCook) -> Result<()> {
        self.replace_with(renderer, cook, None, || Ok(()))
    }
    fn update(&mut self, renderer: &mut WindowRenderer, tick: u32, _quality: bool) -> Result<()> {
        let n = if self.steady || self.grass_demo {
            tick
        } else if self.scene.storm() {
            (tick - 1) % 241 + 1
        } else {
            (tick - 1) % 65 + 1
        };
        if n == 1 {
            self.feet = self.rt.ground.feet([-4.5, 0.])?;
            self.rt.weather.reset();
            self.rt.grass.motion.clear();
        }
        if self.scene == Scene::Erosion && (n == 32 || n == 1 && tick > 1) {
            let mut doc = self
                .base
                .as_ref()
                .ok_or("missing editable terrain")?
                .document()
                .clone();
            if n == 1 {
                doc.recipe.erosion.steps = 0;
            }
            let update = self.active_cook().update(doc)?;
            self.replace(renderer, update.cooked)?;
        }
        if self.scene == Scene::Edit && (n == 18 || n == 49) {
            let update = if n == 18 {
                self.active_cook().apply(&[lab::mound()])?
            } else {
                self.active_cook().update(
                    self.base
                        .as_ref()
                        .ok_or("missing editable terrain")?
                        .document()
                        .clone(),
                )?
            };
            self.replace(renderer, update.cooked)?;
        }
        if let Some((start, delta)) = self.survey.and_then(|s| s.walk(n)) {
            if n == 1 {
                self.feet = self.rt.ground.feet(start)?;
            }
            if delta.length() > 0. {
                let from = self.feet;
                self.feet = self.rt.ground.walk(from, delta);
                self.rt.weather.walk(from, self.feet);
            }
        }
        if self.scene == Scene::Walk {
            let from = self.feet;
            for _ in 0..3 {
                self.feet = self.rt.ground.walk(self.feet, Vec3::X * 0.056);
            }
            self.rt.weather.walk(from, self.feet);
        }
        self.rt.lens = if let Some(lens) = self.free {
            lens
        } else if let Some(view) = self.pine {
            view.lens(&self.rt.ground, tick)?
        } else {
            capture_lens(
                &self.rt.ground,
                self.survey,
                self.choice,
                self.grass_route,
                self.wide_route,
                tick,
                n,
            )?
            .unwrap_or_else(|| Lens::scripted(self.scene, n, self.feet))
        };
        if self.grass_demo {
            // A real, grounded actor, independent of the observing lens.
            // Two crossings at walk and run speeds, then ten seconds of recovery.
            let path = |frame: u32| {
                let phase = frame.saturating_sub(24) as f32 / 60.;
                let x = -10.7 + (phase * 2.5).min(3.) - ((phase - 1.54).max(0.) * 5.5).min(3.);
                [x, 2.55]
            };
            let from = self.rt.ground.feet(path(n - 1))?;
            self.feet = self.rt.ground.feet(path(n))?;
            self.rt.weather.walk(from, self.feet);
            if self.grass_route.is_none() {
                let y = self.rt.ground.feet([-9.3, 2.55])?.y();
                self.rt.lens = Lens::look([-9.3, y + 0.76, 3.12], [-9.3, y + 0.07, 2.55]);
            }
        }
        // A jump invalidates temporal history without rewinding the weather
        // or reloading the terrain cache. A continuous turn keeps history.
        if n == 1
            || self.wide_route.is_some_and(|route| route.cut(tick))
            || matches!(
                self.pine,
                Some(pine::View::Woodland(view)) if view.gallery_len().is_some()
            ) && tick > 1
                && (tick - 1).is_multiple_of(satoyama::HOLD)
            || matches!(self.pine, Some(pine::View::Woodland(satoyama::View::Path)))
                && tick > 1
                && (tick - 1).is_multiple_of(600)
        {
            self.rt.cut_camera(renderer, self.rt.lens)?;
        }
        self.rt.snapshot = if self.steady {
            let climate = sashiko::landscape::Climate(self.rt.ground.scene.daylight);
            // Freeze hydrology after an hour of accumulated water. Keep
            // wind and drops running, even on long camera routes.
            if n == 1 {
                for _ in 0..120 {
                    let at = self.rt.weather.water.time()
                        + u64::from(lab::STEP) * sashiko::environment::SECOND;
                    let time = lab::instant_at(0, at, self.sun_minute);
                    self.rt
                        .weather
                        .water
                        .advance(&self.env.snapshot(climate.on_date(time)))?;
                }
            }
            self.env.snapshot(climate.on_date(lab::instant_at(
                (n - 1).into(),
                self.rt.weather.water.time(),
                self.sun_minute,
            )))
        } else if self.scene.storm() && n > 1 {
            let _zone = sashiko::profiling::zone("terrain_water");
            lab::advance_at(
                &mut self.rt.weather.water,
                &self.env,
                (n - 1).into(),
                self.sun_minute,
            )?
        } else {
            self.env
                .snapshot(lab::instant_at((n - 1).into(), 0, self.sun_minute))
        };
        self.simulate(renderer, true)
    }
    fn draw(&mut self, frame: &mut Frame<'_>) -> Result<()> {
        if let Some(light) = self.rt.local_lights.first_mut() {
            *light = lantern(self.rt.lens)?;
        }
        self.rt.draw(frame)?;
        if let Some(panel) = &mut self.panel {
            panel.draw(frame, self.rt.maps.swatches())?;
        }
        Ok(())
    }
    fn finish(mut self, mut renderer: WindowRenderer) -> Result<()> {
        self.rt.drain_ground_pages(&mut renderer)?;
        if let Some(view) = self.pine {
            eprintln!(
                "pine {view:?} {:?} eye {:?}",
                self.rt.grove.counts, self.rt.lens.eye
            );
        }
        if let Some(stats) = self.rt.collision_stats() {
            eprintln!("terrain collision final {stats:?}");
        }
        if let Some(stats) = self.rt.atlas_stats() {
            eprintln!("terrain atlas final {stats:?}");
        }
        if self.rt.rocks.counts.instances > 0 {
            eprintln!("rock draws {:?}", self.rt.rocks.counts);
        }
        if self.rt.woodland.counts.total > 0 {
            eprintln!("woodland draws {:?}", self.rt.woodland.counts);
        }
        if let Some(pages) = self.rt.ground_page_stats() {
            eprintln!("ground VT final {pages:?}");
        }
        let mut rt = renderer.into_runtime()?;
        if let Some(p) = self.rt.probes.take() {
            p.release(&mut rt)?;
        }
        drop(self);
        validation::check_validation(rt)
    }
}

mod validation {
    use sashiko_renderer_pbr::core as sashiko_renderer_core;
    include!("../../../../crates/sashiko-renderer/examples/support/validation.rs");
}

impl Options {
    fn extent(&self) -> Result<[u32; 2]> {
        let profiling = self.profile.frames.is_some() && self.shots.is_none();
        studio::extent(self.width.unwrap_or(if profiling { 1920 } else { 1280 }))
    }

    fn document(&self) -> sashiko_world_cook::terrain::TerrainDocument {
        use sashiko_world_cook::terrain::{BrushPath, TerrainEffect, TerrainStroke};
        let mut doc = self.initial.clone().unwrap_or_else(lab::ravine);
        if self.pine.is_some() && self.satoyama.is_none() {
            lab::pine::plant(&mut doc, self.pine_mode != Some(pine::Mode::Off));
        }
        if let Some(season) = &self.susuki {
            studio::set_stand(&mut doc.scene, 0, format!("susuki-{season}"));
        }
        if let Some(choice) = self.ground_style.as_deref() {
            let index = ["meadow", "green", "dry", "moss", "litter"]
                .iter()
                .position(|&n| n == choice);
            let layer = &mut doc.layers[2];
            for (i, style) in doc.palette.clone().map(|m| m.id).into_iter().enumerate() {
                if index.is_some_and(|k| k != i) {
                    continue;
                }
                let z = if index.is_some() {
                    0.
                } else {
                    (i as f32 - 2.) * 3.
                };
                layer.strokes.push(TerrainStroke {
                    id: 1 + i as u64,
                    area: BrushPath {
                        points: vec![[-10., z], [-6., z]],
                        radius: if index.is_some() { 3. } else { 1.7 },
                        core: 0.72,
                        spline: false,
                    },
                    effect: TerrainEffect::GroundCover {
                        style: Some(style),
                        strength: 1.,
                    },
                });
            }
        }
        doc
    }
}

fn camera_at(n: usize, ground: &Ground) -> Lens {
    let mut lens = Lens::preset(n);
    lens.place_on(ground);
    lens.set_preset_height(ground, Some(n));
    lens
}
