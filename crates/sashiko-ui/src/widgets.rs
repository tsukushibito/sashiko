//! Small retained screens. Parents precede their descendants in paint order.
use crate::{DisplayList, Draw, Paint, Rect, text::TextLayout};
use std::sync::Arc;
use taffy::prelude::{AvailableSpace, Dimension, FlexDirection, Size, Style, TaffyTree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Row,
    Column,
}

#[derive(Clone)]
pub struct NineSlice {
    /// Atlas regions in row-major order.
    pub regions: [crate::ImageId; 9],
    /// Logical left, top, right and bottom edge widths.
    pub borders: [f32; 4],
}

impl NineSlice {
    fn paint(&self, bounds: Rect, clip: Rect, list: &mut DisplayList) {
        let edges = |axis: usize| {
            let first = self.borders[axis] as f64;
            let last = self.borders[axis + 2] as f64;
            let extent = f64::from(bounds.max[axis]) - f64::from(bounds.min[axis]);
            let scale = (extent / (first + last)).min(1.);
            [
                bounds.min[axis],
                bounds.min[axis] + (first * scale) as f32,
                bounds.max[axis] - (last * scale) as f32,
                bounds.max[axis],
            ]
        };
        let x = edges(0);
        let y = edges(1);
        for (i, image) in self.regions.iter().enumerate() {
            let col = i % 3;
            let row = i / 3;
            let tile = Rect {
                min: [x[col], y[row]],
                max: [x[col + 1], y[row + 1]],
            };
            if let Some(clip) = tile.intersection(clip) {
                list.draws.push(Draw {
                    bounds: tile,
                    clip: Some(clip),
                    paint: Paint::Image(*image),
                });
            }
        }
    }
}

#[derive(Clone)]
pub struct ValueControl<A> {
    pub kind: ControlKind,
    /// One application action per discrete value, in display order.
    pub actions: Arc<[A]>,
    pub selected: usize,
    pub enabled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    Checkbox,
    Select,
    Slider,
}

#[derive(Clone)]
pub enum Widget<A> {
    Control(ValueControl<A>),
    NineSlice(Arc<NineSlice>),
    Image(crate::ImageId),
    Panel { axis: Axis, color: [f32; 4] },
    Text(Arc<TextLayout>),
    Button { action: A, enabled: bool },
}

#[derive(Clone)]
pub struct Element<A> {
    pub key: u64,
    pub parent: Option<usize>,
    pub size: [f32; 2],
    /// Absolute origin within the parent. None participates in flex layout.
    pub origin: Option<[f32; 2]>,
    /// Prepared Taffy style. Overrides the size and axis defaults in flow layout.
    pub style: Option<Arc<Style>>,
    pub widget: Widget<A>,
}

impl<A> Element<A> {
    pub fn panel(
        key: u64,
        parent: Option<usize>,
        size: [f32; 2],
        axis: Axis,
        color: [f32; 4],
    ) -> Self {
        Self {
            key,
            parent,
            size,
            widget: Widget::Panel { axis, color },
            style: None,
            origin: None,
        }
    }
    pub fn button(key: u64, parent: usize, size: [f32; 2], action: A, enabled: bool) -> Self {
        Self {
            key,
            parent: Some(parent),
            size,
            widget: Widget::Button { action, enabled },
            style: None,
            origin: None,
        }
    }
    pub fn text(key: u64, parent: usize, layout: Arc<TextLayout>) -> Self {
        Self {
            key,
            parent: Some(parent),
            size: layout.size(),
            widget: Widget::Text(layout),
            style: None,
            origin: None,
        }
    }
    pub fn image(key: u64, parent: usize, size: [f32; 2], image: crate::ImageId) -> Self {
        Self::leaf(key, parent, size, Widget::Image(image))
    }

    pub fn leaf(key: u64, parent: usize, size: [f32; 2], widget: Widget<A>) -> Self {
        Self {
            key,
            parent: Some(parent),
            size,
            origin: None,
            style: None,
            widget,
        }
    }

    pub fn placed(mut self, bounds: Rect) -> Self {
        self.origin = Some(bounds.min);
        self.size = [bounds.max[0] - bounds.min[0], bounds.max[1] - bounds.min[1]];
        self
    }

    fn axis(&self) -> Axis {
        match self.widget {
            Widget::Panel { axis, .. } => axis,
            _ => Axis::Column,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ViewError {
    Nodes { required: usize },
    Draws { required: usize },
    InvalidParent,
    DuplicateKey,
    InvalidSize,
    InvalidControl,
}

struct Node<A> {
    serial: u64,
    element: Element<A>,
    bounds: Rect,
    local_origin: [f32; 2],
    layout_size: [f32; 2],
    clip: Option<Rect>,
}

#[derive(Clone, Copy)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, PartialEq)]
pub struct ButtonTheme {
    pub normal: [f32; 4],
    pub focused: [f32; 4],
    pub pressed: [f32; 4],
    pub disabled: [f32; 4],
}

impl Default for ButtonTheme {
    fn default() -> Self {
        Self {
            normal: [0.12, 0.28, 0.38, 1.],
            focused: [0.18, 0.4, 0.55, 1.],
            pressed: [0.08, 0.18, 0.25, 1.],
            disabled: [0.1, 0.1, 0.1, 1.],
        }
    }
}

#[derive(Clone, Copy)]
pub enum Input {
    /// Cancel capture, then dismiss the active modal, otherwise bubble to the host.
    Back,
    Press([f32; 2]),
    Release([f32; 2]),
    Move([f32; 2]),
    Adjust(i32),
    Cancel,
    FocusNext,
    FocusPrevious,
    Navigate(Direction),
    Activate,
}

pub struct Response<A> {
    pub consumed: bool,
    pub action: Option<A>,
}

pub struct Screen<A> {
    theme: ButtonTheme,
    nodes: Vec<Node<A>>,
    staging: Vec<Node<A>>,
    node_limit: usize,
    next_serial: u64,
    modal: Option<u64>,
    return_focus: Option<u64>,
    focus: Option<u64>,
    pressed: Option<u64>,
    paint_dirty: bool,
    list: DisplayList,
    draw_limit: usize,
    viewport: [f32; 2],
}

impl<A: Copy> Screen<A> {
    pub fn with_capacity(nodes: usize, draws: usize) -> Self {
        Self {
            theme: ButtonTheme::default(),
            nodes: Vec::with_capacity(nodes),
            staging: Vec::with_capacity(nodes),
            node_limit: nodes,
            next_serial: 0,
            modal: None,
            return_focus: None,
            focus: None,
            pressed: None,
            paint_dirty: true,
            list: DisplayList::with_capacity(draws),
            draw_limit: draws,
            viewport: [0.; 2],
        }
    }

    /// Commit a complete screen or leave the current view and input state intact.
    pub fn update(&mut self, elements: &[Element<A>], viewport: [f32; 2]) -> Result<(), ViewError> {
        if elements.len() > self.node_limit {
            return Err(ViewError::Nodes {
                required: elements.len(),
            });
        }
        if !viewport.iter().all(|v| v.is_finite() && *v > 0.) {
            return Err(ViewError::InvalidSize);
        }
        let mut required = 0usize;
        for (i, e) in elements.iter().enumerate() {
            if !e.size.iter().all(|v| v.is_finite() && *v >= 0.)
                || e.origin.is_some_and(|p| !p.iter().all(|v| v.is_finite()))
            {
                return Err(ViewError::InvalidSize);
            }
            if (i == 0 && e.parent.is_some()) || (i != 0 && e.parent.is_none_or(|p| p >= i)) {
                return Err(ViewError::InvalidParent);
            }
            if elements[..i]
                .iter()
                .any(|other| other.parent == e.parent && other.key == e.key)
            {
                return Err(ViewError::DuplicateKey);
            }
            required = required.saturating_add(match &e.widget {
                Widget::Control(control) => {
                    if control.selected >= control.actions.len()
                        || (control.kind == ControlKind::Checkbox && control.actions.len() != 2)
                    {
                        return Err(ViewError::InvalidControl);
                    }
                    2
                }
                Widget::NineSlice(slice) => {
                    if !slice.borders.iter().all(|v| v.is_finite() && *v >= 0.) {
                        return Err(ViewError::InvalidSize);
                    }
                    9
                }
                Widget::Text(layout) => layout.glyphs().len(),
                _ => 1,
            });
        }
        if required > self.draw_limit {
            return Err(ViewError::Draws { required });
        }
        let geometry_changed = self.viewport != viewport
            || self.nodes.len() != elements.len()
            || self.nodes.iter().zip(elements).any(|(n, e)| {
                n.element.parent != e.parent
                    || n.element.size != e.size
                    || n.element.origin.is_some() != e.origin.is_some()
                    || match (&n.element.style, &e.style) {
                        (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                        (None, None) => false,
                        _ => true,
                    }
                    || n.element.axis() != e.axis()
            });
        let moved = self
            .nodes
            .iter()
            .zip(elements)
            .any(|(n, e)| n.element.origin != e.origin);
        self.paint_dirty |= geometry_changed
            || moved
            || self.nodes.iter().zip(elements).any(|(n, e)| {
                n.element.key != e.key
                    || match (&n.element.widget, &e.widget) {
                        (Widget::Panel { color: a, .. }, Widget::Panel { color: b, .. }) => a != b,
                        (Widget::Text(a), Widget::Text(b)) => !Arc::ptr_eq(a, b),
                        (Widget::Image(a), Widget::Image(b)) => a != b,
                        (Widget::Control(a), Widget::Control(b)) => {
                            a.selected != b.selected
                                || a.kind != b.kind
                                || a.enabled != b.enabled
                                || a.actions.len() != b.actions.len()
                        }
                        (Widget::NineSlice(a), Widget::NineSlice(b)) => !Arc::ptr_eq(a, b),
                        (Widget::Button { enabled: a, .. }, Widget::Button { enabled: b, .. }) => {
                            a != b
                        }
                        _ => true,
                    }
            });
        self.staging.clear();
        for (index, e) in elements.iter().enumerate() {
            let parent = e.parent.map(|p| self.staging[p].serial);
            let matches = |n: &Node<A>| {
                n.element.key == e.key
                    && n.element.parent.map(|p| self.nodes[p].serial) == parent
                    && std::mem::discriminant(&n.element.widget)
                        == std::mem::discriminant(&e.widget)
            };
            let old = self
                .nodes
                .get(index)
                .filter(|n| matches(n))
                .or_else(|| self.nodes.iter().find(|n| matches(n)));
            let serial = old.map_or_else(
                || {
                    self.next_serial = self
                        .next_serial
                        .checked_add(1)
                        .expect("node identity exhausted");
                    self.next_serial
                },
                |n| n.serial,
            );
            let rect = Rect {
                min: [0.; 2],
                max: [0.; 2],
            };
            self.staging.push(Node {
                serial,
                element: e.clone(),
                bounds: self.nodes.get(index).map_or(rect, |n| n.bounds),
                local_origin: self.nodes.get(index).map_or([0.; 2], |n| n.local_origin),
                layout_size: self.nodes.get(index).map_or(e.size, |n| n.layout_size),
                clip: self.nodes.get(index).and_then(|n| n.clip),
            });
        }
        if geometry_changed {
            layout(&mut self.staging, viewport);
        }
        if geometry_changed || moved {
            place(&mut self.staging, viewport);
        }
        std::mem::swap(&mut self.nodes, &mut self.staging);
        self.staging.clear();
        self.viewport = viewport;
        if self
            .modal
            .is_some_and(|id| !self.nodes.iter().any(|n| n.serial == id))
        {
            self.modal = None;
            self.focus = self.return_focus.take();
            self.pressed = None;
        }
        let active = |id| {
            self.nodes
                .iter()
                .any(|n| Some(n.serial) == id && n.button().is_some())
        };
        if !active(self.focus) {
            self.focus = None;
        }
        if !active(self.pressed) {
            self.pressed = None;
        }
        Ok(())
    }

    pub fn set_button_theme(&mut self, theme: ButtonTheme) {
        self.paint_dirty |= self.theme != theme;
        self.theme = theme;
    }

    pub fn bounds(&self, index: usize) -> Option<Rect> {
        self.nodes.get(index).map(|n| n.bounds)
    }
    pub fn focused(&self) -> Option<usize> {
        self.nodes.iter().position(|n| Some(n.serial) == self.focus)
    }
    pub fn focused_action(&self) -> Option<A> {
        self.focused().and_then(|i| self.nodes[i].button())
    }
    pub fn pressed_action(&self) -> Option<A> {
        self.pressed
            .and_then(|s| self.nodes.iter().find(|n| n.serial == s))
            .and_then(Node::button)
    }

    /// Bookmark a focus target across replacement of the whole view.
    pub fn focus_path(&self) -> Option<Vec<u64>> {
        let mut index = self.focused()?;
        let mut path = Vec::new();
        loop {
            let element = &self.nodes[index].element;
            path.push(element.key);
            let Some(parent) = element.parent else { break };
            index = parent;
        }
        path.reverse();
        Some(path)
    }

    pub fn restore_focus(&mut self, path: &[u64]) -> bool {
        let mut parent = None;
        for key in path {
            let Some(index) = self
                .nodes
                .iter()
                .position(|n| n.element.parent == parent && n.element.key == *key)
            else {
                return false;
            };
            parent = Some(index);
        }
        let Some(i) = parent.filter(|&i| self.in_modal(i) && self.nodes[i].button().is_some())
        else {
            return false;
        };
        self.focus = Some(self.nodes[i].serial);
        self.paint_dirty = true;
        true
    }

    /// Development inspection in paint order. Parent indices reconstruct each key path.
    #[cfg(feature = "development-validation")]
    pub fn dump_tree(&self, mut out: impl std::io::Write) -> std::io::Result<()> {
        write!(out, "[")?;
        for (i, node) in self.nodes.iter().enumerate() {
            if i > 0 {
                write!(out, ",")?;
            }
            let kind = match &node.element.widget {
                Widget::Panel { .. } => "Panel",
                Widget::Text(_) => "Text",
                Widget::Image(_) => "Image",
                Widget::Control(c) => match c.kind {
                    ControlKind::Checkbox => "Checkbox",
                    ControlKind::Select => "Select",
                    ControlKind::Slider => "Slider",
                },
                Widget::NineSlice(_) => "NineSlice",
                Widget::Button { .. } => "Button",
            };
            write!(
                out,
                r#"{{"key":{},"kind":"{}","parent":"#,
                node.element.key, kind
            )?;
            if let Some(parent) = node.element.parent {
                write!(out, "{parent}")?;
            } else {
                write!(out, "null")?;
            }
            write!(
                out,
                r#","bounds":[{:?},{:?}],"focused":{},"visible":{},"clip":"#,
                node.bounds.min,
                node.bounds.max,
                Some(node.serial) == self.focus,
                node.clip.is_some()
            )?;
            if let Some(clip) = node.clip {
                write!(out, "[{:?},{:?}]", clip.min, clip.max)?;
            } else {
                write!(out, "null")?;
            }
            write!(out, "}}")?;
        }
        write!(out, "]")
    }

    /// Apply a modal boundary before feeding the next queued event.
    pub fn set_modal(&mut self, root: Option<usize>) -> Result<(), ViewError> {
        let id = root
            .map(|i| {
                self.nodes
                    .get(i)
                    .map(|n| n.serial)
                    .ok_or(ViewError::InvalidParent)
            })
            .transpose()?;
        if self.modal == id {
            return Ok(());
        }
        if self.modal.is_none() {
            self.return_focus = self.focus;
        }
        self.modal = id;
        self.paint_dirty = true;
        self.pressed = None;
        self.focus = if id.is_none() {
            self.return_focus.take()
        } else {
            None
        };
        if self
            .focused()
            .is_none_or(|i| self.nodes[i].button().is_none())
        {
            self.focus = self
                .nodes
                .iter()
                .enumerate()
                .find(|(i, n)| self.in_modal(*i) && n.button().is_some())
                .map(|(_, n)| n.serial);
        }
        Ok(())
    }

    fn in_modal(&self, mut index: usize) -> bool {
        let Some(root) = self.modal else { return true };
        loop {
            let node = &self.nodes[index];
            if node.serial == root {
                return true;
            }
            let Some(parent) = node.element.parent else {
                return false;
            };
            index = parent;
        }
    }

    fn hit(&self, point: [f32; 2]) -> Option<&Node<A>> {
        self.nodes
            .iter()
            .enumerate()
            .rev()
            .find(|(i, n)| {
                self.in_modal(*i)
                    && matches!(n.element.widget, Widget::Button { .. } | Widget::Control(_))
                    && n.clip.is_some_and(|r| {
                        (0..2).all(|a| point[a] >= r.min[a] && point[a] < r.max[a])
                    })
            })
            .map(|(_, n)| n)
    }

    /// Resolve an enabled control beneath the pointer within the active modal.
    pub fn action_at(&self, point: [f32; 2]) -> Option<A> {
        self.hit(point).and_then(Node::button)
    }

    pub fn input(&mut self, event: Input) -> Response<A> {
        let before = (self.pressed, self.focus);
        let (consumed, action) = match event {
            Input::Back => {
                if self.pressed.take().is_some() {
                    (true, None)
                } else if self.modal.is_some() {
                    self.set_modal(None)
                        .expect("clearing a modal needs no target");
                    (true, None)
                } else {
                    (false, None)
                }
            }
            Input::Move(p) => {
                let capture = self
                    .pressed
                    .and_then(|id| self.nodes.iter().find(|n| n.serial == id));
                (capture.is_some(), capture.and_then(|n| n.slider(p)))
            }
            Input::Adjust(delta) => {
                let action = self.focused().and_then(|i| {
                    let Widget::Control(c) = &self.nodes[i].element.widget else {
                        return None;
                    };
                    let index = c
                        .selected
                        .saturating_add_signed(delta as isize)
                        .min(c.actions.len() - 1);
                    Some(c.actions[index])
                });
                (action.is_some(), action)
            }
            Input::Press(p) => {
                let target = self.hit(p);
                let consumed = target.is_some();
                let action = target.and_then(|n| n.slider(p));
                self.pressed = target.filter(|n| n.button().is_some()).map(|n| n.serial);
                if self.pressed.is_some() {
                    self.focus = self.pressed;
                }
                (consumed, action)
            }
            Input::Release(p) => {
                let capture = self.pressed.take();
                let target = self.hit(p);
                (
                    capture.is_some() || target.is_some(),
                    target
                        .filter(|n| Some(n.serial) == capture)
                        .and_then(|n| n.slider(p).or_else(|| n.button())),
                )
            }
            Input::Cancel => (self.pressed.take().is_some(), None),
            Input::Activate => {
                let a = self.focused().and_then(|i| self.nodes[i].button());
                (a.is_some(), a)
            }
            Input::Navigate(direction) => {
                let center = |r: Rect| {
                    [
                        r.min[0] * 0.5 + r.max[0] * 0.5,
                        r.min[1] * 0.5 + r.max[1] * 0.5,
                    ]
                };
                let from = self.focused().and_then(|i| self.nodes[i].clip).map(center);
                let candidates = self
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(i, n)| self.in_modal(*i) && n.button().is_some());
                let next = candidates
                    .filter_map(|(_, n)| {
                        let p = center(n.clip?);
                        let Some(from) = from else {
                            return Some((0., n.serial));
                        };
                        let dx = p[0] - from[0];
                        let dy = p[1] - from[1];
                        let (along, across) = match direction {
                            Direction::Left => (-dx, dy),
                            Direction::Right => (dx, dy),
                            Direction::Up => (-dy, dx),
                            Direction::Down => (dy, dx),
                        };
                        (along > 0.).then_some((along + 2. * across.abs(), n.serial))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, serial)) = next {
                    self.focus = Some(serial);
                }
                (next.is_some(), None)
            }
            Input::FocusNext | Input::FocusPrevious => {
                let len = self.nodes.len();
                let forward = matches!(event, Input::FocusNext);
                let start =
                    self.focused()
                        .unwrap_or(if forward { len.saturating_sub(1) } else { 0 });
                for step in 1..=len {
                    let i = if forward {
                        (start + step) % len
                    } else {
                        (start + len - step) % len
                    };
                    if self.in_modal(i) && self.nodes[i].button().is_some() {
                        self.focus = Some(self.nodes[i].serial);
                        break;
                    }
                }
                (self.focus.is_some(), None)
            }
        };
        self.paint_dirty |= before != (self.pressed, self.focus);
        Response {
            consumed: consumed || self.modal.is_some(),
            action,
        }
    }

    pub fn paint(&mut self) -> &DisplayList {
        if !self.paint_dirty {
            return &self.list;
        }
        self.list.draws.clear();
        for node in &self.nodes {
            let Some(clip) = node.clip else { continue };
            let color = match &node.element.widget {
                Widget::Panel { color, .. } => *color,
                Widget::Control(c) => {
                    let bg = if !c.enabled {
                        self.theme.disabled
                    } else if self.pressed == Some(node.serial) {
                        self.theme.pressed
                    } else if self.focus == Some(node.serial) {
                        self.theme.focused
                    } else {
                        self.theme.normal
                    };
                    self.list.draws.push(Draw {
                        bounds: node.bounds,
                        clip: Some(clip),
                        paint: Paint::Fill(bg),
                    });
                    let mut mark = node.bounds;
                    let fraction = match c.kind {
                        ControlKind::Checkbox => c.selected as f32,
                        _ => (c.selected + 1) as f32 / c.actions.len() as f32,
                    };
                    mark.max[0] = mark.min[0] + (mark.max[0] - mark.min[0]) * fraction;
                    mark.min[1] += (mark.max[1] - mark.min[1]) * 0.7;
                    if let Some(clip) = clip.intersection(mark) {
                        self.list.draws.push(Draw {
                            bounds: mark,
                            clip: Some(clip),
                            paint: Paint::Fill(self.theme.focused),
                        });
                    }
                    continue;
                }
                Widget::NineSlice(slice) => {
                    slice.paint(node.bounds, clip, &mut self.list);
                    continue;
                }
                Widget::Image(id) => {
                    self.list.draws.push(Draw {
                        bounds: node.bounds,
                        clip: Some(clip),
                        paint: Paint::Image(*id),
                    });
                    continue;
                }
                Widget::Text(layout) => {
                    self.list
                        .draws
                        .extend(layout.draws(node.bounds.min, Some(clip)));
                    continue;
                }
                Widget::Button { enabled: false, .. } => self.theme.disabled,
                Widget::Button { .. } if self.pressed == Some(node.serial) => self.theme.pressed,
                Widget::Button { .. } if self.focus == Some(node.serial) => self.theme.focused,
                Widget::Button { .. } => self.theme.normal,
            };
            self.list.draws.push(Draw {
                bounds: node.bounds,
                clip: Some(clip),
                paint: Paint::Fill(color),
            });
        }
        self.paint_dirty = false;
        &self.list
    }
}

impl<A: Copy> Node<A> {
    fn slider(&self, point: [f32; 2]) -> Option<A> {
        let Widget::Control(c) = &self.element.widget else {
            return None;
        };
        if !c.enabled || c.kind != ControlKind::Slider {
            return None;
        }
        let x = ((point[0] - self.bounds.min[0]) / (self.bounds.max[0] - self.bounds.min[0]))
            .clamp(0., 1.);
        let last = c.actions.len() - 1;
        Some(c.actions[((f64::from(x) * last as f64).round() as usize).min(last)])
    }
    fn button(&self) -> Option<A> {
        match self.element.widget {
            Widget::Control(ref c) if c.enabled && self.clip.is_some() => {
                let index = if c.kind == ControlKind::Slider {
                    c.selected
                } else {
                    (c.selected + 1) % c.actions.len()
                };
                Some(c.actions[index])
            }
            Widget::Button {
                action,
                enabled: true,
            } if self.clip.is_some() => Some(action),
            _ => None,
        }
    }
}

fn layout<A>(nodes: &mut [Node<A>], viewport: [f32; 2]) {
    if nodes.is_empty() {
        return;
    }
    if nodes
        .iter()
        .enumerate()
        .all(|(i, n)| n.element.style.is_none() && (i == 0 || n.element.origin.is_some()))
    {
        for node in nodes {
            node.local_origin = [0.; 2];
            node.layout_size = node.element.size;
        }
        return;
    }
    let mut tree = TaffyTree::<()>::with_capacity(nodes.len());
    let mut ids = Vec::with_capacity(nodes.len());
    for node in nodes.iter() {
        let [w, h] = node.element.size;
        let mut style = node
            .element
            .style
            .as_deref()
            .cloned()
            .unwrap_or_else(|| Style {
                size: Size {
                    width: Dimension::length(w),
                    height: Dimension::length(h),
                },
                flex_direction: match node.element.axis() {
                    Axis::Row => FlexDirection::Row,
                    Axis::Column => FlexDirection::Column,
                },
                flex_shrink: 0.,
                ..Default::default()
            });
        if node.element.origin.is_some() {
            style.position = taffy::Position::Absolute;
        }
        let id = tree.new_leaf(style).expect("valid leaf");
        if let Some(p) = node.element.parent {
            tree.add_child(ids[p], id).expect("validated parent");
        }
        ids.push(id);
    }
    tree.compute_layout(
        ids[0],
        Size {
            width: AvailableSpace::Definite(viewport[0]),
            height: AvailableSpace::Definite(viewport[1]),
        },
    )
    .expect("valid root");
    for (node, id) in nodes.iter_mut().zip(ids) {
        let result = tree.layout(id).expect("live layout node");
        node.local_origin = [result.location.x, result.location.y];
        node.layout_size = [result.size.width, result.size.height];
    }
}

fn place<A>(nodes: &mut [Node<A>], viewport: [f32; 2]) {
    let screen = Rect {
        min: [0.; 2],
        max: viewport,
    };
    for i in 0..nodes.len() {
        let (origin, clip) = nodes[i]
            .element
            .parent
            .map_or(([0.; 2], Some(screen)), |p| {
                (nodes[p].bounds.min, nodes[p].clip)
            });
        let local = nodes[i].element.origin.unwrap_or(nodes[i].local_origin);
        let min = [origin[0] + local[0], origin[1] + local[1]];
        let size = nodes[i].layout_size;
        let bounds = Rect {
            min,
            max: [min[0] + size[0], min[1] + size[1]],
        };
        nodes[i].bounds = bounds;
        nodes[i].clip = clip.and_then(|r| r.intersection(bounds));
    }
}
