use super::*;
use sashiko::{
    environment::{Environment, Keyframe, SECOND, Time, Weather},
    landscape::{
        TerrainRenderer, TerrainSettings,
        render::{Lens, Light, TerrainScene},
    },
    math::{Vec2, Vec3},
    window::{KeyCode, WindowControls, WindowHost},
};
use sashiko_renderer_pbr::core::{
    PresentOutcome,
    runtime::{RuntimeConfig, VulkanConfig},
};
use std::{
    path::Path,
    time::{Duration, Instant},
};
#[derive(Default)]
struct Input {
    keys: [bool; 8],
    fast: bool,
    rain: bool,
    night: bool,
    exit: bool,
    look: [f32; 2],
    drag: bool,
}
impl WindowControls for Input {
    fn key(&mut self, key: KeyCode, down: bool) {
        use KeyCode::*;
        match key {
            ShiftLeft | ShiftRight => self.fast = down,
            Escape => self.exit = down,
            KeyR if down => self.rain = !self.rain,
            KeyN if down => self.night = !self.night,
            _ => {
                if let Some(i) = [
                    KeyW, KeyS, KeyA, KeyD, ArrowLeft, ArrowRight, ArrowUp, ArrowDown,
                ]
                .iter()
                .position(|k| key == *k)
                {
                    self.keys[i] = down
                }
            }
        }
    }
    fn focus_lost(&mut self) {
        self.keys.fill(false);
        self.fast = false;
        self.drag = false;
    }
    fn mouse_button(&mut self, _: u16, pressed: bool) {
        self.drag = pressed;
    }
    fn mouse_motion(&mut self, d: [f64; 2]) {
        if self.drag {
            for (a, b) in self.look.iter_mut().zip(d) {
                *a += b as f32 * 0.002;
            }
        }
    }
}
fn weather(rain: f32, wind: f32) -> Weather {
    let wet = (rain / 25.).min(1.);
    Weather {
        temperature_c: 22. - 6. * wet,
        humidity: 0.37 + 0.58 * wet,
        cloud_cover: 0.32 + 0.61 * wet,
        rain_mm_h: rain,
        cloud_base_m: 76.,
        cloud_depth_m: 42.,
        extinction_per_m: 0.00185 + 0.0023 * wet,
        wind: Vec2::new(wind, wind * 0.2),
        gust_mps: wind.abs() * 0.4,
        turbulence_mps: wind.abs() * 0.25,
        ..Weather::default()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    assets: &Path,
    root: &Path,
    asset: &TerrainAsset,
    mut ground: TerrainRuntime,
    mut feet: Vec3,
    camera: Option<CameraSite>,
    args: &[String],
    startup: Option<&sashiko::window::Startup>,
) -> Result<()> {
    let has = |key: &str| args.iter().any(|s| s == key);
    let frames = args
        .windows(2)
        .find(|a| a[0] == "--frames")
        .map(|a| a[1].parse::<u64>())
        .transpose()?;
    let gi = has("--ddgi");
    let backend = if has("--vulkan") {
        RuntimeConfig::Vulkan(VulkanConfig {
            window_ray_query: gi,
            ..Default::default()
        })
    } else {
        RuntimeConfig::D3D12(Default::default())
    };
    let sky = sashiko::landscape::Climate(ground.scene.daylight);
    let settings = TerrainSettings {
        shadow_quality: Some(sashiko::landscape::ShadowQuality::Lightweight),
        ground_texels_per_metre: (!ground.scene.woodland.is_empty()).then_some(960),
        extent: [1920, 1080],
        light: if gi { Light::Dynamic } else { Light::Ibl },
        audio: frames.is_none() && !has("--mute"),
        ..Default::default()
    };
    let mut host = WindowHost::attach(
        startup,
        "Sashiko • Terrain Walk   |   WASD   Shift Run   Drag   R Rain   N Night",
        settings.extent,
        Input {
            rain: has("--rain"),
            night: has("--night"),
            ..Default::default()
        },
        Duration::from_secs(60),
    )?;
    host.window().set_resizable(false);
    let weather = |rain| {
        Environment::new(
            sky.settings(),
            [Keyframe {
                at: 0,
                weather: sky.weather(weather(rain, sky.0.map_or(3., |d| d.wind_mps))),
            }],
        )
    };
    let climate = [weather(0.)?, weather(90.)?];
    let time = |frame, night| {
        sky.on_date(Time {
            solar: if night {
                22 * 3600 * SECOND
            } else {
                u64::from(sky.0.map_or(585, |d| d.minute)) * 60 * SECOND
            },
            weather: frame * 30 * SECOND,
            wind: frame * SECOND / 60,
        })
    };
    host.loading_stage("水と植生を準備しています")?;
    let water = ground.water(asset.document.to_bytes(), 30)?;
    let store = sashiko::asset::ObjectStore::new(root);
    if has("--without-grass") {
        ground.scene.meadow = None;
    }
    let models = ((ground.scene.meadow.is_some()
        || !ground.scene.plants.is_empty()
        || !ground.scene.rocks.is_empty())
        && !has("--bare-ground"))
    .then(|| {
        sashiko::landscape::render::geometry::Models::project(
            &ground,
            assets,
            Some((&store, asset)),
        )
    })
    .transpose()?;
    // A survey station supplies the heading, even when it is high above
    // the terrain. The walker still starts on the ground or bridge deck.
    let start = camera
        .as_ref()
        .or_else(|| ground.scene.cameras.first().filter(|_| sky.0.is_some()));
    let height = start.map_or(1.62, |c| (c.eye[1] - feet.y()).clamp(1.50, 1.74));
    let eye = feet + Vec3::Y * height;
    let lens = start.map_or(Lens::new(eye, 0.15, -0.28), |c| Lens {
        eye,
        ..Lens::look(c.eye, c.target)
    });
    let scene = TerrainScene {
        ground,
        water,
        snapshot: climate[usize::from(has("--rain"))].snapshot(time(0, has("--night"))),
        lens,
        models,
        package: Some((&store, asset)),
    };
    let (mut renderer, mut world) = TerrainRenderer::open(&host, assets, backend, settings, scene)?;
    let mut n = 0;
    'play: while !host.closed() && frames.is_none_or(|f| n < f) {
        let start = Instant::now();
        host.pump(Duration::ZERO);
        let input = host.input();
        if input.exit {
            break;
        }
        n += 1;
        let [w, s, a, d, left, right, up, down] = input.keys.map(|k| u8::from(k) as f32);
        let lens = &mut world.lens;
        lens.yaw += input.look[0] + (right - left) * 0.027;
        lens.pitch = (lens.pitch - input.look[1] + (up - down) * 0.022).clamp(-1.48, 1.48);
        input.look = [0.; 2];
        let (sin, cos) = lens.yaw.sin_cos();
        let step = Vec3::new(cos, 0., sin) * (d - a)
            + Vec3::new(sin, 0., -cos) * (w - s + if frames.is_some() { 1. } else { 0. });
        let next = world
            .ground
            .walk(feet, step * if input.fast { 5.5 / 60. } else { 0.046 });
        if world.ground.query([next.x(), next.z()]).is_some() {
            world.weather.walk(feet, next);
            feet = next;
        }
        lens.eye = feet + Vec3::Y * height;
        world.snapshot = climate[input.rain as usize].snapshot(time(n, input.night));
        world.weather.water.advance(&world.snapshot)?;
        world.simulate(&mut renderer, true)?;
        loop {
            match renderer.draw(|frame| world.draw(frame))? {
                PresentOutcome::Presented { .. } => {
                    if n == 1 {
                        host.finish_startup();
                    }
                    break;
                }
                PresentOutcome::RecreateRequired => {
                    return Err("presentation surface changed".into());
                }
                _ => {
                    host.pump(Duration::ZERO);
                    if host.closed() {
                        break 'play;
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs_f64(1. / 60.).saturating_sub(start.elapsed()));
    }
    let mut runtime = renderer.into_runtime()?;
    if let Some(p) = world.probes.take() {
        p.release(&mut runtime)?;
    }
    println!(
        "presented {n} frames, rain contacts {}, feet {:?}",
        world.weather.rain_impacts, feet
    );
    Ok(())
}
