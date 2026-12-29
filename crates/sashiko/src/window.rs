//! Native Windows event host shared by standalone games and embedded previews.
#[cfg(feature = "frame-profiling")]
use sashiko_renderer_pbr::core::profiling::trace;
use std::{
    num::NonZeroU16,
    sync::Arc,
    time::{Duration, Instant},
};
pub use winit::event::WindowEvent;
pub use winit::keyboard::KeyCode;
pub use winit::window::CursorGrabMode;
pub use winit::window::Window as NativeWindow;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::ElementState,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::PhysicalKey,
    platform::{pump_events::EventLoopExtPumpEvents, windows::EventLoopBuilderExtWindows},
    window::{Window, WindowId},
};

#[cfg(feature = "startup")]
mod startup;
#[cfg(feature = "startup")]
pub use startup::{LoadingScreen, Startup, StartupOptions};

enum Events {
    Local(EventLoop<()>),
    #[cfg(feature = "startup")]
    Remote(startup::Remote),
}

mod child;
pub use child::HostChild;
mod controls;
mod frame_thread;
pub use controls::WindowInput;
pub use frame_thread::{FrameThread, FrameThreadStatus, PerformanceCores};
mod gamepad;
mod pacing;
pub use gamepad::poll_gamepad;
pub use pacing::FrameSchedule;
use pacing::Pacer;

pub trait WindowControls {
    /// Native text, IME and high-DPI tools can consume an event before it
    /// reaches physical game bindings. Return false to keep host handling.
    fn window_input(&mut self, _event: &WindowEvent) -> bool {
        false
    }
    fn mouse_motion(&mut self, _delta: [f64; 2]) {}
    fn mouse_wheel(&mut self, _wheel: crate::input::Wheel) {}
    fn cursor_moved(&mut self, _point: [f64; 2]) {}
    fn focus_gained(&mut self) {}
    fn mouse_button(&mut self, _button: u16, _pressed: bool) {}
    fn poll_devices(&mut self) {}
    fn key(&mut self, key: KeyCode, pressed: bool);
    fn focus_lost(&mut self) {}
    fn quit_requested(&self) -> bool {
        false
    }
}

pub struct WindowHost<A> {
    events: Events,
    pacer: Option<Pacer>,
    state: State<A>,
}

struct State<A> {
    title: String,
    initial: [u32; 2],
    visible: bool,
    controls: A,
    window: Option<Arc<Window>>,
    resized: Option<[u32; 2]>,
    closed: bool,
    error: Option<winit::error::OsError>,
}

impl<A: WindowControls> ApplicationHandler for State<A> {
    fn device_event(
        &mut self,
        _: &ActiveEventLoop,
        _: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        if let winit::event::DeviceEvent::MouseMotion { delta: (x, y) } = event {
            self.controls.mouse_motion([x, y]);
        }
    }
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let [w, h] = self.initial;
        let attrs = Window::default_attributes()
            .with_title(&self.title)
            .with_visible(self.visible)
            .with_inner_size(PhysicalSize::new(w, h));
        match events.create_window(attrs) {
            Ok(window) => self.window = Some(Arc::new(window)),
            Err(error) => self.error = Some(error),
        }
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        self.dispatch(event);
    }
}

impl<A: WindowControls> State<A> {
    fn dispatch(&mut self, event: WindowEvent) {
        if self.controls.window_input(&event) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.closed = true,
            WindowEvent::Resized(size) => self.resized = Some([size.width, size.height]),
            WindowEvent::Focused(true) => self.controls.focus_gained(),
            WindowEvent::MouseWheel { delta, .. } => {
                use crate::{input::Wheel, math::Vec2};
                use winit::event::MouseScrollDelta;
                self.controls.mouse_wheel(match delta {
                    MouseScrollDelta::LineDelta(x, y) => Wheel {
                        lines: Vec2::new(x, y),
                        ..Wheel::default()
                    },
                    MouseScrollDelta::PixelDelta(p) => Wheel {
                        pixels: Vec2::new(p.x as f32, p.y as f32),
                        ..Wheel::default()
                    },
                });
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.controls.cursor_moved([position.x, position.y])
            }
            WindowEvent::MouseInput { state, button, .. } => {
                use winit::event::MouseButton::*;
                let button = match button {
                    Left => 0,
                    Middle => 1,
                    Right => 2,
                    Back => 3,
                    Forward => 4,
                    Other(n) => n.saturating_add(5),
                };
                self.controls
                    .mouse_button(button, state == ElementState::Pressed);
            }
            WindowEvent::Focused(false) => self.controls.focus_lost(),
            WindowEvent::KeyboardInput { event, .. } if !event.repeat => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.controls
                        .key(code, event.state == ElementState::Pressed);
                }
            }
            _ => {}
        }
    }
}

impl<A: WindowControls> WindowHost<A> {
    pub fn open(
        title: &str,
        extent: [u32; 2],
        controls: A,
        timeout: Duration,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Self::create(title, extent, controls, timeout, true)
    }

    fn create(
        title: &str,
        extent: [u32; 2],
        controls: A,
        timeout: Duration,
        visible: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let mut host = Self {
            pacer: None,
            events: Events::Local(EventLoop::builder().with_any_thread(true).build()?),
            state: State {
                title: title.to_owned(),
                initial: extent,
                visible,
                controls,
                window: None,
                resized: None,
                closed: false,
                error: None,
            },
        };
        let start = Instant::now();
        loop {
            host.pump(Duration::from_millis(5));
            if let Some(error) = host.state.error.take() {
                return Err(error.into());
            }
            if host.state.closed || start.elapsed() > timeout {
                return Err("window creation interrupted or timed out".into());
            }
            if host.state.window.is_some() {
                return Ok(host);
            }
        }
    }

    /// Limit new frame starts for run and pump_frame. None (default) is uncapped.
    /// Presentation retries and raw event pumping are never rate-limited.
    pub fn set_max_fps(&mut self, fps: Option<NonZeroU16>) {
        self.pacer = fps.map(Pacer::new);
    }

    /// After pump_frame, the current update's schedule, if capped.
    pub fn frame_schedule(&self) -> Option<FrameSchedule> {
        self.pacer.as_ref().and_then(Pacer::schedule)
    }

    /// Start one frame of a custom loop. Dispatch events while waiting for
    /// the next frame, returning early on close. Use pump for draw retries.
    pub fn pump_frame(&mut self) {
        self.pump(Duration::ZERO);
        while !self.closed() && !self.state.controls.quit_requested() {
            let Some(deadline) = self.pacer.as_mut().and_then(|p| p.defer(Instant::now())) else {
                break;
            };
            self.flow(ControlFlow::WaitUntil(deadline));
            self.pump(deadline.saturating_duration_since(Instant::now()));
            self.flow(ControlFlow::Poll);
        }
    }

    pub fn pump(&mut self, timeout: Duration) {
        match &mut self.events {
            Events::Local(events) => {
                events.pump_app_events(Some(timeout), &mut self.state);
            }
            #[cfg(feature = "startup")]
            Events::Remote(remote) => remote.pump(timeout, &mut self.state),
        }
        self.state.controls.poll_devices();
    }
    fn flow(&mut self, flow: ControlFlow) {
        match &self.events {
            Events::Local(events) => events.set_control_flow(flow),
            #[cfg(feature = "startup")]
            Events::Remote(_) => {}
        }
    }
    pub fn input(&mut self) -> &mut A {
        &mut self.state.controls
    }
    pub fn closed(&self) -> bool {
        self.state.closed
    }
    pub fn window(&self) -> Arc<Window> {
        Arc::clone(self.state.window.as_ref().expect("opened window"))
    }
    pub fn take_resize(&mut self) -> Option<[u32; 2]> {
        self.state.resized.take()
    }
    pub fn pending_resize(&self) -> bool {
        self.state.resized.is_some()
    }
    pub fn queue_resize(&mut self, size: [u32; 2]) {
        self.state.resized = Some(size);
    }
}

/// Actions the host takes after attempting to present the current state.
pub enum Presentation {
    /// The call succeeded at this instant (before optional diagnostics).
    Presented(Instant),
    Retry,
    Resize,
}

pub trait WindowGame<A> {
    type Error: From<Box<dyn std::error::Error>>;
    /// Called just before a capped update, never on a presentation retry.
    fn scheduled(&mut self, _schedule: FrameSchedule) {}
    fn resize(&mut self, size: [u32; 2], retrying: bool) -> Result<(), Self::Error>;
    fn update(&mut self, controls: &mut A, elapsed: Duration) -> Result<(), Self::Error>;
    fn draw(&mut self) -> Result<Presentation, Self::Error>;
    fn presented(&mut self, interval: Duration);
}

impl<A: WindowControls> WindowHost<A> {
    /// Run the standalone game with one event handler until exit. Retry a
    /// pending presentation without advancing the game or consuming more input.
    pub fn run<G: WindowGame<A>>(
        self,
        game: &mut G,
        limit: Option<usize>,
        timeout: Duration,
    ) -> Result<(), G::Error> {
        if limit == Some(0) {
            return Ok(());
        }
        let size = self.window().inner_size();
        let start = Instant::now();
        let mut play = PlayLoop {
            state: self.state,
            pacer: self.pacer,
            game,
            limit,
            timeout,
            extent: [size.width, size.height],
            presented: 0,
            pending: false,
            #[cfg(feature = "tracy")]
            frame_span: None,
            #[cfg(feature = "frame-profiling")]
            pacing_wait: None,
            previous_present: start,
            clock: start,
            error: None,
        };
        match self.events {
            Events::Local(events) => {
                events.set_control_flow(ControlFlow::Poll);
                events
                    .run_app(&mut play)
                    .map_err(Box::<dyn std::error::Error>::from)?;
            }
            #[cfg(feature = "startup")]
            Events::Remote(mut remote) => {
                let mut timeout = Duration::ZERO;
                loop {
                    remote.pump(timeout, &mut play.state);
                    let mut flow = ControlFlow::Poll;
                    if !play.step(&mut flow)? {
                        break;
                    }
                    if play.presented == 1 && remote.finish() {
                        let now = Instant::now();
                        play.clock = now;
                        play.previous_present = now;
                        if let Some(pacer) = &mut play.pacer {
                            pacer.reset();
                        }
                    }
                    timeout = match flow {
                        ControlFlow::WaitUntil(t) => t.saturating_duration_since(Instant::now()),
                        _ => Duration::ZERO,
                    };
                }
            }
        }
        if let Some(error) = play.error {
            return Err(error);
        }
        if limit.is_some_and(|n| play.presented < n) {
            return Err(Box::<dyn std::error::Error>::from(format!(
                "window closed early after {} frames",
                play.presented
            ))
            .into());
        }
        Ok(())
    }
}

struct PlayLoop<'a, A, G: WindowGame<A>> {
    state: State<A>,
    game: &'a mut G,
    pacer: Option<Pacer>,
    limit: Option<usize>,
    timeout: Duration,
    extent: [u32; 2],
    presented: usize,
    pending: bool,
    #[cfg(feature = "tracy")]
    frame_span: Option<tracy_client::Span>,
    #[cfg(feature = "frame-profiling")]
    pacing_wait: Option<Instant>,
    previous_present: Instant,
    clock: Instant,
    error: Option<G::Error>,
}

impl<A: WindowControls, G: WindowGame<A>> ApplicationHandler for PlayLoop<'_, A, G> {
    fn device_event(
        &mut self,
        events: &ActiveEventLoop,
        device: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        self.state.device_event(events, device, event);
    }
    fn resumed(&mut self, events: &ActiveEventLoop) {
        self.state.resumed(events);
    }
    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.state.window_event(events, id, event);
    }
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if events.exiting() {
            return;
        }
        let mut flow = ControlFlow::Poll;
        match self.step(&mut flow) {
            Ok(true) => events.set_control_flow(flow),
            Ok(false) => events.exit(),
            Err(error) => {
                self.error = Some(error);
                events.exit();
            }
        }
    }
}

#[cfg(feature = "frame-profiling")]
fn sample_processor(key: &'static str) {
    use windows_sys::Win32::System::{
        Kernel::PROCESSOR_NUMBER, Threading::GetCurrentProcessorNumberEx,
    };
    let mut cpu = PROCESSOR_NUMBER::default();
    // SAFETY: the API writes one processor number to this live local.
    unsafe { GetCurrentProcessorNumberEx(&mut cpu) };
    trace::count(key, u64::from(cpu.Group) * 64 + u64::from(cpu.Number));
}

impl<A: WindowControls, G: WindowGame<A>> PlayLoop<'_, A, G> {
    fn step(&mut self, flow: &mut ControlFlow) -> Result<bool, G::Error> {
        #[cfg(feature = "frame-profiling")]
        if let Some(start) = self.pacing_wait.take() {
            trace::interval("frame_pacing", start, Instant::now());
        }
        #[cfg(feature = "frame-profiling")]
        let input = trace::zone("input");
        self.state.controls.poll_devices();
        #[cfg(feature = "frame-profiling")]
        drop(input);
        if self.state.closed || self.state.controls.quit_requested() {
            return Ok(false);
        }
        if let Some(size) = self.state.resized.take() {
            if self.extent.contains(&0) {
                self.clock = Instant::now();
                if let Some(pacer) = &mut self.pacer {
                    pacer.reset();
                }
            }
            self.extent = size;
            self.game.resize(size, self.pending)?;
        }
        if self.extent.contains(&0) {
            *flow = ControlFlow::wait_duration(Duration::from_millis(16));
            return Ok(true);
        }
        if !self.pending
            && let Some(pacer) = &mut self.pacer
            && let Some(deadline) = pacer.defer(Instant::now())
        {
            #[cfg(feature = "frame-profiling")]
            {
                self.pacing_wait = Some(Instant::now());
            }
            *flow = ControlFlow::WaitUntil(deadline);
            return Ok(true);
        }
        if !self.pending {
            #[cfg(feature = "tracy")]
            {
                self.frame_span = tracy_client::Client::running()
                    .map(|c| c.span(tracy_client::span_location!("sashiko.frame"), 0));
            }
            #[cfg(feature = "frame-profiling")]
            if trace::is_recording() {
                sample_processor("cpu.update");
                let window = self.state.window.as_ref().expect("opened window");
                trace::count("window.focused", u64::from(window.has_focus()));
            }
            let start = Instant::now();
            #[cfg(feature = "frame-profiling")]
            let _update = trace::zone("update");
            #[cfg(feature = "tracy")]
            let _update_zone = tracy_client::Client::running()
                .map(|c| c.span(tracy_client::span_location!("sashiko.update"), 0));
            if let Some(schedule) = self.pacer.as_ref().and_then(Pacer::schedule) {
                self.game.scheduled(schedule);
            }
            self.game
                .update(&mut self.state.controls, start.duration_since(self.clock))?;
            self.clock = start;
            self.pending = true;
        }
        #[cfg(feature = "frame-profiling")]
        let draw = trace::zone("draw");
        let outcome = self.game.draw()?;
        #[cfg(feature = "frame-profiling")]
        drop(draw);
        match outcome {
            Presentation::Presented(now) => {
                #[cfg(feature = "tracy")]
                drop(self.frame_span.take());
                #[cfg(feature = "frame-profiling")]
                {
                    if trace::is_recording() {
                        sample_processor("cpu.presented");
                    }
                    trace::presented(now, now.duration_since(self.previous_present));
                }
                self.game
                    .presented(now.duration_since(self.previous_present));
                self.previous_present = now;
                self.presented += 1;
                self.pending = false;
                if self.limit == Some(self.presented) {
                    return Ok(false);
                }
            }
            Presentation::Resize => {
                #[cfg(feature = "frame-profiling")]
                trace::count("resize", 1);
                let size = self
                    .state
                    .window
                    .as_ref()
                    .expect("opened window")
                    .inner_size();
                self.state.resized = Some([size.width, size.height]);
            }
            Presentation::Retry => {
                #[cfg(feature = "frame-profiling")]
                let _yield = trace::zone("yield");
                #[cfg(feature = "frame-profiling")]
                trace::count("retries", 1);
                std::thread::yield_now();
            }
        }
        if self.limit.is_some() && self.pending && self.clock.elapsed() > self.timeout {
            return Err(Box::<dyn std::error::Error>::from(format!(
                "presentation timed out after {} frames",
                self.presented
            ))
            .into());
        }
        Ok(true)
    }
}
