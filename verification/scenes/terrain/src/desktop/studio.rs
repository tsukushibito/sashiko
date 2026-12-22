mod check;
#[path = "../../../../../tools/sashiko-terrain-editor/src/studio/edit.rs"]
mod edit;
#[path = "../../../../../tools/sashiko-terrain-editor/src/studio/panel.rs"]
mod panel;
#[path = "../../../../../tools/sashiko-terrain-editor/src/studio/rocks.rs"]
mod rocks;
#[path = "../../../../../tools/sashiko-terrain-editor/src/studio/water.rs"]
mod water;
const CAMERA_NAMES: [&str; 6] = ["渓流", "上空", "水辺", "浅瀬", "林道", "全景"];
include!("../../../../../tools/sashiko-terrain-editor/src/studio/core.rs");
pub(super) fn run(
    assets: &Path,
    backend: RuntimeConfig,
    scene: Scene,
    options: &Options,
    workspace: Option<&Path>,
) -> Result<()> {
    let check = options.studio_check.as_deref();
    let folder = if let Some(output) = check {
        std::fs::create_dir(output)?;
        output.join("case")
    } else if let Some(workspace) = workspace {
        workspace.to_owned()
    } else if let Some(user) = &options.profile.user {
        user.join("terrain-review")
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("provide --workspace DIR")?)
            .join("Sashiko")
            .join("terrain-lab")
    };
    let mut policy = sashiko::window::FrameThread::default();
    let status = policy.set(serde_json::from_value(serde_json::json!(
        &options.profile.frame_thread
    ))?)?;
    if let Some(reason) = status.fallback {
        eprintln!("Frame thread: {reason}");
    }
    let review = TerrainReview::open(&folder, || options.document())?;
    eprintln!("Terrain Lab • {}", review.folder().display());
    if check.is_none() {
        restore_palette(assets, review.cook())?;
    } else if assets.join("palette.json").is_file() {
        let palette: sashiko::terrain::GroundPalette =
            serde_json::from_slice(&std::fs::read(assets.join("palette.json"))?)?;
        if palette != review.cook().document().palette {
            return Err("use preview assets matching the studio check source".into());
        }
    }
    let mut editor = Editor::new(review, Light::for_scene(scene));
    // At 16:30 the ridge already hides the sun behind the plumes.
    // A saved climate or an explicit night launch takes precedence.
    let afternoon = matches!(options.camera, Some(camera::PLUMES | camera::VERGE_SHADOW));
    if afternoon {
        editor.hour = BACKLIGHT_HOUR;
    }
    if let Some(next) = other_season(&editor.review.cook().document().scene) {
        editor.message = season_hint(next);
    }
    if options.ground_style.is_some() {
        editor.brush = Brush::Grass;
        editor.message =
            "草地を観察    J  見本全景    F1〜F5  足元    Tab  パネルを隠す".to_owned();
    }
    let extent = options.extent()?;
    let (mut host, mut renderer, mut stage) = open(
        assets,
        backend,
        scene,
        extent,
        false,
        options,
        Some(editor.review.cook().clone()),
    )?;
    options.profile.configure_window(&mut host, &mut renderer)?;
    if check.is_none() && options.profile.max_fps.is_none() {
        // Interactive input and rain advance in fixed 60 Hz steps.
        host.set_max_fps(std::num::NonZeroU16::new(60));
    }
    let restored = editor.resume(&mut stage);
    editor.report(restored, check.is_some())?;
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
    editor.report(incoming, check.is_some())?;
    let mut scripted = check.map(|root| {
        check::Workflow::new(
            root,
            options.edit_samples,
            options.vary_brush,
            options.rock_edits,
        )
    });
    let mut frame = 0;
    while !editor.exit {
        let capture = scripted.as_ref().and_then(|w| w.begin_timing(frame + 1));
        let start = Instant::now();
        host.pump_frame();
        if capture.is_some() {
            sashiko_world_review_core::edit_timing::step("script");
        }
        if host.closed() {
            break;
        }
        frame += 1;
        let window = host.window();
        let input = host.input();
        if let Some(test) = &mut scripted {
            test.before(frame, input, &mut editor, &stage)?;
            test.rollback(frame, &mut editor, &mut stage, &mut renderer)?;
        }
        if capture.is_some() {
            sashiko_world_review_core::edit_timing::step("input");
        }
        let was_typing = input.typing;
        editor.input(input, &mut stage, &mut renderer, scripted.is_some())?;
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
        if capture.is_some() {
            sashiko_world_review_core::edit_timing::step("update");
        }
        editor.update(&mut stage, &mut renderer, scripted.is_some())?;
        if let Some(test) = &mut scripted {
            let end = Instant::now();
            if let Some(capture) = capture {
                test.end_timing(frame, capture, start, end);
            }
            if frame == 1 && afternoon {
                let minute = if options.night { 1320 } else { 910 };
                if stage.rt.snapshot.time.solar != minute * 60 * SECOND {
                    return Err("unexpected initial solar time at the afternoon camera".into());
                }
            }
            test.after(frame, &editor, &stage, end - start)?;
        }
        let output = scripted
            .as_ref()
            .and_then(|t| t.capture(frame, options.all_frames));
        let res = support::present(
            &mut host,
            &mut renderer,
            &mut stage,
            frame,
            output.as_ref().map(|_| CapturePlane::DisplayColor),
            |_, capture| {
                capture::save_png(
                    output.as_deref().ok_or("unexpected editor capture")?,
                    capture,
                )
            },
        );
        if host.closed() && scripted.is_none() {
            break;
        }
        res?;
        if scripted.as_ref().is_some_and(|test| test.finished(frame)) {
            break;
        }
    }
    if let Some(test) = scripted {
        test.finish(frame, &editor, assets, options.vulkan)?;
    }
    // A closed window never publishes an outstanding edit. Reclaim the
    // single bounded worker before releasing the host and its review data.
    if let Some(job) = editor.regeneration.take() {
        drop(job.finish(&mut editor.review));
    }
    stage.finish(renderer)
}

fn verify(e: &Editor, s: &Stage) -> Result<bool> {
    let reopened = TerrainReview::open(e.review.folder(), lab::ravine)?;
    let saved = water::Saved::open(&reopened)?.ok_or("missing published water")?;
    let ground = crate::lab::prepare(reopened.cook())?;
    let mut rain = lab::water(reopened.cook(), &ground)?;
    rain.restore(&saved.water)?;
    Ok(rain.checkpoint() == s.rt.weather.water.checkpoint()
        && saved.wind_clock == s.rt.snapshot.time.wind
        && saved.paused == e.paused
        && saved.rain == e.rain
        && saved.wind == e.wind
        && saved.hour == e.hour
        && saved.surface == water::Saved::capture(e, s).surface
        && (rain.stored_m3() - rain.balance().retained_m3()).abs() < 1e-6)
}
