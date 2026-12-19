//! GPU expansion of read-only, fixed-tick effect snapshots.
use crate::core::{
    capacity::{GraphRequirements, Preparation},
    graph::*,
    program::{ManagedProgram, ManagedRasterProgram},
};
use crate::passes::temporal::Atmosphere;
use crate::pbr::{Sun, ViewInput};
use sashiko_vfx::{Batch, Blend, Kind, VfxCapacity, VfxWorld};
#[allow(unsafe_code)]
mod program;
pub mod rain;

const CAMERA: u64 = 21 * 16;
const LANES: u32 = 4096;
const BINS: usize = 6;
const STRIDE: usize = 11 * 16;
const MAX_RUNS: usize = 128;
const RUNS: u64 = (STRIDE * MAX_RUNS) as u64;
const DATA: u64 = LANES as u64 * 96;
const LIST: u64 = (64 + BINS as u64 * LANES as u64) * 4;
const VERTICES: u64 = 12 * 4 * BINS as u64;
const INDICES: u64 = 4 * 6 * BINS as u64;
const PASS: &str = "vfx";
const SIM: &str = "simulate particles";
const RESET: &str = "reset visible particles";
const ENCODE: &str = "encode particle draws";

#[derive(Clone)]
pub struct VfxPrograms {
    reset: ManagedProgram,
    sim: ManagedProgram,
    world: [ManagedRasterProgram; 2],
    fog: Option<[ManagedRasterProgram; 2]>,
    screen: [ManagedRasterProgram; 2],
    world_pages: usize,
    overlay_pages: Vec<usize>,
}

fn pages(c: VfxCapacity) -> usize {
    if c.particles == 0 || c.batches == 0 {
        return 0;
    }
    // Each extra page consumes 4096 particles or 128 complete runs.
    1 + ((c.particles - 1) / LANES) as usize + (c.batches - 1) / MAX_RUNS
}

impl VfxPrograms {
    // Two shared geometry uploads and up to two raster passes per layer.
    // Each page uploads camera/runs/templates, then resets, simulates and encodes.
    #[cfg(all(
        windows,
        feature = "presentation",
        any(feature = "vulkan", feature = "d3d12")
    ))]
    pub(crate) fn profile_passes(&self) -> usize {
        std::iter::once(self.world_pages)
            .chain(self.overlay_pages.iter().copied())
            .filter(|&n| n > 0)
            .map(|n| 4 + 6 * n)
            .sum()
    }
    pub fn reserve(&self, p: &mut Preparation, samples: SampleCount) -> Result<(), GraphError> {
        self.reserve_for_view(p, samples, false)
    }
    pub(crate) fn reserve_for_view(
        &self,
        p: &mut Preparation,
        samples: SampleCount,
        fog: bool,
    ) -> Result<(), GraphError> {
        if self.world_pages > 0 && samples != SampleCount::X1 {
            return Err(GraphError::invalid_input(
                "world VFX needs single sample depth",
            ));
        }
        for (screen, n) in std::iter::once((false, self.world_pages))
            .chain(self.overlay_pages.iter().map(|&n| (true, n)))
        {
            if n == 0 {
                continue;
            }
            let pair = if screen { &self.screen } else { &self.world };
            for size in [VERTICES, INDICES] {
                p.reserve_buffer(BufferDesc { size }, 1)?
            }
            p.add_graph_requirements(GraphRequirements {
                resources: 2,
                passes: 3,
                accesses: 4,
                upload_bytes: (VERTICES + INDICES) as usize,
                name_bytes: 128,
                ..Default::default()
            })?;
            p.add_graph_requirements(GraphRequirements::imports("VFX atlas", 1, 1)?)?;
            let [templates, commands] = IndexedInstanceBatch::required_buffers(BINS)?;
            for _ in 0..n {
                for size in [CAMERA, RUNS, DATA, LIST, templates.size, commands.size] {
                    p.reserve_buffer(BufferDesc { size }, 1)?;
                }
                p.add_graph_requirements(GraphRequirements {
                    resources: 6,
                    passes: 3,
                    accesses: 3,
                    upload_bytes: (CAMERA + RUNS + templates.size) as usize,
                    name_bytes: 256,
                    ..Default::default()
                })?;
                p.reserve_dispatch(RESET, &self.reset)?;
                p.reserve_dispatch(SIM, &self.sim)?;
                p.reserve_dispatch(ENCODE, &ManagedProgram::indexed_indirect_encoder())?;
            }
            if !screen {
                p.reserve_raster_pass(PASS, SampleCount::X1, |pass| {
                    pass.attachment()?;
                    pass.indirect_batches(&pair[0], n)
                })?;
            }
            let pair = if !screen && fog {
                self.fog.as_ref().ok_or_else(|| {
                    GraphError::invalid_input("enable VfxPrograms::with_froxel for world effects")
                })?
            } else {
                pair
            };
            p.reserve_raster_pass(PASS, SampleCount::X1, |pass| {
                pass.attachment()?;
                pass.indirect_batches(&pair[0], n * if screen { 2 } else { 4 })?;
                pass.indirect_batches(&pair[1], n)
            })?;
        }
        Ok(())
    }
}

type Camera = [[f32; 4]; 21];

fn camera(
    stable: ViewInput,
    view: ViewInput,
    extent: [u32; 2],
    sun: Sun,
    air: Option<Atmosphere>,
) -> Result<Camera, GraphError> {
    let mut data = [[0.; 4]; 21];
    let matrix = view.clip_from_world();
    data[..4].copy_from_slice(&matrix);
    data[4..8].copy_from_slice(&view.inverse()?.columns());
    let [x, y, z] = view.eye();
    data[8] = [
        x,
        y,
        z,
        if matches!(view.projection(), crate::pbr::Projection::Orthographic) {
            2.
        } else {
            1.
        },
    ];
    data[9] = [extent[0] as f32, extent[1] as f32, 0., view.pre_exposure];
    // Temporal projection adds jitter * clip.w to the two clip coordinates.
    let i = (0..4)
        .max_by(|&a, &b| matrix[a][3].abs().total_cmp(&matrix[b][3].abs()))
        .unwrap();
    if matrix[i][3] != 0. {
        for j in 0..2 {
            data[10][j] = (matrix[i][j] - stable.clip_from_world()[i][j]) / matrix[i][3];
        }
    }
    if let Some(air) = air {
        let (aerosol, profile) = air.coefficients(y);
        data[10][2..].copy_from_slice(&profile);
        data[11] = aerosol;
        let [sx, sy, sz] = sun.direction();
        data[12] = [sx, sy, sz, 0.];
        let rgb = sun
            .rgb_lux()
            .map(|v| (v * (view.pre_exposure / std::f32::consts::PI)).min(65504.));
        data[13][..3].copy_from_slice(&rgb);
        data[14..16].copy_from_slice(&Atmosphere::daylight(profile[1], sy, rgb));
    }
    data[16..20].copy_from_slice(&stable.clip_from_world());
    data[20][0] = 60.;
    Ok(data)
}
fn screen_camera([w, h]: [u32; 2]) -> Result<Camera, GraphError> {
    if w == 0 || h == 0 {
        return Err(GraphError::invalid_input("empty logical VFX viewport"));
    }
    let mut c = [[0.; 4]; 21];
    c[0][0] = 2. / w as f32;
    c[1][1] = 2. / h as f32;
    c[3] = [-1., -1., 0.5, 1.];
    c[9] = [w as f32, h as f32, 0., 1.];
    Ok(c)
}

// A streak can cross the lens even when both endpoints are far away.
fn ribbon_opacity(a: [f32; 3], b: [f32; 3], eye: [f32; 3], [near, far]: [f32; 2]) -> f32 {
    let dot = |v: [f32; 3], w: [f32; 3]| v[0] * w[0] + v[1] * w[1] + v[2] * w[2];
    let p = std::array::from_fn(|i| a[i] - eye[i]);
    let v = std::array::from_fn(|i| b[i] - a[i]);
    let t = (-dot(p, v) / dot(v, v).max(f32::MIN_POSITIVE)).clamp(0., 1.);
    let q = std::array::from_fn(|i| p[i] + t * v[i]);
    let u = ((dot(q, q).sqrt() - near) / (far - near)).clamp(0., 1.);
    u * u * (3. - 2. * u)
}

fn pack(
    b: &Batch<'_>,
    start: u32,
    end: u32,
    offset: u32,
    light: f32,
    opacity: f32,
    out: &mut [u8],
) {
    let e = b.emitter;
    let v = |[x, y, z]: [f32; 3], w| [x, y, z, w];
    let mix = |a: f32, z: f32| a + (z - a) * b.fraction;
    let mut rect = b.sprite.rect;
    let frames = b.sprite.frames as f32;
    rect[2] /= frames;
    rect[0] += rect[2] * (b.fraction * frames).floor().min(frames - 1.);
    let kind = match e.kind {
        Kind::Sprite => 0.,
        Kind::Ribbon => 1.,
        Kind::Decal => 2.,
    };
    let rows = [
        [start, end, b.seed, offset].map(f32::from_bits),
        v(b.position, b.age),
        v(e.spread, b.fraction),
        v(e.velocity, e.drag),
        v(e.scatter, kind),
        v(e.gravity, u32::from(e.blend == Blend::Additive) as f32),
        v(b.wind, b.angle + mix(e.rotation[0], e.rotation[1])),
        v(
            if e.kind == Kind::Ribbon {
                b.end
            } else {
                e.normal
            },
            mix(e.size[0], e.size[1]),
        ),
        std::array::from_fn(|i| {
            mix(e.color[0][i], e.color[1][i]) * if i == 3 { opacity } else { light }
        }),
        rect,
        [e.stretch, e.softness, e.depth, b.age * e.scroll],
    ];
    out.copy_from_slice(
        rows.map(|row| row.map(f32::to_le_bytes))
            .as_flattened()
            .as_flattened(),
    );
}

struct Page {
    camera: BufferHandle,
    data: BufferHandle,
    list: BufferHandle,
    args: [IndexedIndirectArgs; BINS],
    mask: u8,
    // Set only for this graph checkout, after the view depth is known.
    bindings: [std::cell::Cell<Option<RasterBindings>>; 3],
}
/// Per-world CPU workspaces are allocated once. Graph handles are overwritten
/// on every checkout, never carried across submissions.
pub struct VfxLayer {
    pub world: VfxWorld,
    pub rain: rain::RainRenderer,
    radiance_scale: f32,
    ribbon_near_fade: Option<[f32; 2]>,
    runs: Box<[u8]>,
    batch: IndexedInstanceBatch,
    chunks: Vec<Page>,
}
impl VfxLayer {
    pub fn new(world: VfxWorld) -> Result<Self, GraphError> {
        let n = pages(world.capacity());
        Ok(Self {
            world,
            rain: rain::RainRenderer::default(),
            radiance_scale: 1.,
            ribbon_near_fade: None,
            runs: vec![0; RUNS as usize].into_boxed_slice(),
            batch: IndexedInstanceBatch::new(BINS)?,
            chunks: Vec::with_capacity(n),
        })
    }
    /// Scale linear RGB only. The default keeps authored radiance unchanged.
    pub fn set_radiance_scale(&mut self, scale: f32) -> Result<(), GraphError> {
        if !(0.0..=65504.).contains(&scale) {
            return Err(GraphError::invalid_input("invalid effect radiance scale"));
        }
        self.radiance_scale = scale;
        Ok(())
    }
    /// Fade perspective ribbons from transparent to full opacity over a
    /// world-space distance range from the lens. `None` (default) disables
    /// fading. This does not change the simulation, overlays or orthographic views.
    pub fn set_ribbon_near_fade(&mut self, range: Option<[f32; 2]>) -> Result<(), GraphError> {
        if let Some([near, far]) = range
            && !(near >= 0. && near < far && far.is_finite())
        {
            return Err(GraphError::invalid_input("invalid ribbon fade range"));
        }
        self.ribbon_near_fade = range;
        Ok(())
    }
    pub fn recorded_pages(&self) -> usize {
        self.chunks.len()
    }
    /// Indirect commands prepared on the last recording, including buckets
    /// whose visible count is later resolved to zero by the GPU.
    pub fn recorded_draws(&self) -> usize {
        self.chunks
            .iter()
            .map(|p| p.mask.count_ones() as usize)
            .sum()
    }
    pub(crate) fn reset_recording(&mut self) {
        self.chunks.clear();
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
pub(crate) struct DrawList<'a> {
    pages: &'a [Page],
    programs: &'a [ManagedRasterProgram; 2],
    fog: Option<(&'a [ManagedRasterProgram; 2], BufferHandle, ImageView)>,
    atlas: ImageView,
    decals: bool,
    sprites: bool,
}

impl VfxLayer {
    pub(crate) fn world<'a>(
        &'a mut self,
        g: &mut Graph,
        programs: &'a VfxPrograms,
        atlas: ImageView,
        camera_view: (&crate::view::CameraView, ViewInput, Option<ViewInput>, f32),
        sun: Sun,
        air: Option<Atmosphere>,
    ) -> Result<DrawList<'a>, GraphError> {
        let (base, view, previous, dt) = camera_view;
        let mut c = camera(base.camera, view, base.extent, sun, air)?;
        if let Some(prev) = previous.filter(|_| dt > 0.) {
            c[16..20].copy_from_slice(&prev.clip_from_world());
            c[20][0] = 1. / dt.max(0.001);
        }
        // Froxel fog replaces the analytic air, but still needs the key light.
        c[12][..3].copy_from_slice(&sun.direction());
        c[13][..3].copy_from_slice(
            &sun.rgb_lux()
                .map(|v| (v * (view.pre_exposure / std::f32::consts::PI)).min(65504.)),
        );
        self.record(g, programs, atlas, c, programs.world_pages)
    }
    pub(crate) fn overlay<'a>(
        &'a mut self,
        g: &mut Graph,
        programs: &'a VfxPrograms,
        atlas: ImageView,
        logical: [u32; 2],
        index: usize,
    ) -> Result<DrawList<'a>, GraphError> {
        let limit = programs.overlay_pages.get(index).copied().unwrap_or(0);
        self.record(g, programs, atlas, screen_camera(logical)?, limit)
    }
    fn record<'a>(
        &'a mut self,
        g: &mut Graph,
        programs: &'a VfxPrograms,
        atlas: ImageView,
        mut camera: Camera,
        limit: usize,
    ) -> Result<DrawList<'a>, GraphError> {
        self.chunks.clear();
        let [x, y, z, projection] = camera[8];
        let screen = projection == 0.;
        let fade = self.ribbon_near_fade.filter(|_| projection == 1.);
        let stats = self.world.stats();
        let vertices = std::array::from_fn::<_, BINS, _>(|bin| {
            [[-1f32, -1.], [1., -1.], [-1., 1.], [1., 1.]].map(|[x, y]| {
                [x, y, f32::from_bits(1f32.to_bits() | bin as u32)].map(f32::to_le_bytes)
            })
        });
        let indices = std::array::from_fn::<_, BINS, _>(|bin| {
            [0, 1, 2, 2, 1, 3].map(|i| (bin as u32 * 4 + i).to_le_bytes())
        });
        let vb = upload(g, vertices.as_flattened().as_flattened().as_flattened())?;
        let ib = upload(g, indices.as_flattened().as_flattened())?;
        let mut batches = self.world.batches();
        let mut current = batches.next();
        let mut offset = 0;
        let mut rain = 0;
        let total = if screen { 0 } else { self.rain.len() };
        camera[20][1] = self.rain.shutter_s;
        camera[20][2] = self.radiance_scale;
        while current.is_some() || rain < total {
            if self.chunks.len() >= limit || self.chunks.len() == self.chunks.capacity() {
                return Err(GraphError::invalid_input(
                    "VFX exceeds prepared page capacity",
                ));
            }
            let (mut index, mut count, mut mask) = (0, 0, 0u8);
            while rain < total && count < MAX_RUNS && index < LANES {
                let (n, last) = self.rain.pack(
                    rain,
                    index,
                    offset,
                    &mut self.runs[count * STRIDE..(count + 1) * STRIDE],
                );
                index += n;
                count += 1;
                mask |= 15;
                if last {
                    rain += 1;
                    offset = 0;
                } else {
                    offset += n;
                }
            }
            while let Some(b) = &current {
                if index == LANES || count == MAX_RUNS {
                    break;
                }
                let n = (LANES - index).min(b.count - offset);
                if b.emitter.kind == Kind::Decal {
                    mask |= 1 << 5
                } else if b.emitter.blend == Blend::Additive {
                    mask |= 1 << 4
                } else {
                    mask |= if screen { 1 << 3 } else { 15 }
                };
                let opacity = match (b.emitter.kind, fade) {
                    (Kind::Ribbon, Some(range)) => {
                        ribbon_opacity(b.position, b.end, [x, y, z], range)
                    }
                    _ => 1.,
                };
                pack(
                    b,
                    index,
                    index + n,
                    offset,
                    self.radiance_scale,
                    opacity,
                    &mut self.runs[count * STRIDE..(count + 1) * STRIDE],
                );
                offset += n;
                if offset == b.count {
                    offset = 0;
                    current = batches.next();
                }
                index += n;
                count += 1;
                if index == LANES || count == MAX_RUNS {
                    break;
                }
            }
            camera[9][2] = f32::from_bits(1f32.to_bits() | count as u32);
            let view = upload(
                g,
                camera
                    .map(|v| v.map(f32::to_le_bytes))
                    .as_flattened()
                    .as_flattened(),
            )?;
            let runs = upload(g, &self.runs)?;
            let data = g.buffer(PASS, BufferDesc { size: DATA })?;
            let list = g.buffer(PASS, BufferDesc { size: LIST })?;
            g.dispatch(RESET, &programs.reset, &[buffer(0, list, LIST)])?;
            g.dispatch(
                SIM,
                &programs.sim,
                &[
                    buffer(0, view, CAMERA),
                    buffer(1, runs, RUNS),
                    buffer(2, data, DATA),
                    buffer(3, list, LIST),
                ],
            )?;
            self.batch.clear();
            for bin in 0..BINS {
                self.batch.push(
                    vb,
                    ib,
                    IndexedIndirectTemplate {
                        first_index: bin as u32 * 6,
                        index_count: 6,
                    },
                    LANES,
                )?;
            }
            let encoded = self.batch.encode(g, ENCODE, list)?;
            let mut commands = encoded.commands();
            let args = std::array::from_fn(|_| commands.next().unwrap());
            self.chunks.push(Page {
                camera: view,
                data,
                list,
                args,
                mask,
                bindings: Default::default(),
            });
        }
        Ok(DrawList {
            pages: &self.chunks,
            fog: None,
            programs: if screen {
                &programs.screen
            } else {
                &programs.world
            },
            atlas,
            decals: stats.decals > 0,
            sprites: stats.particles > stats.decals || total > 0,
        })
    }
}

enum Layer {
    World,
    Decals,
    Screen,
}

impl<'a> DrawList<'a> {
    pub(crate) fn with_fog(
        mut self,
        g: &Graph,
        programs: &'a VfxPrograms,
        fog: crate::passes::froxel::FogFrame<'_>,
    ) -> Result<Self, GraphError> {
        self.fog = Some((
            programs
                .fog
                .as_ref()
                .ok_or_else(|| GraphError::invalid_input("missing volumetric VFX"))?,
            fog.params,
            g.image_view(fog.integrated, 0, 0)?,
        ));
        Ok(self)
    }
    pub(crate) fn decals(self) -> Option<Self> {
        self.decals.then_some(self)
    }
    pub(crate) fn sprites(self) -> bool {
        self.sprites
    }
    pub(crate) fn project(
        self,
        g: &mut Graph,
        hdr: ImageHandle,
        depth: ImageHandle,
    ) -> Result<(), GraphError> {
        self.draw(g, hdr, Some(depth), Layer::Decals, None)
    }
    pub(crate) fn compose(
        self,
        g: &mut Graph,
        hdr: ImageHandle,
        depth: ImageHandle,
    ) -> Result<(), GraphError> {
        self.draw(g, hdr, Some(depth), Layer::World, None)
    }
    pub(crate) fn screen(
        self,
        g: &mut Graph,
        hdr: ImageHandle,
        clip: Option<RasterRect>,
    ) -> Result<(), GraphError> {
        self.draw(g, hdr, None, Layer::Screen, clip)
    }
    fn draw(
        self,
        g: &mut Graph,
        target: ImageHandle,
        depth: Option<ImageHandle>,
        layer: Layer,
        clip: Option<RasterRect>,
    ) -> Result<(), GraphError> {
        let view = g.image_view(target, 0, 0)?;
        let depth = depth.map(|d| g.image_view(d, 0, 0)).transpose()?;
        let bins = match layer {
            Layer::World => 0..5,
            Layer::Decals => 5..6,
            Layer::Screen => 0..6,
        };
        let mask = bins.clone().fold(0u8, |m, b| m | (1 << b));
        if !self.pages.iter().any(|page| page.mask & mask != 0) {
            return Ok(());
        }
        // A decal cannot sample the integral that it helps produce.
        let fog = self.fog.filter(|_| matches!(layer, Layer::World));
        let programs = fog.map_or(self.programs, |(p, _, _)| p);
        let key = |kind: usize| {
            if matches!(layer, Layer::Decals) && self.fog.is_some() {
                2
            } else {
                kind
            }
        };
        for page in self.pages {
            let slots = [
                buffer(0, page.camera, CAMERA),
                buffer(1, page.data, DATA),
                buffer(2, page.list, LIST),
                image(3, self.atlas),
                image(4, depth.unwrap_or(self.atlas)),
                buffer(
                    5,
                    fog.map_or(page.camera, |(_, u, _)| u),
                    crate::passes::froxel::PARAM_BYTES,
                ),
                image(6, fog.map_or(self.atlas, |(_, _, v)| v)),
                Binding {
                    group: 0,
                    binding: 7,
                    resource: BindingResource::Sampler(
                        crate::core::program::SamplerDescriptor::LinearClamp,
                    ),
                },
            ];
            for (kind, bits) in [0b10_1111, 0b01_0000].into_iter().enumerate() {
                if page.mask & mask & bits != 0 && page.bindings[key(kind)].get().is_none() {
                    let program = &programs[kind];
                    let bindings =
                        g.raster_bindings(program, &slots[..program.bindings().len()])?;
                    page.bindings[key(kind)].set(Some(bindings));
                }
            }
        }
        // Keep the color attachment open across depth buckets and pages.
        g.raster(
            PASS,
            RasterAttachments {
                colors: &[Attachment {
                    view,
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                }],
                color_resolves: &[],
                depth: None,
            },
            |pass| {
                if clip.is_some() {
                    pass.set_scissor(clip)?;
                }
                for bin in bins {
                    let kind = usize::from(bin == 4);
                    for page in self.pages.iter().filter(|p| p.mask & (1 << bin) != 0) {
                        pass.draw_indirect(
                            &programs[kind],
                            page.args[bin],
                            page.bindings[key(kind)].get(),
                            RasterConstants::default(),
                        )?;
                    }
                }
                Ok(())
            },
        )?;
        Ok(())
    }
}

/// Draw onto an initialized linear RGBA16F host target. Use the frame API
/// for automatic atmosphere, temporal history and material ordering.
pub struct VfxTarget {
    pub color: ImageHandle,
    pub atlas: ImageView,
    pub extent: [u32; 2],
    pub clip: Option<RasterRect>,
}
impl VfxLayer {
    /// Host pass for an already shaded opaque scene with matching single-sample depth.
    pub fn draw_world(
        &mut self,
        g: &mut Graph,
        programs: &VfxPrograms,
        target: VfxTarget,
        depth: ImageHandle,
        view: ViewInput,
    ) -> Result<(), GraphError> {
        if self.world.stats().particles == 0 && self.rain.len() == 0 {
            self.chunks.clear();
            return Ok(());
        }
        let cam = camera(view, view, target.extent, Sun::OFF, None)?;
        let d = self.record(g, programs, target.atlas, cam, programs.world_pages)?;
        d.draw(g, target.color, Some(depth), Layer::Decals, target.clip)?;
        d.draw(g, target.color, Some(depth), Layer::World, target.clip)
    }
    /// Host pass in logical pixels. The scissor remains in target pixels.
    pub fn draw_screen(
        &mut self,
        g: &mut Graph,
        programs: &VfxPrograms,
        target: VfxTarget,
        layer: usize,
    ) -> Result<(), GraphError> {
        if self.world.stats().particles == 0 {
            self.chunks.clear();
            return Ok(());
        }
        self.overlay(g, programs, target.atlas, target.extent, layer)?
            .screen(g, target.color, target.clip)
    }
}

#[cfg(test)]
#[test]
fn ribbon_fade_uses_closest_point_and_clamps_to_the_segment() {
    let eye = [3., 1., -2.];
    let alpha = |a, b| ribbon_opacity(a, b, eye, [0.5, 1.5]);
    assert_eq!(alpha([1., 1., -2.], [5., 1., -2.]), 0.);
    assert_eq!(alpha([1., 2., -2.], [5., 2., -2.]), 0.5);
    assert_eq!(alpha([5., 1., -2.], [7., 1., -2.]), 1.);
    assert_eq!(alpha([7., 1., -2.], [4., 1., -2.]), 0.5);
    assert_eq!(alpha(eye, eye), 0.);
    assert_eq!(alpha([3., 1., 0.], [3., 1., 0.]), 1.);
}

#[cfg(all(test, any(feature = "vulkan", all(windows, feature = "d3d12"))))]
mod gpu;
