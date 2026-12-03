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
                    .with_title("Sashiko GUI — click Heal · Space: wall · R: reset")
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
            let image = self.scene.record(
                &mut graph,
                game,
                self.extent,
                self.window.scale_factor() as f32 * 2.,
            )?;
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
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                self.game.cancel();
            }
            WindowEvent::Resized(size) => {
                self.game.cancel();
                d.presenter.discard_frame();
                d.presenter.resize(size.width, size.height);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Some([position.x as f32, position.y as f32])
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if let Some(p) = self.cursor {
                    let size = d.window.inner_size();
                    self.game.pointer(
                        p,
                        [size.width, size.height],
                        d.window.scale_factor() as f32 * 2.,
                        state == ElementState::Pressed,
                    );
                }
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
                    PhysicalKey::Code(KeyCode::Escape) => events.exit(),
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => {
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
                if sample.is_some_and(|(phase, _)| phase == 1) && !d.presenter.has_pending_frame() {
                    if self.game.hp == 10 {
                        self.game.reset();
                    }
                    let scale = d.window.scale_factor() as f32 * 2.;
                    let p = [20. * scale, 40. * scale];
                    self.game.pointer(p, d.extent, scale, true);
                    self.game.pointer(p, d.extent, scale, false);
                }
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
    }
}

pub fn run(config: RuntimeConfig) -> Result<()> {
    let events = EventLoop::new()?;
    let mut host = Host {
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
