//! Exercise the same view in a HUD and a perspective-projected wall terminal.
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static HEAP: sashiko_renderer::core::measurement::CountingAllocator<std::alloc::System> =
    sashiko_renderer::core::measurement::CountingAllocator::new(std::alloc::System);
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[path = "gui_hud_terminal/model.rs"]
mod model;
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[path = "../../sashiko-renderer/examples/support/output_assets.rs"]
mod output_assets;
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[path = "gui_hud_terminal/scene.rs"]
mod scene;
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[path = "../../sashiko-renderer/tests/support/frame_canvas.rs"]
#[allow(dead_code)]
mod shaders;
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[path = "../../sashiko-renderer/examples/support/validation.rs"]
mod validation;

#[cfg(all(
    windows,
    feature = "presentation",
    any(feature = "vulkan", feature = "d3d12")
))]
#[path = "gui_hud_terminal/window.rs"]
mod window;

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use sashiko_renderer::{
        core::{
            graph::GraphPool,
            runtime::{Runtime, RuntimeConfig},
        },
        passes::output::SdrOutput,
    };
    let config = match std::env::args().nth(1).as_deref() {
        #[cfg(feature = "vulkan")]
        Some("vulkan") => RuntimeConfig::Vulkan(Default::default()),
        #[cfg(all(windows, feature = "d3d12"))]
        Some("d3d12") => RuntimeConfig::D3D12(Default::default()),
        _ => return Err("select a compiled backend: vulkan or d3d12".into()),
    };
    #[cfg(all(windows, feature = "presentation"))]
    if std::env::args().any(|arg| arg == "--window") {
        return window::run(config);
    }
    let mut game = model::Game::new();
    let extent = [320, 180];
    let mut scene =
        scene::Scene::new(config, extent, game.atlas.desc(), SdrOutput::capture(false))?;
    let mut runtime = Runtime::new(config, Default::default(), scene.working_set())?;
    let mut pool = GraphPool::new(Default::default(), 1)?;
    let mut capture_into =
        |game: &mut model::Game, pixels: &mut [u8]| -> Result<(), Box<dyn std::error::Error>> {
            let mut graph = pool.begin()?;
            let image = scene.record(&mut graph, game, extent, 1.)?;
            let read = graph.readback_image("demo capture", image)?;
            let submission = runtime.submit(&graph.compile()?)?;
            let mut result = runtime
                .wait_for_frame(submission.id(), std::time::Duration::from_secs(15))?
                .ok_or("capture timed out")?;
            result.readback_into(read, pixels)?;
            Ok(())
        };
    #[cfg(feature = "memory-profiling")]
    if std::env::args().any(|arg| arg == "--measure") {
        use sashiko_renderer::core::measurement::Snapshot;
        let mut pixels = vec![0; 320 * 180 * 4];
        for mode in ["warm", "static", "changing"] {
            let start = Snapshot::now();
            for _ in 0..20 {
                if mode != "static" {
                    if game.hp == 10 {
                        game.reset();
                    }
                    game.pointer([20., 40.], extent, 1., true);
                    game.pointer([20., 40.], extent, 1., false);
                }
                capture_into(&mut game, &mut pixels)?;
            }
            let delta = Snapshot::now().since(start);
            println!("{mode}: {delta:?}");
            if mode != "warm" {
                assert!(delta.is_allocation_free());
            }
        }
        return validation::check_validation(runtime);
    }
    let mut capture = |game: &mut model::Game| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut pixels = vec![0; 320 * 180 * 4];
        capture_into(game, &mut pixels)?;
        Ok(pixels)
    };
    let initial = capture(&mut game)?;
    let click = |game: &mut model::Game, p| {
        game.pointer(p, extent, 1., true);
        game.pointer(p, extent, 1., false);
    };
    click(&mut game, [20., 40.]);
    assert_eq!(game.hp, 4);
    let after_hud = capture(&mut game)?;
    // Project the center of the button (local x=0, y=0.5) into the window.
    let p = [
        160. + 90. * model::FOCAL * model::WORLD_CENTER[0] / model::WORLD_CENTER[2],
        90. + 90. * model::FOCAL * 0.5 * model::WORLD_V / model::WORLD_CENTER[2],
    ];
    click(&mut game, p);
    assert_eq!(game.hp, 5);
    let after_terminal = capture(&mut game)?;
    let changed = |a: &[u8], b: &[u8], rect: [usize; 4]| {
        (rect[1]..rect[3]).any(|y| {
            (rect[0]..rect[2]).any(|x| {
                let offset = 4 * (y * 320 + x);
                a[offset..offset + 4] != b[offset..offset + 4]
            })
        })
    };
    for (a, b) in [(&initial, &after_hud), (&after_hud, &after_terminal)] {
        assert!(changed(a, b, [6, 6, 102, 30]), "HUD label unchanged");
        assert!(
            changed(a, b, [125, 50, 225, 90]),
            "terminal label unchanged"
        );
    }
    game.wall = true;
    click(&mut game, p);
    assert_eq!(game.hp, 5);
    let blocked = capture(&mut game)?;
    if let Some(dir) = std::env::args_os()
        .skip_while(|arg| arg != "--capture-dir")
        .nth(1)
    {
        std::fs::create_dir_all(&dir)?;
        for (name, pixels) in [
            ("initial", &initial),
            ("hud", &after_hud),
            ("terminal", &after_terminal),
            ("wall", &blocked),
        ] {
            let file =
                std::fs::File::create(std::path::Path::new(&dir).join(format!("{name}.png")))?;
            let mut png = png::Encoder::new(std::io::BufWriter::new(file), 320, 180);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header()?.write_image_data(pixels)?;
        }
    }
    let offset = 4 * (p[1] as usize * 320 + p[0] as usize);
    assert_ne!(
        &blocked[offset..offset + 4],
        &after_terminal[offset..offset + 4]
    );
    for _ in 0..8 {
        click(&mut game, [20., 40.]);
    }
    assert_eq!(game.hp, 10);
    game.reset();
    assert_eq!(game.hp, 3);
    println!("HUD, perspective terminal, occlusion and full HP verified");
    validation::check_validation(runtime)
}

#[cfg(not(any(feature = "vulkan", all(windows, feature = "d3d12"))))]
fn main() {
    eprintln!("Enable vulkan or d3d12 to run this example.");
    std::process::exit(2);
}
