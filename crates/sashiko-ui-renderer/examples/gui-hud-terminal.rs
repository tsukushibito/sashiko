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
    use std::time::Duration;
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
            let image = scene.record(&mut graph, game, extent)?;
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
                    game.pointer([20., 40.], extent, true);
                    game.pointer([20., 40.], extent, false);
                }
                capture_into(&mut game, &mut pixels)?;
            }
            let delta = Snapshot::now().since(start);
            println!("{mode}: {delta:?}");
            if mode != "warm" {
                assert!(delta.is_allocation_free());
            }
        }
        game.reset();
        game.pointer([20., 40.], extent, true);
        game.pointer([20., 40.], extent, false);
        let start = Snapshot::now();
        for _ in 0..20 {
            game.advance(std::time::Duration::from_millis(16));
            capture_into(&mut game, &mut pixels)?;
        }
        let delta = Snapshot::now().since(start);
        println!("heal tween: {delta:?}");
        assert!(delta.is_allocation_free());
        let start = Snapshot::now();
        for step in 0..20 {
            game.zoom(if step % 2 == 0 { 0.25 } else { -0.25 });
            capture_into(&mut game, &mut pixels)?;
        }
        let delta = Snapshot::now().since(start);
        println!("HUD zoom: {delta:?}");
        assert!(delta.is_allocation_free());
        game.show_loading(Duration::ZERO, 0.);
        capture_into(&mut game, &mut pixels)?;
        let start = Snapshot::now();
        for step in 1..=20 {
            game.show_loading(Duration::from_millis(step * 100), step as f32 / 20.);
            capture_into(&mut game, &mut pixels)?;
        }
        let delta = Snapshot::now().since(start);
        println!("loading: {delta:?}");
        assert!(delta.is_allocation_free());
        game.reset();
        game.toggle_inventory();
        game.advance(std::time::Duration::from_secs(1));
        for _ in 0..4 {
            game.scroll(11.);
            capture_into(&mut game, &mut pixels)?;
        }
        let start = Snapshot::now();
        for _ in 0..20 {
            game.scroll(11.);
            capture_into(&mut game, &mut pixels)?;
        }
        let delta = Snapshot::now().since(start);
        println!("scrolling inventory: {delta:?}");
        assert!(delta.is_allocation_free());
        return validation::check_validation(runtime);
    }
    let mut capture = |game: &mut model::Game| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut pixels = vec![0; 320 * 180 * 4];
        capture_into(game, &mut pixels)?;
        Ok(pixels)
    };
    game.show_loading(Duration::ZERO, 0.25);
    let loading = capture(&mut game)?;
    game.show_loading(Duration::from_millis(250), 0.75);
    let advanced = capture(&mut game)?;
    game.reset();
    let initial = capture(&mut game)?;
    if let Some(path) = std::env::args_os()
        .skip_while(|a| a != "--inventory-frames")
        .nth(1)
    {
        use std::io::Write;
        let mut frames = std::io::BufWriter::new(std::fs::File::create(path)?);
        for frame in 0..250 {
            game.advance(std::time::Duration::from_millis(20));
            if matches!(frame, 35 | 95 | 155 | 165 | 174 | 210) {
                game.toggle_inventory();
            }
            frames.write_all(&capture(&mut game)?)?;
        }
        frames.flush()?;
        return validation::check_validation(runtime);
    }
    let click = |game: &mut model::Game, p| {
        game.pointer(p, extent, true);
        game.pointer(p, extent, false);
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
    // The spinner turns while the bar advances across its middle half.
    assert!(changed(&loading, &advanced, [42, 11, 66, 35]));
    assert!(changed(&loading, &advanced, [34, 41, 74, 47]));
    assert!(!changed(&loading, &advanced, [14, 41, 34, 47]));
    assert!(!changed(&loading, &advanced, [74, 41, 94, 47]));
    assert!(changed(&loading, &advanced, [125, 50, 225, 115]));
    for (a, b) in [(&initial, &after_hud), (&after_hud, &after_terminal)] {
        assert!(changed(a, b, [6, 6, 102, 26]), "HUD label unchanged");
        assert!(changed(a, b, [6, 26, 102, 29]), "HP gauge unchanged");
        assert!(
            changed(a, b, [125, 50, 225, 90]),
            "terminal label unchanged"
        );
    }
    game.advance(std::time::Duration::from_millis(160));
    let middle = capture(&mut game)?;
    game.advance(std::time::Duration::from_millis(160));
    let settled = capture(&mut game)?;
    for rect in [[6, 6, 102, 30], [155, 75, 195, 88]] {
        assert!(changed(&after_terminal, &middle, rect));
        assert!(changed(&middle, &settled, rect));
    }
    assert_eq!(game.hp, 5);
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
            ("loading", &loading),
            ("advanced", &advanced),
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
    game.wall = false;
    game.toggle_inventory();
    let hidden = capture(&mut game)?;
    game.advance(std::time::Duration::from_millis(160));
    let sliding = capture(&mut game)?;
    game.advance(std::time::Duration::from_millis(160));
    let inventory = capture(&mut game)?;
    for rect in [[6, 6, 102, 54], [155, 75, 195, 88]] {
        assert!(changed(&hidden, &sliding, rect));
        assert!(changed(&sliding, &inventory, rect));
    }
    game.pointer([12., 12.], extent, true);
    game.scroll_drag([12., 53.], extent, 0.1);
    game.pointer([35., 40.], extent, false);
    game.scroll(5011.);
    game.reflow();
    game.navigate(0, 1);
    game.confirm();
    game.navigate(1, 0);
    game.confirm();
    let reflowed = capture(&mut game)?;
    assert!(changed(&inventory, &reflowed, [6, 6, 102, 54]));
    assert!(changed(&inventory, &reflowed, [125, 50, 225, 100]));
    game.toggle_settings();
    game.navigate(0, 1);
    game.confirm();
    let settings = capture(&mut game)?;
    assert!(changed(&settings, &reflowed, [6, 6, 102, 54]));
    game.toggle_editor();
    assert!(game.edit(|e| e.insert("HP 10/10\n回復")));
    assert!(game.edit(|e| e.select_all()));
    let editing = capture(&mut game)?;
    assert!(changed(&editing, &settings, [6, 6, 102, 54]));
    assert!(game.back());
    assert!(game.back());
    assert!(game.back());
    game.advance(std::time::Duration::from_secs(1));
    assert!(!game.back());
    game.moving_hud = true;
    game.pointer([20., 20.], extent, true);
    game.motion([80., 70.], extent);
    game.pointer([80., 70.], extent, false);
    assert_eq!(game.viewport(extent).unwrap().origin(), [66, 56]);
    let moved = capture(&mut game)?;
    game.zoom(0.5);
    let zoomed = capture(&mut game)?;
    assert_eq!(game.viewport(extent).unwrap().extent(), [144, 72]);
    assert!(changed(&moved, &zoomed, [52, 46, 66, 56]));
    assert!(!changed(&moved, &zoomed, [196, 0, 320, 180]));
    println!("HUD, perspective terminal, occlusion and full HP verified");
    validation::check_validation(runtime)
}

#[cfg(not(any(feature = "vulkan", all(windows, feature = "d3d12"))))]
fn main() {
    eprintln!("Enable vulkan or d3d12 to run this example.");
    std::process::exit(2);
}
