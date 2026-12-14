use echoes_of_the_valley::Input;
use sashiko::{
    input::{Button, DeviceInput, key, pad},
    window::{KeyCode, WindowInput},
};
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    ReloadPost,
    TogglePost,
    Left,
    Right,
    Up,
    Down,
    Run,
    Jump,
    Dodge,
    Echo,
    Use,
    Guide,
    Lock,
    Pause,
    Confirm,
    Back,
    #[cfg(feature = "editor")]
    Terrain,
    #[cfg(feature = "editor")]
    Toggle,
    #[cfg(feature = "editor")]
    Cycle,
    #[cfg(feature = "editor")]
    Rotate,
    #[cfg(feature = "editor")]
    Scale,
    #[cfg(feature = "editor")]
    Undo,
    #[cfg(feature = "editor")]
    Redo,
    #[cfg(feature = "editor")]
    Save,
    #[cfg(feature = "editor")]
    Load,
    #[cfg(feature = "editor")]
    Remove,
    #[cfg(feature = "editor")]
    Debug,
}
use Act::*;
pub type Controls = WindowInput<Act>;
pub fn controls() -> Controls {
    let bindings = [
        (key::A, Left),
        (key::D, Right),
        (key::W, Up),
        (key::S, Down),
        (key::LEFT, Left),
        (key::RIGHT, Right),
        (key::UP, Up),
        (key::DOWN, Down),
        (key::CTRL, Dodge),
        (key::SHIFT, Run),
        (Button::Key(228), Dodge),
        (Button::Key(229), Run),
        (key::SPACE, Jump),
        (Button::Mouse(0), Echo),
        (Button::Mouse(2), Lock),
        (key::E, Use),
        #[cfg(feature = "editor")]
        (key::T, Terrain),
        #[cfg(feature = "editor")]
        (key::M, Toggle),
        #[cfg(feature = "editor")]
        (key::C, Cycle),
        #[cfg(feature = "editor")]
        (key::Q, Rotate),
        #[cfg(feature = "editor")]
        (key::R, Scale),
        #[cfg(feature = "editor")]
        (key::Z, Undo),
        #[cfg(feature = "editor")]
        (key::Y, Redo),
        #[cfg(feature = "editor")]
        (key::P, Save),
        #[cfg(feature = "editor")]
        (key::L, Load),
        #[cfg(feature = "editor")]
        (key::X, Remove),
        #[cfg(feature = "editor")]
        (key::V, Debug),
        (Button::Key(63), ReloadPost),
        (Button::Key(64), TogglePost),
        (key::TAB, Guide),
        (key::ESCAPE, Pause),
        (key::ENTER, Confirm),
        (key::SPACE, Confirm),
        (key::ESCAPE, Back),
        (pad::LEFT, Left),
        (pad::RIGHT, Right),
        (pad::UP, Up),
        (pad::DOWN, Down),
        (pad::LEFT_STICK, Run),
        (pad::SOUTH, Jump),
        (pad::EAST, Dodge),
        (pad::WEST, Echo),
        (pad::NORTH, Use),
        (pad::RIGHT_STICK, Lock),
        (pad::LEFT_SHOULDER, Guide),
        (pad::START, Pause),
        (pad::SOUTH, Confirm),
        (pad::EAST, Back),
    ];
    WindowInput::new(DeviceInput::new(&bindings), KeyCode::F12)
}
#[derive(Default)]
pub struct Command {
    pub input: Input,
    #[cfg(feature = "editor")]
    pub tool: Option<Act>,
    pub reload_post: bool,
    pub toggle_post: bool,
    pub pause: bool,
    pub back: bool,
    pub select: bool,
    pub row: i32,
    pub adjust: i32,
}
pub fn sample(input: &mut Controls, sensitivity: u8) -> Command {
    input.devices.sample(|d| command(d, sensitivity))
}

pub fn command(dev: &DeviceInput<Act>, sensitivity: u8) -> Command {
    let m = dev.motion();
    let right = dev.right_stick();
    let left = dev.left_stick();
    let gain = sensitivity as f32 * 0.2;
    let b = dev.actions();
    Command {
        input: Input {
            walk: [left.x() + b.axis(Left, Right), -left.y() + b.axis(Down, Up)],
            look: [
                (m.x() * 0.0026 + right.x() * 0.055) * gain,
                (m.y() * 0.0026 + right.y() * 0.038) * gain,
            ],
            run: b.held(Run),
            jump: b.pressed(Jump),
            dodge: b.pressed(Dodge),
            echo: b.pressed(Echo),
            use_item: b.pressed(Use),
            guide: b.held(Guide),
            lock: b.pressed(Lock),
        },
        #[cfg(feature = "editor")]
        tool: [
            Toggle, Terrain, Cycle, Rotate, Scale, Undo, Redo, Save, Load, Remove, Debug,
        ]
        .into_iter()
        .find(|a| b.pressed(*a)),
        reload_post: b.pressed(ReloadPost),
        toggle_post: b.pressed(TogglePost),
        pause: b.pressed(Pause),
        back: b.pressed(Back),
        select: b.pressed(Confirm),
        row: i32::from(b.pressed(Down)) - i32::from(b.pressed(Up)),
        adjust: i32::from(b.pressed(Right)) - i32::from(b.pressed(Left)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko::{input::PadState, math::Vec2, window::WindowControls};

    #[test]
    fn controls_cover_menu_and_world_across_device_changes() {
        let mut pad = controls();
        let state = PadState {
            buttons: (1 << 13) | 1,
            left: Vec2::new(0., -1.),
            right: Vec2::new(1., 0.),
            ..Default::default()
        };
        pad.devices.gamepad(Some(state));
        let menu = sample(&mut pad, 5);
        assert!(menu.select && menu.row == 1 && pad.devices.using_gamepad());
        pad.devices.gamepad(Some(PadState {
            buttons: 0b1110 | (1 << 10) | (1 << 4) | (1 << 11),
            ..state
        }));
        let game = sample(&mut pad, 5).input;
        assert!(game.echo && game.use_item && game.dodge && game.guide && game.lock && game.run);
        assert_eq!(game.walk, [0., 1.]);
        assert!(game.look[0] > 0.);
        pad.devices.gamepad(None);
        pad.key(KeyCode::KeyW, true);
        pad.key(KeyCode::ShiftLeft, true);
        pad.key(KeyCode::KeyE, true);
        pad.mouse_button(0, true);
        pad.mouse_motion([10., -1.]);
        let kb = sample(&mut pad, 5).input;
        assert_eq!(game.walk, kb.walk);
        assert!(kb.run && kb.echo && kb.use_item && kb.look[0] > 0. && kb.look[1] < 0.);
        assert!(!pad.devices.using_gamepad());
        let next = sample(&mut pad, 5).input;
        assert!(!next.echo && !next.use_item && next.run && next.look == [0., 0.]);
        pad.focus_lost();
        assert_eq!(sample(&mut pad, 5).input, Input::default());
    }
}
