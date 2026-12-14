//! Typed virtual devices exposed only by a development host that opts in.
use sashiko_input::{
    PadState,
    automation::{Event, InputError, VirtualInput},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

pub(crate) const OPERATIONS: &[&str] = &[
    "input.devices",
    "input.bindings",
    "input.key",
    "input.mouse",
    "input.cursor",
    "input.motion",
    "input.wheel",
    "input.gamepad",
    "input.action",
    "input.reset",
    "input.record",
    "input.stop",
    "input.replay",
];

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Key {
    Usage(u16),
    Name(String),
}

impl Key {
    fn usage(self) -> Result<u16, &'static str> {
        let s = match self {
            Self::Name(s) => s.to_ascii_uppercase(),
            Self::Usage(code) => return Ok(code),
        };
        Ok(match s.as_str() {
            "ENTER" => 40,
            "ESCAPE" => 41,
            "BACKSPACE" => 42,
            "TAB" => 43,
            "SPACE" => 44,
            "RIGHT" => 79,
            "LEFT" => 80,
            "DOWN" => 81,
            "UP" => 82,
            "CTRL" => 224,
            "SHIFT" => 225,
            "0" => 39,
            _ => match *s.as_bytes() {
                [b @ b'A'..=b'Z'] => u16::from(b - b'A') + 4,
                [b @ b'1'..=b'9'] => u16::from(b - b'1') + 30,
                _ => return Err("UNKNOWN_KEY"),
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Command {
    #[serde(rename = "input.devices")]
    Devices,
    #[serde(rename = "input.bindings")]
    Bindings,
    #[serde(rename = "input.key")]
    Key {
        key: Key,
        down: bool,
        tick: Option<u64>,
    },
    #[serde(rename = "input.mouse")]
    Mouse {
        button: u16,
        down: bool,
        tick: Option<u64>,
    },
    #[serde(rename = "input.cursor")]
    Cursor {
        position: [f32; 2],
        tick: Option<u64>,
    },
    #[serde(rename = "input.motion")]
    Motion { delta: [f32; 2], tick: Option<u64> },
    #[serde(rename = "input.wheel")]
    Wheel {
        #[serde(default)]
        lines: [f32; 2],
        #[serde(default)]
        pixels: [f32; 2],
        tick: Option<u64>,
    },
    #[serde(rename = "input.gamepad")]
    Gamepad {
        state: Option<PadState>,
        tick: Option<u64>,
    },
    #[serde(rename = "input.action")]
    Action {
        action: Value,
        down: bool,
        tick: Option<u64>,
    },
    #[serde(rename = "input.reset")]
    Reset,
    #[serde(rename = "input.record")]
    Record,
    #[serde(rename = "input.stop")]
    Stop,
    #[serde(rename = "input.replay")]
    Replay {
        tape: Value,
        #[serde(default)]
        offset: usize,
        #[serde(default)]
        more: bool,
    },
}

/// Return a VirtualInput from World::input and sample it exactly once per
/// World::step. Action names are the game's serde representation.
pub trait InputPort {
    fn command(&mut self, request: Command) -> Result<Value, &'static str>;
}

fn code(e: InputError) -> &'static str {
    match e {
        InputError::PastTick => "PAST_TICK",
        InputError::Capacity => "CAPACITY",
        InputError::InvalidValue => "BAD_INPUT",
        InputError::UnknownAction => "UNKNOWN_ACTION",
        InputError::Busy => "INPUT_BUSY",
        InputError::NotRecording => "NOT_RECORDING",
        InputError::InvalidTape => "BAD_TAPE",
    }
}

impl<A: Eq + Copy + Serialize + DeserializeOwned> InputPort for VirtualInput<A> {
    fn command(&mut self, request: Command) -> Result<Value, &'static str> {
        use Command::*;
        let (at, event) = match request {
            Devices => {
                return Ok(
                    json!({"source":"virtual","devices":["keyboard","mouse","gamepad"],
                "tick":self.tick().to_string(),"recording":self.recording(),"playing_until":self.playing_until().map(|t|t.to_string())}),
                );
            }
            Bindings => {
                return Ok(
                    json!({"buttons": self.bindings().collect::<Vec<_>>(), "axes":self.axes()}),
                );
            }
            Key { key, down, tick } => (
                tick,
                Event::Key {
                    key: key.usage()?,
                    down,
                },
            ),
            Mouse { button, down, tick } => (tick, Event::Mouse { button, down }),
            Cursor { position, tick } => (
                tick,
                Event::Cursor {
                    position: position.into(),
                },
            ),
            Motion { delta, tick } => (
                tick,
                Event::Motion {
                    delta: delta.into(),
                },
            ),
            Wheel {
                lines,
                pixels,
                tick,
            } => (
                tick,
                Event::Wheel {
                    lines: lines.into(),
                    pixels: pixels.into(),
                },
            ),
            Gamepad { state, tick } => (tick, Event::Gamepad { state }),
            Action { action, down, tick } => (
                tick,
                Event::Action {
                    action: serde_json::from_value(action).map_err(|_| "UNKNOWN_ACTION")?,
                    down,
                },
            ),
            Reset => {
                self.reset().map_err(code)?;
                return Ok(json!({"state":"reset"}));
            }
            Record => {
                self.record().map_err(code)?;
                return Ok(json!({"state":"recording","tick":self.tick().to_string()}));
            }
            Stop => {
                let tape = self.stop().map_err(code)?;
                return serde_json::to_value(tape).map_err(|_| "BAD_TAPE");
            }
            Replay { tape, offset, more } => {
                let tape: sashiko_input::automation::Tape<A> =
                    serde_json::from_value(tape).map_err(|_| "BAD_TAPE")?;
                let ticks = tape.ticks;
                let count = tape.events.len();
                self.replay_chunk(offset, tape, more).map_err(code)?;
                if more {
                    return Ok(json!({"state":"receiving","offset":offset+count}));
                }
                return Ok(json!({"ticks":ticks,"end_tick":(self.tick()+ticks).to_string()}));
            }
        };
        let tick = at.unwrap_or(self.tick().checked_add(1).ok_or("CAPACITY")?);
        self.schedule(tick, event).map_err(code)?;
        Ok(json!({"scheduled_tick":tick.to_string()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Operation, Request};
    use sashiko_input::{DeviceInput, key};

    #[test]
    fn wire_commands_drive_the_same_binding_as_a_direct_action() {
        let mut port = VirtualInput::new(
            DeviceInput::new(&[(key::W, 1u8)]),
            60.try_into().unwrap(),
            8,
        );
        let send = |p: &mut VirtualInput<u8>, mut v: Value| {
            v["id"] = json!("qa");
            let request: Request = serde_json::from_value(v).unwrap();
            let Operation::Input(cmd) = request.operation else {
                panic!()
            };
            p.command(cmd)
        };
        assert_eq!(
            send(&mut port, json!({"op":"input.bindings"})).unwrap()["buttons"][0],
            json!([{"key":26},1])
        );
        assert_eq!(
            send(&mut port, json!({"op":"input.key","key":"bad","down":true})),
            Err("UNKNOWN_KEY")
        );
        assert_eq!(
            send(
                &mut port,
                json!({"op":"input.action","action":2,"down":true})
            ),
            Err("UNKNOWN_ACTION")
        );
        send(&mut port, json!({"op":"input.record"})).unwrap();
        send(&mut port, json!({"op":"input.key","key":"w","down":true})).unwrap();
        send(
            &mut port,
            json!({"op":"input.action","action":1,"down":true,"tick":2}),
        )
        .unwrap();
        send(
            &mut port,
            json!({"op":"input.key","key":26,"down":false,"tick":2}),
        )
        .unwrap();
        let advance = |p: &mut VirtualInput<u8>| {
            p.advance(|d| assert!(d.actions().pressed(1)));
            p.advance(|d| assert!(d.actions().held(1) && !d.actions().pressed(1)));
        };
        advance(&mut port);
        let tape = send(&mut port, json!({"op":"input.stop"})).unwrap();
        send(&mut port, json!({"op":"input.replay","tape":tape})).unwrap();
        advance(&mut port);
        assert!(
            serde_json::from_value::<Request>(
                json!({"id":"1","op":"input.action","action":1,"down":true,"extra":false})
            )
            .is_err()
        );
    }
}
