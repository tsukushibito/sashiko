//! Depth-equal object velocities override camera reprojection at visible samples.
//! Store the actual posed stream, independently of application animation timing.
use super::*;
use crate::core::{
    ImageFormat,
    capacity::GraphRequirements,
    graph::{
        Attachment, BufferDesc, BufferHandle, GraphCapacityKind, ImportBuffer, LoadOp,
        RasterAttachments, RasterConstants, RasterDraw, SampleCount, StoreOp,
    },
    program::{
        BindingLayout, BindingType, BlendState, CompareOp, D3D12InlineConstantBinding, DepthState,
        ManagedRasterProgram, RasterParameterLayout, RasterProgramDescriptor, ShaderStages,
        VertexAttribute,
    },
    runtime::{FrameSubmission, Runtime},
};
use crate::{
    PipelineResult,
    material::{AlphaMode, MaterialInstance},
    mesh::{MeshHandle, MeshIndexRange, SkinPoseId},
    passes::pbr::{CoveragePrograms, PbrShaderAssets},
    pbr::{PbrVertex, Transform},
    scene::MotionId,
};
use std::collections::HashMap;

const NAME: &str = "object motion";
const POSE: &str = "motion vertices";
const VIEWS: &str = "motion views";
const MODELS: &str = "motion transforms";
// A uniform page fits in 16 KiB and starts at a multiple of 256 bytes.
// The previous model and correspondence bit travel with each instance.
const PAGE: usize = 64;
const MODEL_BYTES: usize = 7 * 16;
const PAGE_BYTES: usize = PAGE * MODEL_BYTES;

#[derive(Clone)]
pub(super) struct GeometryProgram {
    program: ManagedRasterProgram,
    coverage: CoveragePrograms,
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
            TemporalPrograms::OBJECT_MOTION_MODULES,
            vert,
            frag,
            Some(D3D12InlineConstantBinding {
                register: 7,
                space: 0,
            }),
            &[],
        )?;
        // SAFETY: Reviewed digests only. Both inputs fetch the first float3 of a
        // 48-byte PBR vertex. Camera matrices use fixed indices. The shader
        // clamps the inline base plus instance ID to one initialized 64-record page.
        // The depth-equal fragment only writes the single motion attachment.
        let program = unsafe {
            ManagedRasterProgram::from_trusted_owned_descriptor(RasterProgramDescriptor {
                entry: "main",
                vertex_stride: PbrVertex::STRIDE,
                secondary_vertex_stride: PbrVertex::STRIDE,
                vertex_attributes: &[
                    PbrVertex::ATTRIBUTES[0],
                    VertexAttribute {
                        location: 1,
                        stream: 1,
                        ..PbrVertex::ATTRIBUTES[0]
                    },
                ],
                parameters: RasterParameterLayout {
                    size: 16,
                    stages: ShaderStages::VERTEX,
                },
                color_outputs: &[ImageFormat::Rgba16Float],
                bindings: &[
                    BindingLayout {
                        group: 0,
                        binding: 0,
                        kind: BindingType::Uniform,
                        stages: ShaderStages::VERTEX,
                        min_size: 128,
                    },
                    BindingLayout {
                        group: 0,
                        binding: 1,
                        kind: BindingType::Uniform,
                        stages: ShaderStages::VERTEX,
                        min_size: PAGE_BYTES as u64,
                    },
                ],
                binding_bytes: &[128, PAGE_BYTES as u64],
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
            coverage: Default::default(),
            limit,
            poses: poses.to_vec(),
        })
    }
    pub(super) fn prepare_materials(&mut self, assets: &PbrShaderAssets) -> Result<(), GraphError> {
        // The current and previous position come from the same mesh layout.
        // b1 is the fragment prefix here, so the transform page moves to b2.
        static TEMPLATE: RasterProgramDescriptor = RasterProgramDescriptor {
            entry: "main",
            vertex_stride: PbrVertex::STRIDE,
            secondary_vertex_stride: PbrVertex::STRIDE,
            vertex_attributes: &[
                PbrVertex::ATTRIBUTES[0],
                VertexAttribute {
                    location: 1,
                    stream: 1,
                    ..PbrVertex::ATTRIBUTES[0]
                },
                PbrVertex::ATTRIBUTES[3],
            ],
            parameters: RasterParameterLayout {
                size: 16,
                stages: ShaderStages::VERTEX,
            },
            color_outputs: &[ImageFormat::Rgba16Float],
            bindings: &[
                BindingLayout {
                    group: 0,
                    binding: 0,
                    kind: BindingType::Uniform,
                    stages: ShaderStages::VERTEX,
                    min_size: 128,
                },
                crate::passes::pbr::SHADOW.bindings[1],
                BindingLayout {
                    group: 0,
                    binding: 2,
                    kind: BindingType::Uniform,
                    stages: ShaderStages::VERTEX,
                    min_size: PAGE_BYTES as u64,
                },
            ],
            binding_bytes: &[128, 64, PAGE_BYTES as u64],
            sampling_pairs: &[],
            blend: BlendState::Replace,
            depth: DepthState::Required {
                compare: CompareOp::Equal,
                write: false,
                require_load: true,
            },
            shaders: crate::core::program::ShaderBinaries::metadata_only(),
        };
        self.coverage = CoveragePrograms::prepare(
            assets,
            &TEMPLATE,
            crate::material::MaterialPass::Motion,
            TemporalPrograms::OBJECT_MOTION_MODULES,
        )?;
        Ok(())
    }
    pub(super) fn reserve(&self, p: &mut Preparation) -> Result<(), GraphError> {
        if self.limit == 0 || self.poses.contains(&0) || self.poses.len() > self.limit {
            return Err(GraphError::invalid_input("invalid object motion capacity"));
        }
        let pages = self.limit.div_ceil(PAGE);
        let bytes = pages
            .checked_mul(PAGE_BYTES)
            .ok_or_else(|| GraphError::invalid_input("motion transform capacity overflow"))?;
        p.reserve_buffer(BufferDesc { size: bytes as u64 }, 1)?;
        p.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            upload_bytes: bytes,
            name_bytes: 2 * MODELS.len(),
            ..Default::default()
        })?;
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
        self.coverage.reserve(p, self.limit)?;
        if self.coverage.widest().is_some() {
            // The widest projection budgets all draw operands. Unprojected
            // objects reuse just one range per page, within the same draws.
            p.add_working_set(crate::core::capacity::WorkingSet {
                raster: &[crate::core::program::RasterPipelineRequest {
                    binding_sets: Some(pages),
                    ..self.program.clone().into()
                }],
                ..Default::default()
            })?;
        }
        p.reserve_raster_pass(NAME, SampleCount::X1, |pass| {
            pass.attachment()?;
            pass.attachment()?;
            if let Some(widest) = self.coverage.widest() {
                // Per-object opacity can require a distinct binding set.
                pass.draws(widest, self.limit)
            } else {
                pass.draws_sharing_bindings(&self.program, self.limit, pages)
            }
        })?;
        for &count in &self.poses {
            p.reserve_buffer(
                BufferDesc {
                    size: u64::from(count) * u64::from(PbrVertex::STRIDE),
                },
                2,
            )?;
            p.add_graph_requirements(GraphRequirements::imports(POSE, 2, 1)?)?;
            p.reserve_copy(POSE)?;
            p.add_graph_requirements(GraphRequirements {
                upload_bytes: (count as usize)
                    .checked_mul(PbrVertex::STRIDE as usize)
                    .ok_or_else(|| GraphError::invalid_input("motion upload too large"))?,
                ..Default::default()
            })?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum MotionRange {
    Exact(Option<MeshIndexRange>),
    Rigid(MotionId),
}

#[derive(Clone, Copy)]
struct Sample {
    mesh: MeshHandle,
    revision: Option<u64>,
    range: MotionRange,
    pose: Option<SkinPoseId>,
    model: Transform,
}

impl Sample {
    fn capture(
        o: &crate::scene::RenderObject,
        id: MotionId,
        revision: Option<u64>,
    ) -> (MotionId, Self) {
        // Every visible range gets its own velocity draw, but the ranges
        // of one rigid object can all refer to a stable previous model.
        // A previous whole draw or another group may have used the same
        // numeric ID. Keep the group identity in the correspondence test.
        let (previous, range) = match o.surface.rigid_group(id) {
            Some(root) if o.pose.is_none() => (root, MotionRange::Rigid(root)),
            _ => (id, MotionRange::Exact(o.index_range)),
        };
        (
            previous,
            Self {
                mesh: o.mesh,
                revision,
                range,
                pose: o.pose,
                model: o.transform,
            },
        )
    }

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
    variants: Vec<ManagedRasterProgram>,
    models: Vec<[[u8; 4]; 28]>,
    previous: HashMap<MotionId, Sample>,
    current: HashMap<MotionId, Sample>,
    slots: Vec<PoseSlot>,
}

impl GeometryHistory {
    pub(super) fn new(p: &GeometryProgram) -> Self {
        Self {
            draws: Vec::with_capacity(p.limit),
            variants: Vec::with_capacity(if p.coverage.widest().is_some() {
                p.limit
            } else {
                0
            }),
            models: Vec::with_capacity(p.limit.next_multiple_of(PAGE)),
            previous: HashMap::with_capacity(p.limit),
            current: HashMap::with_capacity(p.limit),
            slots: p
                .poses
                .iter()
                .map(|&n| PoseSlot {
                    size: u64::from(n) * u64::from(PbrVertex::STRIDE),
                    cpu: std::array::from_fn(|_| vec![0; n as usize * PbrVertex::STRIDE as usize]),
                    ..Default::default()
                })
                .collect(),
        }
    }

    pub(super) fn begin(&mut self) {
        self.draws.clear();
        self.variants.clear();
        self.models.clear();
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
        sources: MotionSources<'_>,
        views: (ViewInput, Option<ViewInput>),
        depth: ImageHandle,
        velocity: ImageHandle,
    ) -> Result<(), GraphError> {
        let scene = sources.geometry;
        let (view, last) = views;
        let mut objects = scene
            .objects
            .iter()
            .filter(|o| o.camera_visible)
            .filter_map(|o| o.motion.map(|id| (o, id)))
            .peekable();
        if objects.peek().is_none() {
            return Ok(());
        }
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
        let models = g.buffer(
            MODELS,
            BufferDesc {
                size: (p.limit.div_ceil(PAGE) * PAGE_BYTES) as u64,
            },
        )?;
        let mut bindings = None;
        for (o, id) in objects {
            let material = scene.materials.get(o.material)?;
            if material.alpha_mode() == AlphaMode::Blend {
                continue;
            }
            let projected = if matches!(material,MaterialInstance::Pbr(m) if m.graph_instance().is_some())
            {
                // The camera can cull an object before resolving any of its maps.
                let Some(m) = sources
                    .pipeline
                    .and_then(|p| p.resolved_material(o.material))
                else {
                    continue;
                };
                Some(m)
            } else {
                None
            };
            if self.current.len() >= p.limit {
                return Err(GraphError::capacity_error(
                    GraphCapacityKind::Draws,
                    p.limit,
                    Some(p.limit + 1),
                ));
            }
            let mesh = o.import_mesh(g, scene.streams)?;
            if mesh.vertex_stride != projected.map_or(PbrVertex::STRIDE, |m| m.vertex_stride())
                || o.pose.is_some() && mesh.vertex_stride != PbrVertex::STRIDE
            {
                return Err(GraphError::invalid_input(
                    "object motion requires PBR vertices",
                ));
            }
            let (previous_id, sample) =
                Sample::capture(o, id, scene.streams.meshes().resident_revision(o.mesh));
            if self.current.insert(id, sample).is_some() {
                return Err(GraphError::invalid_input("duplicate motion id"));
            }
            let previous = match o.pose {
                Some(key) => self.pose(
                    g,
                    key,
                    mesh.vertices,
                    scene.streams.meshes().cpu_pose_bytes(key),
                )?,
                None => Some(mesh.vertices),
            };
            let prior = self
                .previous
                .get(&previous_id)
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
            words[27] = o.transform.shadow_controls();
            let index = self.models.len();
            let first = index % PAGE;
            if first == 0 {
                bindings = None;
            }
            let geometry = |page| {
                [
                    Binding {
                        group: 0,
                        binding: 0,
                        resource: BindingResource::Buffer {
                            buffer: camera,
                            offset: 0,
                            size: 128,
                        },
                    },
                    Binding {
                        group: 0,
                        binding: page,
                        resource: BindingResource::Buffer {
                            buffer: models,
                            offset: ((index - first) * MODEL_BYTES) as u64,
                            size: PAGE_BYTES as u64,
                        },
                    },
                ]
            };
            let (program, set) = if let Some(m) = projected {
                let program = p.coverage.select(&p.program, m)?;
                (
                    program,
                    Some(CoveragePrograms::bind(g, program, m, &geometry(2))?),
                )
            } else {
                if bindings.is_none() {
                    bindings = Some(g.raster_bindings(&p.program, &geometry(1))?);
                }
                (&p.program, bindings)
            };
            self.models.push(words.map(u32::to_le_bytes));
            let draw = RasterDraw {
                vertices: mesh.vertices,
                indices: mesh.indices,
                first_index: mesh.first_index,
                index_count: mesh.index_count,
                instance_count: 1,
                secondary_vertices: Some(previous.unwrap_or(mesh.vertices)),
                bindings: set,
                parameters: RasterConstants::new(&[first as u32, 0, 0, 0])?,
            };
            append_draw(&mut self.draws, draw);
            if self.variants.capacity() != 0 && self.variants.len() < self.draws.len() {
                self.variants.push(program.clone());
            }
        }
        if !self.draws.is_empty() {
            self.models
                .resize(self.models.len().next_multiple_of(PAGE), [[0; 4]; 28]);
            g.upload_buffer(MODELS, models, 0, self.models.as_flattened().as_flattened())?;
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
                |pass| {
                    if self.variants.is_empty() {
                        return pass.draw(&p.program, self.draws.iter().copied());
                    }
                    let mut start = 0;
                    for group in self.variants.chunk_by(|a, b| a.same(b)) {
                        let end = start + group.len();
                        pass.draw(&group[0], self.draws[start..end].iter().copied())?;
                        start = end;
                    }
                    Ok(())
                },
            )?;
        }
        Ok(())
    }
}

// Keep depth-equal draw order. Never merge across a page, submesh or
// previous pose stream, even if the current vertex data is shared.
fn append_draw(draws: &mut Vec<RasterDraw>, draw: RasterDraw) {
    if let Some(last) = draws.last_mut()
        && last.bindings == draw.bindings
        && last.vertices == draw.vertices
        && last.indices == draw.indices
        && last.first_index == draw.first_index
        && last.index_count == draw.index_count
        && last.secondary_vertices == draw.secondary_vertices
    {
        last.instance_count += 1;
    } else {
        draws.push(draw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::graph::GraphPool;

    #[test]
    fn rigid_clipping_can_share_a_prior_model_but_never_a_stale_revision() {
        use crate::{
            material::{Materials, graph::Material},
            mesh::{JointWeights, MeshCapacity, MeshData, Meshes},
            scene::{RenderObject, RigidMotion},
        };
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 0,
        })
        .unwrap();
        let v = PbrVertex::new([0.; 3], [0., 1., 0.], [1., 0., 0., 1.], [0.; 2]).unwrap();
        let weights = JointWeights {
            joints: [0; 4],
            weights: [1., 0., 0., 0.],
        };
        let mesh = meshes
            .create(
                MeshData::skinned_surface(&[v; 6], &[0, 1, 2, 3, 4, 5], 1, &[weights; 6]).unwrap(),
            )
            .unwrap();
        let mat = Materials::default()
            .create_pbr(Material::dielectric(), &[])
            .unwrap();
        let root = MotionId {
            instance: 11,
            generation: 4,
        };
        let whole = RenderObject::new(mesh, mat);
        let a = whole.with_index_range(0..3).unwrap();
        let b = whole.with_index_range(3..6).unwrap();
        let (_, exact) = Sample::capture(&a, root, Some(7));
        assert!(!Sample::capture(&b, root, Some(7)).1.matches(&exact));
        let group = RigidMotion::new(root);
        let a = group.part(a, 0).unwrap();
        let b = group.part(b, 1).unwrap();
        let capture = |o: &RenderObject, revision| Sample::capture(o, o.motion.unwrap(), revision);
        assert_eq!(a.motion, Some(root));
        assert_eq!(
            b.motion,
            Some(MotionId {
                instance: 12,
                ..root
            })
        );
        let (_, prior) = capture(&a, Some(7));
        let (id, range) = capture(&b, Some(7));
        assert_eq!(id, root);
        assert!(range.matches(&prior));
        for revision in [Some(8), None] {
            assert!(!capture(&b, revision).1.matches(&prior));
        }
        assert!(!range.matches(&capture(&whole.with_motion(root), Some(7)).1));
        let reassigned = b.with_motion(root);
        assert!(!range.matches(&capture(&reassigned, Some(7)).1));
        // The first range of another tree could use a previous part's ID.
        for other in [
            b.motion.unwrap(),
            MotionId {
                generation: 5,
                ..root
            },
        ] {
            let next = RigidMotion::new(other).part(whole, 0).unwrap();
            assert!(!range.matches(&capture(&next, Some(7)).1));
        }
        let overflow = RigidMotion::new(MotionId {
            instance: u64::MAX,
            ..root
        });
        assert!(overflow.part(whole, 1).is_err());
        let mut posed = b;
        posed.pose = Some(meshes.create_pose(mesh).unwrap());
        assert!(group.part(posed, 1).is_err());
        let (current, other) = capture(&posed, Some(7));
        assert_eq!(current, b.motion.unwrap());
        assert!(!other.matches(&prior));
    }

    #[test]
    fn batches_only_adjacent_matching_pose_streams_and_index_ranges() {
        let mut pool = GraphPool::new(Default::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        let mut buffer = || graph.buffer("stream", BufferDesc { size: 144 }).unwrap();
        let vertices = buffer();
        let indices = buffer();
        let previous = buffer();
        let first = RasterDraw {
            vertices,
            indices,
            first_index: 0,
            index_count: 3,
            instance_count: 1,
            secondary_vertices: Some(vertices),
            bindings: None,
            parameters: RasterConstants::new(&[0; 4]).unwrap(),
        };
        let mut draws = Vec::with_capacity(4);
        for (offset, draw) in [
            first,
            first,
            RasterDraw {
                secondary_vertices: Some(previous),
                ..first
            },
            RasterDraw {
                first_index: 3,
                ..first
            },
            first,
        ]
        .into_iter()
        .enumerate()
        {
            append_draw(
                &mut draws,
                RasterDraw {
                    parameters: RasterConstants::new(&[offset as u32, 0, 0, 0]).unwrap(),
                    ..draw
                },
            );
        }
        assert_eq!(draws.len(), 4);
        assert_eq!(draws[0].instance_count, 2);
        assert_eq!(draws[0].parameters.words()[0], 0);
        assert_eq!(draws[1].parameters.words()[0], 2);
        assert_eq!(draws[2].first_index, 3);
        assert_eq!(draws[3].instance_count, 1);
    }
}
