//! Depth-equal object velocities override camera reprojection at visible samples.
//! Store the actual posed stream, independently of application animation timing.
use super::*;
use crate::{
    mesh::{MeshHandle, SkinPoseId},
    pbr::{AlphaMode, Transform},
    pipeline::{MeshIndexRange, PipelineResult, SceneInput},
};
use sashiko_renderer_core::{
    ImageFormat,
    capacity::GraphRequirements,
    graph::{
        Attachment, BufferDesc, BufferHandle, GraphCapacityKind, ImportBuffer, LoadOp,
        RasterAttachments, RasterConstants, RasterDraw, SampleCount, StoreOp,
    },
    program::{
        BindingLayout, BindingType, BlendState, CompareOp, D3D12InlineConstantBinding, DepthState,
        ManagedRasterProgram, RasterParameterLayout, RasterProgramDescriptor, ShaderStages,
        VertexAttribute, VertexFormat,
    },
    runtime::{FrameSubmission, Runtime},
};
use std::collections::HashMap;

const NAME: &str = "object motion";
const POSE: &str = "motion vertices";
const VIEWS: &str = "motion views";

/// Unique for each drawn object. Bump generation on respawn or teleport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MotionId {
    pub instance: u64,
    pub generation: u32,
}

#[derive(Clone)]
pub(super) struct GeometryProgram {
    program: ManagedRasterProgram,
    limit: usize,
    poses: Vec<u32>,
}

impl GeometryProgram {
    pub(super) fn import(
        format: ShaderFormat,
        vert: &[u8],
        frag: &[u8],
        limit: usize,
        poses: &[u32],
    ) -> Result<Self, ShaderImportError> {
        let shaders = crate::shader_assets::raster(
            format,
            ("object_motion.vert", "object_motion.frag"),
            vert,
            frag,
            Some(D3D12InlineConstantBinding {
                register: 7,
                space: 0,
            }),
            &[],
        )?;
        // SAFETY: Reviewed digests only. Both inputs fetch the first float3 of a
        // 48-byte PBR vertex. Two matrices and 28 inline words use fixed indices.
        // The depth-equal fragment only writes the single motion attachment.
        let program = unsafe {
            ManagedRasterProgram::from_trusted_owned_descriptor(RasterProgramDescriptor {
                entry: "main",
                vertex_stride: 48,
                secondary_vertex_stride: 48,
                vertex_attributes: &[
                    VertexAttribute {
                        location: 0,
                        stream: 0,
                        format: VertexFormat::Float32x3,
                        offset: 0,
                    },
                    VertexAttribute {
                        location: 1,
                        stream: 1,
                        format: VertexFormat::Float32x3,
                        offset: 0,
                    },
                ],
                parameters: RasterParameterLayout {
                    size: 112,
                    stages: ShaderStages::VERTEX,
                },
                color_outputs: &[ImageFormat::Rgba16Float],
                bindings: &[BindingLayout {
                    group: 0,
                    binding: 0,
                    kind: BindingType::Uniform,
                    stages: ShaderStages::VERTEX,
                    min_size: 128,
                }],
                binding_bytes: &[128],
                sampling_pairs: &[],
                blend: BlendState::Replace,
                depth: DepthState::Required {
                    compare: CompareOp::Equal,
                    write: false,
                    require_load: true,
                },
                shaders,
            })?
        };
        Ok(Self {
            program,
            limit,
            poses: poses.to_vec(),
        })
    }
    pub(super) fn reserve(&self, p: &mut Preparation) -> Result<(), GraphError> {
        if self.limit == 0 || self.poses.contains(&0) || self.poses.len() > self.limit {
            return Err(GraphError::invalid_input("invalid object motion capacity"));
        }
        p.reserve_buffer(BufferDesc { size: 128 }, 1)?;
        p.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1usize
                .checked_add(self.limit)
                .ok_or_else(|| GraphError::invalid_input("motion capacity overflow"))?,
            upload_bytes: 128,
            name_bytes: 2 * VIEWS.len(),
            ..Default::default()
        })?;
        for _ in 0..2 {
            p.add_graph_requirements(GraphRequirements::imports(POSE, self.limit, 1)?)?;
        }
        p.reserve_raster_pass(NAME, SampleCount::X1, |pass| {
            pass.attachment()?;
            pass.attachment()?;
            pass.draws_sharing_bindings(&self.program, self.limit, 1)
        })?;
        for &count in &self.poses {
            p.reserve_buffer(
                BufferDesc {
                    size: u64::from(count) * 48,
                },
                2,
            )?;
            p.add_graph_requirements(GraphRequirements::imports(POSE, 2, 1)?)?;
            p.reserve_copy(POSE)?;
            p.add_graph_requirements(GraphRequirements {
                upload_bytes: (count as usize)
                    .checked_mul(48)
                    .ok_or_else(|| GraphError::invalid_input("motion upload too large"))?,
                ..Default::default()
            })?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Sample {
    mesh: MeshHandle,
    revision: Option<u64>,
    range: Option<MeshIndexRange>,
    pose: Option<SkinPoseId>,
    model: Transform,
}

impl Sample {
    fn matches(self, last: &Self) -> bool {
        self.mesh == last.mesh
            && self.revision.is_some()
            && self.revision == last.revision
            && self.range == last.range
            && self.pose == last.pose
    }
}

#[derive(Default)]
struct PoseSlot {
    size: u64,
    storage: [Option<ImportBuffer>; 2],
    last: usize,
    pose: Option<SkinPoseId>,
    cpu: [Vec<u8>; 2],
    was_cpu: bool,
    pending: Option<(SkinPoseId, Option<BufferHandle>)>,
    previous: Option<BufferHandle>,
}

#[derive(Default)]
pub(super) struct GeometryHistory {
    draws: Vec<RasterDraw>,
    previous: HashMap<MotionId, Sample>,
    current: HashMap<MotionId, Sample>,
    slots: Vec<PoseSlot>,
}

impl GeometryHistory {
    pub(super) fn new(p: &GeometryProgram) -> Self {
        Self {
            draws: Vec::with_capacity(p.limit),
            previous: HashMap::with_capacity(p.limit),
            current: HashMap::with_capacity(p.limit),
            slots: p
                .poses
                .iter()
                .map(|&n| PoseSlot {
                    size: u64::from(n) * 48,
                    cpu: std::array::from_fn(|_| vec![0; n as usize * 48]),
                    ..Default::default()
                })
                .collect(),
        }
    }

    pub(super) fn begin(&mut self) {
        self.draws.clear();
        self.current.clear();
        for s in &mut self.slots {
            s.pending = None;
            s.previous = None;
        }
    }

    pub(super) fn accept(&mut self, submission: &FrameSubmission) -> PipelineResult<()> {
        for slot in &mut self.slots {
            slot.pose = None;
            if let Some((id, handle)) = slot.pending.take() {
                let next = 1 - slot.last;
                slot.was_cpu = handle.is_none();
                if let Some(buffer) = handle {
                    slot.storage[next] = Some(submission.export_buffer(buffer)?);
                }
                slot.last = next;
                slot.pose = Some(id);
            }
        }
        std::mem::swap(&mut self.current, &mut self.previous);
        Ok(())
    }

    pub(super) fn close(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.previous.clear();
        for s in &mut self.slots {
            s.pose = None;
            for buffer in &mut s.storage {
                if let Some(b) = buffer {
                    rt.delete(b.key())?;
                    *buffer = None;
                }
            }
        }
        Ok(())
    }

    fn pose(
        &mut self,
        g: &mut Graph,
        id: SkinPoseId,
        vertices: BufferHandle,
        cpu: Option<&[u8]>,
    ) -> Result<Option<BufferHandle>, GraphError> {
        if let Some(s) = self
            .slots
            .iter()
            .find(|s| s.pending.is_some_and(|p| p.0 == id))
        {
            return Ok(s.previous);
        }
        let desc = g.buffer_desc(vertices)?;
        let capacity = self.slots.len();
        let slot = self
            .slots
            .iter_mut()
            .filter(|s| s.pending.is_none() && s.size == desc.size)
            .min_by_key(|s| s.pose != Some(id))
            .ok_or_else(|| {
                GraphError::capacity_error(
                    GraphCapacityKind::InputRecords("motion pose sizes"),
                    capacity,
                    None,
                )
            })?;
        // A persistent copy of a CPU upload would retain its originating
        // Graph through index provenance. Keep those bytes in the prepared
        // per-view ring instead. Compute skinning stays GPU resident.
        if let Some(bytes) = cpu {
            slot.cpu[1 - slot.last].copy_from_slice(bytes);
            slot.pending = Some((id, None));
            if slot.pose == Some(id) && slot.was_cpu {
                let previous = g.buffer(POSE, desc)?;
                g.upload_buffer(POSE, previous, 0, &slot.cpu[slot.last])?;
                slot.previous = Some(previous);
            }
            return Ok(slot.previous);
        }
        if let Some(old) = slot.storage[slot.last]
            .as_ref()
            .filter(|_| !slot.was_cpu && slot.pose == Some(id))
        {
            slot.previous = Some(g.import_buffer(POSE, old)?);
        }
        let next = match &slot.storage[1 - slot.last] {
            Some(b) => g.import_buffer(POSE, b)?,
            None => g.buffer(POSE, desc)?,
        };
        g.copy_buffer(POSE, vertices, 0, next, 0, desc.size)?;
        g.export_buffer(next)?;
        slot.pending = Some((id, Some(next)));
        Ok(slot.previous)
    }

    pub(super) fn record(
        &mut self,
        g: &mut Graph,
        p: &GeometryProgram,
        scene: SceneInput<'_>,
        views: (ViewInput, Option<ViewInput>),
        depth: ImageHandle,
        velocity: ImageHandle,
    ) -> Result<(), GraphError> {
        let (view, last) = views;
        let desc = g.image_desc(velocity)?;
        let camera = g.buffer(VIEWS, BufferDesc { size: 128 })?;
        let matrices = [
            view.clip_from_world(),
            last.unwrap_or(view).clip_from_world(),
        ];
        let bytes = matrices.map(|m| m.map(|row| row.map(f32::to_le_bytes)));
        g.upload_buffer(
            VIEWS,
            camera,
            0,
            bytes.as_flattened().as_flattened().as_flattened(),
        )?;
        let bindings = g.raster_bindings(
            &p.program,
            &[Binding {
                group: 0,
                binding: 0,
                resource: BindingResource::Buffer {
                    buffer: camera,
                    offset: 0,
                    size: 128,
                },
            }],
        )?;
        for o in scene.objects.iter().filter(|o| o.camera_visible) {
            let Some(id) = o.motion else { continue };
            if scene.materials.get(o.material)?.alpha_mode() == AlphaMode::Blend {
                continue;
            }
            if self.current.len() >= p.limit {
                return Err(GraphError::capacity_error(
                    GraphCapacityKind::Draws,
                    p.limit,
                    Some(p.limit + 1),
                ));
            }
            let mesh = scene.import_mesh(g, o)?;
            if mesh.vertex_stride != 48 {
                return Err(GraphError::invalid_input(
                    "object motion requires PBR vertices",
                ));
            }
            let sample = Sample {
                mesh: o.mesh,
                revision: scene.meshes.resident_revision(o.mesh),
                range: o.index_range,
                pose: o.pose,
                model: o.transform,
            };
            if self.current.insert(id, sample).is_some() {
                return Err(GraphError::invalid_input("duplicate motion id"));
            }
            let previous = match o.pose {
                Some(key) => self.pose(g, key, mesh.vertices, scene.meshes.cpu_pose_bytes(key))?,
                None => Some(mesh.vertices),
            };
            let prior = self
                .previous
                .get(&id)
                .filter(|old| last.is_some() && previous.is_some() && sample.matches(old));
            let mut words = [0; 28];
            words[..12].copy_from_slice(o.transform.model_key().as_flattened());
            words[12..24]
                .copy_from_slice(prior.unwrap_or(&sample).model.model_key().as_flattened());
            words[24..].copy_from_slice(
                &[
                    desc.width as f32,
                    desc.height as f32,
                    u32::from(prior.is_some()) as f32,
                    0.,
                ]
                .map(f32::to_bits),
            );
            self.draws.push(RasterDraw {
                vertices: mesh.vertices,
                indices: mesh.indices,
                first_index: mesh.first_index,
                index_count: mesh.index_count,
                instance_count: 1,
                secondary_vertices: Some(previous.unwrap_or(mesh.vertices)),
                bindings: Some(bindings),
                parameters: RasterConstants::new(&words)?,
            });
        }
        if !self.draws.is_empty() {
            g.raster(
                NAME,
                RasterAttachments {
                    colors: &[Attachment {
                        view: g.image_view(velocity, 0, 0)?,
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    }],
                    color_resolves: &[],
                    depth: Some(Attachment {
                        view: g.image_view(depth, 0, 0)?,
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    }),
                },
                |pass| pass.draw(&p.program, self.draws.iter().copied()),
            )?;
        }
        Ok(())
    }
}
