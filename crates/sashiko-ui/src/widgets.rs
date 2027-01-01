//! Small retained screens. Parents precede their descendants in paint order.
use crate::{DisplayList, Rect, text::TextLayout};
use std::sync::Arc;

mod indicators;
mod input;
mod layout;
mod paint;
mod reconcile;

pub use indicators::{BarStyle, Gauge, ProgressBar, Spinner};
pub use input::{Direction, Input, Response};
pub use layout::{Grid, GridTrack, LayoutStyle, Length};
pub use paint::{ButtonTheme, NineSlice};
use reconcile::Reconcile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Row,
    Column,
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
    Gauge(Gauge),
    ProgressBar(ProgressBar),
    Spinner(Spinner),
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
    /// Absolute origin within the parent. Takes precedence over style insets.
    pub origin: Option<[f32; 2]>,
    /// Share the same style between updates to reuse a stable layout.
    pub style: Option<Arc<LayoutStyle>>,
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
        Self::leaf(key, parent, size, Widget::Button { action, enabled })
    }
    pub fn text(key: u64, parent: usize, layout: Arc<TextLayout>) -> Self {
        Self::leaf(key, parent, layout.size(), Widget::Text(layout))
    }
    pub fn image(key: u64, parent: usize, size: [f32; 2], image: crate::ImageId) -> Self {
        Self::leaf(key, parent, size, Widget::Image(image))
    }
    /// A read-only level. Reserve two draws for the track and fill.
    pub fn gauge(key: u64, parent: usize, size: [f32; 2], gauge: Gauge) -> Self {
        Self::leaf(key, parent, size, Widget::Gauge(gauge))
    }
    /// A task with known progress. Reserve two draws for the track and fill.
    pub fn progress_bar(key: u64, parent: usize, size: [f32; 2], progress: ProgressBar) -> Self {
        Self::leaf(key, parent, size, Widget::ProgressBar(progress))
    }
    /// A busy indicator. Reserve [`Spinner::DRAWS`] draws.
    pub fn spinner(key: u64, parent: usize, size: [f32; 2], spinner: Spinner) -> Self {
        Self::leaf(key, parent, size, Widget::Spinner(spinner))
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
        self.size = bounds.size();
        self
    }

    fn axis(&self) -> Axis {
        match self.widget {
            Widget::Panel { axis, .. } => axis,
            _ => Axis::Column,
        }
    }

    fn required_draws(&self) -> Result<usize, ViewError> {
        if !self.size.iter().all(|v| v.is_finite() && *v >= 0.)
            || self
                .origin
                .is_some_and(|p| !p.iter().all(|v| v.is_finite()))
        {
            return Err(ViewError::InvalidSize);
        }
        Ok(match &self.widget {
            Widget::Gauge(gauge) => {
                gauge.validate()?;
                2
            }
            Widget::ProgressBar(progress) => {
                progress.validate()?;
                2
            }
            Widget::Spinner(_) => Spinner::DRAWS,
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
        })
    }

    fn needs_reflow(&self, next: &Self) -> bool {
        self.parent != next.parent
            || self.size != next.size
            || self.origin.is_some() != next.origin.is_some()
            || self.axis() != next.axis()
            || match (&self.style, &next.style) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ViewError {
    Nodes {
        required: usize,
    },
    Draws {
        required: usize,
    },
    InvalidParent,
    DuplicateKey,
    InvalidSize,
    InvalidControl,
    /// A non-finite reading or a gauge range with no positive span.
    InvalidIndicator,
}

struct Node<A> {
    element: Element<A>,
    bounds: Rect,
    local_origin: [f32; 2],
    layout_size: [f32; 2],
    clip: Option<Rect>,
}

pub struct Screen<A> {
    theme: ButtonTheme,
    nodes: Vec<Node<A>>,
    staging: Vec<Node<A>>,
    node_limit: usize,
    reconcile: Reconcile,
    modal: Option<usize>,
    return_focus: Option<usize>,
    focus: Option<usize>,
    pressed: Option<usize>,
    paint_dirty: bool,
    list: DisplayList,
    viewport: [f32; 2],
}

impl<A: Copy> Screen<A> {
    /// Reserve nodes (including the root), matching scratch and the worst-case draw count.
    pub fn with_capacity(nodes: usize, draws: usize) -> Self {
        Self {
            theme: ButtonTheme::default(),
            nodes: Vec::with_capacity(nodes),
            staging: Vec::with_capacity(nodes),
            node_limit: nodes,
            reconcile: Reconcile::with_capacity(nodes),
            modal: None,
            return_focus: None,
            focus: None,
            pressed: None,
            paint_dirty: true,
            list: DisplayList::with_capacity(draws),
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
        let remap = self.reconcile.prepare(&self.nodes, elements)?;
        let mut required = 0usize;
        for e in elements {
            required = required.saturating_add(e.required_draws()?);
        }
        if required > self.list.limit {
            return Err(ViewError::Draws { required });
        }

        let mut reflow = self.viewport != viewport || self.nodes.len() != elements.len();
        let mut moved = false;
        let mut repaint = self.paint_dirty || remap.is_some();
        for (index, e) in elements.iter().enumerate() {
            // Layout belongs to a position in the flow. Input follows the keyed widget.
            let previous = self.nodes.get(index);
            if !reflow && let Some(old) = previous {
                reflow = old.element.needs_reflow(e);
                moved |= old.element.origin != e.origin;
                repaint = repaint || old.element.widget.needs_repaint(&e.widget);
            }
            let rect = Rect {
                min: [0.; 2],
                max: [0.; 2],
            };
            self.staging.push(Node {
                element: e.clone(),
                bounds: previous.map_or(rect, |n| n.bounds),
                local_origin: previous.map_or([0.; 2], |n| n.local_origin),
                layout_size: previous.map_or(e.size, |n| n.layout_size),
                clip: previous.and_then(|n| n.clip),
            });
        }
        if (reflow || moved)
            && let Err(error) = layout::place(&mut self.staging, viewport, reflow)
        {
            self.staging.clear();
            return Err(error);
        }
        self.paint_dirty = repaint || reflow || moved;
        std::mem::swap(&mut self.nodes, &mut self.staging);
        self.staging.clear();
        self.viewport = viewport;
        if let Some(indices) = remap {
            let mapped = |old: Option<usize>| old.and_then(|i| indices[i]);
            let had_modal = self.modal.is_some();
            self.modal = mapped(self.modal);
            self.return_focus = mapped(self.return_focus);
            if had_modal && self.modal.is_none() {
                self.reset_modal_focus();
                return Ok(());
            }
            self.focus = mapped(self.focus);
            self.pressed = mapped(self.pressed);
        }
        let active = |&i: &usize| self.nodes[i].button().is_some();
        self.focus = self.focus.filter(active);
        self.pressed = self.pressed.filter(active);
        Ok(())
    }

    /// Indices refer to the most recently committed element order.
    pub fn bounds(&self, index: usize) -> Option<Rect> {
        self.nodes.get(index).map(|n| n.bounds)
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
                Widget::Gauge(_) => "Gauge",
                Widget::ProgressBar(_) => "ProgressBar",
                Widget::Spinner(_) => "Spinner",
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
                Some(i) == self.focus,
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
}
