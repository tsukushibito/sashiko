use sashiko_ui::{
    text::{TextEngine, TextLayout},
    widgets::{Axis, Element, Input, Screen},
};
use sashiko_ui_renderer::atlas::GlyphAtlas;
use std::sync::Arc;

pub const PANEL: [f32; 2] = [96., 48.];
pub const HUD_ORIGIN: [f32; 2] = [6., 6.];
pub fn hud_viewport(extent: [u32; 2], scale: f32) -> [u32; 4] {
    let scale = scale
        .min(extent[0] as f32 / (HUD_ORIGIN[0] + PANEL[0]))
        .min(extent[1] as f32 / (HUD_ORIGIN[1] + PANEL[1]));
    let [x, y] = HUD_ORIGIN.map(|v| (v * scale).round() as u32);
    [
        x,
        y,
        ((PANEL[0] * scale).round() as u32).min(extent[0] - x),
        ((PANEL[1] * scale).round() as u32).min(extent[1] - y),
    ]
}
pub const WORLD_CENTER: [f32; 3] = [0.4, 0., 2.4];
pub const WORLD_U: [f32; 3] = [0.90, 0., 0.45];
pub const WORLD_V: f32 = 0.60;
pub const FOCAL: f32 = 1.8;

/// Unit-square coordinates on the tilted terminal, transformed by the same
/// pinhole camera as the geometry. Local y increases downwards.
pub fn terminal_transform(aspect: f32) -> [[f32; 4]; 4] {
    let [cx, cy, cz] = WORLD_CENTER;
    let [ux, _, uz] = WORLD_U;
    [
        [FOCAL * ux / aspect, 0., uz, uz],
        [0., FOCAL * WORLD_V, 0., 0.],
        [0., 0., 1., 0.],
        [FOCAL * cx / aspect, FOCAL * cy, cz - 0.1, cz],
    ]
}

/// Opaque foreground quad, parallel to the near plane at z=1.
pub fn wall_transform(aspect: f32) -> [[f32; 4]; 4] {
    [
        [0.72 * FOCAL / aspect, 0., 0., 0.],
        [0., 0.45 * FOCAL, 0., 0.],
        [0., 0., 1., 0.],
        [0.18 * FOCAL / aspect, 0., 0.9, 1.],
    ]
}

fn terminal_hit(ndc: [f32; 2], aspect: f32, wall: bool) -> Option<[f32; 2]> {
    let ray = [ndc[0] * aspect / FOCAL, ndc[1] / FOCAL];
    let slope = WORLD_U[2] / WORLD_U[0];
    let distance = (WORLD_CENTER[2] - slope * WORLD_CENTER[0]) / (1. - slope * ray[0]);
    if !distance.is_finite() || distance <= 0. {
        return None;
    }
    if wall && distance > 1. && (ray[0] - 0.18).abs() <= 0.72 && ray[1].abs() <= 0.45 {
        return None;
    }
    let u = (ray[0] * distance - WORLD_CENTER[0]) / WORLD_U[0];
    let v = (ray[1] * distance - WORLD_CENTER[1]) / WORLD_V;
    if !(-1. ..1.).contains(&u) || !(-1. ..1.).contains(&v) {
        return None;
    }
    Some([(1. + u) * 0.5 * PANEL[0], (1. + v) * 0.5 * PANEL[1]])
}

#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Hud,
    Terminal,
}

#[derive(Clone, Copy)]
pub enum Action {
    Heal,
}

pub struct Game {
    pub hud: Screen<Action>,
    pub terminal: Screen<Action>,
    pub atlas: GlyphAtlas,
    hp_labels: Vec<Arc<TextLayout>>,
    heal: Arc<TextLayout>,
    pub hp: usize,
    pub wall: bool,
    captured: Option<Place>,
}

impl Game {
    pub fn reset(&mut self) {
        self.cancel();
        self.hp = 3;
        self.refresh();
    }
    pub fn new() -> Self {
        let font = include_bytes!(
            "../../../../examples/renderer-scenes/assets/gui/NotoSansJP-Regular.otf"
        );
        let mut fonts = TextEngine::new("ja-JP", [font.to_vec()]).unwrap();
        let mut label =
            |s: &str| Arc::new(fonts.prepare(s, "Noto Sans JP", 14., 20., None).unwrap());
        let hp_labels: Vec<_> = (0..=10).map(|hp| label(&format!("HP {hp}/10"))).collect();
        let heal = label("回復");
        let atlas =
            GlyphAtlas::prepare(128, 64, hp_labels.iter().chain([&heal]).map(Arc::as_ref)).unwrap();
        let mut game = Self {
            hud: Screen::with_capacity(4, 16),
            terminal: Screen::with_capacity(4, 16),
            hp_labels,
            heal,
            atlas,
            hp: 3,
            wall: false,
            captured: None,
        };
        game.refresh();
        game
    }
    fn refresh(&mut self) {
        let mut hp = Element::text(1, 0, Arc::clone(&self.hp_labels[self.hp]));
        hp.size = [96., 24.];
        let elements = [
            Element::panel(0, None, PANEL, Axis::Column, [0.025, 0.04, 0.06, 1.]),
            hp,
            Element::button(2, 0, [96., 24.], Action::Heal, self.hp < 10),
            Element::text(3, 2, Arc::clone(&self.heal)),
        ];
        for view in [&mut self.hud, &mut self.terminal] {
            view.update(&elements, PANEL).unwrap();
        }
    }
    pub fn pointer(&mut self, p: [f32; 2], extent: [u32; 2], hud_scale: f32, pressed: bool) {
        if extent.contains(&0) {
            return;
        }
        let [x, y, width, height] = hud_viewport(extent, hud_scale);
        let logical = [
            (p[0] - x as f32) * PANEL[0] / width as f32,
            (p[1] - y as f32) * PANEL[1] / height as f32,
        ];
        let ndc = [
            2. * p[0] / extent[0] as f32 - 1.,
            2. * p[1] / extent[1] as f32 - 1.,
        ];
        let target = if (0..2).all(|a| logical[a] >= 0. && logical[a] < PANEL[a]) {
            Some((Place::Hud, logical))
        } else {
            terminal_hit(ndc, extent[0] as f32 / extent[1] as f32, self.wall)
                .map(|p| (Place::Terminal, p))
        };
        if pressed {
            self.cancel();
        }
        let place = if pressed {
            target.map(|(place, _)| place)
        } else {
            self.captured.take()
        };
        let Some(place) = place else {
            return;
        };
        let screen = match place {
            Place::Hud => &mut self.hud,
            Place::Terminal => &mut self.terminal,
        };
        let event = match target.filter(|(current, _)| *current == place) {
            Some((_, p)) if pressed => Input::Press(p),
            Some((_, p)) => Input::Release(p),
            None => Input::Cancel,
        };
        let response = screen.input(event);
        if pressed && response.consumed {
            self.captured = Some(place);
        }
        if let Some(Action::Heal) = response.action {
            self.hp = (self.hp + 1).min(10);
            self.refresh();
        }
    }
    pub fn cancel(&mut self) {
        self.captured = None;
        self.hud.input(Input::Cancel);
        self.terminal.input(Input::Cancel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pointer_tracks_the_rendered_hud_when_dpi_or_extent_changes() {
        let mut game = Game::new();
        for (extent, scale) in [([720, 405], 2.5), ([80, 50], 2.0)] {
            let [x, y, w, h] = hud_viewport(extent, scale);
            let p = [x as f32 + w as f32 * 0.5, y as f32 + h as f32 * 0.75];
            let hp = game.hp;
            game.pointer(p, extent, scale, true);
            game.pointer(p, extent, scale, false);
            assert_eq!(game.hp, hp + 1);
        }
    }
}
