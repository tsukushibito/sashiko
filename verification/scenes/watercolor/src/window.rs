//! Windows review loop. Both techniques and both encodings are prepared before
//! the first frame. Capture never reads pixels back from the swapchain.
use crate::{
    TIMEOUT,
    config::{EFFECTS, Options, State, VIEWS, gain},
    save,
    studio::{Setup, Studio},
};
use sashiko_renderer::{
    PipelineResult,
    core::{
        graph::ImageDesc,
        presentation::{PresentMode, PresentOutcome, PresentationConfig},
        runtime::{Runtime, WindowPresenter, WindowReadiness},
    },
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

struct Display {
    presenter: WindowPresenter,
    studio: Studio,
    size: [u32; 2],
}

impl Display {
    fn open(opts: &Options, window: Arc<Window>, size: [u32; 2]) -> PipelineResult<Self> {
        let mut setup = Setup::prepare(opts, size, true)?;
        let presentation = PresentationConfig {
            max_frames: 2,
            max_retired_swapchains: 2,
            desired_images: 3,
            present_mode: PresentMode::Fifo,
        };
        // A presented image can remain live after its rendering graph retires.
        setup
            .prep
            .reserve_image(ImageDesc::rgba8(size[0], size[1]), presentation.max_frames)?;
        let limits = setup.prep.runtime_limits(setup.limits)?;
        let (runtime, mut presenter) = Runtime::for_window(
            setup.api,
            limits,
            setup.prep.working_set(),
            window,
            presentation,
        )?;
        presenter.resize(size[0], size[1]);
        let studio = setup.start(opts, runtime)?;
        Ok(Self {
            presenter,
            studio,
            size,
        })
    }
    fn close(mut self) -> PipelineResult<()> {
        if !self.presenter.close(TIMEOUT)? {
            return Err("timed out draining presentation".into());
        }
        drop(self.presenter);
        self.studio.finish()
    }
    fn show(&mut self, state: State) -> PipelineResult<bool> {
        match self.presenter.prepare()? {
            WindowReadiness::Ready { extent, .. } if extent == (self.size[0], self.size[1]) => {}
            _ => return Ok(false),
        }
        if !self.presenter.has_pending_frame() {
            let (mut receipt, _) = self.studio.draw(state, None)?;
            self.presenter.queue_frame(&mut receipt)?;
        }
        Ok(matches!(
            self.presenter.present_frame(&mut self.studio.runtime)?,
            PresentOutcome::Presented { .. }
        ))
    }
}

struct App {
    opts: Options,
    window: Option<Arc<Window>>,
    display: Option<Display>,
    state: State,
    effect: usize,
    paused: bool,
    drag: bool,
    cursor: Option<PhysicalPosition<f64>>,
    last: Instant,
    resize_at: Option<Instant>,
    snapshot: bool,
    serial: usize,
    frames: usize,
    error: Option<Box<dyn std::error::Error>>,
}

impl App {
    fn title(&self) {
        let Some(window) = &self.window else { return };
        let mut settings = self.state.settings;
        let amount = *gain(&mut settings, self.effect);
        let name = if self.state.pbr {
            "PBR"
        } else {
            VIEWS[settings.view as usize].0
        };
        let play = if self.paused { "paused" } else { "playing" };
        window.set_title(&format!("Watercolor Lab   /   {name}   /   {play}     |     {}  {amount:0.2}     |     ← → select    ↑ ↓ adjust    Enter toggle    D view    Tab style    Space pause    R reset    S save",EFFECTS[self.effect]));
    }
    fn shutdown(&mut self) -> PipelineResult<()> {
        if let Some(old) = self.display.take() {
            old.close()?;
        }
        Ok(())
    }
    fn key(&mut self, key: KeyCode) {
        let s = &mut self.state;
        match key {
            KeyCode::Space => self.paused = !self.paused,
            #[cfg(feature = "pbr-compare")]
            KeyCode::Tab => s.pbr = !s.pbr,
            KeyCode::KeyR => {
                self.state = self.opts.state;
                self.effect = 0;
                self.paused = false;
            }
            KeyCode::KeyD => {
                s.pbr = false;
                s.settings.view = VIEWS[(s.settings.view as usize + 1) % VIEWS.len()].1;
            }
            KeyCode::KeyS => {
                if self.opts.snapshots.is_some() {
                    self.snapshot = true;
                } else {
                    eprintln!("Use --snapshots DIR to enable PNGs.");
                }
            }
            KeyCode::ArrowRight => self.effect = (self.effect + 1) % EFFECTS.len(),
            KeyCode::ArrowLeft => self.effect = (self.effect + EFFECTS.len() - 1) % EFFECTS.len(),
            KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::Enter => {
                s.pbr = false;
                let value = gain(&mut s.settings, self.effect);
                *value = match key {
                    KeyCode::ArrowUp => (*value + 0.1).min(2.),
                    KeyCode::ArrowDown => (*value - 0.1).max(0.),
                    _ if *value > 0. => 0.,
                    _ => 1.,
                };
            }
            _ => return,
        }
        self.title();
    }
    fn smoke_step(&mut self, event_loop: &ActiveEventLoop) {
        match self.frames {
            2 => self.key(KeyCode::Space),
            3 => {
                self.key(KeyCode::Tab);
                self.snapshot = self.opts.snapshots.is_some();
            }
            5 => self.key(KeyCode::Tab),
            6 => self.key(KeyCode::KeyD),
            7 => {
                self.key(KeyCode::ArrowRight);
                self.key(KeyCode::ArrowDown);
            }
            8 => self.key(KeyCode::KeyR),
            9 => {
                let _ = self
                    .window
                    .as_ref()
                    .unwrap()
                    .request_inner_size(PhysicalSize::new(851, 479));
            }
            12 => {
                self.key(KeyCode::Space);
                self.snapshot = self.opts.snapshots.is_some();
            }
            18 => event_loop.exit(),
            _ => {}
        }
    }
    fn paint(&mut self, event_loop: &ActiveEventLoop) -> PipelineResult<()> {
        let window = self.window.as_ref().expect("resumed");
        let PhysicalSize { width, height } = window.inner_size();
        let size = [width, height];
        if size.contains(&0) || self.resize_at.is_some_and(|t| Instant::now() < t) {
            return Ok(());
        }
        self.resize_at = None;
        if self.display.as_ref().is_none_or(|d| d.size != size) {
            let handle = Arc::clone(window);
            self.shutdown()?;
            self.display = Some(Display::open(&self.opts, handle, size)?);
            self.last = Instant::now();
        }
        let display = self.display.as_mut().unwrap();
        let now = Instant::now();
        if !self.paused {
            self.state.time =
                (self.state.time + now.duration_since(self.last).as_secs_f32().min(0.1)) % 4.;
        }
        self.last = now;
        if self.snapshot && !display.presenter.has_pending_frame() {
            let root = self.opts.snapshots.as_ref().unwrap();
            std::fs::create_dir_all(root)?;
            let mode = if self.state.pbr {
                "pbr"
            } else {
                VIEWS[self.state.settings.view as usize].0
            };
            let path = loop {
                self.serial += 1;
                let p = root.join(format!("lab-{:04}-{mode}.png", self.serial));
                if !p.exists() {
                    break p;
                }
            };
            let mut pixels = vec![0; width as usize * height as usize * 4];
            drop(display.studio.draw(self.state, Some(&mut pixels))?);
            save(&path, size, &pixels)?;
            println!("saved {} at {:0.4} s", path.display(), self.state.time);
            self.snapshot = false;
        }
        if display.show(self.state)? {
            self.frames += 1;
            if self.opts.smoke {
                self.smoke_step(event_loop);
            }
        }
        Ok(())
    }
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Box<dyn std::error::Error>) {
        self.error = Some(error);
        event_loop.exit();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let [w, h] = self.opts.size;
        let attrs = Window::default_attributes().with_inner_size(PhysicalSize::new(w, h));
        match el.create_window(attrs) {
            Ok(window) => {
                self.window = Some(Arc::new(window));
                self.title();
            }
            Err(e) => self.fail(el, e.into()),
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(_) => {
                // Coalesce interactive dragging. Do not build zero-size graphs.
                self.resize_at = Some(Instant::now() + Duration::from_millis(95));
            }
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    if key == KeyCode::Escape {
                        el.exit();
                    } else if !event.repeat || matches!(key, KeyCode::ArrowUp | KeyCode::ArrowDown)
                    {
                        self.key(key);
                    }
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => self.drag = state == ElementState::Pressed,
            WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => {
                self.drag = false;
                self.cursor = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let (true, Some(p)) = (self.drag, self.cursor.replace(position)) {
                    self.state.orbit[0] -= (position.x - p.x) as f32 * 0.006;
                    self.state.orbit[1] = (self.state.orbit[1] + (position.y - p.y) as f32 * 0.005)
                        .clamp(-0.25, 1.25);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scroll = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 80.,
                };
                self.state.orbit[2] =
                    (self.state.orbit[2] * (-scroll * 0.085).exp()).clamp(2., 17.);
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.paint(el) {
                    self.fail(el, e);
                }
            }
            _ => {}
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            el.set_control_flow(ControlFlow::Wait);
        } else if let Some(t) = self.resize_at.filter(|t| Instant::now() < *t) {
            el.set_control_flow(ControlFlow::WaitUntil(t));
        } else {
            window.request_redraw();
            el.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(2),
            ));
        }
    }
}

pub fn run(opts: Options) -> PipelineResult<()> {
    let mut app = App {
        state: opts.state,
        opts,
        window: None,
        display: None,
        effect: 0,
        paused: false,
        drag: false,
        cursor: None,
        last: Instant::now(),
        resize_at: None,
        snapshot: false,
        serial: 0,
        frames: 0,
        error: None,
    };
    let event_loop = EventLoop::new()?;
    let result = event_loop.run_app(&mut app);
    app.shutdown()?;
    result?;
    if let Some(e) = app.error {
        return Err(e);
    }
    if app.opts.smoke && app.frames < 18 {
        return Err("smoke test stopped early".into());
    }
    println!("{} frames accepted for presentation", app.frames);
    Ok(())
}
