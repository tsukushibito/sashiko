#[path = "studio/edit.rs"]
mod edit;
#[path = "studio/panel.rs"]
mod panel;
#[path = "studio/rocks.rs"]
mod rocks;
#[path = "studio/water.rs"]
mod water;
const CAMERA_NAMES: [&str; 6] = ["視点1", "視点2", "視点3", "視点4", "視点5", "視点6"];
include!("studio/core.rs");

pub(super) fn run(
    assets: &Path,
    backend: RuntimeConfig,
    light: Light,
    options: &Options,
    folder: &Path,
    source: TerrainDocument,
) -> Result<()> {
    use sashiko_renderer_pbr::core::PresentOutcome;
    let review = TerrainReview::open(folder, || source)?;
    restore_palette(assets, review.cook())?;
    if !options.bare_ground && !plant_ids(&review.cook().document().scene).is_empty() {
        prepare_plants(assets, &review.cook().document().scene)?;
    }
    let mut editor = Editor::new(review, light);
    let (mut host, mut renderer, mut stage) = open(
        assets,
        backend,
        light,
        options,
        editor.review.cook().clone(),
        editor.climate()?,
    )?;
    let extent = stage.rt.extent;
    let restored = editor.resume(&mut stage);
    editor.report(restored, false)?;
    if options.night {
        editor.hour = NIGHT_HOUR;
        editor.rain = 0;
        editor.refresh = true;
    }
    if options.downpour {
        editor.rain = 2;
        editor.refresh = true;
        editor.paused = false;
    }
    stage.env = editor.climate()?;
    let incoming = editor.inbox();
    editor.report(incoming, false)?;

    let mut frame = 0;
    while !editor.exit && options.frames.is_none_or(|limit| frame < limit) {
        let start = Instant::now();
        host.pump(Duration::ZERO);
        if host.closed() {
            break;
        }
        let window = host.window();
        let input = host.input();
        let was_typing = input.typing;
        editor.input(input, &mut stage, &mut renderer, false)?;
        if editor.exit {
            break;
        }
        if was_typing != editor.typing {
            input.typing = editor.typing;
            input.moves.fill(false);
            window.set_ime_allowed(editor.typing);
            if editor.typing {
                use winit::dpi::{PhysicalPosition, PhysicalSize};
                let scale = extent[0] as f32 / SIZE[0];
                window.set_ime_cursor_area(
                    PhysicalPosition::new(1112. * scale, 248. * scale),
                    PhysicalSize::new(220., 24.),
                );
            }
        }
        editor.update(&mut stage, &mut renderer, false)?;

        let mut submitted = false;
        loop {
            match renderer.draw(|f| {
                if submitted {
                    return Err("unexpected second submission".into());
                }
                stage.rt.draw(f)?;
                if let Some(p) = &mut stage.panel {
                    p.draw(f, stage.rt.maps.swatches())?;
                }
                submitted = true;
                Ok(())
            })? {
                PresentOutcome::Presented { .. } => {
                    if frame == 0 {
                        host.finish_startup();
                    }
                    break;
                }
                PresentOutcome::RecreateRequired => {
                    return Err("presentation surface changed".into());
                }
                _ => {
                    host.pump(Duration::ZERO);
                    if host.closed() || start.elapsed() > WAIT {
                        return Err("presentation interrupted".into());
                    }
                }
            }
        }
        frame += 1;
        std::thread::sleep(Duration::from_secs_f64(1. / 60.).saturating_sub(start.elapsed()));
    }
    if let Some(job) = editor.regeneration.take() {
        drop(job.finish(&mut editor.review));
    }
    let mut runtime = renderer.into_runtime()?;
    if let Some(p) = stage.rt.probes.take() {
        p.release(&mut runtime)?
    }
    Ok(())
}
