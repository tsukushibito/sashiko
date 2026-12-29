use super::VirtualShadowPrograms;
use crate::core::{
    capacity::Preparation,
    graph::{
        Attachment, BufferHandle, Graph, GraphError, ImageDesc, ImageView, LoadOp,
        RasterAttachments, RasterConstants, RasterDraw, SampleCount, StoreOp,
    },
    program::{RasterParameterLayout, RasterProgramDescriptor, ShaderStages},
};
use crate::{
    material::{AlphaMode, GraphMaterial},
    mesh::Mesh,
    passes::{
        pbr::{CoveragePrograms, SHADOW},
        projection,
    },
    pbr::Transform,
};

const PASS: &str = "virtual shadow receivers";
const IMAGE: &str = "virtual shadow receiver depth";

// Fixed-index loads of one 4x4 matrix, 12 inline model words and the
// same two camera controls as the instanced path. The camera fragment
// uses the 48-byte mesh ABI, material UBO, base-color texture and sampler.
pub(super) fn camera_depth_layout() -> &'static RasterProgramDescriptor<'static> {
    static DESC: RasterProgramDescriptor = RasterProgramDescriptor {
        parameters: RasterParameterLayout {
            size: 56,
            stages: ShaderStages::VERTEX,
        },
        bindings: &[
            projection::LAYOUT,
            SHADOW.bindings[1],
            SHADOW.bindings[2],
            SHADOW.bindings[3],
        ],
        binding_bytes: &[projection::BYTES, SHADOW.binding_bytes[1], 0, 0],
        shaders: crate::core::program::ShaderBinaries::metadata_only(),
        ..SHADOW
    };
    &DESC
}

pub(super) const MODELS: usize = 1024;
pub(super) const MODEL_BYTES: u64 = (MODELS * 3 * 16) as u64;

pub(super) fn instances_layout() -> &'static RasterProgramDescriptor<'static> {
    use crate::core::program::{BindingLayout, BindingType};
    static DESC: RasterProgramDescriptor = RasterProgramDescriptor {
        parameters: RasterParameterLayout {
            size: 12,
            stages: ShaderStages::VERTEX,
        },
        bindings: &[
            projection::LAYOUT,
            SHADOW.bindings[1],
            BindingLayout {
                group: 0,
                binding: 2,
                kind: BindingType::StorageRead,
                min_size: MODEL_BYTES,
                stages: ShaderStages::VERTEX,
            },
            SHADOW.bindings[2],
            SHADOW.bindings[3],
        ],
        binding_bytes: &[
            projection::BYTES,
            SHADOW.binding_bytes[1],
            MODEL_BYTES,
            0,
            0,
        ],
        shaders: crate::core::program::ShaderBinaries::metadata_only(),
        ..SHADOW
    };
    &DESC
}

/// A graph-local receiver with its prepared material projection.
pub struct ReceiverDraw {
    pub(super) draw: RasterDraw,
    pub(super) program: crate::core::program::ManagedRasterProgram,
}

impl VirtualShadowPrograms {
    pub fn reserve_camera_depth(
        &self,
        prep: &mut Preparation,
        extent: [u32; 2],
        max_draws: usize,
    ) -> Result<(), GraphError> {
        projection::reserve(prep)?;
        self.receivers.reserve(prep, max_draws)?;
        prep.reserve_raster_pass(PASS, SampleCount::X1, |pass| {
            pass.transient_attachment(IMAGE, ImageDesc::depth32(extent[0], extent[1]))?;
            pass.draws(&self.camera_depth, max_draws)
        })
    }

    pub fn bind_receiver(
        &self,
        graph: &mut Graph,
        camera: BufferHandle,
        mesh: Mesh,
        transform: Transform,
        material: GraphMaterial,
    ) -> Result<Option<ReceiverDraw>, GraphError> {
        if material.alpha_mode() == AlphaMode::Blend {
            return Ok(None);
        }
        if mesh.vertex_stride != material.vertex_stride() {
            return Err(GraphError::invalid_input(
                "virtual shadow receivers require the PBR vertex stream",
            ));
        }
        let program = self.receivers.select(&self.camera_depth, material)?;
        let bindings =
            CoveragePrograms::bind(graph, program, material, &[projection::binding(camera)])?;
        let mut words = [0; 14];
        words[..12].copy_from_slice(transform.model_key().as_flattened());
        words[12..].copy_from_slice(&transform.camera_depth_controls());
        Ok(Some(ReceiverDraw {
            program: program.clone(),
            draw: RasterDraw {
                vertices: mesh.vertices,
                indices: mesh.indices,
                first_index: mesh.first_index,
                index_count: mesh.index_count,
                instance_count: 1,
                secondary_vertices: None,
                bindings: Some(bindings),
                parameters: RasterConstants::new(&words)?,
            },
        }))
    }
}

impl VirtualShadowPrograms {
    /// Render current opaque and masked receivers at the camera's native extent.
    pub fn draw_camera_depth(
        &self,
        graph: &mut Graph,
        extent: [u32; 2],
        draws: &[ReceiverDraw],
    ) -> Result<ImageView, GraphError> {
        let image = graph.image(IMAGE, ImageDesc::depth32(extent[0], extent[1]))?;
        let view = graph.image_view(image, 0, 0)?;
        graph.raster(
            PASS,
            RasterAttachments {
                colors: &[],
                color_resolves: &[],
                depth: Some(Attachment {
                    view,
                    load: LoadOp::Clear(1.),
                    store: StoreOp::Store,
                }),
            },
            |pass| {
                for group in draws.chunk_by(|a, b| a.program.same(&b.program)) {
                    pass.draw(&group[0].program, group.iter().map(|r| r.draw))?;
                }
                Ok(())
            },
        )?;
        Ok(view)
    }
}
