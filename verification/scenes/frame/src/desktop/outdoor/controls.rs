use super::*;
use sashiko_renderer_pbr::core::PresentOutcome;
use std::time::Instant;

pub(crate) fn interactive(
    scene: Scene,
    assets: &Path,
    backend: RuntimeConfig,
    mut options: Options,
) -> Result<()> {
    let Scene::Environment(route) = scene else {
        return Err("select an env-* scene for interactive use".into());
    };
    options.interactive = true;
    let mut file = options.sky.clone().unwrap_or_else(|| preset(assets, route));
    let (mut host, mut renderer, mut stage) =
        super::super::open(assets, backend, scene, [1280, 720], false, &options)?;
    let window = host.window();
    let mut tick = 1u32;
    let mut rate = 60u64;
    let mut paused = false;
    let mut selected = 0usize;
    let mut hud = true;
    let mut clock = Instant::now();
    let mut title = String::with_capacity(256);
    let mut pending = false;
    while !host.closed() {
        host.pump(Duration::ZERO);
        if host.closed() {
            break;
        }
        if !pending {
            let lab = stage.lab.as_mut().expect("outdoor");
            let state = &mut lab.state;
            state.cut = tick == 1;
            if let Some(k) = host.input().key.take() {
                use KeyCode::*;
                let m = &mut state.moons[selected];
                let mut reload = None;
                state.cut = true;
                match k {
                    Escape => break,
                    Space => paused = !paused,
                    ArrowLeft => state.time.solar = state.time.solar.saturating_sub(1800 * SECOND),
                    ArrowRight => state.time.solar = state.time.solar.saturating_add(1800 * SECOND),
                    ArrowUp => state.time.solar = state.time.solar.saturating_add(DAY),
                    ArrowDown => state.time.solar = state.time.solar.saturating_sub(DAY),
                    KeyT => {
                        rate = match rate {
                            1 => 60,
                            60 => 600,
                            600 => 3600,
                            _ => 1,
                        }
                    }
                    KeyC => {
                        state.camera = (state.camera + 1) % if lab.storm.is_some() { 6 } else { 4 }
                    }
                    KeyD | KeyY | KeyX | KeyN | KeyO | KeyU if lab.storm.is_some() => {
                        let storm = lab.storm.as_mut().unwrap();
                        match k {
                            KeyD => {
                                storm.intensity = match storm.intensity as u32 {
                                    0 => 3.,
                                    3 => 10.,
                                    10 => 18.,
                                    18 => 24.,
                                    _ => 0.,
                                };
                                state.cloud = Some(if storm.intensity == 0. {
                                    0.
                                } else {
                                    0.65 + storm.intensity * 0.01
                                });
                            }
                            KeyY => {
                                storm.speed = match storm.speed {
                                    1 => 60,
                                    60 => 600,
                                    600 => 3600,
                                    _ => 1,
                                }
                            }
                            KeyX => storm.reset(state.time),
                            KeyN => storm.sound.enabled[0] = !storm.sound.enabled[0],
                            KeyO => storm.sound.enabled[1] = !storm.sound.enabled[1],
                            KeyU if !options.no_ssr => storm.ssr = !storm.ssr,
                            _ => (),
                        }
                    }
                    KeyW => {
                        state.wind = Some(match state.wind.unwrap_or(-1.) as i32 {
                            0 => 5.,
                            5 => 12.,
                            12 => -8.,
                            _ => 0.,
                        })
                    }
                    KeyF => {
                        state.fog = Some(if state.fog.unwrap_or(0.) < 0.01 {
                            0.035
                        } else {
                            0.0005
                        })
                    }
                    KeyB => state.cloud = Some((state.cloud.unwrap_or(0.) + 0.25) % 1.25),
                    KeyM => selected = (selected + 1) % lab.maps.sky.settings().moons.len().max(1),
                    KeyV => m.visible = !m.visible,
                    KeyP => m.phase = Some((m.phase.unwrap_or(0.) + 0.125) % 1.),
                    BracketLeft => m.size = (m.size / 1.25).max(0.1),
                    BracketRight => m.size = (m.size * 1.25).min(64.),
                    KeyS => state.density = (state.density + 0.25) % 1.25,
                    KeyG => state.galaxy = !state.galaxy,
                    KeyE => state.exposure = (state.exposure + 1) % 3,
                    Equal => state.fixed = (state.fixed + 1.).min(9.),
                    Minus => state.fixed = (state.fixed - 1.).max(-24.),
                    KeyA => {
                        state.speed = if state.speed >= 4. {
                            0.5
                        } else {
                            state.speed * 2.
                        }
                    }
                    KeyI if lab.probes.is_some() => state.gi = !state.gi,
                    KeyK if route == "env-rain-gi" && lab.probes.is_some() => {
                        // Keep the irradiance history so the response to this change is visible.
                        state.cut = tick == 1;
                        state.wet_gi = !state.wet_gi
                    }
                    KeyH => hud = !hud,
                    KeyR => reload = Some(file.clone()),
                    Digit1 => reload = Some(preset(assets, "env-cycle")),
                    Digit2 => reload = Some(preset(assets, "env-moons")),
                    Digit3 => reload = Some(preset(assets, "env-moon")),
                    _ => state.cut = false,
                }
                if let Some(next) = reload {
                    match lab.maps.reload(&mut renderer, &next) {
                        Ok(()) => {
                            file = next;
                            selected = 0;
                            state.moons = Default::default()
                        }
                        Err(e) => eprintln!("Keeping active sky: {e}"),
                    }
                }
                if state.wind.is_some() || state.cloud.is_some() || state.fog.is_some() {
                    let mut w = lab.snapshot.background;
                    if let Some(storm) = &lab.storm {
                        w.rain_mm_h = storm.intensity;
                    }
                    if let Some(x) = state.wind {
                        w.wind = Vec2::new(x, 0.);
                        w.gust_mps = 0.;
                        w.turbulence_mps = 0.;
                    }
                    if let Some(x) = state.cloud {
                        w.cloud_cover = x;
                        if lab.storm.is_some() {
                            w.humidity = 0.46 + 0.49 * x;
                            w.temperature_c = 26. - 9. * x;
                        }
                    }
                    if let Some(x) = state.fog {
                        w.extinction_per_m = x
                    }
                    lab.environment = Environment::new(
                        Settings {
                            site: Site {
                                latitude_deg: -35.5,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                        [Keyframe { at: 0, weather: w }],
                    )?;
                }
            }
            if tick == 1 || state.cut || tick.is_multiple_of(15) {
                use std::fmt::Write;
                title.clear();
                title.push_str("Sashiko");
                if hud && let Some(storm) = &lab.storm {
                    let p = storm.probe();
                    let audio = storm.sound.levels;
                    let time = state.time.solar / SECOND;
                    write!(
                        &mut title,
                        " rain  {:02}:{:02} | {:.0} mm/h x{} | wind {:.1} m/s | film {:.0}% pool {:.2} mm | {} R {:.0}% W {:.0}% | {} | {}",
                        time / 3600 % 24,
                        time / 60 % 60,
                        storm.intensity,
                        if paused { 0 } else { storm.speed },
                        lab.snapshot.wind.sample(Vec3::ZERO).x(),
                        100. * p.film,
                        p.pool_mm,
                        if storm.sound.live() {
                            "audio"
                        } else {
                            "offline"
                        },
                        100. * audio[0],
                        100. * audio[1],
                        if lab.probes.is_none() && scene.probes() {
                            "IBL (DDGI unavailable)"
                        } else if !state.gi {
                            "IBL"
                        } else if state.wet_gi {
                            "DDGI wet"
                        } else {
                            "DDGI fixed"
                        },
                        if storm.ssr { "SSR" } else { "SSR off" }
                    )?;
                } else if hud {
                    let time = state.time.solar / SECOND;
                    let l = lab.light;
                    let moon = l.moons[selected];
                    let ev = renderer.adapted_ev().unwrap_or_default();
                    write!(
                        &mut title,
                        "  d{} {:02}:{:02} x{} | Sun {:.1}° | Moon {} {:.1}° {:.0}% | direct {:.4} sky {:.4} lx | EV {:.1} ({}) | {}",
                        time / 86400 + 1,
                        time / 3600 % 24,
                        time / 60 % 60,
                        if paused { 0 } else { rate },
                        l.sun.direction.y().asin().to_degrees(),
                        selected + 1,
                        moon.direction.y().asin().to_degrees(),
                        moon.illuminated * 100.,
                        l.direct_lux,
                        l.sky_lux,
                        ev,
                        ["fixed", "auto+4", "auto+9"][state.exposure as usize],
                        if state.gi && lab.probes.is_some() {
                            "DDGI"
                        } else {
                            "IBL"
                        }
                    )?;
                }
                window.set_title(&title);
            }
            stage.update(&mut renderer, tick, false)?;
        }
        match renderer.draw(|f| stage.draw(f))? {
            PresentOutcome::Presented { .. } => {
                pending = false;
                let dt = clock.elapsed().as_secs_f64().min(0.1);
                clock = Instant::now();
                if !paused {
                    let lab = stage.lab.as_mut().unwrap();
                    let time = &mut lab.state.time;
                    let step = (dt * SECOND as f64).round() as u64;
                    time.solar = time.solar.saturating_add(step * rate);
                    time.wind = time.wind.saturating_add(step);
                    time.weather = if let Some(storm) = &lab.storm {
                        time.weather.saturating_add(step * storm.speed)
                    } else {
                        (time.weather + step) % (65 * SECOND / 60)
                    };
                }
                tick = tick.saturating_add(1);
            }
            PresentOutcome::RecreateRequired => return Err("surface changed".into()),
            _ => pending = true,
        }
    }
    stage.finish(renderer)
}
