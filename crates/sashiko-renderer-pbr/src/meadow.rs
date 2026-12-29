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
const GRASS: usize = 384;
const BANK: usize = 24;
const TIERS: usize = 4;
const TREES: usize = 4;
pub(crate) const PAGES: usize = GRASS + TIERS * BANK;
/// Each tier can accept every candidate, even on a camera cut. Excess
/// trees stay intact in the ordinary masked pass instead of losing tips.
pub const MAX_SHOOTS: usize = BANK * 1024;

#[derive(Default)]
pub struct Crowns {
    trees: [[[f32; 4]; 4]; TREES],
    count: usize,
    shoots: usize,
}
impl Crowns {
    /// All trees in one pass share the same immutable four-texel shoot table.
    pub fn push(
        &mut self,
        shoots: usize,
        pose: crate::pbr::Transform,
        coverage: u8,
        wet: f32,
    ) -> bool {
        if shoots == 0
            || self.count == TREES
            || shoots > MAX_SHOOTS / (self.count + 1)
            || (self.count != 0 && shoots != self.shoots)
        {
            return false;
        }
        self.shoots = shoots;
        let model = pose.columns();
        let mask = if coverage == 255 { 0 } else { coverage };
        let scale = model[0][0].hypot(model[0][2]);
        let [x, y, z] = [0, 1, 2].map(|i| model.map(|col| col[i]));
        self.trees[self.count] = [x, y, z, [scale, f32::from(mask), wet.clamp(0., 1.), 0.]];
        self.count += 1;
        true
    }
}

const PAGE: u64 = 1024 * 96;
const COUNTS: u64 = 580 * 4;
const CONTACTS: u64 = 80 + 8 * (128 * 128 + 64 * 64);
const PREVIOUS: usize = 15 + 4 * TREES;
const VIEW_ROWS: usize = PREVIOUS + 7;
const VIEW: u64 = VIEW_ROWS as u64 * 16;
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
    seconds: f32,
    wind: [[f32; 4]; 7],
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
        advance_wind: bool,
    ) -> PipelineResult<()> {
        if let Some((buffers, next)) = self.pending.take() {
            let history = s.export_buffer(buffers.history)?;
            self.table = Some(s.export_buffer(buffers.table)?);
            self.buffer = Some(history);
            if advance_wind {
                self.last = Some(next);
            }
        } else if advance_wind {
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

// A distant record packs four independent axes into the same 96 bytes.
const PACK: usize = 4;
// Preserve the close banks through L1. The remaining 70 pages hold
// 32 K single L2 strips, 56 K L3 blades and 96 K L4 blades per stand.
const END: [usize; 10] = [12, 20, 22, 30, 33, 34, 58, 90, 104, 128];
// The last two bins pack distant blades (z < 0), and conifer shoots
// follow the three grass banks (z >= 16). Neither stores bend history.
const BANK_PAGES: usize = END[END.len() - 1];
const BENDING_PAGES: usize = END[END.len() - 3];
pub(crate) const MOTION_PAGES: usize = GRASS / BANK_PAGES * BENDING_PAGES;

pub(crate) fn bends(page: usize) -> bool {
    page < GRASS && page % BANK_PAGES < BENDING_PAGES
}

const SHOOT_SLOT: usize = 15;
pub(crate) fn material_count(pages: usize) -> usize {
    SHOOT_SLOT + usize::from(pages > GRASS)
}
pub(crate) fn bending_slot(slot: usize) -> bool {
    slot < SHOOT_SLOT && slot % 5 < 3
}
fn material_slot(page: usize) -> usize {
    if page >= GRASS {
        return SHOOT_SLOT;
    }
    page / BANK_PAGES * 5
        + [END[5], END[6], END[7], END[8]].partition_point(|end| *end <= page % BANK_PAGES)
}
const GRIDS: [(usize, usize); 10] = [
    (8, 2),
    (26, 2),
    (1, 3),
    (8, 1), // Long, arching racemes share the silk draw bin.
    (5, 6),
    (11, 6),
    (9, 1),
    (5, 1),
    (3, 1),
    (2, 1),
];
// Needle pairs and stem share an indexed grid (strips, triangular at contact). The last strip
// carries the bud axis. Inactive pairs collapse in the vertex stage.
const SPRIG: [(usize, usize, usize); TIERS] = [(162, 4, 3), (114, 2, 1), (66, 1, 1), (26, 1, 1)];
const fn grid_bytes() -> (u64, u64) {
    let mut i = 0;
    let mut result = (0, 0);
    while i < GRIDS.len() {
        let (n, w) = GRIDS[i];
        let copies = if i >= 8 { PACK } else { 1 };
        result.0 += (copies * (n + 1) * (w + 1) * 48) as u64;
        result.1 += (copies * n * w * 6 * 4) as u64;
        i += 1;
    }
    i = 0;
    while i < TIERS {
        let (copies, n, w) = SPRIG[i];
        result.0 += (copies * (n + 1) * (w + 1) * 48) as u64;
        result.1 += (copies * n * w * 24) as u64;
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
            // SAFETY: digest-pinned native shaders. Reset covers exactly 480*1024
            // six-row records and all 580 counters. Cull reads the two texture
            // views with Load and only writes bounded, independently ticketed
            // records. Budget and cull restrict counter addresses to 0..580.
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
                (PAGES * 16) as u32,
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
    sprig: [IndexedIndirectTemplate; TIERS],
    ranges: [[IndexedIndirectTemplate; 10]; 3],
    batch: IndexedInstanceBatch,
    args: Vec<IndexedIndirectArgs>,
}
#[derive(Clone, Copy)]
pub struct Draw<'a> {
    pub(crate) table: BufferHandle,
    pub(crate) args: &'a [IndexedIndirectArgs],
    pub(crate) materials: [MaterialHandle; 16],
    pub(crate) motion: bool,
}
/// The fullscreen pass reads fill from the first material. Keep the
/// forward pass for diagnostics, graphs, and stands with different fills.
/// Only count the final shoot material when a shoot bank is submitted.
pub(crate) fn shared_fill(fills: &[Option<[f32; 3]>; 16], pages: usize) -> Option<[f32; 3]> {
    let fill = fills[0]?;
    fills[1..material_count(pages)]
        .iter()
        .all(|f| *f == Some(fill))
        .then_some(fill)
}

#[derive(Clone, Copy)]
pub(crate) struct Resolved<'a> {
    pub(crate) draw: Draw<'a>,
    pub(crate) materials: [usize; 16],
    pub(crate) shared_fill: Option<[f32; 3]>,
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
            .map(move |(page, args)| (page as u32, self.materials[material_slot(page)], args))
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
// The distant record has four bits for the pixel focal length. Round
// upwards so the half-pixel allowance never grows with quantization.
// An out-of-range telephoto view keeps the authored width.
fn focal_bin(height: u32, tan_half_fov: f32) -> u32 {
    let bin = (height as f32 / (512. * tan_half_fov)).ceil() as u32;
    if bin <= 15 { bin } else { 0 }
}

impl Workspace {
    /// Longest authored strip in each bank and bin. When the editor
    /// shares all banks, their lengths must be identical. The last two
    /// bins use fixed longitudinal grids for four independent leaves.
    pub fn new(segments: [[usize; 10]; 3]) -> Result<Self, GraphError> {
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
            let (n, w) = GRIDS[bin];
            let copies = if bin >= 8 { PACK } else { 1 };
            for leaf in 0..copies {
                for i in 0..=n {
                    for j in 0..=w {
                        let point = if bin >= 8 {
                            [j as f32, i as f32 / n as f32, -1. - leaf as f32]
                        } else {
                            [j as f32, i as f32, w as f32]
                        };
                        let id = vertex(point);
                        if i > 0 && j > 0 {
                            let b = id - 1 - w as u32;
                            for index in [b - 1, id - 1, b, b, id - 1, id] {
                                indices.extend_from_slice(&index.to_le_bytes());
                            }
                        }
                    }
                }
            }
            IndexedIndirectTemplate {
                first_index,
                index_count: (copies * 6 * n * w) as u32,
            }
        });
        let sprig = std::array::from_fn(|bin| {
            let first_index = (indices.len() / 4) as u32;
            let (copies, n, w) = SPRIG[bin];
            for k in 0..copies {
                for i in 0..=n {
                    for j in 0..=w {
                        let id = vertex([j as f32, i as f32 / n as f32, 16. + k as f32]);
                        if i > 0 && j > 0 {
                            let b = id - 1 - w as u32;
                            for x in [b - 1, id - 1, b, b, id - 1, id] {
                                indices.extend_from_slice(&x.to_le_bytes());
                            }
                        }
                    }
                }
            }
            IndexedIndirectTemplate {
                first_index,
                index_count: (copies * n * w * 6) as u32,
            }
        });
        // The indices are generated root to tip. Every shorter template
        // uses a prefix of the same verified range in the immutable grid.
        let mut ranges = [full; 3];
        for (bank, limits) in ranges.iter_mut().zip(segments) {
            for (bin, ((item, (max, width)), count)) in
                bank.iter_mut().zip(GRIDS).zip(limits).enumerate()
            {
                if !(1..=max).contains(&count) {
                    return Err(GraphError::invalid_input("meadow strip exceeds grid"));
                }
                if bin >= 8 {
                    // Empty distant bins also use the fixed four-leaf layout.
                    continue;
                }
                item.index_count = (6 * count * width) as u32;
            }
        }
        Ok(Self {
            vertices,
            indices,
            ranges,
            sprig,
            batch: IndexedInstanceBatch::new(PAGES)?,
            args: Vec::with_capacity(PAGES),
        })
    }
    /// Use `LeafCluster` materials for dedicated receiver maps and for
    /// animated blades with temporal motion. These masks consume the typed
    /// leaf atlas. The final material is used only when shoots are present.
    pub fn record<'a>(
        &'a mut self,
        frame: &mut crate::Frame<'_>,
        images: [&ImportImage; 2],
        view: [[f32; 4]; 13],
        contacts: &[u8],
        materials: [MaterialHandle; 16],
        crowns: Crowns,
    ) -> Result<Draw<'a>, GraphError> {
        if contacts.len() != CONTACTS as usize {
            return Err(GraphError::invalid_input(
                "invalid meadow interaction window",
            ));
        }
        let focal = focal_bin(frame.scene_view().extent[1], view[2][3]);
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
                seconds: view[3][3],
                wind: std::array::from_fn(|i| view[6 + i]),
            },
        )?;
        let mut params = [[0.; 4]; VIEW_ROWS];
        params[14] = [crowns.shoots as f32, crowns.count as f32, 0., 0.];
        params[15..PREVIOUS].copy_from_slice(crowns.trees.as_flattened());
        params[..13].copy_from_slice(&view);
        params[13][0] = f32::from(reuse);
        params[13][1] = focal as f32;
        // Re-evaluate the immediately preceding bend about the same root.
        // Camera cuts, different stand tables and new views start at rest.
        if let Some(prev) = history.last.filter(|_| reuse) {
            params[13][2] = prev.seconds;
            params[PREVIOUS..].copy_from_slice(&prev.wind);
        }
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
        for page in 0..if crowns.count > 0 { PAGES } else { GRASS } {
            let bin = END.partition_point(|end| *end <= page % BANK_PAGES);
            self.batch.push(
                vb,
                ib,
                if page >= GRASS {
                    self.sprig[(page - GRASS) / BANK]
                } else {
                    self.ranges[page / BANK_PAGES][bin]
                },
                1024,
            )?;
        }
        self.args.clear();
        self.args
            .extend(self.batch.encode(g, "meadow_encode", counts)?.commands());
        Ok(Draw {
            table,
            args: &self.args,
            materials,
            motion: reuse,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distant_focal_bound_tracks_the_viewport_independently_of_lod_clamps() {
        for height in [360, 720, 1080, 1440, 2160, 4320] {
            for half in [12f32, 28., 45.] {
                let slope = half.to_radians().tan();
                let focal = height as f32 / (2. * slope);
                let code = focal_bin(height, slope);
                if focal > 15. * 256. {
                    assert_eq!(code, 0);
                } else {
                    let upper = code as f32 * 256.;
                    assert!(upper >= focal && upper - focal < 256.);
                }
            }
        }
    }

    #[test]
    fn lighting_requires_one_typed_leaf_fill_across_all_banks() {
        let mut fills = [Some([0.03, 0.05, 0.06]); 16];
        assert_eq!(shared_fill(&fills, PAGES), fills[0]);
        fills[15] = None;
        assert_eq!(shared_fill(&fills, GRASS), fills[0]);
        assert_eq!(shared_fill(&fills, PAGES), None);
        fills[15] = fills[0];
        fills[14] = Some([0.03, 0.05, 0.07]);
        assert_eq!(shared_fill(&fills, GRASS), None);
        fills[14] = None;
        assert_eq!(shared_fill(&fills, PAGES), None);
        assert_eq!(shared_fill(&[None; 16], PAGES), None);
    }

    #[test]
    fn motion_only_visits_grids_with_per_blade_history() {
        assert_eq!((0..PAGES).filter(|&page| bends(page)).count(), MOTION_PAGES);
        for page in 0..PAGES {
            let bin = END.partition_point(|end| *end <= page % BANK_PAGES);
            assert_eq!(bends(page), page < GRASS && bin < 8);
            assert_eq!(bends(page), bending_slot(material_slot(page)));
            assert!(material_slot(page) < material_count(if page < GRASS { GRASS } else { PAGES }));
        }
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
        grids[2][8] = 4;
        assert!(Workspace::new(grids).is_err());
    }

    #[test]
    fn crown_banks_admit_whole_trees_only() {
        let mut batch = Crowns::default();
        let pose = crate::pbr::Transform::IDENTITY;
        assert!(!batch.push(0, pose, 255, 0.));
        assert!(!batch.push(MAX_SHOOTS + 1, pose, 255, 0.));
        assert!(batch.push(MAX_SHOOTS / 2, pose, 255, 0.));
        assert!(!batch.push(12, pose, 255, 0.));
        assert!(batch.push(MAX_SHOOTS / 2, pose, 87, 1.));
        assert!(!batch.push(MAX_SHOOTS / 2, pose, 255, 0.));
        assert_eq!(batch.trees[0][3], [1., 0., 0., 0.]);
        assert_eq!(batch.trees[1][3], [1., 87., 1., 0.]);
        assert_eq!(PAGES, 480);
        assert_eq!(COUNTS / 4, PAGES as u64 + 96 + TIERS as u64);
    }

    #[test]
    fn every_draw_fits_one_authored_grid_and_one_transform_page() {
        let limits = std::array::from_fn(|i| GRIDS.get(i).map_or(1, |g| g.0));
        let work = Workspace::new([limits; 3]).unwrap();
        assert_eq!(
            PAGE as usize,
            crate::pbr::instances::InstanceTier::Full.bytes()
        );
        assert_eq!(END[9] * 3, GRASS);
        assert!(END.windows(2).all(|w| w[0] < w[1]));
        let mut base = 0;
        for (bin, ((n, w), range)) in GRIDS.into_iter().zip(work.ranges[0]).enumerate() {
            let copies = if bin >= 8 { PACK } else { 1 };
            assert_eq!(range.index_count as usize, copies * n * w * 6);
            for leaf in 0..copies {
                let end = base + (n + 1) * (w + 1);
                let start = (range.first_index as usize + leaf * n * w * 6) * 4;
                for &word in work.indices[start..start + n * w * 24].as_chunks::<4>().0 {
                    let idx = u32::from_le_bytes(word) as usize;
                    assert!((base..end).contains(&idx));
                    if bin >= 8 {
                        let offset = idx * 48 + 8;
                        assert_eq!(
                            f32::from_le_bytes(
                                work.vertices[offset..offset + 4].try_into().unwrap()
                            ),
                            -1. - leaf as f32
                        );
                    }
                }
                base = end;
            }
        }
        for ((copies, n, w), range) in SPRIG.into_iter().zip(work.sprig) {
            assert_eq!(range.index_count as usize, copies * n * w * 6);
            let end = base + copies * (n + 1) * (w + 1);
            let start = range.first_index as usize * 4;
            for &word in work.indices[start..start + range.index_count as usize * 4]
                .as_chunks::<4>()
                .0
            {
                assert!((base..end).contains(&(u32::from_le_bytes(word) as usize)));
            }
            base = end;
        }
        assert_eq!(base * 48, work.vertices.len());
        assert_eq!(
            (work.vertices.len() as u64, work.indices.len() as u64),
            grid_bytes()
        );
    }
}
