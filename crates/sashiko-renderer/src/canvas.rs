//! Image layers in display-linear space. The caller owns layout and hit testing.
use crate::shader_assets;
mod surface;
use sashiko_renderer_core::{
    ImageFormat,
    graph::{
        Attachment, Binding, BindingResource, Graph, GraphError, ImageHandle, ImageView, LoadOp,
        RasterAttachments, RasterConstants, RasterRect, StoreOp,
    },
    program::{
        BindingLayout, BindingType, BlendState, D3D12InlineConstantBinding, DepthState,
        ManagedRasterProgram, RasterParameterLayout, RasterProgramDescriptor,
        SampledImageSamplerPair, SamplerDescriptor, ShaderBinaries, ShaderImportError,
        ShaderStages, fullscreen_triangle_shaders,
    },
};
pub use surface::{SurfaceProgram, Tile};

/// A premultiplied-alpha image with an optional clip in target coordinates.
/// A transparent canvas output can be reused directly as another layer.
#[derive(Clone, Copy)]
pub enum Paint {
    Image(ImageView),
    /// Full-image origin and size in target pixels, independent of the visible viewport.
    /// Allows a clipped stamp to sample a subrectangle of an atlas.
    MappedImage {
        view: ImageView,
        origin: [f32; 2],
        size: [f32; 2],
    },
    /// Premultiplied linear RGBA.
    Color([f32; 4]),
}

#[derive(Clone, Copy)]
pub struct Layer {
    pub paint: Paint,
    pub rect: RasterRect,
    pub clip: Option<RasterRect>,
}

/// Fragment shader used by one kind of layer in a Canvas.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CanvasFragment {
    Image,
    Fill,
    Surface,
}

/// Optional Canvas stages for a standard frame's linear HDR target.
#[derive(Clone, Default)]
pub struct FrameCanvas {
    pub(crate) image: Option<ManagedRasterProgram>,
    pub(crate) fill: Option<ManagedRasterProgram>,
    pub(crate) surface: Option<Box<SurfaceProgram>>,
}

impl FrameCanvas {
    /// Reserve a separate native-resolution scene view and a styled canvas.
    /// The final transfer must have FXAA disabled, since it would blur the UI.
    pub fn with_surface(mut self, program: SurfaceProgram) -> Self {
        self.surface = Some(Box::new(program));
        self
    }
    /// Supply the fragments used by overlays and resolution scaling.
    pub fn import(
        format: shader_assets::ShaderFormat,
        image: Option<&[u8]>,
        fill: Option<&[u8]>,
    ) -> Result<Self, ShaderImportError> {
        let import = |fragment: CanvasFragment, bytes: Option<&[u8]>| {
            bytes
                .map(|bytes| fragment.import(format, ImageFormat::Rgba16Float, bytes))
                .transpose()
        };
        Ok(Self {
            image: import(CanvasFragment::Image, image)?,
            fill: import(CanvasFragment::Fill, fill)?,
            surface: None,
        })
    }
}

impl CanvasFragment {
    pub const fn module(self) -> &'static str {
        match self {
            Self::Image => "canvas.frag",
            Self::Fill => "canvas_fill.frag",
            Self::Surface => "ui.frag",
        }
    }

    /// Import a fragment cooked for this layer type and prepare it for the target format.
    #[allow(unsafe_code)]
    pub fn import(
        self,
        format: shader_assets::ShaderFormat,
        target: ImageFormat,
        bytes: &[u8],
    ) -> Result<ManagedRasterProgram, ShaderImportError> {
        let template = descriptor(target, self)
            .ok_or(ShaderImportError::InvalidDescriptor("canvas target format"))?;
        let fragment = shader_assets::module(format, self.module(), bytes, &[])?;
        // SAFETY: The digest pins the exact shader for this paint type and the
        // corresponding 16-byte rectangle or four float4 tile parameters,
        // image bindings and single linear output.
        unsafe {
            ManagedRasterProgram::from_trusted_template(
                template,
                fullscreen_triangle_shaders(fragment, CANVAS_CONSTANTS),
            )
        }
    }
}

const CANVAS_CONSTANTS: Option<D3D12InlineConstantBinding> = Some(D3D12InlineConstantBinding {
    register: 0,
    space: 0,
});

const fn descriptor(
    format: ImageFormat,
    fragment: CanvasFragment,
) -> Option<&'static RasterProgramDescriptor<'static>> {
    static DESCRIPTOR: RasterProgramDescriptor = RasterProgramDescriptor {
        entry: "main",
        vertex_stride: 0,
        secondary_vertex_stride: 0,
        vertex_attributes: &[],
        parameters: RasterParameterLayout {
            size: 16,
            stages: ShaderStages::FRAGMENT,
        },
        color_outputs: &[ImageFormat::Rgba8Unorm],
        bindings: &[
            BindingLayout {
                group: 0,
                binding: 0,
                kind: BindingType::SampledImage,
                min_size: 0,
                stages: ShaderStages::FRAGMENT,
            },
            BindingLayout {
                group: 0,
                binding: 1,
                kind: BindingType::Sampler,
                min_size: 0,
                stages: ShaderStages::FRAGMENT,
            },
        ],
        binding_bytes: &[0, 0],
        sampling_pairs: &[SampledImageSamplerPair {
            image_group: 0,
            image_binding: 0,
            sampler_group: 0,
            sampler_binding: 1,
        }],
        blend: BlendState::PremultipliedAlpha,
        depth: DepthState::Disabled,
        shaders: ShaderBinaries::metadata_only(),
    };
    static FLOAT: RasterProgramDescriptor = RasterProgramDescriptor {
        color_outputs: &[ImageFormat::Rgba16Float],
        ..DESCRIPTOR
    };
    static FILL: RasterProgramDescriptor = RasterProgramDescriptor {
        bindings: &[],
        binding_bytes: &[],
        sampling_pairs: &[],
        ..DESCRIPTOR
    };
    static FLOAT_FILL: RasterProgramDescriptor = RasterProgramDescriptor {
        color_outputs: &[ImageFormat::Rgba16Float],
        ..FILL
    };
    static SURFACE: RasterProgramDescriptor = RasterProgramDescriptor {
        parameters: RasterParameterLayout {
            size: 64,
            stages: ShaderStages::FRAGMENT,
        },
        ..FLOAT
    };
    match (format, fragment) {
        (ImageFormat::Rgba8Unorm, CanvasFragment::Image) => Some(&DESCRIPTOR),
        (ImageFormat::Rgba8Unorm, CanvasFragment::Fill) => Some(&FILL),
        (ImageFormat::Rgba16Float, CanvasFragment::Image) => Some(&FLOAT),
        (ImageFormat::Rgba16Float, CanvasFragment::Fill) => Some(&FLOAT_FILL),
        (ImageFormat::Rgba16Float, CanvasFragment::Surface) => Some(&SURFACE),
        _ => None,
    }
}

/// Sampler for Canvas image draws. Reserve it when a host supports image layers.
pub const IMAGE_SAMPLER: SamplerDescriptor = SamplerDescriptor::NearestClamp;

/// Record using the same application-owned programs reserved during preparation.
/// Pass a program only for layer types the application intends to draw.
pub fn record(
    graph: &mut Graph,
    target: ImageHandle,
    load: LoadOp<[f32; 4]>,
    layers: &[Layer],
    image: Option<&ManagedRasterProgram>,
    fill: Option<&ManagedRasterProgram>,
) -> Result<(), GraphError> {
    let target_format = graph.image_desc(target)?.format;
    for (fragment, program) in [(CanvasFragment::Image, image), (CanvasFragment::Fill, fill)] {
        let template = descriptor(target_format, fragment).ok_or_else(|| {
            GraphError::invalid_input("canvas requires a linear RGBA8 or RGBA16F target")
        })?;
        if program.is_some_and(|program| !program.uses_template(template)) {
            return Err(GraphError::invalid_input(
                "canvas program does not match the layer and target format",
            ));
        }
    }
    record_layers(graph, target, load, layers, image, fill)
}

pub(crate) fn record_layers(
    graph: &mut Graph,
    target: ImageHandle,
    load: LoadOp<[f32; 4]>,
    layers: &[Layer],
    image: Option<&ManagedRasterProgram>,
    fill: Option<&ManagedRasterProgram>,
) -> Result<(), GraphError> {
    graph.raster(
        "canvas",
        RasterAttachments {
            colors: &[Attachment {
                view: graph.image_view(target, 0, 0)?,
                load,
                store: StoreOp::Store,
            }],
            color_resolves: &[],
            depth: None,
        },
        |pass| {
            for layer in layers {
                let rect = layer.rect;
                pass.set_viewport(Some(rect))?;
                pass.set_scissor(layer.clip)?;
                let (source, mapping) = match layer.paint {
                    Paint::Image(view) => (
                        view,
                        [rect.x, rect.y, rect.width, rect.height].map(|v| v as f32),
                    ),
                    Paint::MappedImage {
                        view,
                        origin: [x, y],
                        size: [w, h],
                    } => (view, [x, y, w, h]),
                    Paint::Color(rgba) => {
                        pass.draw_fullscreen(
                            fill.ok_or_else(|| {
                                GraphError::invalid_input("canvas fill program is missing")
                            })?,
                            &[],
                            RasterConstants::new(&rgba.map(f32::to_bits))?,
                        )?;
                        continue;
                    }
                };
                let words = mapping.map(f32::to_bits);
                pass.draw_fullscreen(
                    image.ok_or_else(|| {
                        GraphError::invalid_input("canvas image program is missing")
                    })?,
                    &[
                        Binding {
                            group: 0,
                            binding: 0,
                            resource: BindingResource::ImageView(source),
                        },
                        Binding {
                            group: 0,
                            binding: 1,
                            resource: BindingResource::Sampler(IMAGE_SAMPLER),
                        },
                    ],
                    RasterConstants::new(&words)?,
                )?;
            }
            Ok(())
        },
    )?;
    Ok(())
}
