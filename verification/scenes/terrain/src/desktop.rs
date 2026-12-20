use sashiko::window::{KeyCode, WindowControls, WindowHost};
use sashiko_renderer::{
    CapturePlane, Frame, PipelineResult as Result, WindowRenderer,
    core::runtime::RuntimeConfig,
    ddgi::WindowProbes,
    passes::{
        output::{OutputFragment, SdrOutput},
        water::WaterView,
    },
    pipeline::SceneAssets,
};
#[cfg(test)]
use sashiko_renderer::{material::graph as ir, pbr::Bounds};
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
    environment::{Environment, sky::SkyFrame},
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
#[path = "../../support/profile.rs"]
mod profile;
#[path = "../../support/quality.rs"]
mod support;
#[cfg(test)]
#[path = "desktop/textures.rs"]
mod texture_tests;
use camera::Presets;
use sashiko::landscape::render::{
    Light, TerrainRenderer, TerrainScene, TerrainSettings, geometry, textures,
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

#[derive(clap::Args)]
pub(super) struct Options {
    #[arg(long)]
    vulkan: bool,
    #[arg(skip)]
    initial: Option<sashiko_world_cook::terrain::TerrainDocument>,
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
#[path = "../../../../tools/sashiko-terrain-editor/src/controls.rs"]
mod controls;
#[path = "../../../../tools/sashiko-terrain-editor/src/studio.rs"]
mod studio;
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

pub(super) fn run(
    mut args: Args,
    source: Option<sashiko_world_cook::terrain::TerrainDocument>,
) -> Result<()> {
    args.options.initial = source;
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

struct Stage {
    rt: TerrainRenderer,
    map_root: PathBuf,
    scene: Scene,
    choice: Option<usize>,
    survey: Option<camera::Survey>,
    sun_minute: Option<u16>,
    steady: bool,
    feet: Vec3,
    cook: TerrainCook,
    base: TerrainCook,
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
    let ground = crate::lab::prepare(&cook)?;
    let [lo, hi] = ground.detail.base().grid().bounds();
    let start = if interactive {
        [
            (lo[0] + hi[0]) * 0.5 - 4.5_f32.min((hi[0] - lo[0]) * 0.25),
            (lo[1] + hi[1]) * 0.5,
        ]
    } else {
        [-4.5, 0.]
    };
    let feet = ground.feet(start)?;
    let mut lens = match options.camera {
        Some(i) => Lens::preset(i),
        None if options.night => camera::Survey::Grazing.lens(1),
        None => Lens::scripted(scene, 1, feet),
    };
    if interactive && !matches!(scene, Scene::Walk) {
        lens.place_on(&ground);
    }
    if matches!(options.camera, Some(10 | 12..=16)) {
        lens.close_to(&ground);
    }
    let controls = Controls {
        interactive,
        ..Controls::default()
    };
    let host = WindowHost::open("Sashiko  窶｢  Terrain Lab", extent, controls, WAIT)?;
    let window = host.window();
    if <[u32; 2]>::from(window.inner_size()) != extent {
        return Err("terrain window extent changed".into());
    }
    window.set_resizable(false);
    let fmt = backend.shader_format();
    let shaders = assets.join("shaders");
    let root = shaders.join(fmt.asset_directory());
    let read = |name: &str| -> Result<Vec<u8>> {
        let path = root.join(format!("{name}.{}", fmt.extension()));
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()).into())
    };
    let overlay = if interactive {
        let output = SdrOutput::display(false);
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
        Some(canvas.with_surface(ui))
    } else {
        None
    };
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
    let water = lab::water(&cook, &ground)?;
    let settings = TerrainSettings {
        extent,
        light,
        virtual_shadows: options.shadows != Some(Shadows::Off),
        automatic_exposure: options.survey.is_none() || options.auto_exposure,
        screen_reflections: !options.no_ssr,
        moonlit: !options.moonless,
        audio: interactive && !options.mute && options.studio_check.is_none(),
        indirect: options.indirect,
        terrain_only: options.terrain_only,
        overlay,
        capture: if options.shots.is_some() || options.studio_check.is_some() {
            Some(CapturePlane::DisplayColor)
        } else {
            quality.then_some(CapturePlane::Quality)
        },
    };
    let (renderer, mut rt) = TerrainRenderer::open(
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
    rt.display_hz = options.rain_hz.as_deref().unwrap_or("60").parse()?;
    rt.water_view = options.water_view.map(Into::into).unwrap_or_default();
    let stage = Stage {
        rt,
        map_root: assets.to_path_buf(),
        scene,
        choice: options.camera,
        survey: options.survey,
        sun_minute: options.sun_minute,
        steady: options.rain_mm_h.is_some(),
        feet,
        cook,
        base,
        env,
        panel: if interactive {
            Some(studio::Panel::new()?)
        } else {
            None
        },
    };
    Ok((host, renderer, stage))
}
impl Stage {
    fn replace(&mut self, renderer: &mut WindowRenderer, cook: TerrainCook) -> Result<()> {
        self.replace_with(renderer, cook, None, || Ok(()))
    }
    fn replace_with(
        &mut self,
        renderer: &mut WindowRenderer,
        cook: TerrainCook,
        baseline: Option<&sashiko::environment::water::TerrainWater>,
        publish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let changed = self.cook.document().palette != cook.document().palette;
        if changed {
            studio::restore_palette(&self.map_root, &cook)?;
        }
        let result = self.install_prepared(renderer, cook, baseline, publish);
        if result.is_err() && changed {
            studio::restore_palette(&self.map_root, &self.cook)?;
        }
        result
    }
    fn install_prepared(
        &mut self,
        renderer: &mut WindowRenderer,
        cook: TerrainCook,
        baseline: Option<&sashiko::environment::water::TerrainWater>,
        publish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let (ground, mut changes) = crate::lab::rebuild(&self.rt.ground, &cook)?;
        let palette_changed = ground.habitat.palette != self.rt.ground.habitat.palette;
        if palette_changed {
            changes.shading = ground.detail.base().grid().tiles().collect();
        }
        if ground.habitat.palette == self.rt.ground.habitat.palette
            && changes.samples.is_empty()
            && changes.shading.is_empty()
            && changes.drainage.is_empty()
            && changes.collision.is_empty()
        {
            // Layer locks and other metadata-only edits still change the
            // document digest used to bind a saved water checkpoint.
            let mut water = lab::water(&cook, &ground)?;
            water.transfer_from(baseline.unwrap_or(&self.rt.weather.water))?;
            publish()?;
            self.rt.weather.water = water;
            self.rt.ground = ground;
            self.cook = cook;
            return Ok(());
        }
        let prior = &self.rt.ground;
        if self.rt.probes.is_none()
            && ground.detail.shares_geometry(&prior.detail)
            && ground.habitat.palette == prior.habitat.palette
            && changes.samples.iter().all(|&id| {
                let a = ground.detail.base().tile(id).unwrap();
                let b = prior.detail.base().tile(id).unwrap();
                a.samples()
                    .iter()
                    .zip(b.samples())
                    .all(|(p, q)| p.material == q.material)
            })
        {
            let mut water = lab::water(&cook, &ground)?;
            water.transfer_from(baseline.unwrap_or(&self.rt.weather.water))?;
            self.rt.maps.repaint(
                renderer,
                (prior, &ground),
                &changes,
                &mut self.rt.materials,
                &self.rt.handles,
                publish,
            )?;
            self.rt.weather.water = water;
            self.rt.ground = ground;
            self.cook = cook;
            return Ok(());
        }
        let geo = Geometry::build(
            &ground,
            self.rt.models.as_ref(),
            Some((&changes, &self.rt.cover)),
            self.rt.light != Light::Ibl,
        )?;
        let mut new_water = lab::water(&cook, &ground)?;
        new_water.transfer_from(baseline.unwrap_or(&self.rt.weather.water))?;
        let camera = self.rt.lens.view(self.rt.extent)?;
        if !renderer.wait_idle(WAIT)? {
            return Err("waiting for terrain edit boundary".into());
        }
        let atlas = palette_changed
            .then(|| textures::Maps::prepare_atlas(renderer, &self.map_root, &ground))
            .transpose()?;
        let surface = self.rt.maps.prepare(renderer, &ground, &changes)?;
        let water_mesh = geometry::water(&ground, self.rt.bounds)?
            .map(|data| self.rt.meshes.create(data))
            .transpose()?;
        let mut objects = self.rt.objects.clone();
        let mut probes = None;
        let mut groups = Vec::new();
        // Retain every old mesh handle and image until the complete new
        // set, including its indirect scene, has passed preparation.
        let prepare = (|| -> Result<()> {
            for page in geo.pages {
                objects[self.rt.indices[page.slot]].mesh = self.rt.meshes.create(page.mesh)?;
            }
            if let Some(p) = &atlas {
                p.bind(&mut self.rt.materials, self.rt.handles[0])?;
            }
            surface.bind(&mut self.rt.materials, &self.rt.handles)?;
            let mut ready = SceneAssets::new(&mut self.rt.meshes, &mut self.rt.materials, &objects);
            if let Some(mesh) = water_mesh {
                ready.preload_mesh(mesh);
            }
            if let Some(rays) = geo.rays {
                // The probe volume prepares the complete scene with its passes.
                let (p, types) = TerrainRenderer::prepare_probes(renderer, ready, rays)?;
                probes = Some(p);
                groups = types;
            } else if self.rt.probes.is_some() {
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
            if atlas.is_some() {
                self.rt
                    .maps
                    .restore_atlas(&mut self.rt.materials, self.rt.handles[0])?;
            }
            self.rt
                .maps
                .surface
                .bind(&mut self.rt.materials, &self.rt.handles)?;
            for (old, new) in self.rt.objects.iter().zip(&objects) {
                if old.mesh != new.mesh {
                    self.rt.meshes.remove(new.mesh)?;
                }
            }
            if let Some(mesh) = water_mesh {
                self.rt.meshes.remove(mesh)?;
            }
            let mut ready = SceneAssets::new(
                &mut self.rt.meshes,
                &mut self.rt.materials,
                &self.rt.objects,
            );
            if let Some(mesh) = self.rt.water_mesh {
                ready.preload_mesh(mesh);
            }
            if let Some(old) = &self.rt.probes {
                old.restore_scene(renderer, ready)?;
            } else {
                renderer.prepare_scene_with_passes(ready, |_| Ok(()))?;
            }
            return Err(error);
        }
        renderer.retire_probes(&mut self.rt.probes)?;
        for (old, new) in self.rt.objects.iter().zip(&objects) {
            if old.mesh != new.mesh {
                self.rt.meshes.remove(old.mesh)?;
            }
        }
        if let Some(mesh) = self.rt.water_mesh {
            self.rt.meshes.remove(mesh)?;
        }
        self.rt.water_mesh = water_mesh;
        self.rt.objects = objects;
        self.rt.probes = probes;
        self.rt.gi_groups = groups;
        if let Some(p) = atlas {
            self.rt.maps.commit_atlas(p);
        }
        self.rt.maps.surface = surface;
        self.rt.cover = geo.cover;
        self.rt.weather.water = new_water;
        self.rt.ground = ground;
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
            self.feet = self.rt.ground.feet([-4.5, 0.])?;
            self.rt.weather.reset();
            if let Some(p) = &mut self.rt.probes {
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
        self.rt.lens = match self.survey {
            Some(survey) => survey.lens(n),
            None => self
                .choice
                .map(Lens::preset)
                .unwrap_or_else(|| Lens::scripted(self.scene, n, self.feet)),
        };
        if matches!(self.survey, Some(camera::Survey::Meadow))
            || self.survey.is_none() && matches!(self.choice, Some(6..=10 | 12..=16))
        {
            let eye = self.rt.lens.eye;
            let y = self.rt.ground.detail.height([eye.x(), eye.z()]).unwrap();
            self.rt.lens.eye = Vec3::new(eye.x(), y + 0.4, eye.z());
        }
        if n == 1 {
            renderer.cut_camera(self.rt.lens.view(self.rt.extent)?)?;
        }
        self.rt.snapshot = if self.steady {
            // Start with an hour of accumulated water. A ten-second observation
            // is shorter than one hydrology step. Wind and drops run in real time.
            if n == 1 {
                for _ in 0..120 {
                    let at = self.rt.weather.water.time()
                        + u64::from(lab::STEP) * sashiko::environment::SECOND;
                    let mut time = lab::instant(0, at);
                    if let Some(m) = self.sun_minute {
                        time.solar = u64::from(m) * 60 * sashiko::environment::SECOND;
                    }
                    self.rt.weather.water.advance(&self.env.snapshot(time))?;
                }
            }
            self.env
                .snapshot(lab::instant((n - 1).into(), self.rt.weather.water.time()))
        } else if self.scene.storm() && n > 1 {
            let _zone = sashiko::profiling::zone("terrain_water");
            lab::advance(&mut self.rt.weather.water, &self.env, (n - 1).into())?
        } else {
            self.env.snapshot(lab::instant((n - 1).into(), 0))
        };
        if let Some(m) = self.sun_minute {
            let mut t = self.rt.snapshot.time;
            t.solar = u64::from(m) * 60 * sashiko::environment::SECOND;
            self.rt.snapshot = self.env.snapshot(t);
        }
        self.simulate(renderer, true)
    }
    fn draw(&mut self, frame: &mut Frame<'_>) -> Result<()> {
        self.rt.draw(frame)?;
        if let Some(panel) = &mut self.panel {
            panel.draw(frame, self.rt.maps.swatches())?;
        }
        Ok(())
    }
    fn finish(mut self, renderer: WindowRenderer) -> Result<()> {
        let mut rt = renderer.into_runtime()?;
        if let Some(p) = self.rt.probes.take() {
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
        use sashiko_world_cook::terrain::{BrushPath, TerrainEffect, TerrainStroke};
        let mut doc = self.initial.clone().unwrap_or_else(lab::ravine);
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
