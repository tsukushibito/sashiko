//! Tone mapping and SDR output passes and recipe.
#[allow(unsafe_code)]
mod programs;
pub use programs::{OutputFragment, TONE_LAYOUT};
use sashiko_renderer_core::ImageFormat;
use sashiko_renderer_core::capacity::{GraphRequirements, Preparation, ResourceClass, WorkingSet};
use sashiko_renderer_core::graph::{
    Attachment, Binding, BindingResource, Graph, GraphError, ImageDesc, ImageHandle, ImageView,
    LoadOp, PassHandle, RasterAttachments, RasterConstants, SampleCount, StoreOp,
};
use sashiko_renderer_core::program::{
    ManagedRasterProgram, RasterPipelineRequest, SamplerDescriptor,
};
const DISPLAY_LINEAR: &str = "display linear";
const SDR_COLOR: &str = "sdr";
const TONE_MAP: &str = "tone_map";
const WRITE_SDR: &str = "write_sdr";

/// Sampler used by the Neutral tone-mapping pass.
pub const TONE_MAP_SAMPLER: SamplerDescriptor = SamplerDescriptor::NearestClamp;

/// Encoding and storage of the SDR output image.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SdrEncoding {
    /// Store linear RGB for a Presenter that encodes into its sRGB target.
    Linear,
    /// Keep display-linear RGB in RGBA16F until the window's sRGB target.
    Linear16,
    /// Store sRGB-encoded bytes for capture or transfer to an sRGB-aware consumer.
    Srgb,
}

/// Select the SDR output pipeline. Prepare each variant used by the caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SdrOutput {
    pub encoding: SdrEncoding,
    pub fxaa: bool,
}

impl SdrOutput {
    /// Store display-linear bytes for the window Presenter.
    pub const fn display(fxaa: bool) -> Self {
        Self {
            encoding: SdrEncoding::Linear,
            fxaa,
        }
    }

    /// Preserve dark tones through presentation. The same linear fragment
    /// writes to a floating-point attachment; the Presenter applies sRGB.
    pub const fn display_f16(fxaa: bool) -> Self {
        Self {
            encoding: SdrEncoding::Linear16,
            fxaa,
        }
    }

    /// The output attachment must agree with the imported raster program.
    pub const fn format(self) -> ImageFormat {
        match self.encoding {
            SdrEncoding::Linear16 => ImageFormat::Rgba16Float,
            SdrEncoding::Linear | SdrEncoding::Srgb => ImageFormat::Rgba8Unorm,
        }
    }

    pub const fn image_desc(self, [width, height]: [u32; 2]) -> ImageDesc {
        ImageDesc::texture_2d(width, height, self.format())
    }

    /// Store sRGB-encoded bytes for readback.
    pub const fn capture(fxaa: bool) -> Self {
        Self {
            encoding: SdrEncoding::Srgb,
            fxaa,
        }
    }

    /// Sampler used by [`SdrProgram::write`] for this selection.
    pub const fn sampler(self) -> SamplerDescriptor {
        if self.fxaa {
            SamplerDescriptor::LinearClamp
        } else {
            SamplerDescriptor::NearestClamp
        }
    }
}

#[derive(Clone, Copy)]
pub struct Exposure(f32);

impl Exposure {
    pub fn new(value: f32, pass: &str) -> Result<Self, GraphError> {
        if !value.is_normal() || value <= 0.0 || value > f32::MAX / 65536.0 {
            return Err(GraphError::invalid_input(
                "Neutral exposure must be a positive normal multiplier at most f32::MAX / 65536",
            )
            .with_pass_name(pass));
        }
        Ok(Self(value))
    }
}

fn tone_map(
    graph: &mut Graph,
    name: &str,
    source: ImageView,
    destination: ImageHandle,
    exposure: Exposure,
    program: &ManagedRasterProgram,
) -> Result<PassHandle, GraphError> {
    let color = output_view(graph, name, source, destination, ImageFormat::Rgba16Float)?;
    append(
        graph,
        name,
        source,
        color,
        program,
        TONE_MAP_SAMPLER,
        RasterConstants::new(&[exposure.0.to_bits()])?,
    )
}

fn encode_sdr(
    graph: &mut Graph,
    name: &str,
    source: ImageView,
    destination: ImageHandle,
    output: SdrOutput,
    program: &ManagedRasterProgram,
) -> Result<SdrImage, GraphError> {
    let color = output_view(graph, name, source, destination, output.format())?;
    append(
        graph,
        name,
        source,
        color,
        program,
        output.sampler(),
        RasterConstants::default(),
    )?;
    Ok(match output.encoding {
        SdrEncoding::Linear | SdrEncoding::Linear16 => SdrImage::Display(DisplaySdr(destination)),
        SdrEncoding::Srgb => SdrImage::Capture(CaptureSdr(destination)),
    })
}

pub fn output_view(
    graph: &Graph,
    name: &str,
    source: ImageView,
    destination: ImageHandle,
    format: ImageFormat,
) -> Result<ImageView, GraphError> {
    let named = |error: GraphError| error.with_pass_name(name);
    let input = graph.image_desc(source.image()).map_err(named)?;
    let output = graph.image_desc(destination).map_err(named)?;
    if source.image() == destination
        || source.mip_level_count() != 1
        || input.array_layers != 1
        || input.sample_count != SampleCount::X1
        || input.format == ImageFormat::Depth32Float
        || (format == ImageFormat::Rgba16Float && input.format != ImageFormat::Rgba16Float)
        || output.sample_count != SampleCount::X1
        || output.mip_levels != 1
        || output.array_layers != 1
        || output.format != format
        || input.mip_extent(source.mip_level()) != Some([output.width, output.height])
    {
        return Err(named(GraphError::invalid_input(
            "SDR output passes require distinct, matching-extent 1× color inputs and outputs of the supported formats",
        )));
    }
    graph.image_view(destination, 0, 0).map_err(named)
}

fn append(
    graph: &mut Graph,
    name: &str,
    source: ImageView,
    output: ImageView,
    program: &ManagedRasterProgram,
    sampler: SamplerDescriptor,
    parameters: RasterConstants,
) -> Result<PassHandle, GraphError> {
    let bindings = [
        Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::ImageView(source),
        },
        Binding {
            group: 0,
            binding: 1,
            resource: BindingResource::Sampler(sampler),
        },
    ];
    graph.raster(
        name,
        RasterAttachments {
            color_resolves: &[],
            colors: &[Attachment {
                view: output,
                // Fullscreen output always writes alpha one. This clear can
                // also use the existing D3D12 native attachment clear.
                load: LoadOp::Clear([0.0, 0.0, 0.0, 1.0]),
                store: StoreOp::Store,
            }],
            depth: None,
        },
        |raster| raster.draw_fullscreen(program, &bindings, parameters),
    )
}

/// Graph-local SDR output with its transfer function preserved in the type.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SdrImage {
    /// Display-linear RGB for a Presenter with an sRGB target.
    Display(DisplaySdr),
    /// sRGB-encoded bytes for capture.
    Capture(CaptureSdr),
}

impl SdrImage {
    pub const fn display(self) -> Option<DisplaySdr> {
        match self {
            Self::Display(image) => Some(image),
            Self::Capture(_) => None,
        }
    }

    pub const fn capture(self) -> Option<CaptureSdr> {
        match self {
            Self::Capture(image) => Some(image),
            Self::Display(_) => None,
        }
    }

    /// Access the image for custom Graph operations. Preserve the encoding
    /// even when linear and sRGB outputs share RGBA8 UNORM storage.
    pub const fn raw_image(self) -> ImageHandle {
        match self {
            Self::Display(image) => image.raw_image(),
            Self::Capture(image) => image.raw_image(),
        }
    }
}

/// Graph-local display-linear SDR. Select it for presentation before submission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DisplaySdr(ImageHandle);

impl DisplaySdr {
    /// Access the linear image for custom Graph operations.
    pub const fn raw_image(self) -> ImageHandle {
        self.0
    }

    /// Select the frame image for WindowPresenter::queue_frame after submission.
    /// A transient output is released automatically when discarded or presented.
    pub fn export_for_display(self, graph: &mut Graph) -> Result<(), GraphError> {
        graph.export_frame_image(self.0)
    }
}

/// Graph-local sRGB-encoded SDR for readback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CaptureSdr(ImageHandle);

impl CaptureSdr {
    /// Access the encoded image for custom Graph operations.
    pub const fn raw_image(self) -> ImageHandle {
        self.0
    }

    pub fn readback(self, graph: &mut Graph, name: &str) -> Result<PassHandle, GraphError> {
        graph.readback_image(name, self.0)
    }
}

/// Output images belonging to the Graph that produced them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OutputImages {
    pub display_linear: ImageHandle,
    pub sdr: SdrImage,
}

/// A reviewed SDR fragment with its encoding, FXAA choice and sampler.
#[derive(Clone, Debug)]
pub struct SdrProgram {
    options: SdrOutput,
    program: ManagedRasterProgram,
}

impl SdrProgram {
    pub fn import(
        format: crate::shader_assets::ShaderFormat,
        options: SdrOutput,
        bytes: &[u8],
    ) -> Result<Self, sashiko_renderer_core::program::ShaderImportError> {
        Ok(Self {
            options,
            program: OutputFragment::Sdr(options).import(format, bytes)?,
        })
    }

    pub fn pipeline(&self) -> RasterPipelineRequest {
        self.program.clone().into()
    }

    pub fn write(
        &self,
        graph: &mut Graph,
        name: &str,
        source: ImageView,
        destination: ImageHandle,
    ) -> Result<SdrImage, GraphError> {
        encode_sdr(
            graph,
            name,
            source,
            destination,
            self.options,
            &self.program,
        )
    }
}

/// The reviewed fragment pair for neutral tone mapping and one SDR configuration.
#[derive(Clone, Debug)]
pub struct OutputPrograms {
    tone_map: ManagedRasterProgram,
    sdr: SdrProgram,
}

impl OutputPrograms {
    /// Import the two modules cooked for the selected API and SDR configuration.
    pub fn import(
        format: crate::shader_assets::ShaderFormat,
        options: SdrOutput,
        tone_map: &[u8],
        sdr: &[u8],
    ) -> Result<Self, sashiko_renderer_core::program::ShaderImportError> {
        Ok(Self {
            tone_map: OutputFragment::ToneNeutral.import(format, tone_map)?,
            sdr: SdrProgram::import(format, options, sdr)?,
        })
    }

    /// Describe output capacity without providing executable shaders.
    pub const fn metadata(options: SdrOutput) -> Self {
        Self {
            tone_map: OutputFragment::ToneNeutral.metadata(),
            sdr: SdrProgram {
                options,
                program: OutputFragment::Sdr(options).metadata(),
            },
        }
    }

    pub const fn options(&self) -> SdrOutput {
        self.sdr.options
    }

    pub fn tone_pipeline(&self) -> RasterPipelineRequest {
        self.tone_map.clone().into()
    }

    pub fn sdr_pipeline(&self) -> RasterPipelineRequest {
        self.sdr.pipeline()
    }

    /// Apply neutral tone mapping into a caller-owned linear color target.
    pub fn tone_map(
        &self,
        graph: &mut Graph,
        name: &str,
        source: ImageView,
        destination: ImageHandle,
        exposure: f32,
    ) -> Result<PassHandle, GraphError> {
        tone_map(
            graph,
            name,
            source,
            destination,
            Exposure::new(exposure, name)?,
            &self.tone_map,
        )
    }

    /// Encode one display-linear image using this pair's SDR configuration.
    pub fn write_sdr(
        &self,
        graph: &mut Graph,
        name: &str,
        source: ImageView,
        destination: ImageHandle,
    ) -> Result<SdrImage, GraphError> {
        self.sdr.write(graph, name, source, destination)
    }
}

/// Tone mapping and SDR output with fixed extent, encoding and FXAA choice.
#[derive(Clone)]
pub struct PreparedOutput {
    display_linear: ImageDesc,
    sdr: ImageDesc,
    programs: OutputPrograms,
}

impl PreparedOutput {
    pub fn prepare_with_programs(
        preparation: &mut Preparation,
        [width, height]: [u32; 2],
        programs: OutputPrograms,
    ) -> Result<Self, GraphError> {
        let display_linear = ImageDesc::rgba16_float(width, height);
        let sdr = programs.options().image_desc([width, height]);
        let count = preparation.frames_in_flight().get();
        let resources = [display_linear, sdr].map(|desc| ResourceClass::Image { desc, count });
        let mut tone_map = programs.tone_pipeline();
        let mut write_sdr = programs.sdr_pipeline();
        tone_map.binding_sets = Some(1);
        write_sdr.binding_sets = Some(1);
        preparation.add_requirements(
            GraphRequirements {
                resources: 2,
                passes: 2,
                accesses: 4,
                draws: 2,
                raster_constant_words: (tone_map.program.parameter_size()
                    + write_sdr.program.parameter_size())
                    as usize
                    / size_of::<u32>(),
                bindings: tone_map.program.bindings().len() + write_sdr.program.bindings().len(),
                attachments: 2,
                name_bytes: TONE_MAP.len()
                    + WRITE_SDR.len()
                    + DISPLAY_LINEAR.len()
                    + SDR_COLOR.len(),
                ..GraphRequirements::default()
            },
            WorkingSet {
                resources: &resources,
                raster: &[tone_map, write_sdr],
                samplers: &[TONE_MAP_SAMPLER, programs.sdr.options.sampler()],
                ..WorkingSet::default()
            },
        )?;
        Ok(Self {
            display_linear,
            sdr,
            programs,
        })
    }

    /// Append Neutral tone mapping and SDR encoding to the same Graph.
    /// The source is a scene-linear, matching extent 1× RGBA16F mip.
    /// On error, abandon this frame's Graph to return its slot.
    pub fn add_passes(
        &self,
        graph: &mut Graph,
        source: ImageView,
        exposure: f32,
    ) -> Result<OutputImages, GraphError> {
        self.append_validated(graph, source, Self::validate_exposure(exposure)?)
    }

    pub fn validate_exposure(exposure: f32) -> Result<Exposure, GraphError> {
        Exposure::new(exposure, TONE_MAP)
    }

    pub fn append_validated(
        &self,
        graph: &mut Graph,
        source: ImageView,
        exposure: Exposure,
    ) -> Result<OutputImages, GraphError> {
        self.append_to(graph, source, exposure, None)
    }

    pub fn append_to(
        &self,
        graph: &mut Graph,
        source: ImageView,
        exposure: Exposure,
        target: Option<ImageHandle>,
    ) -> Result<OutputImages, GraphError> {
        let display_linear = graph.image(DISPLAY_LINEAR, self.display_linear)?;
        tone_map(
            graph,
            TONE_MAP,
            source,
            display_linear,
            exposure,
            &self.programs.tone_map,
        )?;
        let sdr = match target {
            Some(image) => image,
            None => graph.image(SDR_COLOR, self.sdr)?,
        };
        let linear_view = graph.image_view(display_linear, 0, 0)?;
        let sdr = self
            .programs
            .write_sdr(graph, WRITE_SDR, linear_view, sdr)?;
        Ok(OutputImages {
            display_linear,
            sdr,
        })
    }
}
