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
pub enum Widget<A> {
    Panel { axis: Axis, color: [f32; 4] },
    Text(Arc<TextLayout>),
    Button { action: A, enabled: bool },
}

#[derive(Clone)]
pub struct Element<A> {
    pub key: u64,
    pub parent: Option<usize>,
    pub size: [f32; 2],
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
        }
    }
    pub fn button(key: u64, parent: usize, size: [f32; 2], action: A, enabled: bool) -> Self {
        Self {
            key,
            parent: Some(parent),
            size,
            widget: Widget::Button { action, enabled },
        }
    }
    pub fn text(key: u64, parent: usize, layout: Arc<TextLayout>) -> Self {
        Self {
            key,
            parent: Some(parent),
            size: layout.size(),
            widget: Widget::Text(layout),
        }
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
}

struct Node<A> {
    serial: u64,
    element: Element<A>,
    bounds: Rect,
    clip: Option<Rect>,
}

#[derive(Clone, Copy)]
pub enum Input {
    Press([f32; 2]),
    Release([f32; 2]),
    Cancel,
    FocusNext,
    FocusPrevious,
    Activate,
}

pub struct Response<A> {
    pub consumed: bool,
    pub action: Option<A>,
}

pub struct Screen<A> {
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
            if !e.size.iter().all(|v| v.is_finite() && *v >= 0.) {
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
                    || n.element.axis() != e.axis()
            });
        self.paint_dirty |= geometry_changed
            || self.nodes.iter().zip(elements).any(|(n, e)| {
                n.element.key != e.key
                    || match (&n.element.widget, &e.widget) {
                        (Widget::Panel { color: a, .. }, Widget::Panel { color: b, .. }) => a != b,
                        (Widget::Text(a), Widget::Text(b)) => !Arc::ptr_eq(a, b),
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
                clip: self.nodes.get(index).and_then(|n| n.clip),
            });
        }
        if geometry_changed {
            layout(&mut self.staging, viewport);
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

    pub fn bounds(&self, index: usize) -> Option<Rect> {
        self.nodes.get(index).map(|n| n.bounds)
    }
    pub fn focused(&self) -> Option<usize> {
        self.nodes.iter().position(|n| Some(n.serial) == self.focus)
    }

    /// Development inspection in paint order. Parent indices reconstruct each key path.
    #[cfg(feature = "development-validation")]
    pub fn dump_tree(&self, mut out: impl std::io::Write) -> std::io::Result<()> {
        write!(out, "[")?;
        for (i, node) in self.nodes.iter().enumerate() {
            if i > 0 {
                write!(out, ",")?;
            }
            let kind = match node.element.widget {
                Widget::Panel { .. } => "Panel",
                Widget::Text(_) => "Text",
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
                    && matches!(n.element.widget, Widget::Button { .. })
                    && n.clip.is_some_and(|r| {
                        (0..2).all(|a| point[a] >= r.min[a] && point[a] < r.max[a])
                    })
            })
            .map(|(_, n)| n)
    }

    pub fn input(&mut self, event: Input) -> Response<A> {
        let before = (self.pressed, self.focus);
        let (consumed, action) = match event {
            Input::Press(p) => {
                let target = self.hit(p);
                let consumed = target.is_some();
                self.pressed = target.filter(|n| n.button().is_some()).map(|n| n.serial);
                if self.pressed.is_some() {
                    self.focus = self.pressed;
                }
                (consumed, None)
            }
            Input::Release(p) => {
                let capture = self.pressed.take();
                let target = self.hit(p);
                (
                    capture.is_some() || target.is_some(),
                    target
                        .filter(|n| Some(n.serial) == capture)
                        .and_then(Node::button),
                )
            }
            Input::Cancel => (self.pressed.take().is_some(), None),
            Input::Activate => {
                let a = self.focused().and_then(|i| self.nodes[i].button());
                (a.is_some(), a)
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
                Widget::Text(layout) => {
                    self.list
                        .draws
                        .extend(layout.draws(node.bounds.min, Some(clip)));
                    continue;
                }
                Widget::Button { enabled: false, .. } => [0.1, 0.1, 0.1, 1.],
                Widget::Button { .. } if self.pressed == Some(node.serial) => {
                    [0.08, 0.18, 0.25, 1.]
                }
                Widget::Button { .. } if self.focus == Some(node.serial) => [0.18, 0.4, 0.55, 1.],
                Widget::Button { .. } => [0.12, 0.28, 0.38, 1.],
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
    fn button(&self) -> Option<A> {
        match self.element.widget {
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
    let mut tree = TaffyTree::<()>::with_capacity(nodes.len());
    let mut ids = Vec::with_capacity(nodes.len());
    for node in nodes.iter() {
        let [w, h] = node.element.size;
        let id = tree
            .new_leaf(Style {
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
            })
            .expect("valid leaf");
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
    let screen = Rect {
        min: [0.; 2],
        max: viewport,
    };
    for (i, id) in ids.into_iter().enumerate() {
        let result = tree.layout(id).expect("live layout node");
        let (origin, clip) = nodes[i]
            .element
            .parent
            .map_or(([0.; 2], Some(screen)), |p| {
                (nodes[p].bounds.min, nodes[p].clip)
            });
        let min = [origin[0] + result.location.x, origin[1] + result.location.y];
        let bounds = Rect {
            min,
            max: [min[0] + result.size.width, min[1] + result.size.height],
        };
        nodes[i].bounds = bounds;
        nodes[i].clip = clip.and_then(|r| r.intersection(bounds));
    }
}
