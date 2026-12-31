//! Windows host for a published valley. Authoring tools are only needed by cook.
mod foley;
mod hoofprints;
mod hud;
mod input;
mod models;
mod shots;

use super::{Game, Result, pilot};
use crate::{combat::Motion, trail::Chapter, trek::Trek};
use sashiko::{
    App,
    environment::{Environment, Keyframe, SECOND, Snapshot, Time, Weather},
    landscape::{
        Climate, TerrainAsset, TerrainRenderer, TerrainRuntime, TerrainSettings,
        render::{Lens, Light, ProbeCoverage, TerrainContent, TerrainScene, geometry},
    },
    math::{Vec2, Vec3},
    window::{CursorGrabMode, NativeWindow, Presentation, WindowGame, WindowHost},
};
use sashiko_renderer_pbr::{
    CapturePlane, Frame, WindowRenderer,
    canvas::{CanvasFragment, FrameCanvas},
    core::{
        PresentOutcome,
        runtime::{RuntimeConfig, VulkanConfig},
    },
};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) const SIZE: [u32; 2] = [1280, 720];
const RAIN_MM_H: f32 = 36.;

fn spread(game: &Game) -> f32 {
    if game.chapter == Chapter::Rain {
        ((game.elapsed + 1) as f32 / 132.).min(1.)
    } else {
        0.
    }
}

pub struct Options {
    pub startup: Option<sashiko::window::Startup>,
    pub vulkan: bool,
    pub mute: bool,
    pub demo: bool,
    pub trek: Option<Trek>,
    pub every: std::num::NonZeroU32,
    pub shots: Option<PathBuf>,
    pub intervals: Option<PathBuf>,
}

fn weather(climate: Climate, wet: f32) -> Weather {
    let speed = climate.0.map_or(3., |d| d.wind_mps);
    climate.weather(Weather {
        temperature_c: 24. - 6. * wet,
        humidity: 0.4 + 0.56 * wet,
        cloud_cover: 0.25 + 0.62 * wet,
        rain_mm_h: RAIN_MM_H * wet,
        wind: Vec2::new(speed, speed * 0.17),
        gust_mps: speed * 0.44,
        turbulence_mps: speed * 0.26,
        ..Weather::default()
    })
}

struct Sky {
    climate: Climate,
    env: Environment,
}

impl Sky {
    fn at(&self, game: &Game, at: u64) -> Snapshot {
        let mut s = self.env.snapshot(self.climate.on_date(Time {
            solar: u64::from(self.climate.0.map_or(540, |day| day.minute)) * 60 * SECOND,
            wind: game.ticks * SECOND / 60,
            weather: at,
        }));
        if game.chapter == Chapter::Rain {
            s.background = weather(self.climate, spread(game));
        }
        s
    }
}

fn camera(g: &Game) -> Lens {
    Lens::new(g.view.eye, g.view.yaw, g.view.pitch)
}

// The two tors hide the morning sun even when much of the frame is
// bright sky. The foot of the cut and the upper switchbacks are stacked:
// keep their height ranges separate, easing across the approach to each.
fn shade(world: &mut TerrainRenderer) -> Result<()> {
    use sashiko_renderer_pbr::passes::post::{PostProcessProfile, PostProcessVolume, VolumeShape};
    let base = world.post.camera([0.; 3]).settings();
    let zones = [
        ([149., 14., -172.], [4.5, 2., 7.], 1.08),
        ([159., 25., -190.], [14., 6., 6.], 0.74),
        ([158., 33., -202.], [9., 4., 3.], 0.66),
        ([174., 41., -221.], [2., 1.5, 1.5], 0.4),
        ([108., 55., -204.], [1.5, 3., 4.5], 0.26),
    ]
    .into_iter()
    .map(|(center, half_extent, extra)| PostProcessVolume {
        center,
        shape: VolumeShape::Box { half_extent },
        blend: 9.,
        priority: 0,
        grade: None,
        compensation_ev: Some(base.compensation_ev + extra),
        bloom: None,
    })
    .collect();
    world.post = PostProcessProfile::new(base, zones)?;
    Ok(())
}

pub fn run(
    assets: &Path,
    terrain: &TerrainAsset,
    mut ground: TerrainRuntime,
    app: App<Game>,
    options: Options,
) -> Result<()> {
    let backend = if options.vulkan {
        RuntimeConfig::Vulkan(VulkanConfig {
            window_ray_query: true,
            ..Default::default()
        })
    } else {
        RuntimeConfig::D3D12(Default::default())
    };
    let automated = options.demo || options.shots.is_some() || options.trek.is_some();
    let intervals = options.intervals.map(shots::Intervals::new).transpose()?;
    let shots = options
        .shots
        .map(|dir| shots::Gallery::new(dir, options.trek.as_ref().map(|_| options.every)))
        .transpose()?;
    let climate = Climate(ground.scene.daylight);
    let sky = Sky {
        climate,
        env: Environment::new(
            climate.settings(),
            [Keyframe {
                at: 0,
                weather: weather(climate, 0.),
            }],
        )?,
    };
    let settings = TerrainSettings {
        light: Light::Dynamic,
        shadow_quality: Some(sashiko::landscape::ShadowQuality::Lightweight),
        ground_texels_per_metre: Some(960),
        extent: SIZE,
        audio: !options.mute && shots.is_none(),
        capture: shots.as_ref().map(|_| CapturePlane::DisplayColor),
        ..Default::default()
    };
    println!("里山の地形と樹木を読み込んでいます…");
    let fmt = backend.shader_format();
    let root = assets.join("shaders").join(fmt.asset_directory());
    let shader =
        |c: CanvasFragment| std::fs::read(root.join(format!("{}.{}", c.module(), fmt.extension())));
    let hud = FrameCanvas::import(
        fmt,
        Some(&shader(CanvasFragment::Image)?),
        Some(&shader(CanvasFragment::Fill)?),
    )?;
    let store = sashiko::asset::ObjectStore::new(assets.join("terrain"));
    let package = Some((&store, terrain));
    if let Some(s) = &options.startup {
        s.stage("集落と樹木を読み込んでいます")?;
    }
    let decals = hoofprints::prepare(&mut ground, &app.game.trail)?;
    let scene = TerrainScene {
        models: Some(geometry::Models::project(&ground, assets, package)?),
        water: ground.water(terrain.document.to_bytes(), 30)?,
        snapshot: sky.at(&app.game, 0),
        lens: camera(&app.game),
        package,
        ground,
    };
    let content = TerrainContent {
        decals: Some(decals),
        mesh_capacity: models::MESHES,
        hud: Some(hud),
        probe_coverage: ProbeCoverage::Landscape,
        distant_sun: true,
        agx_lut: Some(std::fs::read(assets.join("agx-base.rgba16f")).map_err(|e| {
            format!("AgX LUT (agx-base.rgba16f): {e}. Re-cook the Rainbound Hart assets.")
        })?),
        grade: sashiko_renderer_pbr::passes::post::ColorGrade {
            saturation: 1.12,
            gamma: [1.12; 3],
            gain: [0.94; 3],
            lift: [0.0008; 3],
            ..Default::default()
        },
    };
    let mut host = WindowHost::attach(
        options.startup.as_ref(),
        "雨を曳く鹿   /   里山を読み込んでいます…",
        SIZE,
        input::Controls::default(),
        Duration::from_secs(60),
    )?;
    host.window().set_resizable(false);
    let (mut renderer, mut world, actors) = TerrainRenderer::open_with_content(
        &host,
        assets,
        backend,
        settings,
        scene,
        content,
        models::Models::prepare,
    )?;
    shade(&mut world)?;
    let prefix = world.objects.len();
    let ui = hud::Hud::new(&mut renderer)?;
    let foley = world
        .weather
        .sound
        .live_controller()
        .map(foley::Foley::prepare)
        .transpose()?;
    let window = host.window();
    window.set_title("雨を曳く鹿   /   The Rainbound Hart");
    let mut play = Session {
        app,
        renderer,
        world,
        actors,
        prints: hoofprints::Reveal::default(),
        sky,
        prefix,
        ui,
        foley,
        trek: options.trek,
        shots,
        intervals,
        automated,
        window,
        exit: host.input().exit.clone(),
        shot: None,
        captured: false,
        clean: false,
        paused: false,
        frames: 0,
        contacts: 0,
        started: Instant::now(),
        #[cfg(feature = "memory-profiling")]
        memory: Default::default(),
    };
    host.set_max_fps(std::num::NonZeroU16::new(60));
    let result = host.run(&mut play, None, Duration::from_secs(60));
    play.capture_mouse(false);
    result?;
    play.finish()
}

struct Session {
    app: App<Game>,
    renderer: WindowRenderer,
    world: TerrainRenderer,
    actors: models::Models,
    prints: hoofprints::Reveal,
    sky: Sky,
    prefix: usize,
    ui: hud::Hud,
    foley: Option<foley::Foley>,
    trek: Option<Trek>,
    shots: Option<shots::Gallery>,
    intervals: Option<shots::Intervals>,
    shot: Option<PathBuf>,
    automated: bool,
    window: Arc<NativeWindow>,
    exit: Rc<Cell<bool>>,
    captured: bool,
    clean: bool,
    paused: bool,
    frames: u64,
    contacts: usize,
    started: Instant,
    #[cfg(feature = "memory-profiling")]
    memory: crate::memory::Frames,
}

impl Session {
    fn capture_mouse(&mut self, grab: bool) {
        if grab != self.captured {
            let _ = self.window.set_cursor_grab(if grab {
                CursorGrabMode::Confined
            } else {
                CursorGrabMode::None
            });
            self.window.set_cursor_visible(!grab);
            self.captured = grab;
        }
    }

    fn advance(&mut self, input: &mut input::Controls, elapsed: Duration) -> Result<(bool, bool)> {
        self.paused = input.paused && !self.automated;
        self.clean = (input.clean && !self.paused) || (self.trek.is_some() && self.shots.is_some());
        self.capture_mouse(input.active && !self.paused && !self.automated);
        if !self.automated && std::mem::take(&mut input.cancel_draw) {
            self.app.game.hunter.draw = 0;
        }
        let steps = if self.paused {
            0
        } else if let Some(gallery) = &self.shots {
            gallery.batch(&self.app.game)
        } else if self.automated {
            1
        } else {
            self.app
                .elapsed_ticks(elapsed.min(Duration::from_millis(100)))
        };
        let mut cut = false;
        for _ in 0..steps {
            let action = if let Some(trek) = &mut self.trek {
                trek.input(&self.app.game)
            } else if self.automated {
                pilot::input(&self.app.game)
            } else {
                input.take()
            };
            cut |= action.retry;
            let tick = self.app.game.ticks;
            let old = self.app.game.hunter.feet;
            let eye = self.app.game.view.eye;
            self.app
                .try_advance(1, |_, _| action, |g, a| g.step(&self.world.ground, a))?;
            if let Some(trek) = &mut self.trek {
                trek.observe(&self.app.game, old, eye, &self.world.ground)?;
            }
            if tick != self.app.game.ticks
                && let Some(effects) = &mut self.foley
            {
                if let Some(mixer) = self.world.weather.sound.live_controller() {
                    effects.step(mixer, &self.app.game)?;
                } else {
                    self.foley = None;
                }
            }
            if self.automated {
                pilot::validate(&self.app.game)?;
                if self.finished() {
                    break;
                }
            }
        }
        Ok((cut, steps > 0 && self.app.game.hunter.hp != 0))
    }

    fn finished(&self) -> bool {
        self.trek.as_ref().map_or_else(
            || pilot::finished(&self.app.game),
            |t| t.finished(&self.app.game),
        )
    }

    fn finish(mut self) -> Result<()> {
        let finished = self.finished();
        // Ground uploads own separate submissions from draws and presentation.
        self.world.drain_ground_pages(&mut self.renderer)?;
        #[cfg(feature = "memory-profiling")]
        self.memory.finish();
        let mut runtime = self.renderer.into_runtime()?;
        if let Some(probes) = self.world.probes.take() {
            probes.release(&mut runtime)?;
        }
        // rain_impacts only counts ripples in standing water. The meadow can
        // absorb rain without forming a single pool.
        let drops = self.world.weather.drops.stats();
        let rate = self.world.snapshot.background.rain_mm_h;
        let game = &self.app.game;
        println!(
            "{} frames • {} ticks • {:?} • {} cleansed • {} mm/h • {} falling • {} hits this frame • {} ripples",
            self.frames,
            game.ticks,
            game.chapter,
            game.cleansed,
            rate,
            drops.falling,
            drops.hits,
            self.world.weather.rain_impacts
        );
        if self.automated {
            if !finished {
                return Err("the demonstration was interrupted before the ending".into());
            }
            println!("Rain in the meadow • {} contacts", self.contacts);
            if self.contacts == 0 || drops.falling == 0 || rate < RAIN_MM_H {
                return Err("no sustained rain at the ending".into());
            }
        }
        if let Some(gallery) = self.shots {
            gallery.complete(game)?;
        }
        if let Some(t) = self.trek {
            if self.frames != game.ticks {
                return Err("the trek must present each simulation tick".into());
            }
            t.verify(game)?;
        }
        if let Some(intervals) = self.intervals {
            intervals.finish(game.ticks)?;
        }
        Ok(())
    }
}

impl WindowGame<input::Controls> for Session {
    type Error = Box<dyn std::error::Error>;

    fn resize(&mut self, size: [u32; 2], _: bool) -> Result<()> {
        if !size.contains(&0) && size != SIZE {
            return Err("the game uses a fixed 1280 × 720 surface".into());
        }
        Ok(())
    }

    fn update(&mut self, input: &mut input::Controls, elapsed: Duration) -> Result<()> {
        #[cfg(feature = "memory-profiling")]
        self.memory.mark(|m| &mut m.host);
        self.started = Instant::now();
        let old = self.app.game.hunter.feet;
        let (cut, simulate) = self.advance(input, elapsed)?;
        let game = &self.app.game;
        let lens = camera(game).with_surround(&self.world.ground);
        #[cfg(feature = "memory-profiling")]
        self.memory.mark(|m| &mut m.game);
        if cut {
            self.world.cut_camera(&mut self.renderer, lens)?;
        } else if old != game.hunter.feet {
            self.world.weather.walk(old, game.hunter.feet);
        }
        self.world.lens = lens;
        if simulate {
            self.world.snapshot = self
                .sky
                .at(game, self.world.weather.water.time() + 30 * SECOND);
            self.world.weather.water.advance(&self.world.snapshot)?;
        }
        self.world.simulate(&mut self.renderer, simulate)?;
        self.prints.update(&mut self.world, game)?;
        if self.automated && game.chapter == Chapter::Rain {
            self.contacts += self.world.weather.drops.stats().hits;
        }
        #[cfg(feature = "memory-profiling")]
        self.memory.mark(|m| &mut m.landscape);
        self.actors.pose(&mut self.world, self.prefix, game)?;
        if let Some(gallery) = &mut self.shots {
            self.shot = if let Some(t) = &self.trek {
                gallery.travel(game, t)
            } else {
                gallery.take(game)
            };
        }
        #[cfg(feature = "memory-profiling")]
        self.memory.mark(|m| &mut m.game);
        Ok(())
    }

    fn draw(&mut self) -> Result<Presentation> {
        if self.started.elapsed() > Duration::from_secs(60) {
            return Err("display timeout".into());
        }
        #[cfg(feature = "memory-profiling")]
        self.memory.mark(|m| &mut m.host);
        let game = &self.app.game;
        let draw = |frame: &mut Frame<'_>| {
            self.world.draw(frame)?;
            if !self.clean || game.hunter.hp == 0 {
                self.ui.draw(frame, game, self.paused)?;
            }
            Ok(())
        };
        let result = if self.shot.is_some() && self.renderer.capture_available() {
            self.renderer
                .draw_with_capture(game.ticks, CapturePlane::DisplayColor, draw)?
        } else {
            self.renderer.draw(draw)?
        };
        let outcome = match result {
            PresentOutcome::Presented { .. } => {
                let now = Instant::now();
                let shot = self.shot.take();
                if let Some(path) = &shot {
                    shots::record(&mut self.renderer, game.ticks, path)?;
                }
                if let (Some(gallery), Some(trek)) = (&mut self.shots, &self.trek) {
                    gallery.presented(game, trek, &self.world, shot.is_some())?;
                }
                #[cfg(feature = "memory-profiling")]
                if self.automated && self.shots.is_none() && (self.frames == 31 || self.finished())
                {
                    self.world.drain_ground_pages(&mut self.renderer)?;
                    if !self.renderer.wait_idle(Duration::from_secs(60))? {
                        return Err("demonstration retirement timeout".into());
                    }
                    if self.frames == 31 {
                        self.memory.start();
                    }
                }
                Presentation::Presented(now)
            }
            PresentOutcome::RecreateRequired => return Err("window surface changed".into()),
            _ => Presentation::Retry,
        };
        #[cfg(feature = "memory-profiling")]
        self.memory.mark(|m| &mut m.render);
        Ok(outcome)
    }

    fn presented(&mut self, interval: Duration) {
        if let Some(intervals) = &mut self.intervals {
            intervals.record(interval);
        }
        self.frames += 1;
        if self.automated && self.finished() {
            self.exit.set(true);
        }
    }
}
