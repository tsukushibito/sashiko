//! Device-independent primitives lowered to a clipped styled tile batch.
use super::{RecordError, ResolvedImage, Target, pixel_rect};
use sashiko_renderer::{
    canvas::{SurfaceProgram, Tile},
    core::{
        graph::{Graph, ImageView, LoadOp, RasterRect},
        program::ShaderImportError,
    },
    shader_assets::ShaderFormat,
};
use sashiko_ui::{DisplayList, ImageId, Paint, Rect};

/// Compile in only the enabled native modules, each with a reviewed digest.
/// Applications may also supply an externally cooked module to SurfaceProgram.
pub fn native_program(
    format: ShaderFormat,
    fxaa: bool,
    scene_output: &[u8],
    capacity: usize,
) -> Result<SurfaceProgram, ShaderImportError> {
    fn module(format: ShaderFormat) -> Result<&'static [u8], ShaderImportError> {
        match format {
            #[cfg(feature = "vulkan")]
            ShaderFormat::SpirV => Ok(include_bytes!("../shaders/vulkan/ui.frag.spv")),
            #[cfg(feature = "d3d12")]
            ShaderFormat::Dxil => Ok(include_bytes!("../shaders/d3d12/ui.frag.dxil")),
            _ => Err(ShaderImportError::InvalidDescriptor(
                "native UI backend unavailable",
            )),
        }
    }
    SurfaceProgram::import(format, module(format)?, fxaa, scene_output, capacity)
}

pub struct SurfaceRenderer {
    tiles: Vec<Tile>,
    capacity: usize,
}
pub struct Surface<'a> {
    pub target: sashiko_renderer::core::graph::ImageHandle,
    pub extent: [u32; 2],
    pub logical_size: [f32; 2],
    pub program: &'a SurfaceProgram,
    pub atlas: ImageView,
}

impl SurfaceRenderer {
    pub fn new(capacity: usize) -> Self {
        Self {
            tiles: Vec::with_capacity(capacity),
            capacity,
        }
    }
    pub fn record(
        &mut self,
        graph: &mut Graph,
        surface: Surface<'_>,
        list: &DisplayList,
        mut resolve: impl FnMut(ImageId) -> Option<ResolvedImage>,
    ) -> Result<(), RecordError> {
        let [w, h] = surface.extent;
        if list.draws().len() > self.capacity {
            return Err(RecordError::Capacity {
                required: list.draws().len(),
            });
        }
        if w == 0
            || h == 0
            || !surface
                .logical_size
                .iter()
                .all(|v| v.is_finite() && *v > 0.)
        {
            return Err(RecordError::InvalidGeometry);
        }
        self.tiles.clear();
        let target = Target {
            image: surface.target,
            viewport: RasterRect::new(0, 0, w, h),
            logical_size: surface.logical_size,
            load: LoadOp::Clear([0.; 4]),
        };
        let screen = Rect {
            min: [0.; 2],
            max: target.logical_size,
        };
        let scale = [w as f32 / screen.max[0], h as f32 / screen.max[1]];
        let dpi = scale[0].min(scale[1]);
        let to_device = |[x, y]: [f32; 2]| [x * scale[0], y * scale[1]];
        for draw in list.draws() {
            let Some(visible) = draw
                .bounds
                .intersection(draw.clip.unwrap_or(screen))
                .and_then(|r| r.intersection(screen))
            else {
                continue;
            };
            let Some(clip) = pixel_rect(&target, visible)? else {
                continue;
            };
            let [x, y] = to_device(draw.bounds.min);
            let [width, height] = to_device(draw.bounds.size());
            let mut tile = Tile {
                clip,
                source: surface.atlas,
                bounds: [x, y, width, height],
                uv: [0., 0., 1., 1.],
                color: [1.; 4],
                style: [0.; 4],
            };
            let texture = |t: &mut Tile,
                           image: ImageId,
                           uv: Rect,
                           resolve: &mut dyn FnMut(ImageId) -> Option<ResolvedImage>|
             -> Result<(), RecordError> {
                let atlas = resolve(image).ok_or(RecordError::MissingImage(image))?;
                let [x, y] = atlas.uv.min;
                let [w, h] = atlas.uv.size();
                t.source = atlas.view;
                t.uv = [
                    x + uv.min[0] * w,
                    y + uv.min[1] * h,
                    x + uv.max[0] * w,
                    y + uv.max[1] * h,
                ];
                Ok(())
            };
            match draw.paint {
                Paint::Fill(c) => tile.color = c,
                Paint::Rounded {
                    color,
                    radius,
                    stroke,
                } => {
                    tile.color = color;
                    tile.style = [0., radius * dpi, stroke * dpi, 0.];
                }
                Paint::Line {
                    from,
                    to,
                    width,
                    color,
                } => {
                    let [x, y] = to_device(from);
                    let [a, b] = to_device(to);
                    tile.uv = [x, y, a, b];
                    tile.style = [4., 0., width * dpi, 0.];
                    tile.color = color;
                }
                Paint::Distance {
                    glyph,
                    color,
                    range,
                } => {
                    texture(&mut tile, ImageId::Glyph(glyph), Rect::UNIT, &mut resolve)?;
                    tile.style = [1., 0., 0., range * dpi];
                    tile.color = color;
                }
                Paint::Texture {
                    image,
                    uv,
                    srgb,
                    radius,
                    tint,
                } => {
                    texture(&mut tile, image, uv, &mut resolve)?;
                    tile.style = [if srgb { 2. } else { 3. }, radius * dpi, 0., 0.];
                    tile.color = tint;
                }
                Paint::Image(id) => {
                    texture(&mut tile, id, Rect::UNIT, &mut resolve)?;
                    tile.style[0] = 3.;
                }
            }
            self.tiles.push(tile);
        }
        surface
            .program
            .record(graph, surface.target, &self.tiles)
            .map_err(RecordError::Graph)
    }
}
