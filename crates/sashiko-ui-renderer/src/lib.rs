//! Record device-independent UI commands into a caller-selected graph image.

use sashiko_renderer::{
    canvas::{self, Layer},
    core::{
        graph::{Graph, GraphError, ImageHandle, ImageView, LoadOp, RasterRect},
        program::ManagedRasterProgram,
    },
};
use sashiko_ui::{DisplayList, ImageId, Paint, Rect, canvas::CanvasViewport};

pub mod atlas;
pub mod surface;

pub struct ResolvedImage {
    pub view: ImageView,
    /// Normalized source rectangle. The full image spans zero to one.
    pub uv: Rect,
}

pub struct Target {
    pub image: ImageHandle,
    pub viewport: RasterRect,
    pub logical_size: [f32; 2],
    pub load: LoadOp<[f32; 4]>,
}

impl Target {
    /// Use the same resolved viewport for layout, pointer events and rendering.
    pub fn from_canvas(image: ImageHandle, canvas: CanvasViewport, load: LoadOp<[f32; 4]>) -> Self {
        let [x, y] = canvas.origin();
        let [w, h] = canvas.extent();
        Self {
            image,
            viewport: RasterRect::new(x, y, w, h),
            logical_size: canvas.logical_size(),
            load,
        }
    }
}

pub struct Programs<'a> {
    pub image: Option<&'a ManagedRasterProgram>,
    pub fill: Option<&'a ManagedRasterProgram>,
}

#[derive(Debug)]
pub enum RecordError {
    MissingStyledProgram,
    Capacity { required: usize },
    MissingImage(ImageId),
    InvalidGeometry,
    Graph(GraphError),
}
impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "UI recording failed: {self:?}")
    }
}
impl std::error::Error for RecordError {}

pub struct UiRenderer {
    layers: Vec<Layer>,
    limit: usize,
}

impl UiRenderer {
    pub fn with_capacity(limit: usize) -> Self {
        Self {
            layers: Vec::with_capacity(limit),
            limit,
        }
    }

    pub fn record(
        &mut self,
        graph: &mut Graph,
        target: Target,
        list: &DisplayList,
        programs: Programs<'_>,
        mut resolve: impl FnMut(ImageId) -> Option<ResolvedImage>,
    ) -> Result<(), RecordError> {
        if list.draws().len() > self.limit {
            return Err(RecordError::Capacity {
                required: list.draws().len(),
            });
        }
        if !target
            .logical_size
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
            || target.viewport.width == 0
            || target.viewport.height == 0
        {
            return Err(RecordError::InvalidGeometry);
        }
        let screen = Rect {
            min: [0.0; 2],
            max: target.logical_size,
        };
        self.layers.clear();
        for draw in list.draws() {
            let Some(visible) = draw
                .bounds
                .intersection(draw.clip.unwrap_or(screen))
                .and_then(|r| r.intersection(screen))
            else {
                continue;
            };
            let Some(scissor) = pixel_rect(&target, visible)? else {
                continue;
            };
            let (paint, rect) = match draw.paint {
                Paint::Rounded { .. }
                | Paint::Line { .. }
                | Paint::Texture { .. }
                | Paint::Distance { .. } => return Err(RecordError::MissingStyledProgram),
                Paint::Fill(color) => (canvas::Paint::Color(color), scissor),
                Paint::Image(id) => {
                    let source = resolve(id).ok_or(RecordError::MissingImage(id))?;
                    let mut origin = [0.; 2];
                    let mut size = [0.; 2];
                    for axis in 0..2 {
                        let delta = source.uv.max[axis] - source.uv.min[axis];
                        let extent = [target.viewport.width, target.viewport.height][axis] as f32;
                        let scale = extent / target.logical_size[axis];
                        size[axis] =
                            (draw.bounds.max[axis] - draw.bounds.min[axis]) * scale / delta;
                        origin[axis] = [target.viewport.x, target.viewport.y][axis] as f32
                            + draw.bounds.min[axis] * scale
                            - source.uv.min[axis] * size[axis];
                        if !(size[axis].is_finite() && size[axis] > 0. && origin[axis].is_finite())
                        {
                            return Err(RecordError::InvalidGeometry);
                        }
                    }
                    (
                        canvas::Paint::MappedImage {
                            view: source.view,
                            origin,
                            size,
                        },
                        scissor,
                    )
                }
            };
            self.layers.push(Layer {
                paint,
                rect,
                clip: Some(scissor),
            });
        }
        canvas::record(
            graph,
            target.image,
            target.load,
            &self.layers,
            programs.image,
            programs.fill,
        )
        .map_err(RecordError::Graph)
    }
}

fn pixel_rect(target: &Target, bounds: Rect) -> Result<Option<RasterRect>, RecordError> {
    let viewport = target.viewport;
    let edge = |axis: usize, value: f32| {
        let (origin, extent) = [(viewport.x, viewport.width), (viewport.y, viewport.height)][axis];
        let pixel = (f64::from(origin)
            + f64::from(value) * f64::from(extent) / f64::from(target.logical_size[axis]))
        .round();
        if !(0.0..=f64::from(u32::MAX)).contains(&pixel) {
            return Err(RecordError::InvalidGeometry);
        }
        Ok(pixel as u32)
    };
    let x = edge(0, bounds.min[0])?;
    let y = edge(1, bounds.min[1])?;
    let width = edge(0, bounds.max[0])?.saturating_sub(x);
    let height = edge(1, bounds.max[1])?.saturating_sub(y);
    Ok((width > 0 && height > 0).then_some(RasterRect {
        x,
        y,
        width,
        height,
    }))
}
