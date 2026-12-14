//! Device-independent colors, shape and interaction variants. Applications
//! may replace a palette or override individual parts of a resolved style.
use crate::widgets::ButtonTheme;
pub type Color = [f32; 4];

/// Convert an sRGB hex triplet to the DisplayList's premultiplied linear space.
pub fn rgb(hex: u32) -> Color {
    let channel = |v: u32| {
        let c = (v & 255) as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    [channel(hex >> 16), channel(hex >> 8), channel(hex), 1.]
}
pub fn opacity(color: Color, alpha: f32) -> Color {
    color.map(|v| v * alpha.clamp(0., 1.))
}
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Scheme {
    #[default]
    Dark,
    Light,
    Indigo,
}
impl Scheme {
    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Indigo,
            Self::Indigo => Self::Dark,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Shape {
    #[default]
    Soft,
    Square,
}
impl Shape {
    pub fn next(self) -> Self {
        match self {
            Self::Soft => Self::Square,
            Self::Square => Self::Soft,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub canvas: Color,
    pub panel: Color,
    pub surface: Color,
    pub raised: Color,
    pub line: Color,
    pub text: Color,
    pub muted: Color,
    pub subtle: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub selected: Color,
    pub warning: Color,
    pub error: Color,
    pub success: Color,
    pub info: Color,
}
impl Palette {
    pub fn from_scheme(scheme: Scheme) -> Self {
        let [
            canvas,
            panel,
            surface,
            raised,
            line,
            text,
            muted,
            subtle,
            accent,
            on_accent,
            selected,
            warning,
            error,
            success,
            info,
        ] = match scheme {
            Scheme::Dark => [
                0x0d1014, 0x161a20, 0x1e232b, 0x282f38, 0x333b46, 0xf1f4f8, 0xaab4c1, 0x8996a7,
                0x70e4c1, 0x09241e, 0x203d37, 0xf4c278, 0xff9295, 0x72dfb1, 0x89bfff,
            ],
            Scheme::Light => [
                0xe9edf2, 0xffffff, 0xf3f5f8, 0xe5ebf1, 0xd3dbe4, 0x17222d, 0x475568, 0x5b6a7e,
                0x006958, 0xffffff, 0xd8f3ec, 0x8f5400, 0xb42b40, 0x167349, 0x195aa3,
            ],
            Scheme::Indigo => [
                0x100f1b, 0x1b1b2d, 0x25263e, 0x303352, 0x424562, 0xf3f2ff, 0xbdbed6, 0x9e9fbf,
                0xb6b6ff, 0x191439, 0x343457, 0xffc580, 0xff93ae, 0x78dbbb, 0x93c7ff,
            ],
        }
        .map(rgb);
        Self {
            canvas,
            panel,
            surface,
            raised,
            line,
            text,
            muted,
            subtle,
            accent,
            on_accent,
            selected,
            warning,
            error,
            success,
            info,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Button,
    Primary,
    Ghost,
    Tool,
    Tab,
    Danger,
    Field,
    Row,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub hover: bool,
    pub pressed: bool,
    pub focused: bool,
    pub selected: bool,
    pub disabled: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub background: Color,
    pub foreground: Color,
    pub border: Color,
    pub width: f32,
    pub radius: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub colors: Palette,
    pub radius: f32,
    pub outline: f32,
    pub text_size: f32,
}
impl Default for Theme {
    fn default() -> Self {
        Self::new(Scheme::Dark, Shape::Soft)
    }
}
impl Theme {
    pub fn new(scheme: Scheme, shape: Shape) -> Self {
        let (radius, outline) = match shape {
            Shape::Soft => (7., 0.),
            Shape::Square => (1., 1.),
        };
        Self {
            colors: Palette::from_scheme(scheme),
            radius,
            outline,
            text_size: 13.,
        }
    }
    pub fn resolve(self, role: Role, state: State) -> Style {
        let c = self.colors;
        let mut style = Style {
            background: c.raised,
            foreground: c.text,
            border: c.line,
            width: self.outline,
            radius: self.radius,
        };
        match role {
            Role::Primary => {
                style.background = c.accent;
                style.foreground = c.on_accent;
                style.width = 0.;
            }
            Role::Ghost | Role::Tool | Role::Tab | Role::Row => {
                style.background = [0.; 4];
                style.foreground = if role == Role::Row { c.text } else { c.muted };
                style.width = 0.;
            }
            Role::Danger => {
                style.background = mix(c.panel, c.error, 0.12);
                style.foreground = c.error;
            }
            Role::Field => {
                style.background = c.canvas;
                style.width = 1.;
            }
            Role::Button => {}
        }
        if state.selected {
            style.background = c.selected;
            style.foreground = c.accent;
            style.width = if role == Role::Row { 1. } else { self.outline };
            style.border = mix(c.selected, c.accent, 0.45);
        }
        if state.disabled {
            style.foreground = mix(c.panel, c.subtle, 0.55);
            if style.background[3] > 0. {
                style.background = c.surface;
            }
            style.border = c.line;
            return style;
        }
        if state.pressed {
            style.background = if role == Role::Primary {
                mix(c.accent, c.on_accent, 0.18)
            } else {
                mix(c.raised, c.accent, 0.22)
            };
        } else if state.hover {
            if role == Role::Primary {
                style.background = mix(c.accent, c.text, 0.13);
            } else if state.selected {
                style.background = mix(c.selected, c.accent, 0.08);
            } else {
                style.background = if role == Role::Button {
                    mix(c.raised, c.muted, 0.15)
                } else {
                    c.raised
                };
                if role != Role::Danger {
                    style.foreground = c.text;
                }
            }
        }
        if state.focused {
            style.width = 1.5;
            style.border = if role == Role::Primary {
                c.text
            } else {
                c.accent
            };
        }
        style
    }
    pub fn buttons(self) -> ButtonTheme {
        let color = |state| self.resolve(Role::Button, state).background;
        ButtonTheme {
            normal: color(State::default()),
            pressed: color(State {
                pressed: true,
                ..State::default()
            }),
            disabled: color(State {
                disabled: true,
                ..State::default()
            }),
            focused: self.colors.selected,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schemes_preserve_contrast_and_disabled_wins_over_hover() {
        let lum = |c: Color| c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722 + 0.05;
        let contrast = |a, b| lum(a).max(lum(b)) / lum(a).min(lum(b));
        for scheme in [Scheme::Dark, Scheme::Light, Scheme::Indigo] {
            let t = Theme::new(scheme, Shape::Soft);
            let c = t.colors;
            for (a, b) in [
                (c.text, c.panel),
                (c.muted, c.panel),
                (c.accent, c.on_accent),
                (c.accent, c.selected),
            ] {
                assert!(contrast(a, b) >= 4.5, "{scheme:?} {}", contrast(a, b));
            }
            let off = State {
                disabled: true,
                ..State::default()
            };
            assert_eq!(
                t.resolve(Role::Primary, off),
                t.resolve(
                    Role::Primary,
                    State {
                        pressed: true,
                        hover: true,
                        ..off
                    }
                )
            );
            assert_eq!(t.colors, Theme::new(scheme, Shape::Square).colors);
        }
    }
}
