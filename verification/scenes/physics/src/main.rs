mod cloth;
#[cfg(all(windows, feature = "desktop"))]
mod desktop;
mod lab;

use lab::{Lab, Scene};
#[cfg(all(windows, feature = "desktop", feature = "memory-profiling"))]
#[global_allocator]
static HEAP: sashiko_heap::CountingAllocator<std::alloc::System> =
    sashiko_heap::CountingAllocator::new(std::alloc::System);
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
struct Options {
    action: cloth::Action,
    ticks: Option<u64>,
    scene: Option<Scene>,
    vulkan: bool,
    frames: Option<usize>,
    stride: Option<std::num::NonZeroUsize>,
    shot: Option<std::path::PathBuf>,
}

fn main() -> Result<()> {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or("missing option value");
        match arg.as_str() {
            "--scene" => {
                options.scene = Some(match value()?.as_str() {
                    "stack" => Scene::Stack,
                    "domino" => Scene::Domino,
                    "rain" => Scene::Rain,
                    "cloth" => Scene::Cloth,
                    _ => return Err("expected stack, domino, rain or cloth".into()),
                })
            }
            "--motion" => {
                let name = value()?;
                options.action.motion = cloth::MOTIONS
                    .into_iter()
                    .find(|m| format!("{m:?}").eq_ignore_ascii_case(&name))
                    .ok_or("expected lift, swing, bend, stop, turn, teleport or stance")?;
            }
            "--wind" => {
                options.action.wind = value()?.parse()?;
                if !matches!(options.action.wind, 0 | 5 | 15) {
                    return Err("expected wind 0, 5 or 15".into());
                }
            }
            "--gusts" => options.action.gusts = true,
            "--ticks" => options.ticks = Some(value()?.parse()?),
            "--frames" => options.frames = Some(value()?.parse()?),
            "--stride" => options.stride = Some(value()?.parse()?),
            "--vulkan" => options.vulkan = true,
            "--shot" => options.shot = Some(value()?.into()),
            "--help" | "-h" => {
                println!(
                    "physics-lab [--scene stack|domino|rain|cloth] [--ticks N]\nCloth: [--motion lift|swing|bend|stop|turn|teleport|stance] [--wind 0|5|15] [--gusts]\nWindows desktop: [--vulkan] [--frames N [--stride N]] [--shot new.png (directory with --frames, capture feature)]"
                );
                return Ok(());
            }
            _ => return Err(format!("unknown argument {arg}").into()),
        }
    }
    if options.frames == Some(0) || options.stride.is_some() && options.frames.is_none() {
        return Err("use a positive --frames count with --stride".into());
    }
    let mut lab = Lab::new(Scene::Stack)?;
    lab.cloth.action = options.action;
    #[cfg(all(windows, feature = "desktop"))]
    {
        if let Some(scene) = options.scene {
            lab.select(scene)?;
        }
        desktop::run(lab, options)
    }
    #[cfg(not(all(windows, feature = "desktop")))]
    {
        if options.vulkan || options.frames.is_some() || options.shot.is_some() {
            return Err("viewing requires Windows and --features desktop".into());
        }
        for scene in lab::SCENES {
            if options.scene.is_some_and(|s| s != scene) {
                continue;
            }
            lab.select(scene)?;
            if scene == Scene::Cloth {
                let mut stats: [cloth::Metrics; 3] = Default::default();
                for t in 0..=options.ticks.unwrap_or(240) {
                    if t > 0 {
                        lab.step()?;
                    }
                    for (s, m) in lab.cloth.samples[lab.cloth.active()].iter().zip(&mut stats) {
                        m.measure(s);
                    }
                }
                for (s, m) in lab.cloth.samples[lab.cloth.active()].iter().zip(stats) {
                    println!(
                        "{:?} {:?} tick={} peak_depth_mm={:.5} surface_mm={:.3} peak_stretch_pct={:.2} last_delta_mm={:.4}",
                        options.action.motion,
                        s.cut,
                        lab.tick(),
                        m.depth * 1000.,
                        m.surface * 1000.,
                        m.strain * 100.,
                        m.residual * 1000.
                    );
                    if s.cut.strip() {
                        println!(
                            "{:?} peak_behind_mm={:.5} peak_hem_gap_mm={:.3}",
                            s.cut,
                            m.behind * 1000.,
                            m.gap * 1000.
                        );
                    }
                }
                continue;
            }
            for _ in 0..options.ticks.unwrap_or(480) {
                lab.step()?;
            }
            println!(
                "{scene:?} tick={} boxes={} awake={} contact_starts={} hash={:016x}",
                lab.world.tick(),
                lab.pieces().len(),
                lab.awake()?,
                lab.impacts,
                lab.world.state_hash()
            );
        }
        Ok(())
    }
}
