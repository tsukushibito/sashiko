use sashiko::window::{KeyCode, WindowControls, WindowHost};
use sashiko_renderer::{
    CapturePlane, Frame, PipelineResult as Result, WindowRenderer, WindowRendererConfig,
    core::runtime::RuntimeConfig,
    material::{Materials, graph as ir},
    mesh::{MeshCapacity, MeshData, MeshHandle, Meshes},
    passes::{
        froxel::{FroxelPrograms, FroxelSettings},
        output::{DisplayPrograms, OutputFragment, OutputPrograms, SdrOutput, ToneCurve},
        post::{PostProcessProfile, PostProcessPrograms, PostProcessSettings},
        temporal,
        virtual_shadow::{MeshletOptions, VirtualShadowPrograms},
        water::{WaterOptics, WaterPrograms, WaterSurface, WaterView},
    },
    pbr::{Bounds, DdgiView, ShadowSettings, Sun, Transform},
    pipeline::{SceneAssets, SceneInput, StandardConfig},
    scene::{MotionId, RenderObject},
    view::{CameraView, ViewId},
};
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
    environment::{Environment, Snapshot, sky::SkyFrame},
    math::{Vec2, Vec3},
    terrain::{TerrainChangeSet, TerrainDetail},
};
use sashiko_renderer::{
    ddgi::{DdgiSky, DdgiTracking, DdgiVolume, WetLayout, WindowProbes},
    material::MaterialHandle,
};
use sashiko_world_cook::terrain::TerrainCook;
use textures::Maps;
#[path = "../../support/ambience.rs"]
mod ambience;
mod camera;
mod capture;
mod geometry;
#[path = "../../support/profile.rs"]
mod profile;
#[path = "../../support/quality.rs"]
mod support;
mod textures;
mod weather;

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

#[derive(clap::Args)]
pub(super) struct Options {
    #[arg(long)]
    vulkan: bool,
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
    /// Capture all frames of the scripted scene or studio workflow.
    #[arg(long, requires = "capture_output")]
    all_frames: bool,
    /// Run the native editing workflow in a new, isolated workspace.
    #[arg(long, group = "capture_output", conflicts_with_all = ["visual_qa", "frames", "workspace"])]
    studio_check: Option<PathBuf>,
    #[arg(long, default_value_t = 1280)]
    width: u32,
    #[arg(long)]
    camera: Option<usize>,
    #[arg(long)]
    indirect: bool,
    /// Isolate the grid's raster passes, keeping weather and GI updates intact.
    #[arg(long, requires = "frames")]
    terrain_only: bool,
    /// Inspect the terrain, river and pools without props or their GI proxies.
    #[arg(long, conflicts_with = "terrain_only")]
    bare_ground: bool,
    /// Seed a new comparison workspace or survey. Never overwrites an existing case.
    #[arg(long, value_parser=["meadow","green","dry","moss","litter","strip"],requires="bare_ground",conflicts_with_all=["studio_check","visual_qa"])]
    ground_style: Option<String>,
    /// Repeatable ground comparison with light-based exposure and a fixed camera path.
    #[arg(long, value_enum, requires_all = ["shots", "bare_ground"], conflicts_with = "camera")]
    survey: Option<camera::Survey>,
    /// Use the studio meter and record the completed EV instead of metering the light.
    #[arg(long, requires = "survey")]
    auto_exposure: bool,
    /// Inspect one water channel with a registered camera.
    #[arg(long, requires = "survey", value_enum)]
    water_view: Option<WaterChannel>,
    /// Hold clear weather during a survey, including on a GI route.
    #[arg(long, requires = "survey")]
    dry: bool,
    /// Hold a fixed rain intensity for ten seconds, with identical cloud cover.
    #[arg(long, requires="survey", conflicts_with="dry",value_parser=clap::value_parser!(u8).range(0..=90))]
    rain_mm_h: Option<u8>,
    #[arg(long,requires="rain_mm_h",value_parser=clap::value_parser!(u8).range(0..=15))]
    wind_mps: Option<u8>,
    /// Presentation frequency for a fixed-rate survey. Rain ticks stay at 60 Hz.
    #[arg(long,requires="rain_mm_h",value_parser=["30","60","120"])]
    rain_hz: Option<String>,
    /// Launch the interactive editor in heavy rain.
    #[arg(long,conflicts_with_all=["shots","visual_qa","frames","studio_check"])]
    downpour: bool,
    #[arg(long, requires = "survey", value_parser = clap::value_parser!(u16).range(0..1440))]
    sun_minute: Option<u16>,
    /// Compare real sun shadows under identical lighting. Only for ground surveys.
    #[arg(long, requires = "survey", value_enum)]
    shadows: Option<Shadows>,
    /// Capture just the first settled dry frame when checking a shadow angle.
    #[arg(long, requires = "dry", conflicts_with = "all_frames")]
    still: bool,
    #[arg(long, requires = "inspect_stdio", conflicts_with = "scene")]
    visual_qa: Option<PathBuf>,
    #[arg(long, requires = "visual_qa")]
    inspect_stdio: bool,
    #[command(flatten)]
    profile: profile::Options,
}
mod controls;
mod studio;
use controls::Controls;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Light {
    Ibl,
    Dynamic,
    Fixed,
}
impl Light {
    fn for_scene(scene: Scene) -> Self {
        match scene {
            Scene::Gi => Self::Dynamic,
            Scene::Fixed => Self::Fixed,
            _ => Self::Ibl,
        }
    }
}

pub(super) fn run(args: Args) -> Result<()> {
    let assets = args.assets.as_deref().ok_or("required --assets DIR")?;
    let options = &args.options;
    let scene = Scene::parse(args.scene.as_deref().unwrap_or("terrain-rain"))?;
    let backend = if options.vulkan {
        RuntimeConfig::Vulkan(sashiko_renderer::core::runtime::VulkanConfig {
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
    if let Some(folder) = &options.shots {
        if options.survey.is_some() && !scene.storm() {
            return Err("ground survey needs a water or rain route".into());
        }
        return capture::shots(folder, assets, backend, scene, options);
    }
    if options.profile.frames.is_some() {
        let extent = [1920, 1080];
        return profile::run(
            &options.profile,
            extent,
            !matches!(scene, Scene::Edit | Scene::Erosion),
            || open(assets, backend, scene, extent, false, options, None),
        );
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
        }
    }
}
const MAX_EXPOSURE_EV: f32 = 4.;
const NIGHT_GRAIN: f32 = 0.025;

struct Stage {
    models: Option<Models>,
    indices: [usize; geometry::OBJECTS],
    cover: geometry::Cover,
    scene: Scene,
    lens: Lens,
    extent: [u32; 2],
    choice: Option<usize>,
    survey: Option<camera::Survey>,
    sun_minute: Option<u16>,
    steady: bool,
    display_hz: u32,
    ground: Ground,
    feet: Vec3,
    cook: TerrainCook,
    base: TerrainCook,
    meshes: Meshes,
    materials: Materials,
    handles: [MaterialHandle; 5],
    objects: Vec<RenderObject>,
    maps: Maps,
    bounds: Bounds,
    sun: Sun,
    light: Light,
    probes: Option<WindowProbes>,
    gi_groups: Vec<usize>,
    indirect: bool,
    terrain_only: bool,
    weather: weather::Storm,
    env: Environment,
    snapshot: Snapshot,
    sky: SkyFrame,
    post: PostProcessProfile,
    tick: u64,
    water_mesh: Option<MeshHandle>,
    water_view: WaterView,
    screen_reflections: bool,
    panel: Option<studio::Panel>,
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
    let models = (!options.bare_ground)
        .then(|| Models::read(assets))
        .transpose()?;
    let light = Light::for_scene(scene);
    let ground = Ground::new(&cook)?;
    let feet = ground.feet([-4.5, 0.])?;
    let mut lens = match options.camera {
        Some(i) => Lens::preset(i),
        None if options.night => camera::Survey::Grazing.lens(1),
        None => Lens::scripted(scene, 1, feet),
    };
    if matches!(options.camera, Some(10 | 12..=16)) {
        lens.close_to(&ground);
    }
    let geo = Geometry::build(&ground, models.as_ref(), None, light != Light::Ibl)?;
    let mut meshes = Meshes::new(MeshCapacity {
        // One live generation and one incoming change at an idle boundary.
        meshes: (geometry::OBJECTS + 1) * 2,
        retired_mesh_versions: (geometry::OBJECTS + 1) * 2,
    })?;
    let bounds = Bounds::new([-129., -32., -129.], [129., 112., 129.])?;
    let water_mesh = geometry::water(&ground, bounds)?
        .map(|data| meshes.create(data))
        .transpose()?;
    let mut materials = Materials::default();
    let graphs = ir::MaterialGraph::named_from_json(include_bytes!("../materials.json"))?;
    let mut handles = Vec::new();
    for name in geometry::NAMES {
        handles
            .push(materials.reserve_pbr(graphs.get(name).ok_or("missing lab material")?.clone())?);
    }
    let handles: [MaterialHandle; 5] = handles.try_into().map_err(|_| "wrong material count")?;
    let mut objects = Vec::new();
    // Stable motion and QA IDs, even when prop pages are absent.
    let mut indices = [usize::MAX; geometry::OBJECTS];
    for p in geo.pages {
        indices[p.slot] = objects.len();
        let mut object =
            RenderObject::new(meshes.create(p.mesh)?, handles[p.kind]).with_motion(MotionId {
                instance: p.slot as u64,
                generation: 0,
            });
        object.casts_shadow = true;
        if quality {
            object.transform = Transform::IDENTITY.with_capture_token(p.slot as u32 + 1)?;
        }
        objects.push(object);
    }
    let controls = Controls {
        interactive,
        ..Controls::default()
    };
    let host = WindowHost::open("Sashiko  •  Terrain Lab", extent, controls, WAIT)?;
    let window = host.window();
    if <[u32; 2]>::from(window.inner_size()) != extent {
        return Err("terrain window extent changed".into());
    }
    window.set_resizable(false);
    let settings = PostProcessSettings {
        quality: sashiko_renderer::passes::post::PostProcessQuality::High,
        auto_exposure: options.survey.is_none() || options.auto_exposure,
        compensation_ev: -0.33,
        sharpen: 0.12,
        adaptation: [-15.75, MAX_EXPOSURE_EV, 3., 1.5],
        gtao: 0.5,
        ssr: if quality || options.no_ssr || options.indirect {
            0.
        } else {
            1.
        },
        ..Default::default()
    };
    let post = PostProcessProfile::new(settings, vec![])?;
    let effects = PostProcessProfile::new(
        PostProcessSettings {
            grain: NIGHT_GRAIN,
            ..settings
        },
        vec![],
    )?;
    let fmt = backend.shader_format();
    let shaders = assets.join("shaders");
    let root = shaders.join(fmt.asset_directory());
    let read = |name: &str| -> Result<Vec<u8>> {
        let path = root.join(format!("{name}.{}", fmt.extension()));
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()).into())
    };
    let temporal = {
        temporal::TemporalPrograms::import(
            fmt,
            &read(temporal::MOTION_MODULE)?,
            &read(temporal::CLOUD_MODULE)?,
            &read(temporal::MODULE)?,
        )?
        .with_object_motion(
            fmt,
            &read("object_motion.vert")?,
            &read("object_motion.frag")?,
            objects.len(),
            &[],
        )?
    };
    let output = SdrOutput::display(false);
    let programs = OutputPrograms::import(
        fmt,
        output,
        &read(OutputFragment::ToneNeutral.module())?,
        &read(OutputFragment::Sdr(output).module())?,
    )?;
    // SAFETY: The reviewed inventory pins the ground and prop material graphs
    // and the exact AO, quality and reflection stage binaries for both APIs.
    let pbr = unsafe {
        sashiko_renderer::passes::pbr::PbrShaderAssets::from_reviewed_directory(
            fmt,
            &shaders,
            include_str!("../materials.sha256"),
        )?
    };
    let mut config = StandardConfig::new(extent);
    config.fxaa = false;
    let shadows = options.shadows.unwrap_or(Shadows::Vsm);
    config.shadows = (shadows != Shadows::Off).then_some(ShadowSettings {
        distance: 70.,
        ..Default::default()
    });
    if shadows == Shadows::Vsm {
        let groups = MeshletOptions {
            // Cover is merged by material. Keep trees and rocks partitioned
            // when the camera reveals a new set of shadow pages.
            max_groups: if models.is_some() { 2048 } else { 1024 },
            cull: true,
            sort: false,
        };
        config.virtual_shadows = Some(VirtualShadowPrograms::import(
            fmt,
            false,
            Some(groups),
            read,
        )?);
    }
    let mut wc = WindowRendererConfig::new(2usize.try_into()?);
    wc.capture = if options.shots.is_some() || options.studio_check.is_some() {
        Some(CapturePlane::DisplayColor)
    } else {
        quality.then_some(CapturePlane::Quality)
    };
    if matches!(backend, RuntimeConfig::Vulkan(_)) {
        wc.presentation.max_frames = 1;
    }
    let mut scene_assets = SceneAssets::new(&mut meshes, &mut materials, &objects)
        .with_pbr_shaders(pbr)
        .with_output_programs(programs)
        .with_display_programs(DisplayPrograms::import(ToneCurve::Neutral, fmt, read)?)
        .with_water_programs(WaterPrograms::import(fmt, read, quality)?)
        .with_temporal_programs(temporal)
        .with_froxel_programs(FroxelPrograms::import(
            FroxelSettings::default().with_capacity(1, 0)?,
            fmt,
            read,
        )?)
        .with_post_programs(PostProcessPrograms::import(&effects, fmt, read)?);
    if let Some(mesh) = water_mesh {
        scene_assets.preload_mesh(mesh);
    }
    {
        let fx =
            sashiko::vfx::VfxPrograms::import(fmt, read, Some(sashiko::rain::Rain::CAPACITY), &[])?
                .with_froxel(fmt, read)?;
        scene_assets = scene_assets.with_vfx_programs(fx);
    }
    if interactive {
        use sashiko_renderer::canvas::{CanvasFragment, FrameCanvas};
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
        scene_assets = scene_assets.with_frame_canvas(canvas.with_surface(ui));
    }
    let mut renderer = WindowRenderer::new_configured(
        window,
        backend,
        CameraView {
            id: ViewId(0),
            extent,
            camera: lens.view(extent)?,
        },
        config,
        scene_assets,
        wc,
        |_| Ok(()),
    )?;

    let maps = Maps::load(
        &mut renderer,
        assets,
        &ground,
        &mut materials,
        &handles,
        interactive,
        !options.moonless,
    )?;
    let mut ready = SceneAssets::new(&mut meshes, &mut materials, &objects);
    if let Some(mesh) = water_mesh {
        ready.preload_mesh(mesh);
    }
    if geo.rays.is_none() {
        renderer.prepare_scene(ready)?;
    }
    let env = if let Some(rate) = options.rain_mm_h {
        let mut weather = lab::weather(rate.into(), options.wind_mps.unwrap_or(3).into());
        weather.cloud_cover = 0.89;
        Environment::new(
            Default::default(),
            [sashiko::environment::Keyframe { at: 0, weather }],
        )?
    } else {
        lab::timeline(scene.storm() && !options.dry)?
    };
    let snapshot = env.snapshot(lab::instant(0, 0));
    let sky = maps.sky.at(&snapshot);
    let weather = weather::Storm::new(
        &cook,
        &ground,
        interactive && !options.mute && options.studio_check.is_none(),
    )?;
    let mut stage = Stage {
        models,
        indices,
        cover: geo.cover,
        scene,
        lens,
        extent,
        choice: options.camera,
        survey: options.survey,
        sun_minute: options.sun_minute,
        steady: options.rain_mm_h.is_some(),
        display_hz: options.rain_hz.as_deref().unwrap_or("60").parse()?,
        ground,
        feet,
        base,
        cook,
        meshes,
        materials,
        handles,
        objects,
        maps,
        bounds,
        sun: Sun::from_lux(
            sky.light_direction.to_array(),
            sky.light_color,
            sky.direct_lux,
        )?,
        light,
        probes: None,
        gi_groups: Vec::new(),
        indirect: options.indirect,
        terrain_only: options.terrain_only,
        env,
        weather,
        snapshot,
        sky,
        post,
        tick: 0,
        water_view: options.water_view.map(Into::into).unwrap_or_default(),
        screen_reflections: !options.no_ssr,
        water_mesh,
        panel: if interactive {
            Some(studio::Panel::new()?)
        } else {
            None
        },
    };
    if let Some(rays) = geo.rays {
        stage.trace(&mut renderer, rays)?;
    }
    Ok((host, renderer, stage))
}

impl Stage {
    fn trace(&mut self, renderer: &mut WindowRenderer, geo: geometry::Rays) -> Result<()> {
        let mut assets = SceneAssets::new(&mut self.meshes, &mut self.materials, &self.objects);
        if let Some(mesh) = self.water_mesh {
            assets.preload_mesh(mesh);
        }
        let (probes, groups) = Self::prepare_probes(renderer, assets, geo)?;
        self.probes = Some(probes);
        self.gi_groups = groups;
        Ok(())
    }
    fn prepare_probes(
        renderer: &mut WindowRenderer,
        assets: SceneAssets<'_>,
        geo: geometry::Rays,
    ) -> Result<(WindowProbes, Vec<usize>)> {
        if !WindowProbes::supported(renderer)? {
            return Err("DDGI requires hardware ray queries".into());
        }
        let volume = DdgiVolume::new([-15., -5., -15.], [15., 7., 15.], [10, 4, 10])?;
        let tracking = DdgiTracking::new(volume, 80, None, true)?.with_rough_reflections();
        let wet = WetLayout {
            extent: [textures::WATER_SIZE; 2],
            center_xz: [0., 0.],
            size_xz: [256.; 2],
            ground: geo.soil,
            saturated_to_dry: 0.48,
            water_to_saturated: sashiko::rain::WATER_REFLECTANCE,
            groups: &geo.groups,
        };
        let probes = WindowProbes::prepare_surfaces(
            renderer,
            assets,
            tracking,
            &geo.triangles,
            geo.receivers,
            &geo.materials,
            Some(wet),
        )?;
        Ok((probes, geo.types))
    }
    fn replace(&mut self, renderer: &mut WindowRenderer, cook: TerrainCook) -> Result<()> {
        self.replace_with(renderer, cook, || Ok(()))
    }
    fn replace_with(
        &mut self,
        renderer: &mut WindowRenderer,
        cook: TerrainCook,
        publish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let (ground, changes) = self.ground.rebuild(&cook)?;
        if changes.samples.is_empty()
            && changes.shading.is_empty()
            && changes.drainage.is_empty()
            && changes.collision.is_empty()
        {
            // Layer locks and other metadata-only edits still change the
            // document digest used to bind a saved water checkpoint.
            let mut water = lab::water(&cook, &ground)?;
            water.transfer_from(&self.weather.water)?;
            publish()?;
            self.weather.water = water;
            self.ground = ground;
            self.cook = cook;
            return Ok(());
        }
        let geo = Geometry::build(
            &ground,
            self.models.as_ref(),
            Some((&changes, &self.cover)),
            self.light != Light::Ibl,
        )?;
        let mut new_water = lab::water(&cook, &ground)?;
        new_water.transfer_from(&self.weather.water)?;
        let camera = self.lens.view(self.extent)?;
        if !renderer.wait_idle(WAIT)? {
            return Err("waiting for terrain edit boundary".into());
        }
        let surface = self.maps.prepare(renderer, &ground, &changes)?;
        let water_mesh = geometry::water(&ground, self.bounds)?
            .map(|data| self.meshes.create(data))
            .transpose()?;
        let mut objects = self.objects.clone();
        let mut probes = None;
        let mut groups = Vec::new();
        // Retain every old mesh handle and image until the complete new
        // set, including its indirect scene, has passed preparation.
        let prepare = (|| -> Result<()> {
            for page in geo.pages {
                objects[self.indices[page.slot]].mesh = self.meshes.create(page.mesh)?;
            }
            surface.bind(&mut self.materials, &self.handles)?;
            let mut ready = SceneAssets::new(&mut self.meshes, &mut self.materials, &objects);
            if let Some(mesh) = water_mesh {
                ready.preload_mesh(mesh);
            }
            if let Some(rays) = geo.rays {
                // The probe volume prepares the complete scene with its passes.
                let (p, types) = Self::prepare_probes(renderer, ready, rays)?;
                probes = Some(p);
                groups = types;
            } else if self.probes.is_some() {
                renderer.prepare_scene_with_passes(ready, |_| Ok(()))?;
            } else {
                renderer.prepare_scene(ready)?;
            }
            renderer.cut_camera(camera)?;
            // The case may have changed since the brush was released. Keep
            // the old scene available until the durable commit succeeds.
            publish()
        })();
        if let Err(error) = prepare {
            renderer.retire_probes(&mut probes)?;
            self.maps.surface.bind(&mut self.materials, &self.handles)?;
            for (old, new) in self.objects.iter().zip(&objects) {
                if old.mesh != new.mesh {
                    self.meshes.remove(new.mesh)?;
                }
            }
            if let Some(mesh) = water_mesh {
                self.meshes.remove(mesh)?;
            }
            let mut ready = SceneAssets::new(&mut self.meshes, &mut self.materials, &self.objects);
            if let Some(mesh) = self.water_mesh {
                ready.preload_mesh(mesh);
            }
            if let Some(old) = &self.probes {
                old.restore_scene(renderer, ready)?;
            } else {
                renderer.prepare_scene_with_passes(ready, |_| Ok(()))?;
            }
            return Err(error);
        }
        renderer.retire_probes(&mut self.probes)?;
        for (old, new) in self.objects.iter().zip(&objects) {
            if old.mesh != new.mesh {
                self.meshes.remove(old.mesh)?;
            }
        }
        if let Some(mesh) = self.water_mesh {
            self.meshes.remove(mesh)?;
        }
        self.water_mesh = water_mesh;
        self.objects = objects;
        self.probes = probes;
        self.gi_groups = groups;
        self.maps.surface = surface;
        self.cover = geo.cover;
        self.weather.water = new_water;
        self.ground = ground;
        self.cook = cook;
        Ok(())
    }
    fn update(&mut self, renderer: &mut WindowRenderer, tick: u32, _quality: bool) -> Result<()> {
        let n = if self.steady {
            tick
        } else if self.scene.storm() {
            (tick - 1) % 241 + 1
        } else {
            (tick - 1) % 65 + 1
        };
        if n == 1 {
            self.feet = self.ground.feet([-4.5, 0.])?;
            self.weather.reset();
            if let Some(p) = &mut self.probes {
                p.cut();
            }
        }
        if self.scene == Scene::Erosion && (n == 32 || n == 1 && tick > 1) {
            let mut doc = self.base.document().clone();
            if n == 1 {
                doc.recipe.erosion.steps = 0;
            }
            let update = self.cook.update(doc)?;
            self.replace(renderer, update.cooked)?;
        }
        if self.scene == Scene::Edit && (n == 18 || n == 49) {
            let update = if n == 18 {
                self.cook.apply(&[lab::mound()])?
            } else {
                self.cook.update(self.base.document().clone())?
            };
            self.replace(renderer, update.cooked)?;
        }
        if let Some((start, delta)) = self.survey.and_then(|s| s.walk(n)) {
            if n == 1 {
                self.feet = self.ground.feet(start)?;
            }
            if delta.length() > 0. {
                let from = self.feet;
                self.feet = self.ground.walk(from, delta);
                self.weather.walk(from, self.feet);
            }
        }
        if self.scene == Scene::Walk {
            let from = self.feet;
            for _ in 0..3 {
                self.feet = self.ground.walk(self.feet, Vec3::X * 0.056);
            }
            self.weather.walk(from, self.feet);
        }
        self.lens = match self.survey {
            Some(survey) => survey.lens(n),
            None => self
                .choice
                .map(Lens::preset)
                .unwrap_or_else(|| Lens::scripted(self.scene, n, self.feet)),
        };
        if matches!(self.survey, Some(camera::Survey::Meadow))
            || self.survey.is_none() && matches!(self.choice, Some(6..=10 | 12..=16))
        {
            let eye = self.lens.eye;
            let y = self.ground.detail.height([eye.x(), eye.z()]).unwrap();
            self.lens.eye = Vec3::new(eye.x(), y + 0.4, eye.z());
        }
        if n == 1 {
            renderer.cut_camera(self.lens.view(self.extent)?)?;
        }
        self.snapshot = if self.steady {
            // Start with an hour of accumulated water. A ten-second observation
            // is shorter than one hydrology step. Wind and drops run in real time.
            if n == 1 {
                for _ in 0..120 {
                    let at = self.weather.water.time()
                        + u64::from(lab::STEP) * sashiko::environment::SECOND;
                    let mut time = lab::instant(0, at);
                    if let Some(m) = self.sun_minute {
                        time.solar = u64::from(m) * 60 * sashiko::environment::SECOND;
                    }
                    self.weather.water.advance(&self.env.snapshot(time))?;
                }
            }
            self.env
                .snapshot(lab::instant((n - 1).into(), self.weather.water.time()))
        } else if self.scene.storm() && n > 1 {
            let _zone = sashiko::profiling::zone("terrain_water");
            lab::advance(&mut self.weather.water, &self.env, (n - 1).into())?
        } else {
            self.env.snapshot(lab::instant((n - 1).into(), 0))
        };
        if let Some(m) = self.sun_minute {
            let mut t = self.snapshot.time;
            t.solar = u64::from(m) * 60 * sashiko::environment::SECOND;
            self.snapshot = self.env.snapshot(t);
        }
        self.simulate(renderer, true)
    }
    fn simulate(&mut self, renderer: &mut WindowRenderer, moving: bool) -> Result<()> {
        self.tick += 1;
        renderer.set_camera(self.lens.view(self.extent)?);
        self.sky = self.maps.sky.at(&self.snapshot);
        self.sun = Sun::from_lux(
            self.sky.light_direction.to_array(),
            self.sky.light_color,
            self.sky.direct_lux,
        )?;
        self.maps.ibl.nits_per_unit = self.sky.sky_lux;
        self.weather.tick(
            &self.ground,
            &self.snapshot,
            &self.sky,
            (self.lens, moving),
            &mut self.materials,
            self.handles,
        )?;
        if let Some(p) = &mut self.probes {
            self.weather
                .reflectance(p, &self.gi_groups, self.light == Light::Dynamic)?;
        }
        Ok(())
    }
    fn draw(&mut self, frame: &mut Frame<'_>) -> Result<()> {
        frame.set_display_delta(Duration::from_secs_f64(1. / f64::from(self.display_hz)));
        let eye = frame.scene_view().camera.eye();
        let mut post = self.post.camera(eye);
        let night = ((-self.sky.sun.direction.y() - 0.105) / 0.204).clamp(0., 1.);
        if !post.settings().auto_exposure || night > 0. {
            let mut settings = post.settings();
            if !settings.auto_exposure {
                settings.exposure_ev = capture::survey_ev(&self.sky);
            }
            // Dither the dark ramp to reduce quantisation of the SDR output.
            settings.grain = NIGHT_GRAIN * night;
            post = PostProcessProfile::new(settings, vec![])?.camera(eye);
        }
        frame.set_post_process(post)?;
        frame.set_sky(self.sky, self.maps.atlas.snapshot())?;
        let w = self.snapshot.background;
        // In the clear-night preset the local haze has settled. Keep the
        // weather front and the daytime aerosol profile at full density.
        let clear = ((0.9 - w.cloud_cover) / 0.45).clamp(0., 1.);
        // The old weather curve already includes a rainfall allowance.
        // Replace it, retaining the dry background and the clear-night profile.
        let rain = sashiko::rain::RainModel::new(w.rain_mm_h).extinction_per_m();
        let extinction = if w.rain_mm_h > 0. {
            0.00185 + rain
        } else {
            w.extinction_per_m * (1. - 0.92 * clear * night)
        };
        frame.set_atmosphere(temporal::Atmosphere::new(
            extinction,
            28.,
            [0.91, 0.955, 1.],
        )?);
        frame.set_clouds(
            temporal::CloudLayer::new(
                [w.cloud_base_m, w.cloud_base_m + w.cloud_depth_m],
                w.cloud_cover,
                0.048,
            )?
            .with_front(self.snapshot.front),
            self.snapshot.cloud_offset_m.to_array(),
        )?;
        let objects = if self.terrain_only {
            &self.objects[..geometry::TILES.len()]
        } else {
            &self.objects[..]
        };
        let mut scene = SceneInput::new(&self.meshes, &self.materials, objects)
            .with_sun(self.sun)
            .with_bounds(self.bounds);
        scene.environment = Some(&self.maps.ibl);
        if !self.terrain_only
            && !self.indirect
            && let Some(mesh) = self.water_mesh
        {
            scene = scene.with_water(WaterSurface {
                mesh,
                levels: &self.weather.levels,
                terrain: self.maps.surface.horizon.snapshot(),
                bank: Some(self.maps.bank()),
                origin: [-128.; 2],
                size: [256.; 2],
                soil: &self.weather.soil,
                ripples: &self.weather.waves,
                ripple_center: self.weather.rings.center().to_array(),
                seconds: (self.snapshot.time.wind as f64 / sashiko::environment::SECOND as f64)
                    as f32,
                wind: w.wind.to_array(),
                rain_mm_h: w.rain_mm_h,
                turbidity: self.weather.water.turbidity(),
                reflect_sky: true,
                screen_reflections: self.screen_reflections,
                optics: WaterOptics::default(),
                tokens: geometry::WATER_TOKENS,
                view: self.water_view,
            });
        }
        if self.light != Light::Ibl
            && let Some(p) = &mut self.probes
        {
            let sky = DdgiSky::UpperHemisphere([self.sky.sky_lux / std::f32::consts::PI; 3]);
            scene = scene.with_ddgi(
                p.update(frame, self.sun, sky, self.tick)?,
                if self.indirect {
                    DdgiView::Indirect
                } else {
                    DdgiView::Shaded
                },
            );
        }
        let graph = frame.graph();
        let tex = graph.import_image("rain atlas", self.maps.drops.snapshot())?;
        let view = graph.image_view(tex, 0, 0)?;
        frame.draw_scene_vfx(scene, 1., self.weather.drops.layer(), view)?;
        if let Some(panel) = &mut self.panel {
            panel.draw(frame, self.maps.swatches())?;
        }
        Ok(())
    }
    fn finish(mut self, renderer: WindowRenderer) -> Result<()> {
        let mut rt = renderer.into_runtime()?;
        if let Some(p) = self.probes.take() {
            p.release(&mut rt)?;
        }
        drop(self);
        validation::check_validation(rt)
    }
}

mod validation {
    use sashiko_renderer::core as sashiko_renderer_core;
    include!("../../../../crates/sashiko-renderer/examples/support/validation.rs");
}

impl Options {
    fn document(&self) -> sashiko_world_cook::terrain::TerrainDocument {
        use sashiko_world_cook::terrain::{BrushPath, GroundStyle, TerrainEffect, TerrainStroke};
        let mut doc = lab::ravine();
        if let Some(choice) = self.ground_style.as_deref() {
            let index = ["meadow", "green", "dry", "moss", "litter"]
                .iter()
                .position(|&n| n == choice);
            let layer = &mut doc.layers[2];
            for (i, style) in GroundStyle::ALL.into_iter().enumerate() {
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
