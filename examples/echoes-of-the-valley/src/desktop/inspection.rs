//! Drive the normal desktop host from a single inspector stream. Rendering
//! continues while input ticks are stopped, including retirement and PNG jobs.
use super::{Controls, Game, Menu, Presentation, Result, Session, WindowGame, WindowHost};
use crate::{
    controls::{Act, Command},
    qa::{self, Host, Playback},
};
use sashiko::audio::{AudioRenderer, Frame, RATE};
use sashiko_inspector_core::{
    Session as Inspector, StdioPort,
    jobs::{Action, Capabilities, Jobs, Status},
    media::{AUDIO_RATE, MAX_SAMPLES, Media, SAMPLES_PER_TICK, Sequence},
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

impl Host for &mut Session {
    #[cfg(feature = "visual-qa")]
    fn quality(&mut self) -> Option<&mut dyn sashiko::inspect::QualityPort> {
        self.quality
            .as_mut()
            .map(|q| q as &mut dyn sashiko::inspect::QualityPort)
    }
    fn game(&self) -> &Game {
        &self.app.game
    }
    fn menu(&self) -> &Menu {
        &self.menu
    }
    fn media(&mut self) -> Option<&mut Media<Act>> {
        self.media.as_mut().map(|s| &mut s.frames)
    }
    fn apply(&mut self, cmd: Command, pad: bool) -> Result<()> {
        self.menu.pad = pad;
        if cmd.reload_post || cmd.toggle_post {
            #[cfg(feature = "visual-qa")]
            if self.quality.is_some() {
                return Err("post settings are fixed for this run".into());
            }
            self.view
                .change_post(cmd.reload_post, cmd.toggle_post, &mut self.renderer)?;
        }
        if self.menu.page == super::Page::Title {
            self.view.title_effects(&self.app.game);
        }
        self.command(cmd, |game, input| {
            qa::tick(game, input)?;
            Ok(true)
        })?;
        if let Some(media) = &mut self.media {
            if let Some(music) = &mut self.sound {
                let g = &self.app.game;
                music.offline_stream(self.menu.focus(g), g.world.streams())?;
            }
            media.mix();
        }
        Ok(())
    }
}

/// At most one outstanding renderer readback. Repeated presents never
/// change the input tick associated with an accepted draw.
pub(super) struct Stream {
    frames: Media<Act>,
    pending: Option<Pending>,
    audio: Option<AudioRenderer>,
    pcm: Box<[Frame]>,
}

struct Pending {
    tick: u64,
    tag: u64,
    stride: u32,
    at: Instant,
}

impl Stream {
    pub(super) fn new(audio: Option<AudioRenderer>) -> Self {
        const {
            assert!(RATE == AUDIO_RATE);
        }
        Self {
            frames: Media::prepare(),
            pending: None,
            audio,
            pcm: vec![[0.; 2]; MAX_SAMPLES].into_boxed_slice(),
        }
    }
    /// Keep the four most recent ticks, including pre-roll. Reading a still
    /// does not consume a sample or disturb the next interval.
    fn mix(&mut self) {
        if let Some(audio) = &mut self.audio {
            self.pcm.copy_within(SAMPLES_PER_TICK.., 0);
            audio.render(&mut self.pcm[MAX_SAMPLES - SAMPLES_PER_TICK..]);
        }
    }

    fn request(&mut self, tick: u64, tag: u64, stride: u32) {
        self.pending = Some(Pending {
            tick,
            tag,
            stride,
            at: Instant::now(),
        });
    }

    pub(super) fn requested(&self, frame: u64) -> bool {
        self.pending.as_ref().is_some_and(|p| p.tag == frame)
    }

    pub(super) fn receive(&mut self, tag: u64, size: [u32; 2], rgba: &[u8]) -> Result<()> {
        let p = self.pending.take().ok_or("unexpected video frame")?;
        if tag != p.tag {
            return Err("capture tag changed".into());
        }
        let from = MAX_SAMPLES - p.stride as usize * SAMPLES_PER_TICK;
        self.frames
            .push(p.tick, tag, size, rgba, &self.pcm[from..])?;
        Ok(())
    }
}

/// The inspector serializes capture jobs. A job is always either waiting
/// for a displayable sample, reading it back, or finishing an explicit PNG.
struct Capture {
    id: u64,
    origin: u64,
    started: Instant,
    output: Output,
}

enum Output {
    Screenshot,
    Saving(PathBuf),
    Sequence { first: u64, plan: Sequence },
}

impl Capture {
    fn poll(
        &mut self,
        inspector: &mut Inspector<Playback<&mut Session>>,
        directory: Option<&Path>,
        wait_scene: bool,
    ) -> Result<Option<Status>> {
        let stride = match &self.output {
            Output::Saving(path) => {
                let encode = &mut inspector.world_mut().host.encode;
                if !encode.as_ref().is_some_and(|job| job.is_finished()) {
                    return Ok(None);
                }
                return Ok(Some(match encode.take().unwrap().join() {
                    Ok(Ok(())) => Status::Complete {
                        artifact: path.to_string_lossy().into_owned(),
                    },
                    Ok(Err(e)) => Status::Failed {
                        reason: e.to_string(),
                    },
                    Err(_) => Status::Failed {
                        reason: "PNG writer panicked".into(),
                    },
                }));
            }
            Output::Sequence { first, plan } => {
                let stream = inspector.world().host.media.as_ref().unwrap();
                if stream.pending.is_some() {
                    return Ok(None);
                }
                let completed = stream.frames.next_frame() - first;
                if completed == u64::from(plan.count()) {
                    return Ok(Some(Status::Recorded {
                        first_frame: first.to_string(),
                        frames: plan.count(),
                        end_tick: inspector.tick().to_string(),
                        fps: plan.fps(),
                    }));
                }
                // Recompute the very same target while the scene streams in.
                // A retry, resize or delayed readback consumes no extra ticks.
                let target = self.origin + (completed + 1) * u64::from(plan.stride());
                while inspector.tick() < target {
                    inspector.step_sequence(self.id)?;
                }
                Some(plan.stride())
            }
            Output::Screenshot => None,
        };
        let tick = inspector.tick();
        let app = &mut inspector.world_mut().host;
        // Check the world *after* applying inputs. Starting a game, crossing
        // a tile boundary and returning to the title can all change the view.
        if wait_scene && !app.view.published_ready(&app.app.game, &app.menu) {
            return Ok(
                (self.started.elapsed() > Duration::from_secs(120)).then(|| Status::Failed {
                    reason: "scene did not become ready".into(),
                }),
            );
        }
        if let Some(stride) = stride {
            app.media
                .as_mut()
                .unwrap()
                .request(tick, app.frames, stride);
        } else {
            let path = directory
                .ok_or("missing screenshot directory")?
                .join(format!("tick-{tick}-{}.png", self.id));
            app.shot = Some((path.clone(), app.frames));
            self.output = Output::Saving(path);
        }
        Ok(None)
    }
}

pub(super) fn run(
    host: WindowHost<Controls>,
    game: &mut Session,
    directory: Option<&Path>,
) -> Result<()> {
    let jobs = Jobs::new(
        Capabilities {
            actions: vec![if game.media.is_some() {
                Action::Sequence
            } else {
                Action::Screenshot
            }],
            views: vec!["main".into()],
            stages: vec!["final_srgb_ui".into()],
            layers: vec![],
            depth_limit: None,
            video_unavailable: game.media.is_none().then_some("use --qa-media"),
            clip_unavailable: game.media.is_none().then_some("use --qa-media"),
        },
        8.try_into()?,
    );
    let mut runner = Runner {
        inspector: Inspector::new(Playback::new(game)).with_jobs(jobs),
        port: StdioPort::open(),
        directory,
        wait_for_scene: std::env::args_os().any(|s| s == "--qa-wait-scene"),
        auto_ticks: 0,
        capture: None,
        next: Instant::now(),
    };
    let result = host.run(&mut runner, None, Duration::from_secs(55));
    runner.port.finish()?;
    result
}

struct Runner<'a> {
    inspector: Inspector<Playback<&'a mut Session>>,
    port: StdioPort<()>,
    directory: Option<&'a Path>,
    auto_ticks: u32,
    wait_for_scene: bool,
    capture: Option<Capture>,
    next: Instant,
}

impl Runner<'_> {
    fn capture(&mut self) -> Result<()> {
        if self.capture.is_none() {
            let Some(ticket) = self.inspector.jobs().unwrap().take() else {
                return Ok(());
            };
            let output = match ticket.sequence {
                Some(plan) => Output::Sequence {
                    first: self
                        .inspector
                        .world()
                        .host
                        .media
                        .as_ref()
                        .unwrap()
                        .frames
                        .next_frame(),
                    plan,
                },
                None => Output::Screenshot,
            };
            self.capture = Some(Capture {
                id: ticket.id,
                origin: ticket.requested_tick,
                started: Instant::now(),
                output,
            });
        }
        let job = self.capture.as_mut().unwrap();
        if let Some(status) = job.poll(&mut self.inspector, self.directory, self.wait_for_scene)? {
            self.inspector.jobs().unwrap().update(job.id, status)?;
            self.capture = None;
        }
        Ok(())
    }
}

impl WindowGame<Controls> for Runner<'_> {
    type Error = Box<dyn std::error::Error>;
    fn resize(&mut self, size: [u32; 2], retrying: bool) -> Result<()> {
        self.inspector.world_mut().host.resize(size, retrying)
    }
    fn update(&mut self, inputs: &mut Controls, _: Duration) -> Result<()> {
        let app = &mut self.inspector.world_mut().host;
        if app.media.is_some() {
            app.collect()?;
            if let Some(p) = app.media.as_ref().and_then(|s| s.pending.as_ref()) {
                if p.at.elapsed() > Duration::from_secs(30) {
                    return Err("video readback timed out".into());
                }
                // Manual jobs already lock input. During automatic playback,
                // finish the current readback before accepting a pause + step.
                if self.capture.is_none() {
                    return app.sync_view();
                }
            }
        }
        let before = self.inspector.tick();
        if !self.port.poll(&mut self.inspector) || self.inspector.world().host.quit {
            inputs.request_quit();
            return Ok(());
        }
        let now = Instant::now();
        if self.inspector.is_paused() || before != self.inspector.tick() {
            self.auto_ticks = 0;
        }
        if self.inspector.is_paused() {
            self.next = now;
        } else if now >= self.next {
            self.inspector.step()?;
            let tick = self.inspector.tick();
            let app = &mut self.inspector.world_mut().host;
            if let Some(media) = &mut app.media {
                self.auto_ticks += 1;
                if self.auto_ticks == 4 {
                    media.request(tick, app.frames, self.auto_ticks);
                    self.auto_ticks = 0;
                }
            }
            self.next = now + Duration::from_secs_f64(1. / 60.);
        }
        self.capture()?;
        self.inspector.world_mut().host.sync_view()
    }
    fn draw(&mut self) -> Result<Presentation> {
        self.inspector.world_mut().host.draw()
    }
    fn presented(&mut self, interval: Duration) {
        self.inspector.world_mut().host.presented(interval);
    }
}
