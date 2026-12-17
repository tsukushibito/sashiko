//! GPU selection for the standard Forward+ camera. The CPU has already
//! rejected out-of-frustum objects. Shadows keep their own unfiltered input.
mod history;
mod record;
#[cfg(test)]
mod tests;
use crate::{
    passes::pbr::{
        PbrShaderAssets,
        occlusion::{GROUP, MAX_GROUPS, Programs, RECORD, RESULT, VIEW},
    },
    pbr::{
        Bounds, Draw, IndexedDraw, SceneLimits,
        instances::{InstanceBuffer, InstanceTier, PAGE_RECORDS, TRANSFORM_BYTES},
    },
    techniques::CharacterDraw,
};
pub(crate) use history::{History, Projection, Targets, Updates};
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation},
    graph::{
        BufferDesc, GraphError, ImageDesc, IndexedIndirectArgs, IndexedIndirectTemplate,
        IndexedInstanceBatch,
    },
    program::ManagedProgram,
};

const BOXES: &str = "camera bounds";
const HEADS: &str = "camera batch starts";
const CAMERA: &str = "occlusion view";
const EARLY: &str = "occlusion_early";
const RETEST: &str = "occlusion_retest";
const FLAGS: &str = "camera visibility";
const TRANSFORMS: &str = "visible transforms";
const COUNTS: &str = "visible counts";
const PACK: &str = "occlusion_pack";
const ENCODE: &str = "occlusion_encode";
const REDUCE: [&str; 2] = ["occlusion_depth_4", "occlusion_depth_16"];

pub(crate) struct Frame<'a> {
    pub work: &'a mut Workspace,
    pub targets: Targets,
}

#[derive(Clone, Copy)]
pub(crate) struct Geometry<'a> {
    pub draws: &'a [Draw],
    pub actors: &'a [CharacterDraw],
    pub transforms: Option<InstanceBuffer>,
    pub args: &'a [IndexedIndirectArgs],
    pub recovered: &'a [IndexedIndirectArgs],
}

pub(crate) struct Workspace {
    #[cfg(any(test, feature = "quality-capture"))]
    pub capture: Option<(sashiko_renderer_core::graph::BufferHandle, usize)>,
    pub preparation: Preparation,
    pub levels: [ImageDesc; 2],
    pub bounds: Vec<Option<Bounds>>,
    pub character_bounds: Vec<Option<Bounds>>,
    programs: Programs,
    records_per_page: usize,
    capacity: usize,
    boxes: Vec<[u8; RECORD]>,
    heads: Vec<[u8; 4]>,
    batch: IndexedInstanceBatch,
    args: Vec<IndexedIndirectArgs>,
    draws: Vec<Draw>,
    actors: Vec<CharacterDraw>,
}

impl Workspace {
    pub(crate) fn new(
        assets: &PbrShaderAssets,
        limits: SceneLimits,
        extent: [u32; 2],
    ) -> Result<Self, GraphError> {
        let n = limits.max_draws.max(1);
        if n > GROUP * MAX_GROUPS as usize {
            return Err(GraphError::invalid_input(
                "two-pass camera exceeds the buffer grid limit",
            ));
        }
        let capacity = n.next_multiple_of(GROUP);
        let records_per_page =
            InstanceTier::for_limit(limits.max_transforms)?.map_or(GROUP, InstanceTier::records);
        let programs = Programs::new(assets)?;
        // A dynamic-resolution camera keeps two fixed registrations. At lower
        // resolutions the reduction replicates edge texels into the unused area.
        let levels = crate::world::depth_levels(extent);
        let mut preparation = Preparation::new(limits.frames_in_flight);
        for (i, level) in levels.iter().enumerate() {
            preparation.reserve_transient_image(history::NAMES[i], *level)?;
            preparation.reserve_dispatch(REDUCE[i], &programs.pyramid[i])?;
        }
        // The retest emits two lists addressing the same compacted records.
        // One shades all survivors, the other only repairs incomplete depth.
        let [templates, commands] = IndexedInstanceBatch::required_buffers(2 * capacity)?;
        for (size, count) in [
            (capacity * RECORD, 1),
            (capacity * 4, 1),
            (VIEW, 2),
            (capacity * RESULT, 2),
            (2 * capacity * 4, 2),
            (
                capacity.next_multiple_of(records_per_page) * TRANSFORM_BYTES,
                2,
            ),
            (templates.size as usize, 2),
            (commands.size as usize, 2),
        ] {
            preparation.reserve_buffer(BufferDesc { size: size as u64 }, count)?;
        }
        for (name, test) in [(EARLY, &programs.early), (RETEST, &programs.retest)] {
            preparation.reserve_dispatch(name, test)?;
            preparation.reserve_dispatch(PACK, &programs.pack)?;
            preparation.reserve_dispatch(ENCODE, &ManagedProgram::indexed_indirect_encoder())?;
        }
        // Two input uploads. Each phase uploads a projection and templates,
        // then supplies one indirect range per draw (two on the retest).
        preparation.add_graph_requirements(GraphRequirements {
            resources: 2 + 2 * 6,
            initial_ranges: 2,
            passes: 2 + 2 * 2,
            accesses: 6 + 3 * n,
            upload_bytes: capacity * (RECORD + 4) + 2 * (VIEW + templates.size as usize),
            name_bytes: 2
                * (BOXES.len()
                    + HEADS.len()
                    + 2 * CAMERA.len()
                    + FLAGS.len()
                    + TRANSFORMS.len()
                    + COUNTS.len()
                    + "indirect templatesindirect argumentsupload indirect templates".len()),
            ..Default::default()
        })?;
        Ok(Self {
            #[cfg(any(test, feature = "quality-capture"))]
            capture: None,
            preparation,
            levels,
            programs,
            records_per_page,
            capacity,
            bounds: Vec::with_capacity(n),
            character_bounds: Vec::with_capacity(limits.max_character_draws),
            boxes: Vec::with_capacity(capacity),
            heads: Vec::with_capacity(capacity),
            batch: IndexedInstanceBatch::new(2 * capacity)?,
            args: Vec::with_capacity(2 * n),
            draws: Vec::with_capacity(n),
            actors: Vec::with_capacity(limits.max_character_draws),
        })
    }

    pub(crate) fn clear_bounds(&mut self) {
        #[cfg(any(test, feature = "quality-capture"))]
        {
            self.capture = None;
        }
        self.bounds.clear();
        self.character_bounds.clear();
    }

    // The small shader tier binds only 64 records, but the common draw ABI
    // uses 1024-based page numbers. No run crosses a workgroup or page.
    fn transform(&self, at: usize) -> u32 {
        (at / self.records_per_page) as u32 * PAGE_RECORDS + (at % self.records_per_page) as u32
    }

    fn append_templates(&mut self) -> Result<(), GraphError> {
        let mut push = |geometry: IndexedDraw, instances| {
            self.batch.push(
                geometry.vertices,
                geometry.indices,
                IndexedIndirectTemplate {
                    first_index: geometry.first_index,
                    index_count: geometry.index_count,
                },
                instances,
            )
        };
        for &draw in &self.draws {
            match draw {
                Draw::Instanced {
                    geometry,
                    instance_count,
                    ..
                } => push(geometry, instance_count)?,
                Draw::WorldSpaceIndexed(g) | Draw::Lightmapped { geometry: g, .. } => push(g, 1)?,
                _ => unreachable!("standard camera inputs are direct"),
            }
        }
        for actor in &self.actors {
            push(actor.geometry, 1)?;
        }
        Ok(())
    }

    fn prepare(&mut self, geometry: Geometry<'_>) -> Result<(), GraphError> {
        self.boxes.clear();
        self.heads.clear();
        self.draws.clear();
        self.actors.clear();
        self.batch.clear();
        // Bounds were captured before CPU instance merging. Merging preserves
        // order and copies disjoint transform ranges into contiguous runs.
        for &draw in geometry.draws {
            let mut at = self.boxes.len();
            match draw {
                Draw::Instanced {
                    geometry,
                    mut first_transform,
                    mut instance_count,
                } => {
                    while instance_count > 0 {
                        let count = (instance_count as usize).min(GROUP - at % GROUP);
                        self.heads.push((at as u32).to_le_bytes());
                        self.draws.push(Draw::Instanced {
                            geometry,
                            first_transform: self.transform(at),
                            instance_count: count as u32,
                        });
                        for &bounds in &self.bounds[at..at + count] {
                            self.boxes
                                .push(candidate(bounds, at, count, first_transform));
                        }
                        first_transform += count as u32;
                        instance_count -= count as u32;
                        at += count;
                    }
                }
                Draw::WorldSpaceIndexed(_) => {
                    self.heads.push((at as u32).to_le_bytes());
                    self.draws.push(draw);
                    self.boxes.push(candidate(self.bounds[at], at, 1, 0));
                }
                Draw::Lightmapped {
                    geometry,
                    mut surface,
                } => {
                    self.heads.push((at as u32).to_le_bytes());
                    self.boxes.push(candidate(
                        self.bounds[at],
                        at,
                        1,
                        surface.transform.unwrap_or(0),
                    ));
                    surface.transform = surface.transform.map(|_| self.transform(at));
                    self.draws.push(Draw::Lightmapped { geometry, surface });
                }
                _ => unreachable!("standard camera inputs are direct"),
            }
        }
        for (i, actor) in geometry.actors.iter().enumerate() {
            let at = self.boxes.len();
            self.heads.push((at as u32).to_le_bytes());
            self.actors.push(CharacterDraw {
                transform: self.transform(at),
                ..*actor
            });
            self.boxes
                .push(candidate(self.character_bounds[i], at, 1, actor.transform));
        }
        self.boxes
            .resize(self.boxes.len().next_multiple_of(GROUP), [0; RECORD]);
        Ok(())
    }
}

fn candidate(bounds: Option<Bounds>, start: usize, count: usize, transform: u32) -> [u8; RECORD] {
    let mut out = [0; RECORD];
    let mut segment = (start % GROUP) as u32 | (((count - 1) as u32) << 6);
    if let Some(b) = bounds {
        segment |= 1 << 12;
        out[..12].copy_from_slice(b.min().map(f32::to_le_bytes).as_flattened());
        out[16..28].copy_from_slice(b.max().map(f32::to_le_bytes).as_flattened());
    }
    out[12..16].copy_from_slice(&segment.to_le_bytes());
    out[28..].copy_from_slice(&transform.to_le_bytes());
    out
}
