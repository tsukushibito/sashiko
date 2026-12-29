//! Opt-in Windows host. The calling thread keeps all renderer and game
//! state, including non-Send resources. Only the UI thread pumps winit.
use super::*;
use std::{
    collections::VecDeque,
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    thread::{self, JoinHandle},
};
mod screen;
mod sound;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub struct LoadingScreen {
    pub title: &'static str,
    /// RGB colors, with the high byte unused.
    pub background: u32,
    pub accent: u32,
}

#[derive(Clone, Copy)]
pub struct StartupOptions {
    pub intro: bool,
    pub sound: bool,
    pub skippable: bool,
    pub loading: LoadingScreen,
}

const CAPACITY: usize = 256;

enum Input {
    Event(WindowEvent),
    Motion([f64; 2]),
}

struct Shared {
    trace: Option<Instant>,
    pending: Mutex<VecDeque<Input>>,
    wake: Condvar,
    stage: Mutex<&'static str>,
    ready: AtomicBool,
    playing: AtomicBool,
    closed: AtomicBool,
    quit: AtomicBool,
    skip: AtomicBool,
    error: Mutex<Option<String>>,
}

impl Shared {
    fn new(intro: bool) -> Self {
        Self {
            trace: std::env::var_os("SASHIKO_STARTUP_TRACE").map(|_| Instant::now()),
            pending: Mutex::new(VecDeque::with_capacity(CAPACITY)),
            wake: Condvar::new(),
            stage: Mutex::new("準備しています"),
            ready: AtomicBool::new(false),
            playing: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            skip: AtomicBool::new(!intro),
            error: Mutex::new(None),
        }
    }

    fn intro_done(&self, elapsed: Duration) -> bool {
        self.skip.load(Relaxed) || elapsed >= crate::intro::DURATION
    }

    fn close(&self) {
        self.closed.store(true, Relaxed);
        self.wake.notify_all();
    }

    fn push(&self, input: Input) {
        let mut q = self.pending.lock().unwrap();
        match (q.back_mut(), &input) {
            (
                Some(Input::Event(WindowEvent::Resized(size))),
                Input::Event(WindowEvent::Resized(new)),
            ) => {
                *size = *new;
                return;
            }
            (Some(Input::Motion(a)), Input::Motion(b)) => {
                a[0] += b[0];
                a[1] += b[1];
                return;
            }
            (
                Some(Input::Event(WindowEvent::CursorMoved { .. })),
                Input::Event(WindowEvent::CursorMoved { .. }),
            ) => {
                q.pop_back();
            }
            _ => {}
        }
        if q.len() == CAPACITY {
            // A stalled consumer must not leave a held key or drag latched.
            q.clear();
            q.push_back(Input::Event(WindowEvent::Focused(false)));
            q.push_back(Input::Event(WindowEvent::Focused(true)));
        }
        q.push_back(input);
        self.wake.notify_one();
    }
}

struct Session {
    shared: Arc<Shared>,
    ui: Option<JoinHandle<()>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.shared.quit.store(true, Relaxed);
        if let Some(ui) = self.ui.take() {
            let _ = ui.join();
        }
    }
}

/// Retain the UI and its event loop until the renderer releases the surface.
#[derive(Clone)]
pub struct Startup {
    window: Arc<Window>,
    session: Arc<Session>,
}

impl Startup {
    pub fn begin(
        title: &'static str,
        extent: [u32; 2],
        options: StartupOptions,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let shared = Arc::new(Shared::new(options.intro));
        let (tx, rx) = mpsc::sync_channel(1);
        let state = shared.clone();
        let ui = thread::Builder::new()
            .name("sashiko-ui".into())
            .spawn(move || {
                let result = show(title, extent, options, &state, &tx);
                state.close();
                if let Err(err) = result {
                    eprintln!("startup: {err}");
                    let _ = tx.try_send(Err(err.to_string()));
                }
            })?;
        let session = Arc::new(Session {
            shared,
            ui: Some(ui),
        });
        let window = rx.recv_timeout(Duration::from_secs(15))??;
        Ok(Self { window, session })
    }

    /// Update the app's loading message and observe a cooperative close request.
    pub fn stage(&self, text: &'static str) -> std::io::Result<()> {
        let shared = &self.session.shared;
        if shared.closed.load(Relaxed) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "startup cancelled",
            ));
        }
        if let Some(t) = shared.trace {
            eprintln!("startup {:.3}s {text}", t.elapsed().as_secs_f64());
        }
        *shared.stage.lock().unwrap() = text;
        Ok(())
    }

    // Windows reports a zero client area when minimized. Never build a
    // swapchain against it. The UI thread keeps pumping throughout the wait.
    fn wait_for_surface(&self) -> std::io::Result<()> {
        loop {
            if self.session.shared.closed.load(Relaxed) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "startup cancelled",
                ));
            }
            let size = self.window.inner_size();
            if size.width > 0 && size.height > 0 && self.window.is_minimized() != Some(true) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(16));
        }
    }

    /// Keep startup errors readable until dismissal. Close during a load is normal.
    pub fn run(
        &self,
        work: impl FnOnce() -> Result<(), Box<dyn std::error::Error>>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let result = work();
        let shared = &self.session.shared;
        if !shared.playing.load(Relaxed) {
            if shared.closed.load(Relaxed) {
                return Ok(());
            }
            if let Err(err) = &result {
                *shared.error.lock().unwrap() = Some(err.to_string());
                while !shared.closed.load(Relaxed)
                    && !self.session.ui.as_ref().unwrap().is_finished()
                {
                    thread::sleep(Duration::from_millis(20));
                }
            }
        }
        result
    }
}

pub(super) struct Remote {
    startup: Startup,
    received: VecDeque<Input>,
    finished: bool,
}

impl Remote {
    pub(super) fn pump<A: WindowControls>(&mut self, timeout: Duration, state: &mut State<A>) {
        let s = &self.startup.session.shared;
        let mut queue = s.pending.lock().unwrap();
        if !timeout.is_zero() && queue.is_empty() && !s.closed.load(Relaxed) {
            queue = s.wake.wait_timeout(queue, timeout).unwrap().0;
        }
        std::mem::swap(&mut self.received, &mut queue);
        drop(queue);
        state.closed |=
            s.closed.load(Relaxed) || self.startup.session.ui.as_ref().unwrap().is_finished();
        for input in self.received.drain(..) {
            match input {
                Input::Event(event) => state.dispatch(event),
                Input::Motion(delta) => state.controls.mouse_motion(delta),
            }
        }
    }

    pub(super) fn finish(&mut self) -> bool {
        if self.finished {
            return false;
        }
        let s = &self.startup.session.shared;
        if let Some(t) = s.trace {
            eprintln!("startup {:.3}s first present", t.elapsed().as_secs_f64());
        }
        s.ready.store(true, Relaxed);
        while !s.playing.load(Relaxed)
            && !s.closed.load(Relaxed)
            && !self.startup.session.ui.as_ref().unwrap().is_finished()
        {
            thread::sleep(Duration::from_millis(2));
        }
        self.finished = true;
        true
    }
}

// Private to the renderer. The session retains the UI loop and the window
// through swapchain destruction even if the app drops its WindowHost first.
#[cfg(feature = "terrain-rendering")]
pub(crate) struct Target(Arc<Window>, Option<Startup>);

#[cfg(feature = "terrain-rendering")]
impl raw_window_handle::HasWindowHandle for Target {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        use winit::platform::windows::WindowExtWindows;
        if self.1.is_some() {
            // SAFETY: The renderer uses only cross-thread Win32 queries and
            // DXGI/Vulkan surface operations. UI dispatch stays live via .1.
            unsafe { self.0.window_handle_any_thread() }
        } else {
            self.0.window_handle()
        }
    }
}

impl<A: WindowControls> WindowHost<A> {
    #[cfg(feature = "terrain-rendering")]
    pub(crate) fn presentation_target(&self) -> Target {
        Target(self.window(), self.startup().cloned())
    }
    pub fn loading_stage(&self, text: &'static str) -> std::io::Result<()> {
        self.startup().map_or(Ok(()), |s| s.stage(text))
    }

    /// Reuse the startup window. Automated callers pass None to keep the local loop.
    pub fn attach(
        startup: Option<&Startup>,
        title: &str,
        extent: [u32; 2],
        controls: A,
        timeout: Duration,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let Some(startup) = startup else {
            return Self::open(title, extent, controls, timeout);
        };
        startup.stage("描画を準備しています")?;
        startup.wait_for_surface()?;
        Ok(Self {
            events: Events::Remote(Remote {
                startup: startup.clone(),
                received: VecDeque::with_capacity(CAPACITY),
                finished: false,
            }),
            state: State {
                title: title.to_owned(),
                initial: extent,
                visible: true,
                controls,
                window: Some(startup.window.clone()),
                resized: None,
                closed: false,
                error: None,
            },
            pacer: None,
        })
    }

    /// Call after the first successful presentation in custom pump loops.
    pub fn finish_startup(&mut self) {
        if let Events::Remote(remote) = &mut self.events
            && remote.finish()
            && let Some(pacer) = &mut self.pacer
        {
            pacer.reset();
        }
    }

    #[cfg(feature = "terrain-rendering")]
    pub(crate) fn wait_for_surface(&self) -> std::io::Result<()> {
        self.startup().map_or(Ok(()), Startup::wait_for_surface)
    }

    pub fn startup(&self) -> Option<&Startup> {
        match &self.events {
            Events::Remote(remote) => Some(&remote.startup),
            Events::Local(_) => None,
        }
    }
}

struct Ui {
    shared: Arc<Shared>,
    skippable: bool,
    held: [bool; 3],
}
impl Ui {
    // A skip key held into gameplay must not become an action or a quit.
    fn consume_skip(&mut self, key: PhysicalKey, state: ElementState) -> bool {
        let i = match key {
            PhysicalKey::Code(KeyCode::Escape) => 0,
            PhysicalKey::Code(KeyCode::Enter) => 1,
            PhysicalKey::Code(KeyCode::Space) => 2,
            _ => return false,
        };
        if self.shared.playing.load(Relaxed) && !self.held[i] {
            return false;
        }
        self.held[i] = state == ElementState::Pressed;
        if self.held[i] && self.skippable {
            self.shared.skip.store(true, Relaxed);
        }
        true
    }
}

impl WindowControls for Ui {
    fn key(&mut self, _: KeyCode, _: bool) {}
    fn window_input(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                self.shared.close();
                return true;
            }
            WindowEvent::KeyboardInput { event, .. }
                if self.consume_skip(event.physical_key, event.state) =>
            {
                return true;
            }
            WindowEvent::Focused(false) => self.held.fill(false),
            WindowEvent::RedrawRequested => return true,
            _ => {}
        }
        if self.shared.playing.load(Relaxed) || matches!(event, WindowEvent::Resized(_)) {
            self.shared.push(Input::Event(event.clone()));
        }
        true
    }
    fn mouse_motion(&mut self, delta: [f64; 2]) {
        if self.shared.playing.load(Relaxed) {
            self.shared.push(Input::Motion(delta));
        }
    }
}

fn show(
    title: &str,
    extent: [u32; 2],
    options: StartupOptions,
    shared: &Arc<Shared>,
    tx: &mpsc::SyncSender<Result<Arc<Window>, String>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let ui = Ui {
        shared: shared.clone(),
        skippable: options.skippable,
        held: [false; 3],
    };
    let mut host = WindowHost::create(title, extent, ui, Duration::from_secs(10), false)?;
    let window = host.window();
    window.set_resizable(false);
    let mut screen = screen::Screen::new(&window, extent, options)?;
    window.set_visible(true);
    screen.draw(
        Duration::ZERO,
        !options.intro,
        *shared.stage.lock().unwrap(),
        None,
    );
    tx.send(Ok(window.clone()))?;
    let start = Instant::now();
    let mut sound = sound::Clock::start(options.intro && options.sound, shared.clone(), start);
    let mut previous = start;
    let mut max_gap = Duration::ZERO;
    while !shared.quit.load(Relaxed) {
        let now = Instant::now();
        let elapsed = sound.time(start);
        let error = shared.error.lock().unwrap();
        let done = shared.intro_done(elapsed) || error.is_some();
        if done {
            shared.skip.store(true, Relaxed);
        }
        if shared.closed.load(Relaxed) {
            window.set_visible(false);
            break;
        }
        if done && shared.ready.load(Relaxed) {
            break;
        }
        if now.duration_since(previous) >= Duration::from_millis(15) || previous == start {
            max_gap = max_gap.max(now.duration_since(previous));
            previous = now;
            let stage = *shared.stage.lock().unwrap();
            if window.is_minimized() != Some(true) {
                screen.draw(elapsed, done, stage, error.as_deref());
            }
        }
        drop(error);
        host.flow(ControlFlow::Wait);
        host.pump(Duration::from_millis(16).saturating_sub(previous.elapsed()));
    }
    drop(screen);
    if shared.ready.load(Relaxed) && !shared.closed.load(Relaxed) {
        // A background launch never gained focus. Synthesizing a loss here
        // would pause the game before the first user interaction.
        if window.has_focus() {
            shared.push(Input::Event(WindowEvent::Focused(true)));
        }
        if let Some(t) = shared.trace {
            eprintln!(
                "startup {:.3}s play, longest redraw gap {max_gap:?}",
                t.elapsed().as_secs_f64()
            );
        }
        shared.playing.store(true, Relaxed);
    }
    // Keep dispatching even on close until the last presentation owner retires.
    while !shared.quit.load(Relaxed) {
        host.flow(ControlFlow::Wait);
        host.pump(Duration::from_millis(30));
    }
    Ok(())
}
