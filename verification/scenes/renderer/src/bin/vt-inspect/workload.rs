//! Capture-independent source data, shared by the three GPU trials.
mod charts;
mod wide;
use super::Args;
use sashiko_asset::{
    Digest, ImageBlob, ImageBlobFormat, MaterialSlot, ObjectStore,
    scene::{PerspectiveView, ScenePackage},
    vt::{AtlasLayout, ImageTiles, PageLayout, PageProducer, TilePack},
};
use sashiko_asset_renderer::RenderImage;
use sashiko_asset_renderer::scene::RenderCamera;
use sashiko_asset_renderer::vt::{LightmapFlags, LightmapTiles};
use sashiko_renderer_pbr::{
    PipelineResult,
    core::graph::ImageDesc,
    pbr::{LightmapPage, PbrVertex, Sun, SurfaceLightmapIndex},
    view::{CameraView, IDENTITY},
};
use std::sync::Arc;

#[derive(Default)]
pub struct Piece {
    pub vertices: Vec<PbrVertex>,
    pub indices: Vec<u32>,
    pub uv2: Vec<[f32; 2]>,
    pub asset: usize,
}

pub enum Level {
    Color(ImageDesc, Arc<[u8]>),
    Surface(Arc<LightmapPage>),
}
impl Level {
    pub fn desc(&self) -> ImageDesc {
        match self {
            Self::Color(desc, _) => *desc,
            Self::Surface(page) => page.image_desc(),
        }
    }
}

pub struct Asset {
    pub pack: sashiko_asset::vt::Source,
    pub digest: Digest,
    pub slots: u16,
    pub flags: Option<LightmapFlags>,
    pub ordinary: Option<[Level; 2]>,
    pub first: u8,
}

impl Asset {
    fn cook(
        opts: &Args,
        id: usize,
        assets: usize,
        source: &impl PageProducer,
        flags: Option<LightmapFlags>,
        mut level: impl FnMut(u8) -> PipelineResult<Level>,
        size: impl Fn(u8) -> u64,
    ) -> PipelineResult<Self> {
        let share = opts
            .texture_budget()?
            .checked_div(assets as u64)
            .ok_or("empty bake")?;
        let ordinary = opts.budget / assets as u64;
        let layout = source.layout();
        let last = layout.root().mip;
        // Keep a fallback through a whole-image version change. The fixed run
        // can use the same quality upfront, without needing the extra image.
        let first = (0..=last)
            .find(|&m| size(m) + if m == last { 0 } else { size(last) } <= ordinary)
            .ok_or("budget cannot fit an ordinary fallback")?;
        let count = (share / layout.bytes() as u64)
            .min(layout.page_count() as u64)
            .min(u16::MAX.into());
        let slots = (1..=count as u16)
            .rev()
            .find(|&n| AtlasLayout::new(layout, n).is_ok_and(|a| a.bytes() as u64 <= share))
            .ok_or("budget cannot fit a pinned atlas root")?;
        let path = opts.output.join(format!("texture-{id}.vt"));
        let digest = TilePack::cook(&path, source)?;
        Ok(Self {
            pack: Arc::new(TilePack::open(&path, digest)?),
            digest,
            slots,
            flags,
            ordinary: Some([level(last)?, level(first)?]),
            first,
        })
    }
    pub fn levels(&self) -> PipelineResult<&[Level; 2]> {
        self.ordinary
            .as_ref()
            .ok_or_else(|| "procedural VT has no resident chain".into())
    }
    pub fn layout(&self) -> PageLayout {
        self.pack.layout()
    }
}

pub struct Workload {
    screen: [u32; 2],
    route: Option<wide::Route>,
    pub pieces: Vec<Piece>,
    pub assets: Vec<Asset>,
    pub placements: usize,
    pub sun: Sun,
    view: PerspectiveView,
    travel: f32,
}

impl Workload {
    pub fn load(opts: &Args) -> PipelineResult<Self> {
        match opts.scene.as_str() {
            "wide" => wide::build(opts),
            "terrain" => Self::ground(opts, false),
            "shared" => Self::ground(opts, true),
            "bistro" => Self::bistro(opts),
            "charts" => charts::build(opts),
            _ => Err("expected terrain, shared, wide, charts, or bistro".into()),
        }
    }

    /// Translate current screen requests by a constant velocity along +Z.
    /// Sample every fourth hit for a lower weight than visible demand. No
    /// future camera, geometry or second feedback raster is consulted.
    pub fn predict(
        &self,
        frames: u8,
        raster: &sashiko_renderer_pbr::passes::vt::FeedbackRaster,
        stream: &mut sashiko_asset_renderer::vt::VirtualTextures,
    ) -> PipelineResult<()> {
        if frames == 0 {
            return Ok(());
        }
        let route = self
            .route
            .as_ref()
            .ok_or("prediction requires wide terrain")?;
        let layout = self.assets[0].layout();
        let advance = route.speed() * f32::from(frames) / 60. * 120. / f32::from(layout.inner());
        let shifts: [u32; 17] =
            std::array::from_fn(|m| (advance / (1u32 << m) as f32).round() as u32);
        let mut prior = None;
        for sample in raster.samples().step_by(4) {
            if prior == Some(sample) {
                continue;
            }
            prior = Some(sample);
            let (id, mut key) = stream.address(sample).ok_or("invalid prediction input")?;
            let shift = shifts[key.mip as usize];
            if shift != 0 {
                key.xy[1] += shift;
                if key.xy[1] < layout.tiles()[1].div_ceil(1 << key.mip) {
                    stream.prefetch(id, key, 1)?;
                }
            }
        }
        Ok(())
    }

    // Move, hold, turn around in one frame and hold again.
    pub fn camera(&self, frame: usize, frames: usize) -> PipelineResult<CameraView> {
        if let Some(route) = &self.route {
            return route.camera(self, frame, frames);
        }
        let mut view = self.view;
        let approach = (frame as f32 / (frames / 4) as f32).min(1.);
        for i in [0, 2] {
            view.position[i] -= (1. - approach) * self.travel * view.forward[i];
            if frame >= frames / 2 {
                view.forward[i] = -view.forward[i];
            }
        }
        view.camera(self.screen, [0.1, 800.])
    }

    fn ground(opts: &Args, shared: bool) -> PipelineResult<Self> {
        let side = if shared { 1024u32 } else { 4096 };
        let source = pattern(side, shared);
        let producer = ImageTiles::new(&source, [shared; 2])?;
        let full = source.texture_desc(MaterialSlot::BaseColor)?;
        let descriptor = |m: u8| ImageDesc {
            width: side >> m,
            height: side >> m,
            mip_levels: full.mip_levels - u32::from(m),
            ..full
        };
        let size = |m| descriptor(m).byte_len().unwrap();
        let asset = Asset::cook(
            opts,
            0,
            1,
            &producer,
            None,
            |m| {
                Ok(Level::Color(
                    descriptor(m),
                    Arc::from(&source.pixels[source.pixels.len() - size(m) as usize..]),
                ))
            },
            size,
        )?;
        let pieces = ground_mesh(if shared { 12 } else { 1 }, 512., height, false)?;
        Ok(Self {
            screen: opts.screen,
            route: None,
            placements: pieces.len(),
            pieces,
            assets: vec![asset],
            view: PerspectiveView {
                position: [0., 12., -8.],
                forward: [0.26, -0.39, 0.88],
                up: [0., 1., 0.],
                vertical_fov_degrees: 56.,
                mirror_x: false,
            },
            sun: Sun::from_rgb_lux([0.48, 0.89, -0.25], [4.5, 4.35, 4.1])?,
            travel: 46.,
        })
    }

    // Preserve all baked UVs and geometry. Collapse identical transforms
    // per chart to isolate texture traffic from draw submission overhead.
    fn bistro(opts: &Args) -> PipelineResult<Self> {
        let root = opts.package.as_ref().ok_or("bistro needs --package DIR")?;
        let scene = ScenePackage::open(root)?;
        let store = ObjectStore::new(root);
        let baked = scene.baked.as_ref().ok_or("missing baked lighting")?;
        let index = SurfaceLightmapIndex::from_bytes(&store.load(&baked.index)?[..])?;
        if index.page_count() == 0 {
            return Err("empty bake".into());
        }
        let mut assets = Vec::new();
        let mut pieces = Vec::new();
        let mut placements = 0;
        for (i, record) in index.pages().iter().enumerate() {
            let selection = index.load([i], None, |sha| {
                let digest = Digest::from_sha256(*sha);
                let page = baked
                    .pages
                    .iter()
                    .find(|p| p.hash == digest)
                    .ok_or("missing baked page")?;
                Ok(store.load(page)?.to_vec())
            })?;
            let page = &selection.pages()[0];
            let raw = page.rgba32f();
            if (1..record.placements().len()).any(|j| raw[16 + j * 32..48 + j * 32] != raw[16..48])
            {
                return Err("benchmark requires a shared UV2 rectangle per chart".into());
            }
            let surface = LightmapTiles::new(page, 1)?;
            let [w, h] = surface.layout().pixels();
            let asset = Asset::cook(
                opts,
                i,
                index.page_count(),
                &surface,
                Some(surface.flags()),
                |m| Ok(Level::Surface(Arc::new(surface.surface_level(m)?))),
                |m| u64::from((w >> m).max(1) + 2) * u64::from((h >> m).max(1) + 3) * 16,
            )?;
            let mut piece = Piece {
                asset: i,
                ..Default::default()
            };
            for object in &scene.placements {
                let Some(key) = object.surface.lightmap else {
                    continue;
                };
                if !selection.placements().contains_key(&key) {
                    continue;
                }
                if object.transform != IDENTITY {
                    return Err("expected pretransformed baked placements".into());
                }
                placements += 1;
                let primitive = &scene.primitives[object.primitive];
                let encoded = store.load(&primitive.mesh)?;
                let mesh = encoded.mesh()?;
                let uv = store.load(
                    baked
                        .mesh_uvs
                        .get(&primitive.mesh.hash)
                        .ok_or("missing UV2")?,
                )?;
                if uv.len() != mesh.vertices.len() * 8 {
                    return Err("UV2 length mismatch".into());
                }
                let base = u32::try_from(piece.vertices.len())?;
                for v in &mesh.vertices {
                    piece
                        .vertices
                        .push(PbrVertex::new(v.position, v.normal, v.tangent, v.uv)?);
                }
                for b in uv.as_chunks::<8>().0 {
                    piece.uv2.push([
                        f32::from_le_bytes(b[..4].try_into().unwrap()),
                        f32::from_le_bytes(b[4..].try_into().unwrap()),
                    ]);
                }
                for &n in &mesh.indices {
                    piece
                        .indices
                        .push(base.checked_add(n).ok_or("mesh index overflow")?);
                }
            }
            if piece.indices.is_empty() {
                return Err("missing lightmapped geometry".into());
            }
            pieces.push(piece);
            assets.push(asset);
        }
        Ok(Self {
            screen: opts.screen,
            route: None,
            pieces,
            assets,
            placements,
            sun: Sun::OFF,
            view: *scene.view("street")?,
            travel: 2.,
        })
    }
}

// A continuous relief field under either a unique contour map, or 144
// repeating sections. Both use the same triangle density and camera.
fn height(x: f32, z: f32) -> f32 {
    3.0 * (x * 0.061).sin() * (z * 0.042).cos()
        + 1.5 * ((x + z) * 0.097).sin()
        + 0.24 * (x * 0.27 - z * 0.41).cos()
}
fn ground_mesh(
    pieces: u32,
    width: f32,
    height: fn(f32, f32) -> f32,
    charts: bool,
) -> PipelineResult<Vec<Piece>> {
    let n = 384 / pieces;
    let mut output = Vec::new();
    for pz in 0..pieces {
        for px in 0..pieces {
            let mut piece = Piece::default();
            if charts {
                piece.asset = output.len();
            }
            for y in 0..=n {
                for x in 0..=n {
                    let [u, v] = [x, y].map(|i| i as f32 / n as f32);
                    if charts {
                        piece.uv2.push([u, v]);
                    }
                    let x = ((px as f32 + u) / pieces as f32 - 0.5) * width;
                    let z = ((pz as f32 + v) / pieces as f32 - 0.5) * width;
                    let h = height(x, z);
                    let dx = height(x + 0.5, z) - height(x - 0.5, z);
                    let dz = height(x, z + 0.5) - height(x, z - 0.5);
                    let scale = (1. + dx * dx + dz * dz).sqrt().recip();
                    let t = (1. + dx * dx).sqrt().recip();
                    piece.vertices.push(PbrVertex::new(
                        [x, h, z],
                        [-dx * scale, scale, -dz * scale],
                        [t, dx * t, 0., -1.],
                        [u, v],
                    )?);
                }
            }
            for y in 0..n {
                for x in 0..n {
                    let i = y * (n + 1) + x;
                    piece
                        .indices
                        .extend([i, i + n + 1, i + 1, i + 1, i + n + 1, i + n + 2]);
                }
            }
            output.push(piece);
        }
    }
    Ok(output)
}

// Author the deterministic calibration texture once, then use its exact
// mip bytes for both the conventional chain and the seekable tile pack.
fn pattern(side: u32, shared: bool) -> ImageBlob {
    let mut pixels = Vec::with_capacity((side * side * 6) as usize);
    for y in 0..side {
        for x in 0..side {
            let [u, v] = [x, y].map(|i| (i as f32 + 0.5) / side as f32);
            let value = if shared {
                let [a, b] = [u, v].map(|q| q * std::f32::consts::TAU);
                (a * 4. + (3. * b).sin()).sin() * 0.6 + (b * 7. + (6. * a).cos()).cos() * 0.4
            } else {
                height((u - 0.5) * 512., (v - 0.5) * 512.) * 0.2
            };
            let t = ((value + 1.) * 0.5).clamp(0., 1.);
            let grid = if x % 128 < 2 || y % 128 < 2 { 18. } else { 0. };
            let seed =
                (x.wrapping_mul(0x5ab71265) ^ y.wrapping_mul(0xbf58476d)).wrapping_mul(0x92fead71);
            let grain = (seed >> 24) as f32 * 0.094 - 12.;
            let contour = if (value * 8.).rem_euclid(1.) < 0.095 {
                46.
            } else {
                0.
            };
            for (a, b) in [(26., 223.), (89., 184.), (99., 107.)] {
                pixels.push((a + (b - a) * t + grain + grid - contour) as u8);
            }
            pixels.push(255);
        }
    }
    let mut start = 0;
    let mut width = side as usize;
    let linear: [f32; 256] = std::array::from_fn(|v| {
        let c = v as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    while width > 1 {
        for y in (0..width).step_by(2) {
            for x in (0..width).step_by(2) {
                for c in 0..3 {
                    let i = start + (y * width + x) * 4 + c;
                    let l = [0, 4, width * 4, width * 4 + 4]
                        .map(|o| linear[pixels[i + o] as usize])
                        .into_iter()
                        .sum::<f32>()
                        * 0.25;
                    let s = if l <= 0.0031308 {
                        l * 12.92
                    } else {
                        1.055 * l.powf(1. / 2.4) - 0.055
                    };
                    pixels.push((s * 255.).round() as u8);
                }
                pixels.push(255);
            }
        }
        start += width * width * 4;
        width /= 2;
    }
    ImageBlob {
        width: side,
        height: side,
        mip_levels: side.ilog2() + 1,
        format: ImageBlobFormat::Rgba8Srgb,
        pixels,
    }
}
