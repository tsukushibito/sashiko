use super::model::{Game, PANEL, hud_viewport, terminal_transform, wall_transform};
use super::{output_assets, shaders};
use sashiko_renderer::{
    canvas::{self, CanvasFragment, Layer},
    core::{
        ImageFormat,
        graph::{
            Attachment, Binding, BindingResource, BufferDesc, Graph, GraphError, ImageDesc,
            ImageHandle, LoadOp, RasterAttachments, RasterDraw, RasterParameters, RasterRect,
            StoreOp,
        },
        program::{ManagedRasterProgram, RasterPipelineRequest, SamplerDescriptor},
        runtime::{ResourceClass, RuntimeConfig, WorkingSet},
    },
    passes::output::{OutputPrograms, SdrOutput, TONE_MAP_SAMPLER},
};
use sashiko_ui::ImageId;
use sashiko_ui_renderer::{Programs, Target, UiRenderer};
use std::error::Error;

const VERTICES: BufferDesc = BufferDesc { size: 4 * 28 };
const INDICES: BufferDesc = BufferDesc { size: 6 * 4 };
const OFFSET: BufferDesc = BufferDesc { size: 16 };
const PANEL_DESC: ImageDesc = ImageDesc::rgba8(PANEL[0] as u32, PANEL[1] as u32);
pub struct Scene {
    image: ManagedRasterProgram,
    fill: ManagedRasterProgram,
    hdr_image: ManagedRasterProgram,
    hdr_fill: ManagedRasterProgram,
    output: OutputPrograms,
    ui: UiRenderer,
    raster: Vec<RasterPipelineRequest>,
    resources: Vec<ResourceClass>,
    samplers: Vec<SamplerDescriptor>,
}

impl Scene {
    pub fn new(
        config: RuntimeConfig,
        extent: [u32; 2],
        atlas: ImageDesc,
        sdr: SdrOutput,
    ) -> Result<Self, Box<dyn Error>> {
        let shader = |format, fragment| shaders::canvas(config.shader_format(), format, fragment);
        let image = shader(ImageFormat::Rgba8Unorm, CanvasFragment::Image)?;
        let fill = shader(ImageFormat::Rgba8Unorm, CanvasFragment::Fill)?;
        let hdr_image = shader(ImageFormat::Rgba16Float, CanvasFragment::Image)?;
        let hdr_fill = shader(ImageFormat::Rgba16Float, CanvasFragment::Fill)?;
        let output = output_assets::load(config, sdr)?;
        let mut raster = vec![output.tone_pipeline(), output.sdr_pipeline()];
        raster.extend(
            [
                image.clone(),
                fill.clone(),
                hdr_image.clone(),
                hdr_fill.clone(),
                ManagedRasterProgram::mesh(),
                ManagedRasterProgram::textured_mesh(),
            ]
            .map(RasterPipelineRequest::from),
        );
        let mut samplers = vec![canvas::IMAGE_SAMPLER];
        for sampler in [TONE_MAP_SAMPLER, sdr.sampler()] {
            if !samplers.contains(&sampler) {
                samplers.push(sampler);
            }
        }
        let [w, h] = extent;
        let mut resources = vec![];
        for (desc, count) in [
            (atlas, 4),
            (PANEL_DESC, 4),
            (ImageDesc::rgba8(w, h), 8),
            (ImageDesc::depth32(w, h), 4),
            (ImageDesc::rgba16_float(w, h), 8),
        ] {
            resources.push(ResourceClass::Image { desc, count });
        }
        resources.extend(
            [VERTICES, INDICES, OFFSET].map(|desc| ResourceClass::Buffer { desc, count: 4 }),
        );
        Ok(Self {
            image,
            fill,
            hdr_image,
            hdr_fill,
            output,
            ui: UiRenderer::with_capacity(16),
            raster,
            resources,
            samplers,
        })
    }
    pub fn working_set(&self) -> WorkingSet<'_> {
        WorkingSet {
            samplers: &self.samplers,
            resources: &self.resources,
            raster: &self.raster,
            compute: &[],
        }
    }

    pub fn record(
        &mut self,
        graph: &mut Graph,
        game: &mut Game,
        extent: [u32; 2],
        scale: f32,
    ) -> Result<ImageHandle, Box<dyn Error>> {
        let [w, h] = extent;
        let atlas = game.atlas.upload(graph)?;
        let resolve = |id| match id {
            ImageId::Glyph(g) => game.atlas.resolve(atlas, g),
            _ => None,
        };
        let panel = graph.image("terminal surface", PANEL_DESC)?;
        self.ui
            .record(
                graph,
                Target {
                    image: panel,
                    logical_size: PANEL,
                    viewport: RasterRect::new(0, 0, PANEL_DESC.width, PANEL_DESC.height),
                    load: LoadOp::Clear([0.; 4]),
                },
                game.terminal.paint(),
                Programs {
                    image: Some(&self.image),
                    fill: Some(&self.fill),
                },
                resolve,
            )
            .map_err(|e| format!("terminal UI: {e:?}"))?;
        let world = world(graph, panel, extent, game.wall)?;
        let hdr = ImageDesc::rgba16_float(w, h);
        let scene = graph.image("linear scene", hdr)?;
        let world_view = graph.image_view(world, 0, 0)?;
        canvas::record(
            graph,
            scene,
            LoadOp::Clear([0.; 4]),
            &[Layer {
                paint: canvas::Paint::Image(world_view),
                rect: RasterRect::new(0, 0, w, h),
                clip: None,
            }],
            Some(&self.hdr_image),
            None,
        )?;
        let linear = graph.image("tone mapped scene and HUD", hdr)?;
        let scene_view = graph.image_view(scene, 0, 0)?;
        self.output
            .tone_map(graph, "tone map world", scene_view, linear, 1.)?;
        let [x, y, width, height] = hud_viewport(extent, scale);
        if width > 0 && height > 0 {
            self.ui
                .record(
                    graph,
                    Target {
                        image: linear,
                        logical_size: PANEL,
                        viewport: RasterRect::new(x, y, width, height),
                        load: LoadOp::Load,
                    },
                    game.hud.paint(),
                    Programs {
                        image: Some(&self.hdr_image),
                        fill: Some(&self.hdr_fill),
                    },
                    resolve,
                )
                .map_err(|e| format!("HUD: {e:?}"))?;
        }
        let result = graph.image("SDR output", ImageDesc::rgba8(w, h))?;
        let view = graph.image_view(linear, 0, 0)?;
        self.output.write_sdr(graph, "encode SDR", view, result)?;
        Ok(result)
    }
}

fn world(
    graph: &mut Graph,
    panel: ImageHandle,
    [w, h]: [u32; 2],
    wall: bool,
) -> Result<ImageHandle, GraphError> {
    let vertices = graph.buffer("unit quad", VERTICES)?;
    let indices = graph.buffer("quad indices", INDICES)?;
    let offset = graph.buffer("clip offset", OFFSET)?;
    let bytes = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
        .map(|[x, y]| [x, y, 0., 1., 1., 1., 1.].map(f32::to_le_bytes));
    graph.upload_buffer("quad", vertices, 0, bytes.as_flattened().as_flattened())?;
    graph.upload_buffer(
        "indices",
        indices,
        0,
        [0u32, 1, 2, 2, 3, 0].map(u32::to_le_bytes).as_flattened(),
    )?;
    graph.upload_buffer("zero offset", offset, 0, &[0; 16])?;
    let program = ManagedRasterProgram::textured_mesh();
    let bindings = graph.raster_bindings(
        &program,
        &[
            Binding {
                group: 0,
                binding: 0,
                resource: BindingResource::Buffer {
                    buffer: offset,
                    offset: 0,
                    size: 16,
                },
            },
            Binding {
                group: 1,
                binding: 0,
                resource: BindingResource::ImageView(graph.image_view(panel, 0, 0)?),
            },
            Binding {
                group: 1,
                binding: 1,
                resource: BindingResource::Sampler(canvas::IMAGE_SAMPLER),
            },
        ],
    )?;
    let color = graph.image("room", ImageDesc::rgba8(w, h))?;
    let depth = graph.image("depth", ImageDesc::depth32(w, h))?;
    let aspect = w as f32 / h as f32;
    let draw = RasterDraw {
        secondary_vertices: None,
        vertices,
        indices,
        first_index: 0,
        index_count: 6,
        instance_count: 1,
        bindings: Some(bindings),
        parameters: RasterParameters::new(terminal_transform(aspect), [1.; 4])?.into(),
    };
    graph.raster(
        "wall and terminal",
        RasterAttachments {
            colors: &[Attachment {
                view: graph.image_view(color, 0, 0)?,
                load: LoadOp::Clear([0.10, 0.13, 0.16, 1.]),
                store: StoreOp::Store,
            }],
            color_resolves: &[],
            depth: Some(Attachment {
                view: graph.image_view(depth, 0, 0)?,
                load: LoadOp::Clear(1.),
                store: StoreOp::Store,
            }),
        },
        |pass| {
            if wall {
                pass.draw(
                    &ManagedRasterProgram::mesh(),
                    [RasterDraw {
                        bindings: None,
                        parameters: RasterParameters::new(
                            wall_transform(aspect),
                            [0.23, 0.18, 0.11, 1.],
                        )?
                        .into(),
                        ..draw
                    }],
                )?;
            }
            pass.draw(&program, [draw])
        },
    )?;
    Ok(color)
}
