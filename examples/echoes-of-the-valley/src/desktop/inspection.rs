//! Drive the normal desktop host from a single inspector stream. Rendering
//! continues while input ticks are stopped, including retirement and PNG jobs.
use super::{Controls, Game, Menu, Presentation, Result, Session, WindowGame, WindowHost};
use crate::{
    controls::{Act, Command},
    qa::{self, Host, Playback},
};
use sashiko::audio::{AudioRenderer, Frame, RATE};
use sashiko::inspect::{
    Session as Inspector, StdioPort,
    jobs::{Action, Capabilities, Jobs, Status},
    media::{AUDIO_RATE, MAX_SAMPLES, Media, SAMPLES_PER_TICK, Sequence},
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

impl Host for &mut Session {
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
            self.view
                .change_post(cmd.reload_post, cmd.toggle_post, &mut self.renderer)?;
        }
        if self.menu.page == super::Page::Title {
            self.view.title_effects();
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

struct Recording {
    id: u64,
    first: u64,
    sequence: Sequence,
    fps: u32,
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
        waiting: None,
        recording: None,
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
    recording: Option<Recording>,
    auto_ticks: u32,
    wait_for_scene: bool,
    waiting: Option<(sashiko::inspect::jobs::Ticket, Instant)>,
    capture: Option<(u64, PathBuf)>,
    next: Instant,
}

impl Runner<'_> {
    fn advance_recording(&mut self) -> Result<()> {
        let recording = self.recording.as_mut().unwrap();
        let stream = self.inspector.world().host.media.as_ref().unwrap();
        if stream.pending.is_some() {
            return Ok(());
        }
        if stream.frames.next_frame() - recording.first == u64::from(recording.sequence.count()) {
            let status = Status::Recorded {
                first_frame: recording.first.to_string(),
                frames: recording.sequence.count(),
                end_tick: self.inspector.tick().to_string(),
                fps: recording.fps,
            };
            self.inspector
                .jobs()
                .unwrap()
                .update(recording.id, status)?;
            self.recording = None;
            return Ok(());
        }
        for _ in 0..recording.sequence.stride() {
            self.inspector.step_sequence(recording.id)?;
        }
        let tick = self.inspector.tick();
        let app = &mut self.inspector.world_mut().host;
        app.media
            .as_mut()
            .unwrap()
            .request(tick, app.frames, recording.sequence.stride());
        Ok(())
    }

    fn capture(&mut self) -> Result<()> {
        if self.recording.is_some() {
            return self.advance_recording();
        }
        let app = &mut self.inspector.world_mut().host;
        if let Some((id, path)) = &self.capture {
            if !app.encode.as_ref().is_some_and(|job| job.is_finished()) {
                return Ok(());
            }
            let status = match app.encode.take().unwrap().join() {
                Ok(Ok(())) => Status::Complete {
                    artifact: path.to_string_lossy().into_owned(),
                },
                Ok(Err(e)) => Status::Failed {
                    reason: e.to_string(),
                },
                Err(_) => Status::Failed {
                    reason: "PNG writer panicked".into(),
                },
            };
            self.inspector.jobs().unwrap().update(*id, status)?;
            self.capture = None;
        }
        if self.waiting.is_none() {
            self.waiting = self
                .inspector
                .jobs()
                .unwrap()
                .take()
                .map(|t| (t, Instant::now()));
        }
        if let Some((ticket, start)) = self.waiting.take() {
            let app = &mut self.inspector.world_mut().host;
            // Keep presenting to service bounded transfers while the input
            // clock is frozen. Never advance the game to force readiness.
            if self.wait_for_scene && !app.view.complete(&app.app.game, &app.menu) {
                if start.elapsed() > Duration::from_secs(120) {
                    self.inspector.jobs().unwrap().update(
                        ticket.id,
                        Status::Failed {
                            reason: "scene did not become ready".into(),
                        },
                    )?;
                } else {
                    self.waiting = Some((ticket, start));
                }
                return Ok(());
            }
            if ticket.request.action == Action::Sequence {
                let fps = ticket.request.fps.unwrap_or(15);
                let sequence = Sequence::new(ticket.request.ticks.unwrap(), fps)?;
                let stream = app.media.as_mut().unwrap();
                self.recording = Some(Recording {
                    id: ticket.id,
                    first: stream.frames.next_frame(),
                    sequence,
                    fps,
                });
                return self.advance_recording();
            }
            let path = self
                .directory
                .ok_or("missing screenshot directory")?
                .join(format!("tick-{}-{}.png", ticket.requested_tick, ticket.id));
            app.shot = Some((path.clone(), app.frames));
            self.capture = Some((ticket.id, path));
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
                if self.recording.is_none() {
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
