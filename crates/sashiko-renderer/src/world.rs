//! Resident clustered vegetation for single-sample HDR scenes.
//! One page is partitioned into sixteen independently versioned blocks.
//! Commands, bins and uploads are bounded at preparation.
use crate::core::{
    capacity::{GraphRequirements, Preparation},
    graph::*,
    program::{ManagedProgram, ManagedRasterProgram},
    runtime::{FrameSubmission, Runtime},
};
use crate::pbr::{Sun, ViewInput};
use crate::pipeline::PipelineResult;
use std::sync::atomic::{AtomicU64, Ordering};
#[allow(unsafe_code)]
mod program;

pub const CAPACITY: usize = 4096;
pub const BLOCK_SIZE: usize = 256;
const BLOCKS: usize = CAPACITY / BLOCK_SIZE;
// Cross over to one contiguous transfer when more than half a page changes.
const PATCH_LIMIT: usize = BLOCKS / 2;
const BINS: usize = 4;
const RECORD: usize = 64;
const DATA: u64 = (CAPACITY * RECORD) as u64;
const BLOCK: u64 = (BLOCK_SIZE * RECORD) as u64;
const LIST: u64 = (64 + BINS as u64 * CAPACITY as u64) * 4;
const CAMERA: u64 = 128;
const PASS: &str = "world cover";
const VERTICES: u64 = 6 * 4 * 12;
const INDICES: u64 = 6 * 6 * 4;
type Packed = [u8; RECORD];
type Camera = [[f32; 4]; 8];

/// Positive distances are detailed members, negative distances a merged far card.
/// Members and their surrogate must share the same center and absolute distance.
#[derive(Clone, Copy, Debug)]
pub struct Cluster {
    pub center: [f32; 3],
    pub distance: f32,
}
#[derive(Clone, Copy, Debug)]
pub enum Material {
    Grass,
    Evergreen,
}
#[derive(Clone, Copy, Debug)]
pub struct Plant {
    pub root: [f32; 3],
    pub height: f32,
    pub half_width: f32,
    pub wind: f32,
    pub range: f32,
    pub material: Material,
    pub albedo: [f32; 3],
    pub cluster: Option<Cluster>,
}
impl Plant {
    fn pack(self) -> Result<Packed, GraphError> {
        let [x, y, z] = self.root;
        let [r, g, b] = self.albedo;
        let [u, v, w, d] = self.cluster.map_or([0.; 4], |c| {
            let [u, v, w] = c.center;
            [u, v, w, c.distance]
        });
        let a = [
            x,
            y,
            z,
            self.height,
            self.half_width,
            self.wind,
            self.range,
            match self.material {
                Material::Grass => 0.,
                Material::Evergreen => 1.,
            },
            r,
            g,
            b,
            0.,
            u,
            v,
            w,
            d,
        ];
        if a.iter().any(|s| !s.is_finite() || s.abs() > 1e7)
            || self.height <= 0.
            || self.half_width <= 0.
            || self.range <= 0.
            || self.albedo.iter().any(|&c| !(0.0..=1.).contains(&c))
            || (self.cluster.is_some() && d == 0.)
        {
            return Err(GraphError::invalid_input(
                "invalid plant dimensions, cluster or reflectance",
            ));
        }
        Ok(*a
            .map(f32::to_le_bytes)
            .as_flattened()
            .first_chunk()
            .unwrap())
    }
}
/// Authoring side of a page. Invalid edits leave the prior revision intact.
pub struct WorldPage {
    slots: Box<[Packed]>,
    versions: [u64; BLOCKS],
}
impl Default for WorldPage {
    fn default() -> Self {
        Self {
            slots: vec![[0; RECORD]; CAPACITY].into_boxed_slice(),
            versions: [0; BLOCKS],
        }
    }
}
impl WorldPage {
    pub fn set(&mut self, index: usize, plant: Option<Plant>) -> Result<(), GraphError> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let slot = self
            .slots
            .get_mut(index)
            .ok_or_else(|| GraphError::invalid_input("world page capacity exceeded"))?;
        let bytes = plant.map_or(Ok([0; RECORD]), Plant::pack)?;
        if *slot != bytes {
            self.versions[index / BLOCK_SIZE] = NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| GraphError::invalid_input("world revision exhausted"))?;
            *slot = bytes;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// CPU reference culling, with the same indirect encoder and raster as the GPU paths.
    Cpu,
    /// On-device classification and compaction.
    Frustum,
    /// As Frustum, with current-frame occlusion against the opaque scene.
    HiZ,
}

#[derive(Debug, Clone, Copy)]
pub struct WorldView {
    pub visibility: Visibility,
    /// Projected half-width for the switch to the detailed pair of cards.
    pub detail_pixels: f32,
    /// Stable grass density from 0 to 1. Does not thin trees.
    pub density: f32,
    /// Vertex wind phase in radians, normally driven by simulation time.
    pub wind_phase: f32,
}
impl Default for WorldView {
    fn default() -> Self {
        Self {
            visibility: Visibility::Frustum,
            detail_pixels: 12.,
            density: 1.,
            wind_phase: 0.,
        }
    }
}

#[derive(Clone)]
pub struct WorldPrograms {
    init: ManagedProgram,
    patch: ManagedProgram,
    reset: ManagedProgram,
    cull: ManagedProgram,
    occlude: ManagedProgram,
    z: ManagedProgram,
    reduce: ManagedProgram,
    draw: ManagedRasterProgram,
}

fn levels([w, h]: [u32; 2]) -> [ImageDesc; 2] {
    [4, 16].map(|s| ImageDesc::rgba16_float(w.div_ceil(s), h.div_ceil(s)))
}

impl WorldPrograms {
    pub(crate) fn reserve(
        &self,
        p: &mut Preparation,
        extent: [u32; 2],
        samples: SampleCount,
    ) -> Result<(), GraphError> {
        if samples != SampleCount::X1 {
            return Err(GraphError::invalid_input(
                "world cover requires single-sample depth",
            ));
        }
        for desc in levels(extent) {
            p.reserve_transient_image(PASS, desc)?;
        }
        let [templates, commands] = IndexedInstanceBatch::required_buffers(BINS)?;
        for size in [
            VERTICES,
            INDICES,
            CAMERA,
            DATA,
            DATA,
            LIST,
            BLOCK,
            16,
            templates.size,
            commands.size,
        ] {
            p.reserve_buffer(BufferDesc { size }, 1)?;
        }
        for _ in 1..PATCH_LIMIT {
            p.reserve_buffer(BufferDesc { size: BLOCK }, 1)?;
            p.reserve_buffer(BufferDesc { size: 16 }, 1)?;
            p.reserve_dispatch(PASS, &self.patch)?;
            p.add_graph_requirements(GraphRequirements {
                resources: 2,
                passes: 2,
                accesses: 2,
                name_bytes: 4 * PASS.len(),
                ..Default::default()
            })?;
        }
        p.add_graph_requirements(GraphRequirements::imports(PASS, 1, 1)?)?;
        p.add_graph_requirements(GraphRequirements {
            resources: 10,
            passes: 7,
            accesses: 8,
            upload_bytes: (CAMERA + VERTICES + INDICES + DATA + LIST + templates.size) as usize,
            name_bytes: 512,
            ..Default::default()
        })?;
        for program in [
            &self.init,
            &self.patch,
            &self.z,
            &self.reduce,
            &self.reset,
            &self.cull,
            &self.occlude,
            &ManagedProgram::indexed_indirect_encoder(),
        ] {
            p.reserve_dispatch(PASS, program)?;
        }
        p.reserve_raster_pass(PASS, SampleCount::X1, |pass| {
            pass.attachment()?;
            pass.attachment()?;
            pass.indirect_batches(&self.draw, BINS)
        })
    }
}
fn upload(g: &mut Graph, bytes: &[u8]) -> Result<BufferHandle, GraphError> {
    let b = g.buffer(
        PASS,
        BufferDesc {
            size: bytes.len() as u64,
        },
    )?;
    g.upload_buffer(PASS, b, 0, bytes)?;
    Ok(b)
}
fn buffer(binding: u32, buffer: BufferHandle, size: u64) -> Binding {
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
fn image(binding: u32, view: ImageView) -> Binding {
    Binding {
        group: 0,
        binding,
        resource: BindingResource::ImageView(view),
    }
}

#[derive(Clone, Copy)]
struct Pending {
    data: BufferHandle,
    versions: [u64; BLOCKS],
    options: WorldView,
}
pub(crate) struct State {
    resident: Option<ImportBuffer>,
    versions: [u64; BLOCKS],
    pending: Option<Pending>,
    recorded: bool,
    batch: std::cell::RefCell<IndexedInstanceBatch>,
    cpu: Box<[Packed]>,
    list: Box<[[u8; 4]]>,
    cpu_lod: [Box<[i8]>; 2],
    cpu_valid: bool,
    reset: bool,
}
impl State {
    pub(crate) fn new() -> Result<Box<Self>, GraphError> {
        Ok(Box::new(Self {
            resident: None,
            versions: [0; BLOCKS],
            pending: None,
            recorded: false,
            batch: IndexedInstanceBatch::new(BINS)?.into(),
            cpu: vec![[0; RECORD]; CAPACITY].into_boxed_slice(),
            list: vec![[0; 4]; LIST as usize / 4].into_boxed_slice(),
            cpu_lod: std::array::from_fn(|_| vec![0; CAPACITY].into_boxed_slice()),
            cpu_valid: false,
            reset: true,
        }))
    }
    pub(crate) fn begin(&mut self) -> &mut Self {
        self.pending = None;
        self.recorded = false;
        self
    }
    pub(crate) fn cut(&mut self) {
        self.reset = true;
        self.cpu_valid = false;
    }
    pub(crate) fn accept(&mut self, s: &FrameSubmission) -> PipelineResult<()> {
        if let Some(p) = self.pending.take().filter(|_| self.recorded) {
            self.resident = Some(s.export_buffer(p.data)?);
            self.versions = p.versions;
            self.cpu_valid = p.options.visibility == Visibility::Cpu;
            if self.cpu_valid {
                self.cpu_lod.swap(0, 1);
            }
            self.reset = self.cpu_valid;
        } else {
            self.cut();
        }
        Ok(())
    }
    pub(crate) fn close(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        if let Some(b) = &self.resident {
            rt.delete(b.key())?;
            self.resident = None;
        }
        Ok(())
    }
    pub(crate) fn update(
        &mut self,
        g: &mut Graph,
        programs: &WorldPrograms,
        page: &WorldPage,
        options: WorldView,
    ) -> Result<usize, GraphError> {
        if self.pending.is_some()
            || !(0.01..=65536.).contains(&options.detail_pixels)
            || !(0.0..=1.).contains(&options.density)
            || !options.wind_phase.is_finite()
        {
            return Err(GraphError::invalid_input(
                "duplicate world layer or invalid settings",
            ));
        }
        let data = if let Some(b) = &self.resident {
            g.import_buffer(PASS, b)?
        } else {
            g.buffer(PASS, BufferDesc { size: DATA })?
        };
        let dirty = (0..BLOCKS).filter(|&i| self.versions[i] != page.versions[i]);
        let count = dirty.clone().count();
        let size = if self.resident.is_none() || count > PATCH_LIMIT {
            let source = upload(g, page.slots.as_flattened())?;
            g.dispatch(
                PASS,
                &programs.init,
                &[buffer(1, source, DATA), buffer(2, data, DATA)],
            )?;
            DATA as usize
        } else {
            for i in dirty {
                let part = upload(
                    g,
                    page.slots[i * BLOCK_SIZE..(i + 1) * BLOCK_SIZE].as_flattened(),
                )?;
                let index = upload(g, &(i as u128).to_le_bytes())?;
                g.dispatch(
                    PASS,
                    &programs.patch,
                    &[
                        buffer(1, part, BLOCK),
                        buffer(2, data, DATA),
                        buffer(3, index, 16),
                    ],
                )?;
            }
            count * BLOCK as usize
        };
        if options.visibility == Visibility::Cpu {
            self.cpu.copy_from_slice(&page.slots);
        }
        self.pending = Some(Pending {
            data,
            versions: page.versions,
            options,
        });
        Ok(size)
    }
    pub(crate) fn prepare_draw<'a>(
        &'a mut self,
        g: &mut Graph,
        programs: &'a WorldPrograms,
        camera: ViewInput,
        sun: Sun,
        extent: [u32; 2],
    ) -> Result<Option<Draw<'a>>, GraphError> {
        let Some(pending) = self.pending else {
            return Ok(None);
        };
        let Pending { data, options, .. } = pending;
        let mut params = [[0.; 4]; 8];
        let m = camera.clip_from_world();
        params[..4].copy_from_slice(&m);
        params[4][..3].copy_from_slice(&camera.eye());
        let focal = (m[0][1] * m[0][1] + m[1][1] * m[1][1] + m[2][1] * m[2][1]).sqrt()
            * extent[1] as f32
            * 0.5;
        params[5] = [
            extent[0] as f32,
            extent[1] as f32,
            focal,
            options.detail_pixels,
        ];
        let scale =
            camera.pre_exposure * (0.18 + 0.42 * sun.direction()[1].max(0.)) / std::f32::consts::PI;
        params[6][..3].copy_from_slice(&sun.rgb_lux().map(|x| (x * scale).min(65504.)));
        params[7] = [
            options.density,
            if self.reset { 1. } else { 0. },
            options.wind_phase,
            0.,
        ];
        let view = upload(
            g,
            params
                .map(|v| v.map(f32::to_le_bytes))
                .as_flattened()
                .as_flattened(),
        )?;
        let list = g.buffer(PASS, BufferDesc { size: LIST })?;
        if options.visibility == Visibility::Cpu {
            self.reference(&params, pending);
            g.upload_buffer(PASS, list, 0, self.list.as_flattened())?;
        }
        self.recorded = true;
        Ok(Some(Draw {
            programs,
            data,
            view,
            list,
            visibility: options.visibility,
            batch: &self.batch,
        }))
    }

    // Reference path for A/B captures. Uses the same geometry, density and sorting
    // buckets. CPU readback of depth would serialize the pipeline, so it omits Hi-Z.
    fn reference(&mut self, cam: &Camera, pending: Pending) {
        let mut counts = [0usize; BINS];
        let [old, next] = &mut self.cpu_lod;
        self.list.fill([0; 4]);
        let distance = |[x, y, z]: [f32; 3]| {
            ((x - cam[4][0]).powi(2) + (y - cam[4][1]).powi(2) + (z - cam[4][2]).powi(2)).sqrt()
        };
        for (i, packed) in self.cpu.iter().enumerate() {
            let mut state = if self.cpu_valid
                && self.versions[i / BLOCK_SIZE] == pending.versions[i / BLOCK_SIZE]
            {
                old[i]
            } else {
                0
            };
            next[i] = state;
            let p: [f32; 16] = std::array::from_fn(|n| {
                f32::from_le_bytes(packed[n * 4..n * 4 + 4].try_into().unwrap())
            });
            if p[3] == 0. {
                continue;
            }
            let center = [p[0], p[1] + p[3] * 0.5, p[2]];
            let mut weight = ((p[6] - distance(center)) * 8. / p[6]).clamp(0., 1.);
            if p[15] != 0. {
                let blend =
                    ((1.1 - distance([p[12], p[13], p[14]]) / p[15].abs()) * 5.).clamp(0., 1.);
                weight *= if p[15] > 0. { blend } else { 1. - blend };
            }
            if p[7] == 0. {
                let rank = ((p[0].to_bits().wrapping_mul(2654435761)
                    ^ p[2].to_bits().wrapping_mul(2246822519))
                    >> 24) as f32
                    / 256.;
                weight *= ((cam[7][0] - rank) * 16.).clamp(0., 1.);
            }
            let coverage = (weight * 255.).round() as u32;
            if coverage == 0 {
                continue;
            }
            let clip: [f32; 4] = std::array::from_fn(|j| {
                center[0] * cam[0][j] + center[1] * cam[1][j] + center[2] * cam[2][j] + cam[3][j]
            });
            let span: [f32; 4] = std::array::from_fn(|j| {
                (p[4] + p[5].abs()) * (cam[0][j].abs() + cam[2][j].abs())
                    + p[3] * 0.5 * cam[1][j].abs()
                    + 0.0001
            });
            let w = clip[3] + span[3];
            if w <= 0.
                || clip[2] + span[2] < 0.
                || clip[2] - span[2] > w
                || (0..2).any(|j| clip[j].abs() - span[j] > w)
            {
                continue;
            }
            let ratio = p[4] * cam[5][2] / clip[3].max(0.01) / cam[5][3];
            if ratio > 1.12 {
                state = 1
            } else if ratio < 0.88 {
                state = -1
            }
            next[i] = state;
            let detail = (((ratio - 1.) * 2. + 0.5 + 0.08 * state as f32).clamp(0., 1.) * 255.)
                .round() as u32;
            let bin = if p[7] == 0. { 0 } else { 2 };
            for (j, active) in [(bin, detail > 0), (bin + 1, detail < 255)] {
                if active {
                    self.list[64 + j * CAPACITY + counts[j]] =
                        (i as u32 | (coverage << 12) | (detail << 20)).to_le_bytes();
                    counts[j] += 1;
                }
            }
        }
        for (dst, n) in self.list.iter_mut().zip(counts) {
            *dst = (n as u32).to_le_bytes();
        }
    }
}

/// Graph-local inputs. The PBR recipe supplies depth only after all opaque
/// draws; the prepared command encoder is borrowed for that recording alone.
#[derive(Clone, Copy)]
pub(crate) struct Draw<'a> {
    programs: &'a WorldPrograms,
    data: BufferHandle,
    view: BufferHandle,
    list: BufferHandle,
    visibility: Visibility,
    batch: &'a std::cell::RefCell<IndexedInstanceBatch>,
}
impl Draw<'_> {
    pub(crate) fn record(
        self,
        g: &mut Graph,
        color: ImageHandle,
        depth: ImageHandle,
    ) -> Result<(), GraphError> {
        let Self {
            programs: p,
            data,
            view,
            list,
            ..
        } = self;
        let desc = g.image_desc(depth)?;
        let extent = [desc.width, desc.height];
        let bindings = [
            buffer(0, view, CAMERA),
            buffer(1, data, DATA),
            buffer(2, list, LIST),
        ];
        if self.visibility != Visibility::Cpu {
            g.dispatch(PASS, &p.reset, &[buffer(0, list, LIST)])?;
            if self.visibility == Visibility::HiZ {
                let mut src = depth;
                for (desc, k) in levels(extent).into_iter().zip([&p.z, &p.reduce]) {
                    let out = g.image(PASS, desc)?;
                    g.dispatch(
                        PASS,
                        k,
                        &[
                            image(0, g.image_view(src, 0, 0)?),
                            Binding {
                                group: 1,
                                ..image(0, g.image_view(out, 0, 0)?)
                            },
                        ],
                    )?;
                    src = out;
                }
                g.dispatch(
                    PASS,
                    &p.occlude,
                    &[
                        bindings[0],
                        bindings[1],
                        bindings[2],
                        image(3, g.image_view(src, 0, 0)?),
                    ],
                )?;
            } else {
                g.dispatch(PASS, &p.cull, &bindings)?;
            }
        }
        g.export_buffer(data)?;
        // The two detailed materials each have a crossed pair of cards. The
        // other two bins use a single camera-facing impostor with matching fade.
        let vertices = [0u32, 4, 1, 2, 6, 3].map(|kind| {
            [[-1f32, 0.], [1., 0.], [-1., 1.], [1., 1.]]
                .map(|[x, y]| [x, y, f32::from_bits(1f32.to_bits() | kind)].map(f32::to_le_bytes))
        });
        let indices = std::array::from_fn::<_, 6, _>(|i| {
            [0, 1, 2, 2, 1, 3].map(|j| (i as u32 * 4 + j).to_le_bytes())
        });
        let vb = upload(g, vertices.as_flattened().as_flattened().as_flattened())?;
        let ib = upload(g, indices.as_flattened().as_flattened())?;
        let mut batch = self
            .batch
            .try_borrow_mut()
            .map_err(|_| GraphError::invalid_input("world batch is already recording"))?;
        batch.clear();
        for (first_index, index_count) in [(0, 12), (12, 6), (18, 12), (30, 6)] {
            batch.push(
                vb,
                ib,
                IndexedIndirectTemplate {
                    first_index,
                    index_count,
                },
                CAPACITY as u32,
            )?;
        }
        let encoded = batch.encode(g, PASS, list)?;
        let set = g.raster_bindings(&p.draw, &bindings)?;
        let attachment = |view| Attachment {
            view,
            load: LoadOp::Load,
            store: StoreOp::Store,
        };
        g.raster(
            PASS,
            RasterAttachments {
                colors: &[attachment(g.image_view(color, 0, 0)?)],
                color_resolves: &[],
                depth: Some(Attachment {
                    view: g.image_view(depth, 0, 0)?,
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                }),
            },
            |pass| {
                for args in encoded.commands() {
                    pass.draw_indirect(&p.draw, args, Some(set), RasterConstants::default())?;
                }
                Ok(())
            },
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
