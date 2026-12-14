//! Drive the normal desktop host from a single inspector stream. Rendering
//! continues while input ticks are stopped, including retirement and PNG jobs.
use super::{Controls, Game, Menu, Presentation, Result, Session, WindowGame, WindowHost};
use crate::{
    controls::Command,
    qa::{self, Host, Playback},
};
use sashiko::inspect::{
    Session as Inspector, StdioPort,
    jobs::{Action, Capabilities, Jobs, Status},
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
        })
    }
}

pub(super) fn run(host: WindowHost<Controls>, game: &mut Session, directory: &Path) -> Result<()> {
    let jobs = Jobs::new(
        Capabilities {
            actions: vec![Action::Screenshot],
            views: vec!["main".into()],
            stages: vec!["final_srgb_ui".into()],
            layers: vec![],
            depth_limit: None,
            video_unavailable: Some("still images only"),
            clip_unavailable: Some("still images only"),
        },
        8.try_into()?,
    );
    let mut runner = Runner {
        inspector: Inspector::new(Playback::new(game)).with_jobs(jobs),
        port: StdioPort::open(),
        directory,
        wait_for_scene: std::env::args_os().any(|s| s == "--qa-wait-scene"),
        waiting: None,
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
    directory: &'a Path,
    wait_for_scene: bool,
    waiting: Option<(sashiko::inspect::jobs::Ticket, Instant)>,
    capture: Option<(u64, PathBuf)>,
    next: Instant,
}

impl Runner<'_> {
    fn capture(&mut self) -> Result<()> {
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
            let path = self
                .directory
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
        if !self.port.poll(&mut self.inspector) || self.inspector.world().host.quit {
            inputs.request_quit();
        }
        let now = Instant::now();
        if self.inspector.is_paused() {
            self.next = now;
        } else if now >= self.next {
            self.inspector.step()?;
            self.next = now + Duration::from_secs_f64(1. / 60.);
        }
        self.inspector.world_mut().host.sync_view()?;
        self.capture()
    }
    fn draw(&mut self) -> Result<Presentation> {
        self.inspector.world_mut().host.draw()
    }
    fn presented(&mut self, interval: Duration) {
        self.inspector.world_mut().host.presented(interval);
    }
}
