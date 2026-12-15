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
    ticks: Option<u64>,
    scene: Option<Scene>,
    vulkan: bool,
    frames: Option<usize>,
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
                    _ => return Err("expected stack, domino or rain".into()),
                })
            }
            "--ticks" => options.ticks = Some(value()?.parse()?),
            "--frames" => options.frames = Some(value()?.parse()?),
            "--vulkan" => options.vulkan = true,
            "--shot" => options.shot = Some(value()?.into()),
            "--help" | "-h" => {
                println!(
                    "physics-lab [--scene stack|domino|rain] [--ticks N]\nWindows desktop: [--vulkan] [--frames N] [--shot new.png (capture feature)]"
                );
                return Ok(());
            }
            _ => return Err(format!("unknown argument {arg}").into()),
        }
    }
    if options.frames == Some(0) || options.shot.is_some() && options.frames.is_some() {
        return Err("use a positive --frames count or --shot alone".into());
    }
    let lab = Lab::new(options.scene.unwrap_or(Scene::Stack))?;
    #[cfg(all(windows, feature = "desktop"))]
    {
        desktop::run(lab, options)
    }
    #[cfg(not(all(windows, feature = "desktop")))]
    {
        let mut lab = lab;
        if options.vulkan || options.frames.is_some() || options.shot.is_some() {
            return Err("viewing requires Windows and --features desktop".into());
        }
        for scene in lab::SCENES {
            if options.scene.is_some_and(|s| s != scene) {
                continue;
            }
            lab.select(scene)?;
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
