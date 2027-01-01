use super::{model::Game, scene::Scene, validation};
use sashiko_renderer::{
    core::{
        graph::GraphPool,
        runtime::{Runtime, RuntimeConfig, WindowPresenter, WindowReadiness},
    },
    passes::output::SdrOutput,
};
use std::{error::Error, sync::Arc, time::Duration};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const TITLE: &str = "Sashiko GUI — click Heal · Space: wall · R: reset · -/=: HUD zoom";

struct Display {
    presented: usize,
    window: Arc<Window>,
    runtime: Runtime,
    presenter: WindowPresenter,
    pool: GraphPool,
    scene: Scene,
    extent: [u32; 2],
}
impl Display {
    fn new(events: &ActiveEventLoop, config: RuntimeConfig, game: &Game) -> Result<Self> {
        let window = Arc::new(
            events.create_window(
                Window::default_attributes()
                    .with_title(TITLE)
                    .with_inner_size(LogicalSize::new(720., 405.)),
            )?,
        );
        let size = window.inner_size();
        let extent = [size.width.max(1), size.height.max(1)];
        let scene = Scene::new(config, extent, game.atlas.desc(), SdrOutput::display(false))?;
        let (runtime, presenter) = Runtime::for_window(
            config,
            Default::default(),
            scene.working_set(),
            Arc::clone(&window),
            Default::default(),
        )?;
        let pool = GraphPool::new(Default::default(), 4)?;
        Ok(Self {
            presented: 0,
            window,
            runtime,
            presenter,
            pool,
            scene,
            extent,
        })
    }
    fn draw(&mut self, game: &mut Game, config: RuntimeConfig) -> Result<()> {
        while self.runtime.poll_frame()?.is_some() {}
        self.presenter.poll()?;
        if !self.presenter.has_pending_frame() {
            let WindowReadiness::Ready { extent: (w, h), .. } = self.presenter.prepare()? else {
                return Ok(());
            };
            if self.extent != [w, h] {
                let scene =
                    Scene::new(config, [w, h], game.atlas.desc(), SdrOutput::display(false))?;
                if let Err(e) = self.runtime.prepare_working_set(scene.working_set()) {
                    if e.capacity()
                        .is_some_and(|c| c.recovery == sashiko_renderer::CapacityRecovery::Poll)
                    {
                        return Ok(());
                    }
                    return Err(e.into());
                }
                self.scene = scene;
                self.extent = [w, h];
            }
            if self.pool.leased_slots() == 4 {
                return Ok(());
            }
            let mut graph = self.pool.begin()?;
            let image = self.scene.record(&mut graph, game, self.extent)?;
            graph.export_image(image)?;
            if let Err(e) = self
                .presenter
                .submit_frame(&mut self.runtime, &graph.compile()?, image)
            {
                if e.capacity()
                    .is_some_and(|c| c.recovery == sashiko_renderer::CapacityRecovery::Poll)
                {
                    return Ok(());
                }
                return Err(e.into());
            }
        }
        if matches!(
            self.presenter.present_frame(&mut self.runtime)?,
            sashiko_renderer::core::PresentOutcome::Presented { .. }
        ) {
            self.presented += 1;
        }
        Ok(())
    }
}
struct Host {
    last_input_tick: std::time::Instant,
    modifiers: winit::keyboard::ModifiersState,
    pad_buttons: u16,
    #[cfg(feature = "memory-profiling")]
    measure: Option<[sashiko_renderer::core::measurement::Snapshot; 2]>,
    smoke: bool,
    config: RuntimeConfig,
    game: Game,
    display: Option<Display>,
    cursor: Option<[f32; 2]>,
    error: Option<Box<dyn Error>>,
}
impl ApplicationHandler for Host {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.display.is_some() {
            return;
        }
        match Display::new(events, self.config, &self.game) {
            Ok(display) => {
                display.window.request_redraw();
                self.display = Some(display);
            }
            Err(e) => {
                self.error = Some(e);
                events.exit();
            }
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(d) = &mut self.display else { return };
        let previous_notice = self.game.edit_notice;
        match event {
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Ime(event) if self.game.editing => {
                use winit::event::Ime;
                match event {
                    Ime::Commit(s) => {
                        self.game.edit(|e| e.insert(&s));
                    }
                    Ime::Preedit(s, selection) => {
                        self.game.edit(|e| e.compose(&s, selection));
                    }
                    Ime::Disabled => {
                        self.game.edit(|e| e.set_preedit(""));
                    }
                    _ => {}
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && self.game.editing =>
            {
                let shift = self.modifiers.shift_key();
                let ctrl = self.modifiers.control_key();
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Escape) => {
                        self.game.back();
                        d.window.set_ime_allowed(self.game.editing);
                    }
                    PhysicalKey::Code(KeyCode::F2) => {
                        self.game.toggle_editor();
                        d.window.set_ime_allowed(false);
                    }
                    PhysicalKey::Code(KeyCode::KeyA) if ctrl => {
                        self.game.edit(|e| e.select_all());
                    }
                    PhysicalKey::Code(KeyCode::KeyC | KeyCode::KeyX) if ctrl => {
                        if !self.game.editor.selected().is_empty()
                            && clipboard_win::set_clipboard_string(self.game.editor.selected())
                                .is_ok()
                            && event.physical_key == PhysicalKey::Code(KeyCode::KeyX)
                        {
                            self.game.edit(|e| e.insert(""));
                        }
                    }
                    PhysicalKey::Code(KeyCode::KeyV) if ctrl => {
                        if let Ok(s) = clipboard_win::get_clipboard_string() {
                            self.game.edit(|e| e.insert(&s.replace("\r\n", "\n")));
                        } else {
                            self.game.edit_notice = Some("クリップボードを読み取れませんでした");
                        }
                    }
                    PhysicalKey::Code(KeyCode::ArrowLeft | KeyCode::ArrowRight) => {
                        self.game.edit(|e| {
                            e.move_grapheme(
                                event.physical_key == PhysicalKey::Code(KeyCode::ArrowRight),
                                shift,
                            )
                        });
                    }
                    PhysicalKey::Code(KeyCode::Backspace | KeyCode::Delete) => {
                        self.game.edit(|e| {
                            e.delete(event.physical_key == PhysicalKey::Code(KeyCode::Delete))
                        });
                    }
                    PhysicalKey::Code(KeyCode::Enter) => {
                        self.game.edit(|e| e.insert("\n"));
                    }
                    _ if !ctrl => {
                        if let Some(s) = event.text
                            && s.chars().all(|c| !c.is_control())
                        {
                            self.game.edit(|e| e.insert(&s));
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Focused(false)
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::ScaleFactorChanged { .. } => {
                self.cursor = None;
                self.game.cancel();
            }
            WindowEvent::Resized(size) => {
                self.cursor = None;
                self.game.cancel();
                d.presenter.discard_frame();
                d.presenter.resize(size.width, size.height);
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = [position.x as f32, position.y as f32];
                self.cursor = Some(p);
                let size = d.window.inner_size();
                self.game.motion(p, [size.width, size.height]);
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if let Some(p) = self.cursor {
                    let size = d.window.inner_size();
                    self.game
                        .pointer(p, [size.width, size.height], state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let units = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => f64::from(y) * 24.,
                    winit::event::MouseScrollDelta::PixelDelta(p) => {
                        let Some(hud) = self.game.viewport(d.window.inner_size().into()) else {
                            return;
                        };
                        p.y * f64::from(hud.logical_size()[1]) / f64::from(hud.extent()[1])
                    }
                };
                self.game.scroll(-units);
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Space) => {
                        self.game.wall = !self.game.wall;
                        self.game.cancel();
                    }
                    PhysicalKey::Code(KeyCode::KeyR) => self.game.reset(),
                    PhysicalKey::Code(KeyCode::Minus) => self.game.zoom(-0.25),
                    PhysicalKey::Code(KeyCode::Equal) => self.game.zoom(0.25),
                    PhysicalKey::Code(KeyCode::KeyI) => self.game.toggle_inventory(),
                    PhysicalKey::Code(KeyCode::F3) => {
                        self.game.cancel();
                        self.game.moving_hud = !self.game.moving_hud;
                    }
                    PhysicalKey::Code(KeyCode::KeyS) => self.game.toggle_settings(),
                    PhysicalKey::Code(KeyCode::F2) => {
                        self.game.toggle_editor();
                        d.window.set_ime_allowed(self.game.editing);
                    }
                    PhysicalKey::Code(KeyCode::ArrowLeft) => self.game.navigate(-1, 0),
                    PhysicalKey::Code(KeyCode::ArrowRight) => self.game.navigate(1, 0),
                    PhysicalKey::Code(KeyCode::ArrowUp) => self.game.navigate(0, -1),
                    PhysicalKey::Code(KeyCode::ArrowDown) => self.game.navigate(0, 1),
                    PhysicalKey::Code(KeyCode::Enter) => self.game.confirm(),
                    PhysicalKey::Code(KeyCode::KeyG) => self.game.reflow(),
                    PhysicalKey::Code(KeyCode::PageDown) => self.game.scroll(48.),
                    PhysicalKey::Code(KeyCode::PageUp) => self.game.scroll(-48.),
                    PhysicalKey::Code(KeyCode::Escape) if !self.game.back() => events.exit(),
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => {
                let now = std::time::Instant::now();
                let frame_time = now.duration_since(self.last_input_tick);
                let elapsed = frame_time.as_secs_f64();
                self.last_input_tick = now;
                let extent = d.window.inner_size().into();
                if let Some(cursor) = self.cursor {
                    self.game.scroll_drag(cursor, extent, elapsed);
                }
                if self.game.editing
                    && let Some(hud) = self.game.viewport(extent)
                {
                    let [x, y] = hud.to_physical(self.game.caret);
                    d.window.set_ime_cursor_area(
                        winit::dpi::PhysicalPosition::new(x, y),
                        winit::dpi::PhysicalSize::new(1u32, (15. * hud.scale()).ceil() as u32),
                    );
                }
                use windows_sys::Win32::UI::Input::XboxController::*;
                let mut state = XINPUT_STATE::default();
                // SAFETY: slot zero writes one XINPUT_STATE to a live local.
                let connected = unsafe { XInputGetState(0, &mut state) } == 0;
                let buttons = if connected { state.Gamepad.wButtons } else { 0 };
                let pressed = buttons & !self.pad_buttons;
                self.pad_buttons = buttons;
                if d.window.has_focus() && pressed & XINPUT_GAMEPAD_B != 0 {
                    self.game.back();
                    d.window.set_ime_allowed(self.game.editing);
                } else if d.window.has_focus() && !self.game.editing {
                    if pressed & XINPUT_GAMEPAD_Y != 0 {
                        self.game.toggle_inventory();
                    }
                    if pressed & XINPUT_GAMEPAD_START != 0 {
                        self.game.toggle_settings();
                    }
                    let axis = |pos, neg| {
                        isize::from(pressed & pos != 0) - isize::from(pressed & neg != 0)
                    };
                    let dx = axis(XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_LEFT);
                    let dy = axis(XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_UP);
                    if dx != 0 || dy != 0 {
                        self.game.navigate(dx, dy);
                    }
                    if pressed & XINPUT_GAMEPAD_A != 0 {
                        self.game.confirm();
                    }
                }
                #[cfg(feature = "memory-profiling")]
                let sample = self.measure.as_ref().and_then(|_| {
                    (d.presented >= 20).then(|| {
                        let changing = d.presented >= 40;
                        (
                            usize::from(changing),
                            sashiko_renderer::core::measurement::Snapshot::now(),
                        )
                    })
                });
                #[cfg(feature = "memory-profiling")]
                if sample.is_some_and(|(phase, _)| phase == 1)
                    && !d.presenter.has_pending_frame()
                    && let Some(hud) = self.game.viewport(extent)
                {
                    if self.game.hp == 10 {
                        self.game.reset();
                    }
                    let p = hud.to_physical([14., 34.]);
                    self.game.pointer(p, extent, true);
                    self.game.pointer(p, extent, false);
                }
                self.game.advance(frame_time);
                if let Err(e) = d.draw(&mut self.game, self.config) {
                    self.error = Some(e);
                    events.exit();
                    return;
                }
                #[cfg(feature = "memory-profiling")]
                if let (Some((phase, start)), Some(samples)) = (sample, self.measure.as_mut()) {
                    samples[phase].accumulate(
                        sashiko_renderer::core::measurement::Snapshot::now().since(start),
                    );
                    if d.presented >= 60 {
                        for (name, s) in ["static", "changing"].into_iter().zip(samples.iter()) {
                            println!("present {name}: {s:?}");
                            if !s.is_allocation_free() {
                                self.error = Some("presentation memory acceptance failed".into());
                            }
                        }
                        events.exit();
                        return;
                    }
                }
                if self.smoke && d.presented >= 4 {
                    events.exit();
                    return;
                }
                if d.window.inner_size().width != 0 && d.window.inner_size().height != 0 {
                    d.window.request_redraw();
                }
            }
            _ => {}
        }
        if self.game.edit_notice != previous_notice {
            d.window.set_title(self.game.edit_notice.unwrap_or(TITLE));
        }
    }
}

pub fn run(config: RuntimeConfig) -> Result<()> {
    let events = EventLoop::new()?;
    let mut host = Host {
        last_input_tick: std::time::Instant::now(),
        modifiers: Default::default(),
        pad_buttons: 0,
        #[cfg(feature = "memory-profiling")]
        measure: std::env::args()
            .any(|arg| arg == "--measure")
            .then(Default::default),
        smoke: std::env::args().any(|arg| arg == "--smoke"),
        config,
        game: Game::new(),
        display: None,
        cursor: None,
        error: None,
    };
    events.run_app(&mut host)?;
    if let Some(mut d) = host.display {
        d.presenter.discard_frame();
        if !d.presenter.close(Duration::from_secs(15))? {
            return Err("presenter close timed out".into());
        }
        drop(d.presenter);
        validation::check_validation(d.runtime)?;
    }
    host.error.map_or(Ok(()), Err)
}
