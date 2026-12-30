//! The same plot and camera script drive captures, timing and free flight.
use super::*;
use sashiko_vegetation_cook::tree::pine::{Design, bark_view};

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
pub(super) enum Mode {
    Off,
    Normal,
    Detail,
    Cards,
}

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(super) enum View {
    #[value(skip)]
    Woodland(satoyama::View),
    Meadow,
    Whole,
    Bark,
    Rake,
    Roots,
    Collar,
    Crown,
    Needles,
    Canopy,
    Sprig,
    CrownFlight,
    Woods,
    Approach,
    Walk,
}

const WHOLE: [[f32; 3]; 2] = [[0., 2.12, 14.8], [1.8, 5.15, 0.]];
const CANOPY: [[f32; 3]; 2] = [[1.65, 7.15, 4.42], [2., 7.88, 1.4]];

#[cfg(test)]
mod tests;
impl View {
    pub(super) fn lens(self, ground: &Ground, tick: u32) -> Result<Lens> {
        let floor = |x, z| {
            ground
                .detail
                .height([x, z])
                .ok_or("camera outside pine plot")
        };
        let base = Vec3::new(0., floor(0., 0.)? - sashiko::terrain::TreeGrove::INSET, 0.);
        let whole = base + Vec3::from(WHOLE[0]);
        let (patch, axis, normal) = bark_view(&Design::meadow());
        let patch = base + patch;
        let tangent = axis.cross(normal);
        let phase = (tick - 1) as f32 * std::f32::consts::TAU / 600.;
        let u = 0.5 - 0.5 * phase.cos();
        let (eye, at) = match self {
            Self::Woodland(view) => return view.lens(ground, tick),
            Self::Meadow => (
                Vec3::new(3., floor(3., 22.)? + 1.74, 22.),
                base + Vec3::new(11.8, 2.48, 0.),
            ),
            Self::Whole => (whole, base + Vec3::from(WHOLE[1])),
            Self::Bark => (patch + normal * 0.30, patch),
            Self::Rake => (patch + normal * 0.19 + tangent * 0.36, patch),
            Self::Roots => (
                base + Vec3::new(-1.25, 0.95, 1.56),
                base + Vec3::new(0.12, 0.51, 0.),
            ),
            // Look along the ray from Whole to the front root junction.
            Self::Collar => {
                let at = base + Vec3::new(0., 0.26, 0.);
                (at + (whole - at) * 0.14, at)
            }
            Self::Needles => (
                base + Vec3::new(2.60, 9.46, 0.69),
                base + Vec3::new(2.62, 9.46, 0.42),
            ),
            Self::Sprig => (
                base + Vec3::new(2.58, 9.47, 0.99),
                base + Vec3::new(2.62, 9.46, 0.42),
            ),
            Self::Canopy => (base + Vec3::from(CANOPY[0]), base + Vec3::from(CANOPY[1])),
            Self::CrownFlight => {
                let near = Vec3::new(2.60, 9.46, 0.69);
                let far = Vec3::new(1.4, 5.5, 13.);
                (
                    base + near + (far - near) * u,
                    base + Vec3::new(2.62, 9.46, 0.42) + Vec3::new(-0.32, -1.86, -0.42) * u,
                )
            }
            Self::Crown => (
                base + Vec3::new(1.4, 5.5, 6.5),
                base + Vec3::new(2.3, 7.6, 0.),
            ),
            Self::Woods => (
                Vec3::new(9., floor(9., -7.)? + 1.55, -7.),
                base + Vec3::new(12., 4., -28.),
            ),
            Self::Approach => {
                let start = base + Vec3::new(-3., 2., 17.);
                (
                    start + (patch + normal * 0.30 - start) * u,
                    patch + Vec3::new(1.55, 3.1, 0.) * (1. - u),
                )
            }
            Self::Walk => {
                let z = 8. - 25. * u;
                let x = 2.7 + 5. * u;
                (
                    Vec3::new(x, floor(x, z)? + 1.6, z),
                    base + Vec3::new(-2. + 18. * u, 4.4, z - 10.),
                )
            }
        };
        Ok(Lens::look(eye.to_array(), at.to_array()))
    }
}

const DIGITS: [KeyCode; 10] = {
    use KeyCode::*;
    [
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
    ]
};
// Visit the original cedar shoots before returning to the canopy for
// the movement check. The ten gallery frames and their timing stay fixed.
const WOODLAND_KEYS: [KeyCode; 11] = {
    use KeyCode::*;
    [
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, KeyT, Digit0,
    ]
};
const VALLEY_KEYS: [KeyCode; satoyama::VALLEY.len()] = {
    use KeyCode::*;
    [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12]
};
const PINE_STATIONS: [View; 10] = [
    View::Meadow,
    View::Whole,
    View::Bark,
    View::Rake,
    View::Roots,
    View::Crown,
    View::Woods,
    View::Collar,
    View::Needles,
    View::Canopy,
];

/// Replay the same key actions as the viewer. Hold each position long
/// enough to finish both five-frame fades before sampling draw counts.
fn exercise(input: &mut Controls, frame: u32, woodland: bool, valley: bool) -> bool {
    use KeyCode::*;
    let keys = [
        Digit1, Digit2, Digit3, KeyB, KeyB, Digit4, Digit5, Digit6, Digit8, KeyB, KeyB, Digit9,
        KeyN, KeyN, Digit0, Digit7,
    ];
    let keys: &[KeyCode] = if woodland { &WOODLAND_KEYS } else { &keys };
    let step = ((frame - 1) / 18) as usize;
    let extra = if valley { &VALLEY_KEYS[..] } else { &[] };
    let mountains = if valley { satoyama::MOUNTAIN.len() } else { 0 };
    let mut sequence = keys
        .iter()
        .chain(extra)
        .copied()
        .chain(std::iter::repeat_n(KeyH, mountains))
        .chain(valley.then_some(KeyP));
    if let Some(k) = sequence.nth(step) {
        if (frame - 1).is_multiple_of(18) {
            input.key(k, true);
            input.key(k, false);
        }
    } else if step == keys.len() + extra.len() + mountains + usize::from(valley) {
        input.key(KeyW, true);
        input.look = [2., 1.];
    } else {
        return true;
    }
    false
}

pub(super) fn run(
    assets: &Path,
    backend: RuntimeConfig,
    scene: Scene,
    options: &Options,
) -> Result<()> {
    let (mut host, mut renderer, mut stage) = open(
        assets,
        backend,
        scene,
        options.extent()?,
        false,
        options,
        None,
    )?;
    options.profile.configure_window(&mut host, &mut renderer)?;
    if options.profile.max_fps.is_none() {
        host.set_max_fps(std::num::NonZeroU16::new(60));
    }
    let checking = options.pine_check || options.satoyama_check;
    let valley = options.satoyama.is_some()
        && lab::satoyama::valley::views(&stage.rt.ground.scene).is_some();
    let mut visited = [false; 6];
    let mut downstream = (options.satoyama == Some(satoyama::View::StreamRun)).then_some(1);
    let mut mountain = satoyama::MOUNTAIN.into_iter().cycle();
    for frame in 1.. {
        host.pump_frame();
        if host.closed() {
            if checking {
                return Err("tree check was interrupted".into());
            }
            break;
        }
        let input = host.input();
        if checking && exercise(input, frame, options.satoyama_check, valley) {
            if options.satoyama_check {
                let (last, tick) = if valley {
                    (satoyama::View::StreamRun, 18)
                } else {
                    (satoyama::View::Canopy, 1)
                };
                let eye = last.lens(&stage.rt.ground, tick)?.eye;
                if downstream.is_some()
                    || (stage.rt.lens.eye - eye).length() < 0.5
                    || !visited.into_iter().all(|v| v)
                {
                    return Err(format!("missing camera motion or tree LODs {visited:?}").into());
                }
                println!(
                    "satoyama check: ten stations, cedar shoots, six crown levels, shadows and movement passed"
                );
                if valley {
                    println!(
                        "satoyama valley: valley and mountain stations, stream traverse and free flight passed"
                    );
                }
                break;
            }
            if (stage.rt.lens.eye - View::Woods.lens(&stage.rt.ground, 1)?.eye).length() < 0.5 {
                return Err("pine free flight did not move".into());
            }
            println!("pine check: ten views, bark and GPU needles on/off/on and movement passed");
            break;
        }
        let mut lens = stage.rt.lens;
        let mut cut = false;
        for e in input.events.drain(..) {
            if let controls::Input::Key(k, false) = e {
                use KeyCode::*;
                match k {
                    KeyH if valley => {
                        lens = mountain.next().unwrap().lens(&stage.rt.ground, 1)?;
                    }
                    KeyP if valley => {
                        downstream = downstream.is_none().then_some(1);
                        continue;
                    }
                    KeyN => {
                        stage.rt.grove.cards_only = !stage.rt.grove.cards_only;
                        continue;
                    }
                    KeyB => stage.rt.grove.hide_relief = !stage.rt.grove.hide_relief,
                    KeyT if options.satoyama.is_some() => {
                        lens =
                            View::Woodland(satoyama::View::CedarTip).lens(&stage.rt.ground, 1)?;
                    }
                    Escape => return stage.finish(renderer),
                    _ => {
                        if valley && let Some(i) = VALLEY_KEYS.iter().position(|&key| key == k) {
                            lens = satoyama::VALLEY[i].lens(&stage.rt.ground, 1)?;
                            cut = true;
                            continue;
                        }
                        let Some(i) = DIGITS.iter().position(|&key| k == key) else {
                            continue;
                        };
                        let view = if options.satoyama.is_some() {
                            View::Woodland(satoyama::STATIONS[i])
                        } else {
                            PINE_STATIONS[i]
                        };
                        lens = view.lens(&stage.rt.ground, 1)?;
                    }
                }
                cut = true;
            }
        }
        let [dx, dy] = std::mem::take(&mut input.look);
        // Hand the camera back at the current position on input or at
        // the bridge. Only the jump to the upstream end is a camera cut.
        if cut || dx != 0. || dy != 0. || input.moves[..6].iter().any(|&k| k) {
            downstream = None;
        }
        if let Some(tick) = downstream {
            lens = satoyama::View::StreamRun.lens(&stage.rt.ground, tick)?;
            cut = tick == 1;
            downstream = (tick <= lab::satoyama::valley::STREAM_STEPS).then_some(tick + 1);
        }
        lens.yaw += dx * 0.003;
        lens.pitch = (lens.pitch - dy * 0.003).clamp(-1.53, 1.53);
        let [left, right, forward, back, down, up, fast] = input.moves;
        let [r, _, f] = lens.axes();
        let step = |a: bool, b: bool| (a as i32 - b as i32) as f32;
        let speed = if fast && valley {
            0.57
        } else if fast {
            0.18
        } else {
            0.037
        };
        let eye = lens.eye
            + (r * step(right, left) + Vec3::Y * step(up, down) + f * step(forward, back)) * speed;
        if let Some(y) = stage.rt.ground.detail.height([eye.x(), eye.z()]) {
            lens.eye = Vec3::new(eye.x(), eye.y().max(y + 0.14), eye.z());
        }
        stage.free = Some(lens);
        if cut {
            stage.rt.cut_camera(&mut renderer, lens)?;
        }
        stage.update(&mut renderer, frame, false)?;
        support::present(&mut host, &mut renderer, &mut stage, frame, None, |_, _| {
            Ok(())
        })?;
        if frame == 1 {
            host.finish_startup();
        }
        if options.satoyama_check && frame.is_multiple_of(18) {
            let c = stage.rt.woodland.counts;
            for (seen, n) in visited.iter_mut().zip(c.levels) {
                *seen |= n > 0;
            }
            let key = WOODLAND_KEYS.get((frame / 18 - 1) as usize);
            if valley
                && frame as usize / 18
                    == WOODLAND_KEYS.len() + VALLEY_KEYS.len() + satoyama::MOUNTAIN.len() + 1
            {
                let expected = satoyama::View::StreamRun.lens(&stage.rt.ground, 18)?;
                if downstream != Some(19) || (stage.rt.lens.eye - expected.eye).length() > 0.01 {
                    return Err("stream traverse did not start".into());
                }
            }
            if valley
                && let Some(i) = (frame as usize / 18 - 1).checked_sub(WOODLAND_KEYS.len())
                && let Some(&view) = satoyama::VALLEY.iter().chain(&satoyama::MOUNTAIN).nth(i)
            {
                let expected = view.lens(&stage.rt.ground, 1)?;
                if (expected.eye - stage.rt.lens.eye).length() > 0.01 {
                    return Err(format!("missing valley camera {view:?}").into());
                }
            }
            if key == Some(&KeyCode::KeyT)
                && (c.shoots == 0 || c.levels[0] == 0 || c.branch_shadows == 0)
            {
                return Err(format!(
                    "missing original cedar shoots or nearby shadows at frame {frame}: {c:?}"
                )
                .into());
            }
            if c.total == 0
                || c.triangles == 0
                || c.casters > c.caster_limit
                || c.caster_limit >= c.total
                || (frame == 18
                    && (stage.rt.grove.counts.triangles == 0 || c.shadow_triangles == 0))
            {
                return Err(format!("missing mixed forest at frame {frame}: {c:?}").into());
            }
        }
        if options.pine_check && frame.is_multiple_of(18) {
            let c = stage.rt.grove.counts;
            let step = frame / 18;
            if matches!(step, 12..=15) && (c.needle_shoots > 0) != (step != 13) {
                return Err(format!("pine needle path missing at frame {frame}: {c:?}").into());
            }
            if c.triangles == 0
                || (c.bark_meshlets > 0) != matches!(frame / 18, 3 | 5 | 6 | 7 | 9 | 11)
            {
                return Err(format!("unexpected tree draws at frame {frame}: {c:?}").into());
            }
        }
    }
    stage.finish(renderer)
}
