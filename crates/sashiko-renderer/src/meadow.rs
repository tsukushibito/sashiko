//! GPU-generated bendable strips. Logical objects (stands and habitat) live in
//! the vegetation client. The renderer owns the fixed draw ABI and shader slots.
use crate::{
    PipelineResult,
    core::{
        capacity::{GraphRequirements, Preparation},
        graph::*,
        program::*,
    },
    material::MaterialHandle,
    shader_assets,
};

const PASS: &str = "meadow";
pub(crate) const PAGES: usize = 384;
const PAGE: u64 = 1024 * 96;
const COUNTS: u64 = 512 * 4;
const CONTACTS: u64 = 80 + 8 * (128 * 128 + 64 * 64);
const VIEW: u64 = 14 * 16;
const HISTORY: u64 = 512 * 512 * 4;
static EMPTY_HISTORY: [u8; HISTORY as usize] = [0; HISTORY as usize];

#[derive(Default)]
pub(crate) struct History {
    buffer: Option<ImportBuffer>,
    table: Option<ImportBuffer>,
    last: Option<Selection>,
    pending: Option<(Buffers, Selection)>,
}

#[derive(Clone, Copy)]
struct Buffers {
    history: BufferHandle,
    table: BufferHandle,
    counts: BufferHandle,
}
#[derive(Clone, Copy)]
struct Selection {
    keys: [ResourceKey; 2],
    eye: [f32; 4],
    mode: [f32; 4],
}
impl History {
    pub(crate) fn begin(&mut self) -> &mut Self {
        self.pending = None;
        self
    }
    pub(crate) fn cut(&mut self) {
        self.last = None;
    }
    fn record(
        &mut self,
        g: &mut Graph,
        reset: &ManagedProgram,
        next: Selection,
    ) -> Result<(Buffers, bool), GraphError> {
        if self.pending.is_some() {
            return Err(GraphError::invalid_input("one meadow per camera"));
        }
        let reuse = self.last.is_some_and(|last| {
            last.keys == next.keys
                && last.mode == next.mode
                && last
                    .eye
                    .into_iter()
                    .zip(next.eye)
                    .all(|(a, b)| (a - b).abs() < 4.)
        });
        let history = match &self.buffer {
            Some(b) => g.import_buffer(PASS, b)?,
            None => upload(g, &EMPTY_HISTORY)?,
        };
        // Initialize the entire table before its first export. Every later
        // cull writes a dense prefix per page, and this frame's fresh counts
        // bound the indirect draws. A cut invalidates selection, not storage.
        let size = PAGE * PAGES as u64;
        let (table, counts) = if let Some(table) = &self.table {
            (
                g.import_buffer(PASS, table)?,
                upload(g, &[0; COUNTS as usize])?,
            )
        } else {
            let table = g.buffer(PASS, BufferDesc { size })?;
            let counts = g.buffer(PASS, BufferDesc { size: COUNTS })?;
            g.dispatch(
                "meadow_reset",
                reset,
                &[bind(3, table, size), bind(4, counts, COUNTS)],
            )?;
            (table, counts)
        };
        let buffers = Buffers {
            history,
            table,
            counts,
        };
        self.pending = Some((buffers, next));
        Ok((buffers, reuse))
    }
    pub(crate) fn accept(
        &mut self,
        s: &crate::core::runtime::FrameSubmission,
    ) -> PipelineResult<()> {
        if let Some((buffers, next)) = self.pending.take() {
            let history = s.export_buffer(buffers.history)?;
            self.table = Some(s.export_buffer(buffers.table)?);
            self.buffer = Some(history);
            self.last = Some(next);
        } else {
            self.cut()
        }
        Ok(())
    }
    pub(crate) fn close(&mut self, r: &mut crate::core::runtime::Runtime) -> PipelineResult<()> {
        if let Some(t) = &self.table {
            r.delete(t.key())?;
            self.table = None;
        }
        if let Some(b) = &self.buffer {
            r.delete(b.key())?;
            self.buffer = None;
        }
        Ok(())
    }
}

mod tuft;
pub use tuft::Tuft;

const END: [usize; 10] = [12, 20, 22, 30, 33, 34, 58, 106, 116, 128];
const GRIDS: [(usize, usize); 8] = [
    (8, 2),
    (26, 2),
    (1, 3),
    (3, 1),
    (5, 6),
    (11, 6),
    (9, 1),
    (5, 1),
];
const fn grid_bytes() -> (u64, u64) {
    let mut i = 0;
    let blades = (Tuft::Near.blades() + Tuft::Far.blades()) as u64;
    let mut result = (blades * 5 * 48, blades * Tuft::INDICES.len() as u64 * 4);
    while i < GRIDS.len() {
        let (n, w) = GRIDS[i];
        result.0 += ((n + 1) * (w + 1) * 48) as u64;
        result.1 += (n * w * 6 * 4) as u64;
        i += 1;
    }
    result
}
#[derive(Clone)]
pub struct Programs {
    reset: ManagedProgram,
    budget: ManagedProgram,
    cull: ManagedProgram,
}
impl Programs {
    #[allow(unsafe_code)]
    pub fn import(
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> PipelineResult<Vec<u8>>,
    ) -> PipelineResult<Self> {
        use BindingType::*;
        let mut load = |name: &str,
                        groups: u32,
                        slots: &[(u32, BindingType, u64)]|
         -> PipelineResult<ManagedProgram> {
            let code = read(name)?;
            let shaders = shader_assets::module(format, name, &code, &[])?;
            let bindings: Vec<_> = slots
                .iter()
                .map(|&(binding, kind, min_size)| BindingLayout {
                    group: 0,
                    binding,
                    kind,
                    min_size,
                    stages: ShaderStages::COMPUTE,
                })
                .collect();
            let sizes: Vec<_> = bindings.iter().map(|b| b.min_size).collect();
            // SAFETY: digest-pinned native shaders. Reset covers exactly 384*1024
            // six-row records and all 512 counters. Cull reads the two texture
            // views with Load and only writes bounded, independently ticketed
            // records. Budget and cull restrict counter addresses to 0..474.
            // The extra cull groups split 13x13 cells among 32 groups
            // each. Tickets still check both the bank and the bin limit.
            // The budget kernel owns one cell per lane in a window no
            // wider than 511. x/z are masked to nine bits in the ring.
            Ok(unsafe {
                ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                    entry: "main",
                    workgroup_size: [64, 1, 1],
                    bindings: &bindings,
                    dispatch: DispatchContract {
                        workgroups: DispatchWorkgroups::Fixed([groups, 1, 1]),
                        bytes: &sizes,
                    },
                    shaders,
                })?
            })
        };
        let size = PAGE * PAGES as u64;
        Ok(Self {
            reset: load(
                "meadow_reset.comp",
                6144,
                &[(3, StorageWrite, size), (4, StorageWrite, COUNTS)],
            )?,
            budget: load(
                "meadow_budget.comp",
                4096,
                &[
                    (0, Uniform, VIEW),
                    (1, SampledImage, 0),
                    (2, SampledImage, 0),
                    (4, StorageReadWrite, COUNTS),
                    (5, StorageReadWrite, HISTORY),
                ],
            )?,
            cull: load(
                "meadow_cull.comp",
                4096 + 13 * 13 * 32,
                &[
                    (0, Uniform, VIEW),
                    (1, SampledImage, 0),
                    (2, SampledImage, 0),
                    (3, StorageReadWrite, size),
                    (4, StorageReadWrite, COUNTS),
                    (5, StorageRead, HISTORY),
                    (6, StorageRead, CONTACTS),
                ],
            )?,
        })
    }
    pub(crate) fn reserve(&self, prep: &mut Preparation) -> PipelineResult<()> {
        let [templates, commands] = IndexedInstanceBatch::required_buffers(PAGES)?;
        let (v, i) = grid_bytes();
        for size in [
            PAGE * PAGES as u64,
            COUNTS,
            HISTORY,
            v,
            i,
            VIEW,
            CONTACTS,
            templates.size,
            commands.size,
        ] {
            prep.reserve_buffer(BufferDesc { size }, 1)?;
        }
        prep.reserve_dispatch(PASS, &self.reset)?;
        prep.reserve_dispatch(PASS, &self.budget)?;
        prep.reserve_dispatch(PASS, &self.cull)?;
        prep.reserve_dispatch(PASS, &ManagedProgram::indexed_indirect_encoder())?;
        prep.add_graph_requirements(GraphRequirements::imports(PASS, 4, 1)?)?;
        prep.add_graph_requirements(GraphRequirements {
            resources: 11,
            passes: 10,
            accesses: 16 + 6 * PAGES,
            initial_ranges: 7,
            upload_bytes: (v + i + VIEW + CONTACTS + HISTORY + COUNTS + templates.size) as usize,
            name_bytes: 512,
            ..Default::default()
        })?;
        Ok(())
    }
}
/// Prepared parameter grids. Frame storage never grows with the number of blades.
pub struct Workspace {
    vertices: Vec<u8>,
    indices: Vec<u8>,
    ranges: [[IndexedIndirectTemplate; 10]; 3],
    batch: IndexedInstanceBatch,
    args: Vec<IndexedIndirectArgs>,
}
#[derive(Clone, Copy)]
pub struct Draw<'a> {
    pub(crate) table: BufferHandle,
    pub(crate) args: &'a [IndexedIndirectArgs],
    pub(crate) materials: [MaterialHandle; 15],
}
/// The fullscreen pass reads fill from the first material. Keep the
/// forward pass for diagnostics, graphs, and stands with different fills.
pub(crate) fn shared_fill(fills: &[Option<[f32; 3]>; 15]) -> bool {
    fills[0].is_some() && fills.iter().all(|f| *f == fills[0])
}

#[derive(Clone, Copy)]
pub(crate) struct Resolved<'a> {
    pub(crate) draw: Draw<'a>,
    pub(crate) materials: [usize; 15],
    pub(crate) shared_fill: bool,
}
impl Resolved<'_> {
    pub(crate) fn table(self) -> crate::pbr::instances::InstanceBuffer {
        crate::pbr::instances::InstanceBuffer {
            handle: self.draw.table,
            page_bytes: PAGE,
        }
    }

    pub(crate) fn commands(self) -> impl Iterator<Item = (u32, usize, IndexedIndirectArgs)> {
        self.draw
            .args
            .iter()
            .copied()
            .enumerate()
            .map(move |(page, args)| {
                let slot = page / 128 * 5
                    + [END[5], END[6], END[7], END[8]].partition_point(|end| *end <= page % 128);
                (page as u32, self.materials[slot], args)
            })
    }
}
fn upload(g: &mut Graph, data: &[u8]) -> Result<BufferHandle, GraphError> {
    let h = g.buffer(
        PASS,
        BufferDesc {
            size: data.len() as u64,
        },
    )?;
    g.upload_buffer(PASS, h, 0, data)?;
    Ok(h)
}
fn bind(binding: u32, buffer: BufferHandle, size: u64) -> Binding {
    Binding {
        group: 0,
        binding,
        resource: BindingResource::Buffer {
            buffer,
            offset: 0,
            size,
        },
    }
}
impl Workspace {
    /// Longest authored strip in each bank and bin. When the editor
    /// shares all banks, their lengths must be identical. The last two
    /// bins use one frame per tuft. Profiling builds can select a vertex
    /// reconstruction of the same template before creating the workspace.
    pub fn new(segments: [[usize; 10]; 3]) -> Result<Self, GraphError> {
        #[cfg(feature = "memory-profiling")]
        if let Some(mode) = std::env::var_os("SASHIKO_MEADOW_TUFT") {
            match mode.to_str() {
                Some("mesh") => {}
                Some("procedural") => return Self::prepare(segments, true),
                _ => {
                    return Err(GraphError::invalid_input(
                        "expected SASHIKO_MEADOW_TUFT=mesh or procedural",
                    ));
                }
            }
        }
        Self::prepare(segments, false)
    }

    fn prepare(segments: [[usize; 10]; 3], procedural: bool) -> Result<Self, GraphError> {
        let (v, i) = grid_bytes();
        let mut vertices = Vec::with_capacity(v as usize);
        let mut indices = Vec::with_capacity(i as usize);
        let mut vertex = |point: [f32; 3]| {
            let id = (vertices.len() / 48) as u32;
            for f in point
                .into_iter()
                .chain([0., 1., 0., 1., 0., 0., -1., 0., 0.])
            {
                vertices.extend_from_slice(&f.to_le_bytes());
            }
            id
        };
        let full = std::array::from_fn(|bin| {
            let first_index = (indices.len() / 4) as u32;
            if bin >= GRIDS.len() {
                let tuft = if bin == GRIDS.len() {
                    Tuft::Near
                } else {
                    Tuft::Far
                };
                for blade in 0..tuft.blades() {
                    let points = if procedural {
                        // Negative Y distinguishes (strip, corner, count)
                        // from local coordinates in both vertex passes.
                        std::array::from_fn(|i| {
                            [blade as f32, -1. - i as f32, tuft.blades() as f32]
                        })
                    } else {
                        tuft.blade(blade)
                    };
                    let base = vertex(points[0]);
                    for &point in &points[1..] {
                        vertex(point);
                    }
                    for index in Tuft::INDICES {
                        indices.extend_from_slice(&(base + index).to_le_bytes());
                    }
                }
                return IndexedIndirectTemplate {
                    first_index,
                    index_count: (tuft.blades() * Tuft::INDICES.len()) as u32,
                };
            }
            let (n, w) = GRIDS[bin];
            for i in 0..=n {
                for j in 0..=w {
                    let id = vertex([j as f32, i as f32, w as f32]);
                    if i > 0 && j > 0 {
                        let b = id - 1 - w as u32;
                        for index in [b - 1, id - 1, b, b, id - 1, id] {
                            indices.extend_from_slice(&index.to_le_bytes());
                        }
                    }
                }
            }
            IndexedIndirectTemplate {
                first_index,
                index_count: (6 * n * w) as u32,
            }
        });
        // The indices are generated root to tip. Every shorter template
        // uses a prefix of the same verified range in the immutable grid.
        let mut ranges = [full; 3];
        for (bank, limits) in ranges.iter_mut().zip(segments) {
            if limits[GRIDS.len()..] != [1, 1] {
                return Err(GraphError::invalid_input("invalid meadow tuft segments"));
            }
            for ((item, (max, width)), count) in bank.iter_mut().zip(GRIDS).zip(limits) {
                if !(1..=max).contains(&count) {
                    return Err(GraphError::invalid_input("meadow strip exceeds grid"));
                }
                item.index_count = (6 * count * width) as u32;
            }
        }
        Ok(Self {
            vertices,
            indices,
            ranges,
            batch: IndexedInstanceBatch::new(PAGES)?,
            args: Vec::with_capacity(PAGES),
        })
    }
    pub fn record<'a>(
        &'a mut self,
        frame: &mut crate::Frame<'_>,
        images: [&ImportImage; 2],
        view: [[f32; 4]; 13],
        contacts: &[u8],
        materials: [MaterialHandle; 15],
    ) -> Result<Draw<'a>, GraphError> {
        if contacts.len() != CONTACTS as usize {
            return Err(GraphError::invalid_input(
                "invalid meadow interaction window",
            ));
        }
        let (g, programs, history) = frame.meadow_resources()?;
        let contact = upload(g, contacts)?;
        let (
            Buffers {
                history: h,
                table,
                counts,
            },
            reuse,
        ) = history.record(
            g,
            &programs.reset,
            Selection {
                keys: images.map(|i| i.key()),
                eye: view[0],
                mode: view[5],
            },
        )?;
        let mut params = [[0.; 4]; 14];
        params[..13].copy_from_slice(&view);
        params[13][0] = f32::from(reuse);
        let view = upload(
            g,
            params
                .map(|row| row.map(f32::to_le_bytes))
                .as_flattened()
                .as_flattened(),
        )?;
        let size = PAGE * PAGES as u64;
        let mut image = |binding, input| -> Result<Binding, GraphError> {
            let h = g.import_image(PASS, input)?;
            Ok(Binding {
                group: 0,
                binding,
                resource: BindingResource::ImageView(g.image_view(h, 0, 0)?),
            })
        };
        let args = [
            bind(0, view, VIEW),
            image(1, images[0])?,
            image(2, images[1])?,
            bind(3, table, size),
            bind(4, counts, COUNTS),
            bind(5, h, HISTORY),
            bind(6, contact, CONTACTS),
        ];
        g.dispatch(
            "meadow_budget",
            &programs.budget,
            &[args[0], args[1], args[2], args[4], args[5]],
        )?;
        g.dispatch("meadow_cull", &programs.cull, &args)?;
        g.export_buffer(h)?;
        g.export_buffer(table)?;
        let vb = upload(g, &self.vertices)?;
        let ib = upload(g, &self.indices)?;
        self.batch.clear();
        for page in 0..PAGES {
            let bin = END.partition_point(|end| *end <= page % 128);
            self.batch
                .push(vb, ib, self.ranges[page / 128][bin], 1024)?;
        }
        self.args.clear();
        self.args
            .extend(self.batch.encode(g, "meadow_encode", counts)?.commands());
        Ok(Draw {
            table,
            args: &self.args,
            materials,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lighting_requires_one_typed_leaf_fill_across_all_banks() {
        let mut fills = [Some([0.03, 0.05, 0.06]); 15];
        assert!(shared_fill(&fills));
        fills[14] = Some([0.03, 0.05, 0.07]);
        assert!(!shared_fill(&fills));
        fills[14] = None;
        assert!(!shared_fill(&fills));
        assert!(!shared_fill(&[None; 15]));
    }

    #[test]
    fn per_bank_grids_drop_only_unused_rings() {
        let mut grids = [[1; 10]; 3];
        grids[0][6] = 6;
        grids[1][6] = 3;
        let work = Workspace::new(grids).unwrap();
        assert_eq!(work.ranges.map(|r| r[6].index_count), [36, 18, 6]);
        assert_eq!(work.ranges[0][6].first_index, work.ranges[1][6].first_index);
        grids[2][6] = 10;
        assert!(Workspace::new(grids).is_err());
        grids[2][6] = 0;
        assert!(Workspace::new(grids).is_err());
        grids[2][6] = 1;
        grids[2][8] = 2;
        assert!(Workspace::new(grids).is_err());
    }

    #[test]
    fn every_draw_fits_one_authored_grid_and_one_transform_page() {
        let limits = std::array::from_fn(|i| GRIDS.get(i).map_or(1, |g| g.0));
        let work = Workspace::prepare([limits; 3], false).unwrap();
        assert_eq!(
            PAGE as usize,
            crate::pbr::instances::InstanceTier::Full.bytes()
        );
        assert_eq!(END[9] * 3, PAGES);
        assert!(END.windows(2).all(|w| w[0] < w[1]));
        let mut base = 0;
        for ((n, w), range) in GRIDS.into_iter().zip(work.ranges[0]) {
            let end = base + (n + 1) * (w + 1);
            let bytes = &work.indices[range.first_index as usize * 4..][..n * w * 6 * 4];
            assert_eq!(range.index_count as usize, n * w * 6);
            for &word in bytes.as_chunks::<4>().0 {
                assert!((base..end).contains(&(u32::from_le_bytes(word) as usize)));
            }
            base = end;
        }
        let gpu = Workspace::prepare([limits; 3], true).unwrap();
        assert_eq!(work.indices, gpu.indices);
        assert_eq!(&work.vertices[..base * 48], &gpu.vertices[..base * 48]);
        for (tuft, range) in [Tuft::Near, Tuft::Far]
            .into_iter()
            .zip(&work.ranges[0][8..])
        {
            assert_eq!(range.index_count as usize, 9 * tuft.blades());
            for blade in 0..tuft.blades() {
                let start = range.first_index as usize * 4 + blade * 36;
                for (&bytes, index) in work.indices[start..start + 36]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(Tuft::INDICES)
                {
                    assert_eq!(u32::from_le_bytes(bytes), base as u32 + index);
                }
                for (i, point) in tuft.blade(blade).into_iter().enumerate() {
                    let offset = base * 48;
                    let read = |w: &Workspace| -> [f32; 3] {
                        std::array::from_fn(|k| {
                            f32::from_le_bytes(
                                w.vertices[offset + k * 4..][..4].try_into().unwrap(),
                            )
                        })
                    };
                    assert_eq!(read(&work), point);
                    assert_eq!(
                        read(&gpu),
                        [blade as f32, -1. - i as f32, tuft.blades() as f32]
                    );
                    base += 1;
                }
            }
        }
        assert_eq!(base * 48, work.vertices.len());
        assert_eq!(
            (work.vertices.len() as u64, work.indices.len() as u64),
            grid_bytes()
        );
    }
}
