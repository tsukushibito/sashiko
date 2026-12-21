//! Reduced-resolution texture feedback. RG32_UINT carries independent XY
//! coordinates (16 bits each) plus a 27-bit owner and 5-bit mip. All shader
//! operations use ordinary 32-bit integers. Zero owner denotes an occluder.
use crate::{
    core::{
        ImageFormat,
        capacity::{GraphRequirements, Preparation},
        graph::{
            Attachment, BufferHandle, Graph, GraphError, ImageDesc, LoadOp, PassHandle,
            RasterAttachments, RasterConstants, RasterDraw, SampleCount, StoreOp,
        },
        program::{
            D3D12InlineConstantBinding, ManagedRasterProgram, RasterParameterLayout,
            RasterProgramDescriptor, ShaderBinaries, ShaderImportError, ShaderStages,
            VertexAttribute,
        },
        runtime::{ExecutionError, FrameCompletion},
    },
    mesh::Mesh,
    passes::{camera_matrix, pbr::SHADOW, projection},
    pbr::{Transform, ViewInput},
    shader_assets::{self, ShaderFormat},
};

const COLOR: &str = "virtual texture feedback";
const DEPTH: &str = "virtual texture feedback depth";
const READ: &str = "virtual texture feedback readback";
const WORDS: usize = 22;

const PRIMARY: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    parameters: RasterParameterLayout {
        size: WORDS as u32 * 4,
        stages: ShaderStages::VERTEX,
    },
    bindings: &[projection::LAYOUT],
    binding_bytes: &[projection::BYTES],
    color_outputs: &[ImageFormat::Rg32Uint],
    sampling_pairs: &[],
    shaders: ShaderBinaries::metadata_only(),
    ..SHADOW
};
const SECONDARY: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
    secondary_vertex_stride: 8,
    vertex_attributes: &[
        SHADOW.vertex_attributes[0],
        VertexAttribute {
            stream: 1,
            offset: 0,
            ..SHADOW.vertex_attributes[1]
        },
    ],
    ..PRIMARY
};

/// Programs for ordinary UV0 and a separate, tightly packed float2 UV stream.
pub struct FeedbackProgram {
    primary: ManagedRasterProgram,
    secondary: ManagedRasterProgram,
}

impl FeedbackProgram {
    pub const MODULES: [&'static str; 2] = ["vt_feedback.vert", "vt_feedback.frag"];
    #[allow(unsafe_code)]
    pub fn import<E: From<ShaderImportError>>(
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        let [vs, fs] = Self::MODULES;
        let vertex = read(vs)?;
        let fragment = read(fs)?;
        let shaders = shader_assets::raster(
            format,
            (vs, fs),
            &vertex,
            &fragment,
            Some(D3D12InlineConstantBinding {
                register: 7,
                space: 0,
            }),
            &[],
        )?;
        // SAFETY: verified shader bytes. Both templates supply position and UV
        // at 0/3, a 64-byte matrix, 22 vertex words, one uint2 color and D32.
        // The fragment shader has no descriptor accesses or side effects.
        unsafe {
            Ok(Self {
                primary: ManagedRasterProgram::from_trusted_template(&PRIMARY, shaders)?,
                secondary: ManagedRasterProgram::from_trusted_template(&SECONDARY, shaders)?,
            })
        }
    }
}

/// Opaque mapping to one asset (or several maps with identical texel layout).
/// The owner keeps the mapping stable through readback completion.
#[derive(Clone, Copy, Debug)]
pub struct FeedbackTarget([u32; 4]);
impl FeedbackTarget {
    pub const MAX_OWNER: u32 = (1 << 27) - 1;
    pub const OCCLUDER: Self = Self([1, 1, 0, 1]);
    pub fn new(
        owner: u32,
        pixels: [u32; 2],
        inner: u16,
        repeat: [bool; 2],
    ) -> Result<Self, GraphError> {
        if !(1..=Self::MAX_OWNER).contains(&owner) || inner == 0 || pixels.contains(&0) {
            return Err(GraphError::invalid_input("invalid VT feedback target"));
        }
        let tiles = pixels.map(|n| n.div_ceil(u32::from(inner)));
        if tiles[0].max(tiles[1]) > 65536 {
            return Err(GraphError::invalid_input("VT feedback page range exceeded"));
        }
        let root = tiles[0].max(tiles[1]).next_power_of_two().ilog2();
        Ok(Self([
            pixels[0],
            pixels[1],
            owner,
            u32::from(inner)
                | (root << 16)
                | (u32::from(repeat[0]) << 24)
                | (u32::from(repeat[1]) << 25),
        ]))
    }
}

#[derive(Clone, Copy)]
pub struct FeedbackDraw {
    pub mesh: Mesh,
    pub model: Transform,
    pub target: FeedbackTarget,
    pub uv: Option<BufferHandle>,
    pub uv_transform: [f32; 4],
}
impl FeedbackDraw {
    pub fn new(mesh: Mesh, model: Transform, target: FeedbackTarget) -> Self {
        Self {
            mesh,
            model,
            target,
            uv: None,
            uv_transform: [1., 1., 0., 0.],
        }
    }
}

/// Independent pass storage. Keep one destination for each concurrent CPU
/// consumer, or consume completed frames one at a time using the same storage.
pub struct FeedbackRaster {
    programs: FeedbackProgram,
    extent: [u32; 2],
    scale: [f32; 2],
    limit: usize,
    draws: Vec<RasterDraw>,
    pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeedbackSample {
    pub owner: u32,
    pub mip: u8,
    pub xy: [u32; 2],
}
impl FeedbackSample {
    pub const BYTES: usize = 8;
    pub fn decode(bytes: [u8; Self::BYTES]) -> Option<Self> {
        let bits = u64::from_le_bytes(bytes);
        let pos = bits as u32;
        let tag = (bits >> 32) as u32;
        let owner = tag >> 5;
        (owner != 0).then_some(Self {
            owner,
            mip: (tag & 31) as u8,
            xy: [pos & 65535, pos >> 16],
        })
    }
}

impl FeedbackRaster {
    pub fn new(
        programs: FeedbackProgram,
        screen: [u32; 2],
        divisor: u32,
        max_draws: usize,
    ) -> Result<Self, GraphError> {
        if screen.contains(&0) || divisor == 0 || max_draws == 0 {
            return Err(GraphError::invalid_input(
                "invalid feedback raster capacity",
            ));
        }
        let extent = screen.map(|n| n.div_ceil(divisor));
        let bytes = ImageDesc::rg32_uint(extent[0], extent[1])
            .byte_len()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| GraphError::invalid_input("feedback size overflow"))?;
        let mut draws = Vec::new();
        let mut pixels = Vec::new();
        let overflow = |_| GraphError::invalid_input("feedback capacity is too large");
        draws.try_reserve_exact(max_draws).map_err(overflow)?;
        pixels.try_reserve_exact(bytes).map_err(overflow)?;
        pixels.resize(bytes, 0);
        Ok(Self {
            programs,
            extent,
            limit: max_draws,
            draws,
            pixels,
            scale: std::array::from_fn(|i| extent[i] as f32 / screen[i] as f32),
        })
    }
    pub fn extent(&self) -> [u32; 2] {
        self.extent
    }
    pub fn readback_desc(&self) -> ImageDesc {
        ImageDesc::rg32_uint(self.extent[0], self.extent[1])
    }
    pub fn readback_bytes(&self) -> usize {
        self.pixels.len()
    }

    /// Reserve this pass, including its transient attachments and camera.
    /// The caller accounts for mesh imports and readback staging.
    pub fn prepare(&self, prep: &mut Preparation) -> Result<(), GraphError> {
        projection::reserve(prep)?;
        prep.add_graph_requirements(GraphRequirements {
            accesses: self.limit,
            ..Default::default()
        })?;
        let [w, h] = self.extent;
        prep.reserve_raster_pass(COLOR, SampleCount::X1, |pass| {
            pass.transient_attachment(COLOR, ImageDesc::rg32_uint(w, h))?;
            pass.transient_attachment(DEPTH, ImageDesc::depth32(w, h))?;
            pass.draws_sharing_bindings(&self.programs.primary, self.limit, 1)?;
            pass.draws_sharing_bindings(&self.programs.secondary, self.limit, 1)
        })?;
        prep.reserve_readback(READ)
    }

    /// Add the pass to the consuming graph. Zero draws record no work.
    /// The result belongs to exactly this graph and its completion.
    pub fn record(
        &mut self,
        graph: &mut Graph,
        view: ViewInput,
        inputs: &[FeedbackDraw],
    ) -> Result<Option<PassHandle>, GraphError> {
        if inputs.is_empty() {
            return Ok(None);
        }
        if inputs.len() > self.limit {
            return Err(GraphError::invalid_input("feedback draw capacity exceeded"));
        }
        let matrix = camera_matrix(graph, view)?;
        self.draws.clear();
        let mut middle = 0;
        for (uses_secondary, program) in [
            (false, &self.programs.primary),
            (true, &self.programs.secondary),
        ] {
            let mut bindings = None;
            for input in inputs.iter().filter(|i| i.uv.is_some() == uses_secondary) {
                let mesh = input.mesh;
                if mesh.vertex_stride != PRIMARY.vertex_stride
                    || !input.uv_transform.into_iter().all(f32::is_finite)
                {
                    return Err(GraphError::invalid_input("invalid VT mesh or UV transform"));
                }
                if bindings.is_none() {
                    bindings =
                        Some(graph.raster_bindings(program, &[projection::binding(matrix)])?);
                }
                let mut words = [0; WORDS];
                words[..12].copy_from_slice(input.model.model_key().as_flattened());
                words[12..16].copy_from_slice(&input.target.0);
                words[16..20].copy_from_slice(&input.uv_transform.map(f32::to_bits));
                words[20..22].copy_from_slice(&self.scale.map(f32::to_bits));
                self.draws.push(RasterDraw {
                    secondary_vertices: input.uv,
                    vertices: mesh.vertices,
                    indices: mesh.indices,
                    first_index: mesh.first_index,
                    index_count: mesh.index_count,
                    instance_count: 1,
                    bindings,
                    parameters: RasterConstants::new(&words)?,
                });
            }
            if !uses_secondary {
                middle = self.draws.len()
            }
        }
        let [w, h] = self.extent;
        let color = graph.image(COLOR, ImageDesc::rg32_uint(w, h))?;
        let depth = graph.image(DEPTH, ImageDesc::depth32(w, h))?;
        graph.raster(
            COLOR,
            RasterAttachments {
                colors: &[Attachment {
                    view: graph.image_view(color, 0, 0)?,
                    load: LoadOp::Clear([0.; 4]),
                    store: StoreOp::Store,
                }],
                color_resolves: &[],
                depth: Some(Attachment {
                    view: graph.image_view(depth, 0, 0)?,
                    load: LoadOp::Clear(1.),
                    store: StoreOp::Discard,
                }),
            },
            |pass| {
                if middle > 0 {
                    pass.draw(&self.programs.primary, &self.draws[..middle])?
                }
                if middle < self.draws.len() {
                    pass.draw(&self.programs.secondary, &self.draws[middle..])?
                }
                Ok(())
            },
        )?;
        graph.readback_image(READ, color).map(Some)
    }
    pub fn read<'a>(
        &'a mut self,
        completed: &mut FrameCompletion,
        pass: PassHandle,
    ) -> Result<impl Iterator<Item = FeedbackSample> + 'a, ExecutionError> {
        completed.readback_into(pass, &mut self.pixels)?;
        Ok(self.samples())
    }
    pub fn samples(&self) -> impl Iterator<Item = FeedbackSample> + '_ {
        self.pixels
            .as_chunks::<{ FeedbackSample::BYTES }>()
            .0
            .iter()
            .filter_map(|&p| FeedbackSample::decode(p))
    }
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_fields_do_not_alias_the_empty_value_or_each_other() {
        assert_eq!(FeedbackSample::decode([0; 8]), None);
        assert_eq!(
            FeedbackSample::decode([0xff; 8]),
            Some(FeedbackSample {
                owner: FeedbackTarget::MAX_OWNER,
                mip: 31,
                xy: [65535; 2]
            })
        );
        assert!(FeedbackTarget::new(0, [128; 2], 120, [false; 2]).is_err());
        assert!(FeedbackTarget::new(1 << 27, [128; 2], 120, [false; 2]).is_err());
        assert!(FeedbackTarget::new(4096, [65536 * 120; 2], 120, [false; 2]).is_ok());
        assert!(FeedbackTarget::new(1, [65536 * 120 + 1; 2], 120, [false; 2]).is_err());
    }
}
