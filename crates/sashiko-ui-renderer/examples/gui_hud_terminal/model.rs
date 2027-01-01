use sashiko_ui::{
    Rect,
    canvas::{CanvasScaler, CanvasViewport, DpiAxis, DpiCurve},
    editor::TextEditor,
    text::{TextEngine, TextLayout},
    tween::{Easing, Tween},
    virtual_view::{CollectionTarget, VirtualGrid},
    widgets::{
        Axis, ControlKind, Direction, Element, Gauge, Input, ProgressBar, Screen, Spinner,
        ValueControl, Widget,
    },
};
use sashiko_ui_renderer::atlas::GlyphAtlas;
use std::sync::Arc;

pub const PANEL: [f32; 2] = [96., 48.];
const PANEL_COLOR: [f32; 4] = [0.025, 0.04, 0.06, 1.];
pub const HUD_ORIGIN: [f32; 2] = [6., 6.];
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
    Select(usize),
    Wall(bool),
    Columns(std::num::NonZeroUsize),
    Intensity(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Hud,
    Inventory,
    Settings,
    Editor,
}

struct PreviousView {
    menu: Menu,
    grid: Option<VirtualGrid>,
    focus: [Option<Vec<u64>>; 2],
}

pub struct Game {
    hud_scaler: CanvasScaler<'static>,
    inventory_x: Tween<f32>,
    closing_inventory: bool,
    heal_feedback: Tween<[f32; 4]>,
    pub edit_notice: Option<&'static str>,
    pub moving_hud: bool,
    hud_position: Option<[f32; 2]>,
    hud_grab: Option<[f32; 2]>,
    thumb_grab: Option<f32>,
    pub editing: bool,
    pub editor: TextEditor,
    pub caret: [f32; 2],
    fonts: TextEngine,
    edited_layout: Option<Arc<TextLayout>>,
    settings: bool,
    settings_actions: [Arc<[Action]>; 3],
    settings_labels: [Arc<TextLayout>; 3],
    intensity: usize,
    inventory: Option<VirtualGrid>,
    columns: std::num::NonZeroUsize,
    cells: Vec<Element<Action>>,
    selected: Option<CollectionTarget<u64>>,
    history: Vec<PreviousView>,
    items: Vec<Option<u64>>,
    drag: Option<u64>,
    pickup: Option<u64>,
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
        self.heal_feedback = Tween::new(PANEL_COLOR);
        self.cancel();
        self.hp = 3;
        self.refresh();
    }
    pub fn new() -> Self {
        let font = include_bytes!("../../../../crates/sashiko-ui/fonts/NotoSansJP-Regular.otf");
        let mut fonts = TextEngine::new("ja-JP", [font.to_vec()]).unwrap();
        let mut label =
            |s: &str| Arc::new(fonts.prepare(s, "Noto Sans JP", 14., 20., None).unwrap());
        let hp_labels: Vec<_> = (0..=10).map(|hp| label(&format!("HP {hp}/10"))).collect();
        let heal = label("回復");
        let settings_labels = ["Wall", "Columns", "Intensity"].map(&mut label);
        let atlas = GlyphAtlas::prepare(
            128,
            64,
            hp_labels
                .iter()
                .chain([&heal])
                .chain(&settings_labels)
                .map(Arc::as_ref),
        )
        .unwrap();
        let mut game = Self {
            // Keep the 320x180 capture at 1x and the 720x405 window at 2x.
            hud_scaler: CanvasScaler {
                dpi_curve: Some(
                    DpiCurve::new(DpiAxis::ShortestSide, &[(180, 1.), (405, 8. / 9.)]).unwrap(),
                ),
                ..CanvasScaler::new([320., 180.])
            },
            inventory_x: Tween::new(PANEL[0]),
            closing_inventory: false,
            heal_feedback: Tween::new(PANEL_COLOR),
            edit_notice: None,
            moving_hud: false,
            hud_position: None,
            hud_grab: None,
            thumb_grab: None,
            editing: false,
            editor: TextEditor::default(),
            caret: [0.; 2],
            fonts,
            edited_layout: None,
            settings: false,
            settings_actions: [
                Arc::new([Action::Wall(false), Action::Wall(true)]),
                Arc::new([
                    Action::Columns(4.try_into().unwrap()),
                    Action::Columns(6.try_into().unwrap()),
                ]),
                (0..5).map(Action::Intensity).collect(),
            ],
            settings_labels,
            intensity: 4,
            inventory: None,
            columns: std::num::NonZeroUsize::new(6).unwrap(),
            cells: Vec::with_capacity(64),
            selected: None,
            history: Vec::with_capacity(3),
            items: (0..10_000)
                .map(|id| (id % 17 != 16).then_some(id))
                .collect(),
            drag: None,
            pickup: None,
            hud: Screen::with_capacity(64, 64),
            terminal: Screen::with_capacity(64, 64),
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
    fn enter(&mut self, destination: Menu) -> bool {
        if let Some(index) = self.history.iter().position(|v| v.menu == destination) {
            self.history.truncate(index + 1);
            self.close_view();
            return false;
        }
        let menu = if self.settings {
            Menu::Settings
        } else if self.editing {
            Menu::Editor
        } else if self.inventory.is_some() {
            Menu::Inventory
        } else {
            Menu::Hud
        };
        self.history.push(PreviousView {
            menu,
            grid: self.inventory,
            focus: [self.hud.focus_path(), self.terminal.focus_path()],
        });
        true
    }

    fn close_view(&mut self) {
        self.closing_inventory = false;
        self.edit_notice = None;
        self.cancel();
        let previous = self.history.pop().expect("open menu has a return view");
        self.editing = previous.menu == Menu::Editor;
        self.settings = previous.menu == Menu::Settings;
        self.inventory = previous.grid.and_then(|old| {
            let mut grid = VirtualGrid::new(self.items.len(), self.columns, 24., PANEL)?;
            if let Some(anchor) = old.anchor(|i| self.cell_key(i)) {
                grid.restore(anchor, |key| {
                    (0..self.items.len()).find(|&i| self.cell_key(i) == key)
                });
            }
            Some(grid)
        });
        // Restore focus against the fully visible layout before accepting input.
        self.inventory_x = Tween::new(0.);
        self.refresh();
        for (screen, path) in [&mut self.hud, &mut self.terminal]
            .into_iter()
            .zip(previous.focus)
        {
            if !path.is_some_and(|p| screen.restore_focus(&p)) {
                screen.input(Input::FocusNext);
            }
        }
    }

    pub fn back(&mut self) -> bool {
        if self.closing_inventory {
            return true;
        }
        if self.pickup.is_some()
            || self.drag.is_some()
            || self.captured.is_some()
            || self.hud_grab.is_some()
        {
            self.cancel();
            return true;
        }
        if self.hud.input(Input::Back).consumed || self.terminal.input(Input::Back).consumed {
            return true;
        }
        if self.inventory.is_some() {
            self.slide_inventory(false);
            return true;
        }
        if self.settings || self.editing {
            self.close_view();
            return true;
        }
        false
    }

    pub fn toggle_inventory(&mut self) {
        if self.inventory.is_some() {
            self.slide_inventory(self.closing_inventory);
            return;
        }
        if !self.enter(Menu::Inventory) {
            return;
        }
        self.cancel();
        self.editing = false;
        self.settings = false;
        self.inventory = VirtualGrid::new(self.items.len(), self.columns, 24., PANEL);
        self.inventory_x = Tween::new(PANEL[0]);
        self.slide_inventory(true);
        let slot = self.selected_slot().unwrap_or(0);
        self.selected = self.target_at(slot);
        if let Some(grid) = &mut self.inventory {
            grid.reveal(slot);
        }
        self.refresh();
    }

    fn slide_inventory(&mut self, open: bool) {
        self.cancel();
        self.closing_inventory = !open;
        let target = if open { 0. } else { PANEL[0] };
        let fraction = (target - self.inventory_x.value()).abs() / PANEL[0];
        self.inventory_x.retarget(
            target,
            std::time::Duration::from_secs_f32(0.32 * fraction),
            if open {
                Easing::EaseOut
            } else {
                Easing::EaseIn
            },
        );
        if !open && fraction == 0. {
            self.close_view();
        }
    }

    fn sliding(&self) -> bool {
        self.inventory.is_some() && (self.closing_inventory || self.inventory_x.value() != 0.)
    }

    pub fn scroll(&mut self, delta: f64) {
        if self.sliding() {
            return;
        }
        if let Some(grid) = &mut self.inventory {
            grid.scroll_to(grid.offset() + delta);
            self.refresh();
        }
    }

    pub fn reflow(&mut self) {
        if self.sliding() {
            return;
        }
        let Some(old) = self.inventory else { return };
        let anchor = old.anchor(|i| self.cell_key(i));
        self.columns =
            std::num::NonZeroUsize::new(if self.columns.get() == 6 { 4 } else { 6 }).unwrap();
        let mut grid = VirtualGrid::new(self.items.len(), self.columns, 24., PANEL).unwrap();
        if let Some(anchor) = anchor {
            grid.restore(anchor, |key| {
                (0..self.items.len()).find(|&i| self.cell_key(i) == key)
            });
        }
        self.inventory = Some(grid);
        self.refresh();
    }

    pub fn toggle_settings(&mut self) {
        if self.sliding() {
            return;
        }
        if self.settings {
            self.close_view();
            return;
        }
        if !self.enter(Menu::Settings) {
            return;
        }
        self.cancel();
        self.editing = false;
        self.settings = !self.settings;
        self.inventory = None;
        self.refresh();
        if self.settings {
            self.hud.input(Input::FocusNext);
        }
    }

    fn selected_slot(&self) -> Option<usize> {
        self.selected?.resolve(self.items.len(), |key| {
            self.items.iter().position(|item| *item == Some(*key))
        })
    }

    fn target_at(&self, i: usize) -> Option<CollectionTarget<u64>> {
        self.items
            .get(i)
            .map(|item| item.map_or(CollectionTarget::Slot(i), CollectionTarget::Item))
    }

    fn cell_key(&self, i: usize) -> u64 {
        self.items[i].map_or(2 * i as u64, |item| 2 * item + 1)
    }

    fn drop_item(&mut self, key: u64, to: usize) {
        if let Some(from) = self.items.iter().position(|&item| item == Some(key))
            && to < self.items.len()
        {
            self.items.swap(from, to);
            self.selected = Some(CollectionTarget::Item(key));
        } else {
            self.selected = None;
        }
    }

    pub fn navigate(&mut self, horizontal: isize, vertical: isize) {
        if self.sliding() {
            return;
        }
        if self.settings {
            let input = if horizontal != 0 {
                Input::Adjust(horizontal as i32)
            } else if vertical < 0 {
                Input::Navigate(Direction::Up)
            } else {
                Input::Navigate(Direction::Down)
            };
            if let Some(a) = self.hud.input(input).action {
                self.apply(a);
            }
            return;
        }
        let selected = self.selected_slot();
        let Some(grid) = &mut self.inventory else {
            self.hud.input(Input::FocusNext);
            return;
        };
        if self.items.is_empty() {
            return;
        }
        let from = selected.unwrap_or_else(|| grid.visible(0).start);
        let next = from
            .saturating_add_signed(horizontal + vertical * self.columns.get() as isize)
            .min(self.items.len() - 1);
        grid.reveal(next);
        self.selected = Some(if self.pickup.is_some() {
            CollectionTarget::Slot(next)
        } else {
            self.items[next].map_or(CollectionTarget::Slot(next), CollectionTarget::Item)
        });
        self.refresh();
    }

    pub fn confirm(&mut self) {
        if self.sliding() {
            return;
        }
        if self.inventory.is_none() && !self.editing {
            if let Some(a) = self.hud.input(Input::Activate).action {
                self.apply(a);
            }
            return;
        }
        if let (Some(grid), Some(slot)) = (self.inventory, self.selected_slot()) {
            if !grid.visible(0).contains(&slot) {
                return;
            }
            if let Some(from) = self.pickup.take() {
                self.drop_item(from, slot);
            } else {
                self.pickup = self.items[slot];
                self.selected = Some(CollectionTarget::Slot(slot));
            }
            self.refresh();
        }
    }

    pub fn toggle_editor(&mut self) {
        if self.sliding() {
            return;
        }
        if self.editing {
            self.close_view();
            return;
        }
        if !self.enter(Menu::Editor) {
            return;
        }
        self.cancel();
        self.settings = false;
        self.inventory = None;
        self.editing = !self.editing;
        if self.editing {
            self.edit(|e| e.set_preedit(""));
        } else {
            self.refresh();
        }
    }

    /// Prepare the edited text and atlas together, keeping the previous view
    /// if the sample font, atlas or retained screen cannot hold the new text.
    pub fn edit(&mut self, change: impl FnOnce(&mut TextEditor)) -> bool {
        let result = self.prepare_edit(change);
        self.edit_notice = result.err().map(EditFailure::message);
        self.edit_notice.is_none()
    }

    fn prepare_edit(&mut self, change: impl FnOnce(&mut TextEditor)) -> Result<(), EditFailure> {
        let (next, (layout, atlas)) = self.editor.prepare_edit(change, |next| {
            let [before, composition, after] = next.display_parts();
            let display = [before, composition, after].concat();
            let (anchor, caret) = next.display_selection();
            if display.chars().count() > 256 {
                return Err(EditFailure::Length);
            }
            let layout = self
                .fonts
                .prepare_editor(
                    &display,
                    "Noto Sans JP",
                    [12., 15.],
                    PANEL[0] - 2.,
                    anchor,
                    caret,
                )
                .map_err(EditFailure::Text)?;
            if layout.glyphs().len().max(1) + layout.selection().len() + 2 > 64 {
                return Err(EditFailure::DrawCapacity);
            }
            let atlas = GlyphAtlas::prepare(
                128,
                64,
                self.hp_labels
                    .iter()
                    .chain([&self.heal])
                    .chain(&self.settings_labels)
                    .map(Arc::as_ref)
                    .chain([&layout]),
            )
            .map_err(|_| EditFailure::AtlasCapacity)?;
            Ok((layout, atlas))
        })?;
        self.edited_layout = Some(Arc::new(layout));
        self.atlas = atlas;
        self.editor = next;
        self.refresh();
        Ok(())
    }

    pub fn advance(&mut self, elapsed: std::time::Duration) {
        if self.inventory.is_some() && self.inventory_x.advance(elapsed) {
            if self.closing_inventory && self.inventory_x.value() == PANEL[0] {
                self.close_view();
            } else {
                self.refresh();
            }
        }
        if self.heal_feedback.advance(elapsed)
            && self.inventory.is_none()
            && !self.settings
            && !self.editing
        {
            self.refresh();
        }
    }

    /// The headless demo supplies a fixed clock and simulated loading progress.
    pub fn show_loading(&mut self, elapsed: std::time::Duration, fraction: f32) {
        let elements = [
            Element::panel(0, None, PANEL, Axis::Column, PANEL_COLOR),
            Element::spinner(1, 0, [24.; 2], Spinner::new(elapsed))
                .placed(Rect::xywh(36., 5., 24., 24.)),
            Element::progress_bar(2, 0, [80., 6.], ProgressBar::new(fraction))
                .placed(Rect::xywh(8., 35., 80., 6.)),
        ];
        for view in [&mut self.hud, &mut self.terminal] {
            view.update(&elements, PANEL).unwrap();
        }
    }

    fn refresh(&mut self) {
        if self.editing
            && let Some(layout) = &self.edited_layout
        {
            let caret = layout.caret().unwrap_or(Rect {
                min: [0., 0.],
                max: [1., 15.],
            });
            let scroll = (caret.max[1] - PANEL[1]).max(0.);
            let translate = |mut r: Rect| {
                r.min[1] -= scroll;
                r.max[1] -= scroll;
                r
            };
            self.cells.clear();
            self.cells.push(Element::panel(
                0,
                None,
                PANEL,
                Axis::Column,
                [0.025, 0.04, 0.06, 1.],
            ));
            for (i, rect) in layout.selection().iter().enumerate() {
                self.cells.push(
                    Element::panel(
                        i as u64 + 3,
                        Some(0),
                        [0.; 2],
                        Axis::Row,
                        [0.12, 0.32, 0.6, 1.],
                    )
                    .placed(translate(*rect)),
                );
            }
            self.cells
                .push(Element::text(1, 0, layout.clone()).placed(translate(Rect {
                    min: [0.; 2],
                    max: [PANEL[0], layout.size()[1]],
                })));
            let caret = translate(caret);
            self.caret = caret.min;
            self.cells
                .push(Element::panel(2, Some(0), [0.; 2], Axis::Row, [1.; 4]).placed(caret));
            for view in [&mut self.hud, &mut self.terminal] {
                view.update(&self.cells, PANEL).unwrap();
            }
            return;
        }
        if self.settings {
            self.cells.clear();
            self.cells.push(Element::panel(
                0,
                None,
                PANEL,
                Axis::Column,
                [0.025, 0.04, 0.06, 1.],
            ));
            let values = [
                usize::from(self.wall),
                usize::from(self.columns.get() == 6),
                self.intensity,
            ];
            for (i, kind) in [
                ControlKind::Checkbox,
                ControlKind::Select,
                ControlKind::Slider,
            ]
            .into_iter()
            .enumerate()
            {
                let parent = self.cells.len();
                let control = Widget::Control(ValueControl {
                    kind,
                    actions: self.settings_actions[i].clone(),
                    selected: values[i],
                    enabled: true,
                });
                self.cells
                    .push(Element::leaf(i as u64, 0, [96., 16.], control));
                self.cells
                    .push(Element::text(0, parent, self.settings_labels[i].clone()));
            }
            for view in [&mut self.hud, &mut self.terminal] {
                view.update(&self.cells, PANEL).unwrap();
            }
            return;
        }
        if let Some(grid) = self.inventory {
            self.cells.clear();
            self.cells.push(Element::panel(
                0,
                None,
                PANEL,
                Axis::Row,
                [0.025, 0.04, 0.06, 1.],
            ));
            self.cells[0].origin = Some([self.inventory_x.value(), 0.]);
            for i in grid.visible(1) {
                let item = self.items[i];
                let mut bounds = grid.bounds(i).unwrap();
                bounds.min[0] *= (PANEL[0] - 5.) / PANEL[0];
                bounds.max[0] *= (PANEL[0] - 5.) / PANEL[0];
                bounds.max = bounds.max.map(|v| v - 1.);
                let parent = self.cells.len();
                self.cells.push(
                    Element::button(self.cell_key(i), 0, [0.; 2], Action::Select(i), true)
                        .placed(bounds),
                );
                let color = if item.is_some() && self.pickup == item {
                    [0.1, 0.8, 0.8, 1.]
                } else if self.selected == self.target_at(i)
                    || self.selected == Some(CollectionTarget::Slot(i))
                {
                    [0.9, 0.75, 0.1, 1.]
                } else if let Some(item) = item {
                    [
                        0.2 + (item % 3) as f32 * 0.16,
                        0.18 + (item % 5) as f32 * 0.10,
                        0.08 + self.intensity as f32 * 0.06,
                        1.,
                    ]
                } else {
                    [0.05, 0.07, 0.08, 1.]
                };
                self.cells.push(
                    Element::panel(0, Some(parent), [0.; 2], Axis::Row, color).placed(Rect {
                        min: [3., 4.],
                        max: [bounds.max[0] - bounds.min[0] - 3., 17.],
                    }),
                );
            }
            let [top, height] = grid.thumb(5.);
            self.cells.push(
                Element::panel(u64::MAX, Some(0), [0.; 2], Axis::Row, [0.6, 0.7, 0.8, 1.]).placed(
                    Rect {
                        min: [PANEL[0] - 4., top],
                        max: [PANEL[0], top + height],
                    },
                ),
            );
            for view in [&mut self.hud, &mut self.terminal] {
                view.update(&self.cells, PANEL).unwrap();
            }
            return;
        }
        let mut hp = Element::text(1, 0, Arc::clone(&self.hp_labels[self.hp]));
        hp.size = [96., 24.];
        let elements = [
            Element::panel(0, None, PANEL, Axis::Column, self.heal_feedback.value()),
            hp,
            Element::button(2, 0, [96., 24.], Action::Heal, self.hp < 10),
            Element::text(3, 2, Arc::clone(&self.heal)),
            Element::gauge(4, 0, [96., 3.], Gauge::new(self.hp as f32, 10.))
                .placed(Rect::xywh(0., 20., 96., 3.)),
        ];
        for view in [&mut self.hud, &mut self.terminal] {
            view.update(&elements, PANEL).unwrap();
        }
    }
    pub fn zoom(&mut self, step: f32) {
        self.cancel();
        self.hud_scaler.ui_scale = (self.hud_scaler.ui_scale + step).clamp(0.5, 2.);
    }
    fn hud_origin(&self, canvas: CanvasViewport) -> [f32; 2] {
        let size = canvas.logical_size();
        self.hud_position.map_or(HUD_ORIGIN, |position| {
            std::array::from_fn(|i| position[i] * (size[i] - PANEL[i]))
        })
    }
    pub fn viewport(&self, extent: [u32; 2]) -> Option<CanvasViewport> {
        let canvas = self.hud_scaler.resolve(extent)?;
        let [x, y] = self.hud_origin(canvas);
        canvas.region(Rect::xywh(x, y, PANEL[0], PANEL[1]))
    }
    fn target(&self, p: [f32; 2], extent: [u32; 2]) -> Option<(Place, [f32; 2])> {
        if extent.contains(&0) {
            return None;
        }
        if let Some(logical) = self.viewport(extent).and_then(|hud| hud.local_at(p)) {
            return Some((Place::Hud, logical));
        }
        let ndc = [
            2. * p[0] / extent[0] as f32 - 1.,
            2. * p[1] / extent[1] as f32 - 1.,
        ];
        terminal_hit(ndc, extent[0] as f32 / extent[1] as f32, self.wall)
            .map(|p| (Place::Terminal, p))
    }
    pub fn scroll_drag(&mut self, p: [f32; 2], extent: [u32; 2], elapsed: f64) {
        if self.drag.is_none() {
            return;
        }
        let Some((_, local)) = self
            .target(p, extent)
            .filter(|(place, _)| Some(*place) == self.captured)
        else {
            return;
        };
        let edge = 6.;
        let speed = ((local[1] - (PANEL[1] - edge)).max(0.) - (edge - local[1]).max(0.)) / edge;
        if speed != 0. {
            self.scroll(f64::from(speed) * 96. * elapsed.min(0.1));
        }
    }
    pub fn motion(&mut self, p: [f32; 2], extent: [u32; 2]) {
        if let Some(grab) = self.hud_grab {
            let Some(canvas) = self.hud_scaler.resolve(extent) else {
                return;
            };
            let pointer = canvas.to_logical(p);
            let size = canvas.logical_size();
            self.hud_position = Some(std::array::from_fn(|i| {
                ((pointer[i] - grab[i]) / (size[i] - PANEL[i])).clamp(0., 1.)
            }));
        } else if let Some((place, local)) = self
            .target(p, extent)
            .filter(|(place, _)| Some(*place) == self.captured)
        {
            if let (Some(grab), Some(grid)) = (self.thumb_grab, &mut self.inventory) {
                grid.drag_thumb(local[1] - grab, 5.);
                self.refresh();
            } else {
                let screen = match place {
                    Place::Hud => &mut self.hud,
                    Place::Terminal => &mut self.terminal,
                };
                if let Some(a) = screen.input(Input::Move(local)).action {
                    self.apply(a);
                }
            }
        }
    }
    pub fn pointer(&mut self, p: [f32; 2], extent: [u32; 2], pressed: bool) {
        if self.sliding() {
            return;
        }
        let target = self.target(p, extent);
        if pressed {
            self.cancel();
            if self.moving_hud
                && matches!(target, Some((Place::Hud, _)))
                && let Some(canvas) = self.hud_scaler.resolve(extent)
            {
                // Drag in the parent space. The panel's snapped edges can
                // give it a slightly different scale on each axis.
                let pointer = canvas.to_logical(p);
                let origin = self.hud_origin(canvas);
                self.hud_grab = Some(std::array::from_fn(|i| pointer[i] - origin[i]));
                return;
            }
            if let (Some((place, local)), Some(grid)) = (target, self.inventory)
                && local[0] >= PANEL[0] - 5.
            {
                let [top, h] = grid.thumb(5.);
                self.thumb_grab = Some(if (top..top + h).contains(&local[1]) {
                    local[1] - top
                } else {
                    h * 0.5
                });
                self.captured = Some(place);
                self.motion(p, extent);
                return;
            }
        } else if self.hud_grab.is_some() || self.thumb_grab.is_some() {
            self.motion(p, extent);
            self.cancel();
            return;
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
        match event {
            Input::Press(p) => {
                self.drag = match screen.action_at(p) {
                    Some(Action::Select(i)) => self.items.get(i).copied().flatten(),
                    _ => None,
                };
            }
            Input::Release(p) => {
                if let (Some(from), Some(Action::Select(to))) =
                    (self.drag.take(), screen.action_at(p))
                {
                    self.drop_item(from, to);
                    self.refresh();
                    return;
                }
            }
            _ => self.drag = None,
        }
        if pressed && response.consumed {
            self.captured = Some(place);
        }
        if let Some(action) = response.action {
            self.apply(action);
        }
    }
    fn apply(&mut self, action: Action) {
        match action {
            Action::Heal => {
                self.hp = (self.hp + 1).min(10);
                self.heal_feedback = Tween::new([0.06, 0.50, 0.18, 1.]);
                self.heal_feedback.retarget(
                    PANEL_COLOR,
                    std::time::Duration::from_millis(320),
                    Easing::EaseOut,
                );
            }
            Action::Select(i) => self.selected = self.target_at(i),
            Action::Wall(wall) => self.wall = wall,
            Action::Columns(columns) => self.columns = columns,
            Action::Intensity(value) => self.intensity = value,
        }
        self.refresh();
    }
    pub fn cancel(&mut self) {
        self.hud_grab = None;
        self.thumb_grab = None;
        self.drag = None;
        if let Some(key) = self.pickup.take() {
            self.selected = Some(CollectionTarget::Item(key));
            let slot = self.selected_slot();
            if let (Some(grid), Some(i)) = (&mut self.inventory, slot) {
                grid.reveal(i);
            }
            self.refresh();
        }
        self.captured = None;
        self.hud.input(Input::Cancel);
        self.terminal.input(Input::Cancel);
    }
}

#[derive(Debug)]
enum EditFailure {
    Length,
    Text(sashiko_ui::text::TextError),
    DrawCapacity,
    AtlasCapacity,
}

impl EditFailure {
    fn message(self) -> &'static str {
        match self {
            Self::Length => "入力は256文字までです",
            Self::Text(sashiko_ui::text::TextError::MissingGlyph) => {
                "このフォントで表示できない文字があります"
            }
            Self::Text(_) => "文字を描画用に準備できませんでした",
            Self::DrawCapacity => "表示できる文字・選択範囲の描画数を超えました",
            Self::AtlasCapacity => "文字画像の格納容量を超えました",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversing_slide_keeps_position_and_does_not_push_another_menu() {
        use std::time::Duration;
        let mut game = Game::new();
        game.toggle_inventory();
        game.advance(Duration::from_millis(80));
        let opening = game.inventory_x.value();
        assert!(opening > 0. && opening < PANEL[0]);
        game.confirm();
        assert!(game.pickup.is_none());
        game.toggle_inventory();
        assert_eq!(game.inventory_x.value(), opening);
        game.advance(Duration::from_millis(20));
        let closing = game.inventory_x.value();
        assert!(closing > opening);
        game.toggle_inventory();
        assert_eq!(game.inventory_x.value(), closing);
        game.advance(Duration::from_secs(1));
        assert_eq!(game.inventory_x.value(), 0.);
        assert_eq!(game.history.len(), 1);
        game.back();
        game.advance(Duration::from_secs(1));
        assert!(game.inventory.is_none() && game.history.is_empty());
    }
    #[test]
    fn back_unwinds_pickup_then_restores_the_hud() {
        let mut game = Game::new();
        game.hud.input(Input::FocusNext);
        let origin = game.hud.focus_path();
        game.toggle_inventory();
        game.advance(std::time::Duration::from_secs(1));
        game.confirm();
        assert_eq!(game.pickup, Some(0));
        game.navigate(1, 0);
        game.items.swap(0, 5);
        assert_eq!(game.selected_slot(), Some(1));
        assert!(game.back());
        assert_eq!(game.selected_slot(), Some(5));
        assert!(game.inventory.is_some());
        game.confirm();
        game.navigate(1, 0);
        game.items.swap(5, 8);
        game.confirm();
        assert_eq!(game.items[6], Some(0));
        game.drop_item(0, 16);
        assert_eq!(game.items[6], None);
        assert_eq!(game.selected_slot(), Some(16));
        assert!(game.back());
        game.advance(std::time::Duration::from_secs(1));
        assert_eq!(game.hud.focus_path(), origin);
        assert!(!game.back());
    }

    #[test]
    fn rejected_paste_preserves_text_and_reports_the_limit() {
        let mut game = Game::new();
        game.toggle_editor();
        assert!(game.edit(|e| e.insert("HP")));
        assert!(!game.edit(|e| e.insert(&"A".repeat(257))));
        assert_eq!(game.editor.text(), "HP");
        assert_eq!(game.edit_notice, Some(EditFailure::Length.message()));
        assert!(game.edit(|e| e.insert("1")));
        assert!(game.edit_notice.is_none());
    }
    #[test]
    fn pointer_tracks_the_rendered_hud_when_dpi_or_extent_changes() {
        let mut game = Game::new();
        assert_eq!(game.viewport([720, 405]).unwrap().extent(), [192, 96]);
        for (extent, step) in [
            ([720, 405], 0.25),
            ([80, 50], 0.75),
            ([1001, 455], -0.75),
            ([405, 720], -0.25),
        ] {
            game.zoom(step);
            let hud = game.viewport(extent).unwrap();
            let p = hud.to_physical([48., 36.]);
            let hp = game.hp;
            game.pointer(p, extent, true);
            game.pointer(p, extent, false);
            assert_eq!(game.hp, hp + 1);
        }
    }

    #[test]
    fn grabbing_near_a_rounded_edge_does_not_move_the_hud() {
        let mut game = Game::new();
        game.moving_hud = true;
        let extent = [888, 444];
        let before = game.viewport(extent).unwrap();
        let p = [223., 35.];
        game.pointer(p, extent, true);
        assert!(game.hud_grab.is_some());
        game.pointer(p, extent, false);
        let after = game.viewport(extent).unwrap();
        assert_eq!(after.origin(), before.origin());
        assert_eq!(after.extent(), before.extent());
    }

    #[test]
    fn dragged_hud_stays_at_the_bottom_right_after_zoom_and_resize() {
        let mut game = Game::new();
        let extent = [1001, 455];
        game.moving_hud = true;
        let grab = game.viewport(extent).unwrap().to_physical([12., 8.]);
        game.pointer(grab, extent, true);
        game.pointer([1024., 512.], extent, false);
        game.moving_hud = false;
        assert!(game.viewport([0, 0]).is_none());
        for extent in [extent, [320, 180], [455, 1001], [1680, 1050]] {
            game.zoom(0.25);
            let hud = game.viewport(extent).unwrap();
            assert_eq!(hud.to_physical(PANEL), extent.map(|v| v as f32));
            let p = hud.to_physical([12., 36.]);
            game.pointer(p, extent, true);
            let hp = game.hp;
            game.zoom(-0.25);
            game.pointer(p, extent, false);
            assert_eq!(game.hp, hp);
        }
    }
}
