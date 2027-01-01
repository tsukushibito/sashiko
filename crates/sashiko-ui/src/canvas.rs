//! Resolution-independent layout, rendering and pointer coordinates.
use crate::{Rect, widgets::Input};

/// Physical viewport dimension used to look up a DPI correction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiAxis {
    ShortestSide,
    LongestSide,
    Horizontal,
    Vertical,
}

/// Piecewise-linear multipliers applied to the uniform Expand scale.
/// A factor of 1 keeps the reference scaling. End values extend beyond the keys.
#[derive(Clone, Copy, Debug)]
pub struct DpiCurve<'a> {
    axis: DpiAxis,
    keys: &'a [(u32, f32)],
}

impl<'a> DpiCurve<'a> {
    /// Borrow a nonempty sequence of (physical pixels, positive finite multiplier).
    /// Validate once when loading the settings. Pixel positions must strictly increase.
    pub fn new(axis: DpiAxis, keys: &'a [(u32, f32)]) -> Option<Self> {
        (!keys.is_empty()
            && keys.iter().all(|&(_, scale)| positive(scale))
            && keys.windows(2).all(|pair| pair[0].0 < pair[1].0))
        .then_some(Self { axis, keys })
    }

    /// Evaluate the correction at the selected dimension of a physical extent.
    pub fn sample(self, [w, h]: [u32; 2]) -> f32 {
        let px = match self.axis {
            DpiAxis::ShortestSide => w.min(h),
            DpiAxis::LongestSide => w.max(h),
            DpiAxis::Horizontal => w,
            DpiAxis::Vertical => h,
        };
        let i = self.keys.partition_point(|&(x, _)| x < px);
        if i == 0 {
            return self.keys[0].1;
        }
        let (x0, a) = self.keys[i - 1];
        let Some(&(x1, b)) = self.keys.get(i) else {
            return a;
        };
        let t = f64::from(px - x0) / f64::from(x1 - x0);
        (f64::from(a) * (1. - t) + f64::from(b) * t) as f32
    }
}

/// Expand the logical canvas to the aspect ratio of a physical viewport.
///
/// At unit multipliers the entire reference rectangle fits, with extra logical
/// space on the wider or taller axis. Increasing the UI scale or the curve
/// multiplier zooms in, so lay out against the resolved size on every resize.
///
/// ```
/// use sashiko_ui::canvas::{CanvasScaler, DpiAxis, DpiCurve};
/// let scaler = CanvasScaler {
///     dpi_curve: Some(DpiCurve::new(DpiAxis::ShortestSide, &[(720, 1.2), (1080, 1.)]).unwrap()),
///     ..CanvasScaler::default()
/// };
/// let canvas = scaler.resolve([2560, 1080]).unwrap();
/// assert_eq!(canvas.logical_size(), [2560., 1080.]);
/// assert_eq!(canvas.to_physical([100., 50.]), [100., 50.]);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct CanvasScaler<'a> {
    /// Logical dimensions at the design resolution. Defaults to 1920 by 1080.
    pub reference_size: [f32; 2],
    /// Optional resolution-dependent correction. Omit for plain Expand.
    pub dpi_curve: Option<DpiCurve<'a>>,
    /// Additional zoom, e.g. 1.25 for 125%. No implicit OS scale is applied.
    pub ui_scale: f32,
}

impl Default for CanvasScaler<'_> {
    fn default() -> Self {
        Self::new([1920., 1080.])
    }
}

impl CanvasScaler<'_> {
    pub const fn new(reference_size: [f32; 2]) -> Self {
        Self {
            reference_size,
            dpi_curve: None,
            ui_scale: 1.,
        }
    }

    /// Resolve an entire window or render target. Skip zero-sized frames.
    pub fn resolve(self, extent: [u32; 2]) -> Option<CanvasViewport> {
        self.resolve_in([0, 0], extent)
    }

    /// Resolve within a physical sub-viewport, e.g. one player's split screen.
    /// Returns None for invalid settings or an empty or unrepresentable viewport.
    pub fn resolve_in(self, origin: [u32; 2], extent: [u32; 2]) -> Option<CanvasViewport> {
        if extent.contains(&0)
            || !self.reference_size.into_iter().all(positive)
            || !positive(self.ui_scale)
        {
            return None;
        }
        for axis in 0..2 {
            origin[axis].checked_add(extent[axis])?;
        }
        let [w, h] = extent.map(f64::from);
        let [rw, rh] = self.reference_size.map(f64::from);
        let expand = (w / rw).min(h / rh);
        let correction = self.dpi_curve.map_or(1., |curve| curve.sample(extent));
        let scale = expand * f64::from(correction) * f64::from(self.ui_scale);
        let logical_size = [w, h].map(|v| (v / scale) as f32);
        let scale = scale as f32;
        (positive(scale) && logical_size.into_iter().all(positive)).then_some(CanvasViewport {
            origin,
            extent,
            logical_size,
            scale,
        })
    }
}

fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.
}

/// One resolved mapping for layout, drawing, pointer input and IME placement.
/// Coordinates are relative to the top-left of this canvas in logical units,
/// and to the top-left of the whole render target in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasViewport {
    origin: [u32; 2],
    extent: [u32; 2],
    logical_size: [f32; 2],
    scale: f32,
}

impl CanvasViewport {
    /// Top-left corner in physical pixels relative to the whole target.
    pub fn origin(self) -> [u32; 2] {
        self.origin
    }

    /// Width and height of this viewport in physical pixels.
    pub fn extent(self) -> [u32; 2] {
        self.extent
    }

    /// Pass to Screen::update or Studio::begin and use to size the root.
    pub fn logical_size(self) -> [f32; 2] {
        self.logical_size
    }

    /// Uniform pixels per logical unit before snapping region edges to pixels.
    pub fn scale(self) -> f32 {
        self.scale
    }

    /// Transform a local point, e.g. the text caret, to target pixels.
    pub fn to_physical(self, point: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| self.physical_edge(i, point[i]) as f32)
    }

    fn physical_edge(self, i: usize, value: f32) -> f64 {
        f64::from(self.origin[i])
            + f64::from(value) * f64::from(self.extent[i]) / f64::from(self.logical_size[i])
    }

    /// Unclamped so that captured drags and releases can leave the viewport.
    pub fn to_logical(self, point: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| {
            ((f64::from(point[i]) - f64::from(self.origin[i])) * f64::from(self.logical_size[i])
                / f64::from(self.extent[i])) as f32
        })
    }

    /// Route a physical point to this viewport. The right and bottom edges
    /// belong to the next viewport. Use `to_logical` for a captured pointer.
    pub fn local_at(self, point: [f32; 2]) -> Option<[f32; 2]> {
        let bounds = Rect {
            min: [0.; 2],
            max: self.logical_size,
        };
        let local = self.to_logical(point);
        bounds.contains(local).then_some(local)
    }

    /// Map physical pointer events into the same space as the layout.
    pub fn input(self, event: Input) -> Input {
        match event {
            Input::Press(p) => Input::Press(self.to_logical(p)),
            Input::Move(p) => Input::Move(self.to_logical(p)),
            Input::Release(p) => Input::Release(self.to_logical(p)),
            other => other,
        }
    }

    /// Place a local panel inside this canvas. Snap both edges like the renderer
    /// and use those same edges for input. Reject cropped or subpixel-empty panels.
    pub fn region(self, bounds: Rect) -> Option<Self> {
        let logical_size = bounds.size();
        let mut origin = [0; 2];
        let mut extent = [0; 2];
        for i in 0..2 {
            if !positive(logical_size[i])
                || bounds.min[i] < 0.
                || bounds.max[i] > self.logical_size[i]
            {
                return None;
            }
            origin[i] = self.physical_edge(i, bounds.min[i]).round() as u32;
            let end = self.physical_edge(i, bounds.max[i]).round() as u32;
            extent[i] = end - origin[i];
            if extent[i] == 0 {
                return None;
            }
        }
        Some(Self {
            origin,
            extent,
            logical_size,
            scale: self.scale,
        })
    }
}
