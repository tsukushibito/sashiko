//! A clipped tile batch. The renderer has no dependency on widget layout,
//! hit testing or font resources. All programs are fixed at preparation.
use super::*;
use crate::passes::output::{SdrOutput, SdrProgram};

#[derive(Clone)]
pub struct SurfaceProgram {
    program: ManagedRasterProgram,
    scene: SdrProgram,
    encoding: SdrOutput,
    capacity: usize,
}

/// Source and destination rectangles survive clipping. The shader uses a
/// 64-byte fragment parameter block and one linearly filtered sampled image.
#[derive(Clone, Copy)]
pub struct Tile {
    pub clip: RasterRect,
    pub source: ImageView,
    pub bounds: [f32; 4],
    pub uv: [f32; 4],
    pub color: [f32; 4],
    pub style: [f32; 4],
}

impl SurfaceProgram {
    pub fn program(&self) -> &ManagedRasterProgram {
        &self.program
    }
    pub fn scene(&self) -> &SdrProgram {
        &self.scene
    }
    pub fn encoding(&self) -> SdrOutput {
        self.encoding
    }
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn import(
        format: shader_assets::ShaderFormat,
        fragment: &[u8],
        fxaa: bool,
        scene_output: &[u8],
        capacity: usize,
    ) -> Result<Self, ShaderImportError> {
        if capacity == 0 {
            return Err(ShaderImportError::InvalidDescriptor(
                "empty surface capacity",
            ));
        }
        let program = CanvasFragment::Surface.import(format, ImageFormat::Rgba16Float, fragment)?;
        let encoding = SdrOutput::display(fxaa);
        let scene = SdrProgram::import(format, encoding, scene_output)?;
        Ok(Self {
            program,
            scene,
            encoding,
            capacity,
        })
    }

    pub fn record(
        &self,
        graph: &mut Graph,
        target: ImageHandle,
        tiles: &[Tile],
    ) -> Result<(), GraphError> {
        if tiles.len() > self.capacity {
            return Err(GraphError::invalid_input("surface draw capacity exceeded"));
        }
        graph.raster(
            "styled surface",
            RasterAttachments {
                colors: &[Attachment {
                    view: graph.image_view(target, 0, 0)?,
                    load: LoadOp::Clear([0., 0., 0., 1.]),
                    store: StoreOp::Store,
                }],
                color_resolves: &[],
                depth: None,
            },
            |pass| {
                for t in tiles {
                    pass.set_scissor(Some(t.clip))?;
                    let data = [t.bounds, t.uv, t.color, t.style].map(|a| a.map(f32::to_bits));
                    pass.draw_fullscreen(
                        &self.program,
                        &[
                            Binding {
                                group: 0,
                                binding: 0,
                                resource: BindingResource::ImageView(t.source),
                            },
                            Binding {
                                group: 0,
                                binding: 1,
                                resource: BindingResource::Sampler(SamplerDescriptor::LinearClamp),
                            },
                        ],
                        RasterConstants::new(data.as_flattened())?,
                    )?;
                }
                Ok(())
            },
        )?;
        Ok(())
    }
}
