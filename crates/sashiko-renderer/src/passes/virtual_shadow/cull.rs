use super::programs::CasterPrograms;
use super::{AssignedPages, CAMERA_BYTES, LEVELS, PageRequests, SLOT_BYTES, layout};
use sashiko_renderer_core::program::{
    BindingType::{StorageRead, StorageWrite, Uniform},
    ManagedProgram,
};
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation},
    graph::{Binding, BindingResource, BufferDesc, BufferHandle, Graph, GraphError},
    program::{ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups},
};

pub(super) const WIDTH: usize = 32;
const LANES: usize = 64;
const BOUNDS: &str = "virtual shadow caster bounds";
const LISTS: &str = "dirty shadow pages per caster";
const COUNTS: &str = "virtual shadow caster counts";
const CULL: &str = "compact dirty caster pages";
const GATHER: &str = "gather shadow instance counts";
pub(super) const ENCODE: &str = "encode virtual shadow draws";

// Each entry owns a complete dirty list, and either one command or
// WIDTH commands. Dispatch contracts include the full padded record.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub width: usize,
    pub rect: usize,
    pub list: usize,
    chunk: usize,
    pub cull: &'static ComputeProgramDescriptor<'static>,
    pub gather: &'static ComputeProgramDescriptor<'static>,
}

impl std::fmt::Debug for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Layout")
            .field("width", &self.width)
            .finish_non_exhaustive()
    }
}

impl Layout {
    pub const WHOLE: Self = LayoutOf::<1>::LAYOUT;
    pub const MESHLETS: Self = LayoutOf::<WIDTH>::LAYOUT;

    pub fn commands(self, capacity: usize) -> Result<usize, GraphError> {
        capacity
            .checked_mul(self.width)
            .ok_or_else(|| GraphError::invalid_input("virtual caster capacity overflow"))
    }

    pub fn alignment(self) -> usize {
        LANES / self.width
    }
}

struct LayoutOf<const W: usize>;
impl<const W: usize> LayoutOf<W> {
    const RECT: usize = LEVELS * 16 + if W == 1 { 0 } else { W * (16 + 4) };
    const LIST: usize = if W == 1 { 4096 } else { 8192 };
    // Stay within 32 MiB per descriptor and the portable Vulkan group limit.
    const CHUNK: usize = 32 * 1024 * 1024 / Self::LIST;
    const LAYOUT: Layout = Layout {
        width: W,
        rect: Self::RECT,
        list: Self::LIST,
        chunk: Self::CHUNK,
        cull: &Self::CULL,
        gather: &Self::GATHER,
    };
    // Each group checks owner levels before indexing the eight rectangles
    // and initializes its complete list, including unused meshlet entries.
    const CULL: ComputeProgramDescriptor<'static> = ComputeProgramDescriptor {
        entry: "main",
        workgroup_size: [64, 1, 1],
        bindings: &[
            layout(0, Uniform, CAMERA_BYTES),
            layout(1, StorageRead, SLOT_BYTES),
            layout(2, StorageRead, Self::RECT),
            layout(3, StorageWrite, Self::LIST),
        ],
        dispatch: DispatchContract {
            workgroups: DispatchWorkgroups::BufferGrid2d {
                group: 0,
                binding: 3,
                read_bindings: &[(0, 2)],
                max_workgroups: [Self::CHUNK as u32, 1],
            },
            bytes: &[
                CAMERA_BYTES as u64,
                SLOT_BYTES as u64,
                Self::RECT as u64,
                Self::LIST as u64,
            ],
        },
        shaders: sashiko_renderer_core::program::ShaderBinaries::metadata_only(),
    };
    // Sixty-four lanes write a disjoint range of 64 count words.
    const GATHER: ComputeProgramDescriptor<'static> = ComputeProgramDescriptor {
        entry: "main",
        workgroup_size: [64, 1, 1],
        bindings: &[
            layout(0, StorageRead, Self::LIST * (LANES / W)),
            layout(1, StorageWrite, 4 * LANES),
        ],
        dispatch: DispatchContract {
            workgroups: DispatchWorkgroups::BufferGrid2d {
                group: 0,
                binding: 1,
                read_bindings: &[(0, 0)],
                max_workgroups: [(Self::CHUNK / (LANES / W)) as u32, 1],
            },
            bytes: &[(Self::LIST * (LANES / W)) as u64, (4 * LANES) as u64],
        },
        shaders: sashiko_renderer_core::program::ShaderBinaries::metadata_only(),
    };
}

impl CasterPrograms {
    pub(super) fn reserve_culling(
        &self,
        prep: &mut Preparation,
        capacity: usize,
    ) -> Result<(), GraphError> {
        if capacity == 0 {
            return Ok(());
        }
        let padded = capacity
            .checked_next_multiple_of(self.layout.alignment())
            .ok_or_else(|| GraphError::invalid_input("virtual caster capacity overflow"))?;
        let list_bytes = padded
            .checked_mul(self.layout.list)
            .ok_or_else(|| GraphError::invalid_input("virtual caster list size overflow"))?;
        for _ in 0..padded.div_ceil(self.layout.chunk) {
            prep.reserve_dispatch(CULL, &self.cull_casters)?;
            prep.reserve_dispatch(GATHER, &self.caster_counts)?;
        }
        prep.reserve_dispatch(ENCODE, &ManagedProgram::indexed_indirect_encoder())?;
        let [templates, commands] =
            sashiko_renderer_core::graph::IndexedInstanceBatch::required_buffers(
                self.layout.commands(capacity)?,
            )?;
        for size in [
            padded * self.layout.rect,
            list_bytes,
            padded * self.layout.width * 4,
            templates.size as usize,
            commands.size as usize,
        ] {
            prep.reserve_buffer(BufferDesc { size: size as u64 }, 1)?;
        }
        prep.add_graph_requirements(GraphRequirements {
            resources: 5,
            passes: 2,
            accesses: 2,
            upload_bytes: padded * self.layout.rect + templates.size as usize,
            name_bytes: BOUNDS.len() * 2
                + LISTS.len()
                + COUNTS.len()
                + "indirect templates".len()
                + "indirect arguments".len()
                + "upload indirect templates".len(),
            ..Default::default()
        })
    }
}

fn buffer(binding: u32, buffer: BufferHandle, offset: usize, size: usize) -> Binding {
    Binding {
        group: 0,
        binding,
        resource: BindingResource::Buffer {
            buffer,
            offset: offset as u64,
            size: size as u64,
        },
    }
}

impl CasterPrograms {
    pub(super) fn record_culling(
        &self,
        graph: &mut Graph,
        requests: &PageRequests,
        pages: &AssignedPages,
        rectangles: &[u8],
        capacity: usize,
    ) -> Result<(BufferHandle, BufferHandle), GraphError> {
        let padded = rectangles.len() / self.layout.rect;
        let reserved = capacity.next_multiple_of(self.layout.alignment());
        let bounds = graph.buffer(
            BOUNDS,
            BufferDesc {
                size: (reserved * self.layout.rect) as u64,
            },
        )?;
        graph.upload_buffer(BOUNDS, bounds, 0, rectangles)?;
        let lists = graph.buffer(
            LISTS,
            BufferDesc {
                size: (reserved * self.layout.list) as u64,
            },
        )?;
        let counts = graph.buffer(
            COUNTS,
            BufferDesc {
                size: (reserved * self.layout.width * 4) as u64,
            },
        )?;
        for start in (0..padded).step_by(self.layout.chunk) {
            let n = (padded - start).min(self.layout.chunk);
            graph.dispatch_buffer_grid(
                CULL,
                &self.cull_casters,
                &[
                    buffer(0, requests.camera, 0, CAMERA_BYTES),
                    buffer(1, pages.slots, 0, SLOT_BYTES),
                    buffer(2, bounds, start * self.layout.rect, n * self.layout.rect),
                    buffer(3, lists, start * self.layout.list, n * self.layout.list),
                ],
                [n as u32, 1],
            )?;
            graph.dispatch_buffer_grid(
                GATHER,
                &self.caster_counts,
                &[
                    buffer(0, lists, start * self.layout.list, n * self.layout.list),
                    buffer(
                        1,
                        counts,
                        start * self.layout.width * 4,
                        n * self.layout.width * 4,
                    ),
                ],
                [(n / self.layout.alignment()) as u32, 1],
            )?;
        }
        Ok((lists, counts))
    }
}
