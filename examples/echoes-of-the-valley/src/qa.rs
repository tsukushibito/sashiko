//! Development-only inspection of the same menu, commands and 60 Hz game.
use crate::{Game, Input, journey::Journey};
use crate::{
    controls::{self, Act, Command},
    menu::{Effect, Menu, Page, Settings},
};
use sashiko::{
    input::automation::VirtualInput,
    inspect::{
        Event, EventSchema, Field, Journal, Kind, Object, ObjectId, Schema, Value, World,
        input::InputPort, media::Source,
    },
};
use sashiko_inspector_core::{media::Media, serve_stdio};
use std::{
    error::Error,
    time::{Duration, Instant},
};

pub trait Host {
    #[cfg(all(windows, feature = "visual-qa"))]
    fn quality(&mut self) -> Option<&mut dyn sashiko::inspect::QualityPort> {
        None
    }
    fn game(&self) -> &Game;
    fn menu(&self) -> &Menu;
    fn media(&mut self) -> Option<&mut Media<Act>> {
        None
    }
    fn apply(&mut self, cmd: Command, pad: bool) -> Result<(), Box<dyn Error>>;
}

pub struct Playback<H> {
    pub host: H,
    devices: VirtualInput<Act>,
}

impl<H> Playback<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            devices: VirtualInput::new(controls::devices(), 60.try_into().unwrap(), 4096),
        }
    }
}

// Input ticks continue through menus. Game::clock only advances in play.
// A temporarily unavailable floor is not a second input opportunity.
pub fn tick(game: &mut Game, input: Input) -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    while !game.tick(input) {
        if start.elapsed() > Duration::from_secs(15) {
            return Err("terrain did not become ready for the requested tick".into());
        }
        std::thread::yield_now();
    }
    Ok(())
}

const fn field(id: &'static str, kind: Kind, description: &'static str) -> Field {
    Field {
        id,
        kind,
        description,
        unit: None,
    }
}

impl<H: Host> World for Playback<H> {
    type Facts = ();
    #[cfg(all(windows, feature = "visual-qa"))]
    fn quality(&mut self) -> Option<&mut dyn sashiko::inspect::QualityPort> {
        self.host.quality()
    }
    fn input(&mut self) -> Option<&mut dyn InputPort> {
        Some(&mut self.devices)
    }
    fn media(&mut self) -> Option<&mut dyn Source> {
        self.host.media().map(|m| m as &mut dyn Source)
    }
    fn schemas(&self) -> &'static [Schema] {
        const PLAYER: &[Schema] = &[Schema {
            id: "Player",
            version: 4,
            description: "Traveler and current controls",
            fields: &[
                field("page", Kind::Text, "Active menu or play"),
                field("row", Kind::Number, "Zero-based menu row"),
                field("item", Kind::Text, "Label of the focused item"),
                field("pad", Kind::Bool, "Gamepad prompts active"),
                field("volume", Kind::Number, "Volume setting"),
                field("sensitivity", Kind::Number, "Camera sensitivity"),
                field("high", Kind::Bool, "High quality setting"),
                field("cpu", Kind::Text, "Frame thread preference"),
                field("cpu_applied", Kind::Text, "Active frame thread setting"),
                field("clock", Kind::Number, "Simulation ticks since spawn"),
                field("terrain_samples", Kind::Number, "Edited height samples"),
                field("placements", Kind::Number, "Manually placed scenery"),
                field("x", Kind::Number, "Feet X in metres"),
                field("y", Kind::Number, "Feet Y in metres"),
                field("z", Kind::Number, "Feet Z in metres"),
                field("yaw", Kind::Number, "Camera yaw in radians"),
                field("pitch", Kind::Number, "Camera pitch in radians"),
                field("rolling", Kind::Number, "Remaining dodge ticks"),
                field("grounded", Kind::Bool, "Standing on a collider"),
                field("hp", Kind::Number, "Health"),
                field("checkpoint", Kind::Number, "Latest checkpoint"),
                field("won", Kind::Bool, "Completed the return"),
            ],
            events: &[
                EventSchema {
                    id: "left_ground",
                    description: "Lost ground support",
                    fields: &[],
                },
                EventSchema {
                    id: "landed",
                    description: "Regained ground support",
                    fields: &[],
                },
                EventSchema {
                    id: "damaged",
                    description: "Lost health",
                    fields: &[],
                },
                EventSchema {
                    id: "checkpoint",
                    description: "Changed checkpoint",
                    fields: &[],
                },
                EventSchema {
                    id: "page_changed",
                    description: "Changed page",
                    fields: &[],
                },
                EventSchema {
                    id: "dodge_started",
                    description: "Started rolling",
                    fields: &[],
                },
            ],
        }];
        PLAYER
    }
    fn find(
        &self,
        kind: Option<&str>,
        offset: usize,
        limit: usize,
        visit: &mut dyn FnMut(Object<'_>),
    ) {
        if offset == 0 && limit > 0 && kind.is_none_or(|k| k == "Player") {
            visit(Object {
                id: 1,
                kind: "Player",
                name: "Traveler",
            });
        }
    }
    fn object_type(&self, id: ObjectId) -> Option<&'static str> {
        (id == 1).then_some("Player")
    }
    fn read(&self, id: ObjectId, field: &str) -> Option<Value<'_>> {
        self.object_type(id)?;
        let g = self.host.game();
        let m = self.host.menu();
        use Value::*;
        Some(match field {
            "page" => Text(match m.page {
                Page::Title => "title",
                Page::Play => "play",
                Page::Pause => "pause",
                Page::Help => "help",
                Page::Options => "options",
                Page::Confirm => "confirm",
                Page::End => "end",
                Page::Defeat => "defeat",
            }),
            "row" => Number(m.row as f64),
            "item" => Text(m.items().get(m.row).map_or("", |i| i.label())),
            "pad" => Bool(m.pad),
            "volume" => Number(m.settings.volume.into()),
            "sensitivity" => Number(m.settings.sensitivity.into()),
            "high" => Bool(m.settings.high),
            "cpu" => Text(crate::menu::cpu_label(m.settings.frame_thread)),
            "cpu_applied" => Text(crate::menu::cpu_label(m.applied_cpu)),
            "clock" => Number(g.clock as f64),
            "terrain_samples" => Number(g.world.layout().terrain_samples() as f64),
            "placements" => Number(g.world.layout().items().len() as f64),
            "x" => Number(g.player.x().into()),
            "y" => Number(g.player.y().into()),
            "z" => Number(g.player.z().into()),
            "yaw" => Number(g.yaw.into()),
            "pitch" => Number(g.pitch.into()),
            "rolling" => Number(g.motion.rolling().into()),
            "grounded" => Bool(g.motion.support().is_some()),
            "hp" => Number(g.hp.into()),
            "checkpoint" => Number(g.progress.checkpoint.into()),
            "won" => Bool(g.progress.won),
            _ => return None,
        })
    }
    fn step(&mut self, journal: &mut dyn Journal<()>) -> Result<(), &'static str> {
        let page = self.host.menu().page;
        let rolling = self.host.game().motion.rolling();
        let sensitivity = self.host.menu().settings.sensitivity;
        let before = self.host.game();
        let grounded = before.motion.support().is_some();
        let hp = before.hp;
        let checkpoint = before.progress.checkpoint;
        let mut media = self.host.media();
        if let Some(frames) = &mut media {
            frames.advance(self.devices.tick() + 1)?;
        }
        let (command, pad) = self.devices.advance_observed(
            |event| {
                if let Some(frames) = &mut media {
                    frames.input(event);
                }
            },
            |d| (controls::command(d, sensitivity), d.using_gamepad()),
        );
        self.host.apply(command, pad).map_err(|e| {
            eprintln!("QA update: {e}");
            "UPDATE_FAILED"
        })?;
        let menu = self.host.menu().page;
        let game = self.host.game();
        let started = rolling == 0 && game.motion.rolling() > 0;
        let supported = game.motion.support().is_some();
        let damaged = game.hp < hp;
        let changed = game.progress.checkpoint != checkpoint;
        let mut emit = |kind| {
            if let Some(frames) = self.host.media() {
                frames.event(kind, 1);
            }
            journal.emit(Event {
                kind,
                subject: 1,
                actor: None,
                facts: (),
            })
        };
        if menu != page {
            emit("page_changed");
        }
        if started {
            emit("dodge_started");
        }
        if page == Page::Play {
            if supported != grounded {
                emit(if supported { "landed" } else { "left_ground" });
            }
            if damaged {
                emit("damaged");
            }
            if changed {
                emit("checkpoint");
            }
        }
        Ok(())
    }
}

struct Headless {
    game: Game,
    menu: Menu,
    saved: Journey,
    initial_weather: Option<crate::weather::Playback>,
}

impl Host for Headless {
    fn game(&self) -> &Game {
        &self.game
    }
    fn menu(&self) -> &Menu {
        &self.menu
    }
    fn apply(&mut self, cmd: Command, pad: bool) -> Result<(), Box<dyn Error>> {
        let menu = &mut self.menu;
        menu.pad = pad;
        match menu.route(&cmd) {
            Effect::Start(new) => {
                if new {
                    self.saved = Journey {
                        weather: self.initial_weather.unwrap_or_default(),
                        ..Default::default()
                    };
                }
                let mut game = Game::with_weather(
                    self.saved.progress,
                    crate::streaming::Streams::new(),
                    self.initial_weather.unwrap_or(self.saved.weather),
                );
                game.world.set_layout(self.game.world.layout().clone())?;
                self.game = game;
                menu.has_save = true;
                menu.show(if self.saved.progress.won {
                    Page::End
                } else {
                    Page::Play
                });
            }
            Effect::Play => {
                tick(&mut self.game, cmd.input)?;
                if self.saved.progress != self.game.progress {
                    self.saved = Journey::checkpoint(&self.game);
                }
                if self.game.dead > 0 {
                    menu.show(Page::Defeat);
                }
                if self.game.progress.won {
                    menu.show(Page::End);
                }
            }
            Effect::Stay | Effect::Settings => {}
            Effect::Exit => return Err("close the inspection stream to quit".into()),
        }
        Ok(())
    }
}

pub fn headless(
    mut game: Game,
    initial_weather: Option<crate::weather::Playback>,
) -> Result<(), Box<dyn Error>> {
    for _ in 0..12 {
        tick(&mut game, Input::default())?;
    }
    game.frame_title();
    let host = headless_host(game, initial_weather);
    serve_stdio(Playback::new(host), Duration::from_secs_f64(1. / 60.))?;
    Ok(())
}

fn headless_host(game: Game, initial_weather: Option<crate::weather::Playback>) -> Headless {
    Headless {
        game,
        initial_weather,
        saved: Journey::default(),
        menu: Menu {
            #[cfg(all(windows, feature = "editor"))]
            editor: None,
            page: Page::Title,
            from: Page::Title,
            row: 0,
            pad: false,
            settings: Settings::default(),
            applied_cpu: Default::default(),
            has_save: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::valley::{Brush, Layout};

    #[test]
    fn starting_and_retrying_use_the_initial_world() {
        let mut game = Game::new(crate::Progress::default());
        let mut layout = Layout::default();
        layout.sculpt([50., 190.], 2., 1., Brush::Raise).unwrap();
        game.world.set_layout(layout.clone()).unwrap();
        let mut host = headless_host(game, None);
        for page in [Page::Title, Page::Defeat] {
            host.menu.show(page);
            host.apply(
                Command {
                    select: true,
                    ..Default::default()
                },
                false,
            )
            .unwrap();
            assert_eq!(host.menu.page, Page::Play);
            assert_eq!(host.game.world.layout(), &layout);
        }
    }

    #[test]
    fn inspection_honours_weather_on_new_game_and_retry() {
        let plan = crate::weather::Playback::day().resume(4800);
        for override_plan in [None, Some(plan)] {
            let mut host = headless_host(Game::new(Default::default()), override_plan);
            let select = || Command {
                select: true,
                ..Default::default()
            };
            host.apply(select(), false).unwrap();
            let initial = override_plan.unwrap_or_default();
            assert_eq!(host.game.weather.playback(), initial);
            host.game.clock = 601;
            host.saved = Journey::checkpoint(&host.game);
            host.menu.show(Page::Defeat);
            host.apply(select(), false).unwrap();
            assert_eq!(
                host.game.weather.playback(),
                override_plan.unwrap_or(initial.resume(601))
            );
        }
    }
}
