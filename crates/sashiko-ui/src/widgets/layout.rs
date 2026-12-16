//! Layout inputs in logical pixels. All Taffy types stay in this adapter.
use super::{Axis, Element, Node, Rect, ViewError};
use taffy::prelude::{
    AvailableSpace, Dimension, Display, FlexDirection, FlexWrap, LengthPercentageAuto, Position,
    Size, Style, TaffyTree, auto, fr, length, percent,
};

#[derive(Clone, Copy, Debug, Default)]
pub enum Length {
    #[default]
    Auto,
    Pixels(f32),
    /// Fraction of the available length, e.g. 0.5 for half.
    Percent(f32),
}

#[derive(Clone, Copy, Debug)]
pub enum GridTrack {
    Auto,
    Pixels(f32),
    Percent(f32),
    /// Weight when distributing remaining space.
    Fraction(f32),
}

#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub columns: Vec<GridTrack>,
    pub rows: Vec<GridTrack>,
}

/// Flex by default along the panel axis, with fixed-size children.
/// Edge arrays follow left, top, right, bottom order.
#[derive(Clone, Debug, Default)]
pub struct LayoutStyle {
    /// Width and height. None uses the element's measured size.
    pub size: Option<[Length; 2]>,
    /// Width divided by height, useful with one automatic dimension.
    pub aspect_ratio: Option<f32>,
    pub margin: [f32; 4],
    pub padding: [f32; 4],
    /// Horizontal and vertical spacing between children.
    pub gap: [f32; 2],
    pub grow: f32,
    pub shrink: f32,
    pub wrap: bool,
    /// Place children on grid tracks in declaration order instead of flex lines.
    pub grid: Option<Grid>,
    /// Absolute placement from the parent's edges. Auto leaves an edge free.
    pub inset: Option<[Length; 4]>,
}

fn non_negative(value: f32) -> Result<f32, ViewError> {
    (value.is_finite() && value >= 0.)
        .then_some(value)
        .ok_or(ViewError::InvalidSize)
}

impl Length {
    fn dimension(self) -> Result<Dimension, ViewError> {
        Ok(match self {
            Self::Auto => auto(),
            Self::Pixels(v) => length(non_negative(v)?),
            Self::Percent(v) => percent(non_negative(v)?),
        })
    }

    fn offset(self) -> Result<LengthPercentageAuto, ViewError> {
        match self {
            Self::Auto => Ok(auto()),
            Self::Pixels(v) if v.is_finite() => Ok(length(v)),
            Self::Percent(v) if v.is_finite() => Ok(percent(v)),
            _ => Err(ViewError::InvalidSize),
        }
    }
}

fn edges<T>([left, top, right, bottom]: [T; 4]) -> taffy::Rect<T> {
    taffy::Rect {
        left,
        top,
        right,
        bottom,
    }
}

fn style_for<A>(element: &Element<A>) -> Result<Style, ViewError> {
    let [w, h] = element.size;
    let mut style = Style {
        size: Size {
            width: length(w),
            height: length(h),
        },
        flex_direction: match element.axis() {
            Axis::Row => FlexDirection::Row,
            Axis::Column => FlexDirection::Column,
        },
        flex_shrink: 0.,
        ..Default::default()
    };
    if element.origin.is_some() {
        style.position = Position::Absolute;
    }
    let Some(s) = &element.style else {
        return Ok(style);
    };
    if let Some([w, h]) = s.size {
        style.size = Size {
            width: w.dimension()?,
            height: h.dimension()?,
        };
    }
    if s.aspect_ratio.is_some_and(|v| !v.is_finite() || v <= 0.)
        || !s.margin.iter().all(|v| v.is_finite())
        || !s.padding.iter().all(|v| v.is_finite() && *v >= 0.)
    {
        return Err(ViewError::InvalidSize);
    }
    style.aspect_ratio = s.aspect_ratio;
    style.margin = edges(s.margin.map(length));
    style.padding = edges(s.padding.map(length));
    style.gap = Size {
        width: length(non_negative(s.gap[0])?),
        height: length(non_negative(s.gap[1])?),
    };
    style.flex_grow = non_negative(s.grow)?;
    style.flex_shrink = non_negative(s.shrink)?;
    if s.wrap {
        style.flex_wrap = FlexWrap::Wrap;
    }
    if let Some([l, t, r, b]) = s.inset {
        style.position = Position::Absolute;
        style.inset = edges([l.offset()?, t.offset()?, r.offset()?, b.offset()?]);
    }
    if let Some(grid) = &s.grid {
        let tracks = |values: &[GridTrack]| {
            values
                .iter()
                .map(|&track| {
                    Ok(match track {
                        GridTrack::Auto => auto(),
                        GridTrack::Pixels(v) => length(non_negative(v)?),
                        GridTrack::Percent(v) => percent(non_negative(v)?),
                        GridTrack::Fraction(v) => fr(non_negative(v)?),
                    })
                })
                .collect::<Result<_, ViewError>>()
        };
        style.display = Display::Grid;
        style.grid_template_columns = tracks(&grid.columns)?;
        style.grid_template_rows = tracks(&grid.rows)?;
    }
    Ok(style)
}

fn layout<A>(nodes: &mut [Node<A>], viewport: [f32; 2]) -> Result<(), ViewError> {
    if nodes.is_empty() {
        return Ok(());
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
        return Ok(());
    }
    let mut tree = TaffyTree::<()>::with_capacity(nodes.len());
    let mut ids = Vec::with_capacity(nodes.len());
    for node in nodes.iter() {
        let style = style_for(&node.element)?;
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
    Ok(())
}

pub(super) fn place<A>(
    nodes: &mut [Node<A>],
    viewport: [f32; 2],
    reflow: bool,
) -> Result<(), ViewError> {
    if reflow {
        layout(nodes, viewport)?;
    }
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
        if !bounds.max.iter().all(|x| x.is_finite()) {
            return Err(ViewError::InvalidSize);
        }
        nodes[i].bounds = bounds;
        nodes[i].clip = clip.and_then(|r| r.intersection(bounds));
    }
    Ok(())
}
