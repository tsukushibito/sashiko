use super::{
    Result,
    editor::{Editor, Mode},
    geometry::{self, Inspection},
    panel::{self, Panel},
};
mod plant;
use plant::Plant;
use sashiko::{space::OrbitView, window::NativeWindow};
use sashiko_renderer::{
    Frame, WindowRenderer, WindowRendererConfig,
    canvas::{CanvasFragment, FrameCanvas},
    core::{
        graph::ImageDesc,
        runtime::{ManagedImage, Runtime, RuntimeConfig},
    },
    material::{Materials, PbrParams},
    mesh::{MeshCapacity, Meshes},
    passes::{
        output::{
            CameraDisplay, DisplayPrograms, ExposureMode, OutputFragment, OutputPrograms,
            SdrOutput, ToneCurve,
        },
        pbr::PbrShaderAssets,
    },
    pbr::{Bounds, ShadowSettings, Sun, Transform},
    pipeline::{AssetPreparation, SceneAssets, SceneInput, StandardConfig},
    scene::RenderObject,
    view::{CameraView, ViewId},
};
use sashiko_ui::{ImageId, Rect};
use sashiko_ui_renderer::{
    ResolvedImage,
    atlas::GlyphAtlas,
    surface::{Surface, SurfaceRenderer, native_program},
};
use sashiko_vegetation::{Vec3, cooked::TreeMap};
use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

const PAGE: u32 = 1024;

pub fn camera(e: &Editor, extent: [u32; 2], size: [f32; 2]) -> Result<CameraView> {
    let o = &e.orbit;
    let (forward, right, up) = o.axes();
    let distance = 10.6 / o.zoom * (size[1] / (size[0] - panel::WIDTH)).max(1.);
    let span = distance * 2. * 14f32.to_radians().tan();
    let offset = span * panel::WIDTH * 0.5 / size[1];
    let center = Vec3::Y * 2. + right * (o.pan[0] * 4. - offset) + up * ((o.pan[1] - 0.5) * 4.);
    OrbitView {
        eye: center - forward * distance,
        forward,
    }
    .view(ViewId(0), extent, 28., [0.024, 120.])
}

fn upload(r: &mut WindowRenderer, d: ImageDesc, bytes: &[u8]) -> Result<ManagedImage> {
    r.check_texture_support(d, true)?;
    let (ticket, image) = r.upload_texture_mips("vegetation", d, 0..d.mip_levels, bytes)?;
    let start = Instant::now();
    while !r.poll_texture_upload(ticket)? {
        if start.elapsed() > Duration::from_secs(20) {
            return Err("texture upload timed out".into());
        }
        std::thread::yield_now();
    }
    Ok(image)
}

pub struct Scene {
    meshes: Meshes,
    materials: Materials,
    objects: Vec<RenderObject>,
    floor: RenderObject,
    plant: Plant,
    inspection: Option<Inspection>,
    lines: Vec<RenderObject>,
    surface: SurfaceRenderer,
    page: Option<(GlyphAtlas, ManagedImage)>,
    sun: Sun,
    bounds: Bounds,
}
impl Scene {
    pub fn new(
        resources: &super::Resources,
        window: Arc<NativeWindow>,
        backend: RuntimeConfig,
        camera: CameraView,
    ) -> Result<(Self, WindowRenderer)> {
        let format = backend.shader_format();
        let read = |name: &str| {
            let folder = if name.starts_with("canvas") {
                &resources.canvas
            } else {
                &resources.shaders
            };
            fs::read(
                folder
                    .join(format.asset_directory())
                    .join(format!("{name}.{}", format.extension())),
            )
        };
        let mut config = StandardConfig::new(camera.extent);
        config.shader_assets = PbrShaderAssets::from_directory(format, resources.shaders.clone());
        config.clear_color = [0.82, 0.88, 0.84, 1.];
        config.fxaa = false;
        config.display = Some(CameraDisplay {
            mode: ExposureMode::Fixed(0.),
            ..Default::default()
        });
        config.shadows = Some(ShadowSettings {
            resolution: 2048,
            distance: 20.,
            ..Default::default()
        });
        let mut meshes = Meshes::new(MeshCapacity {
            // Floor, three pairs of meshes and up to four exposure groups.
            meshes: 1 + 3 * 2 + 4,
            retired_mesh_versions: 3 * 2 + 4,
        })?;
        let mut materials = Materials::default();
        let output = SdrOutput::display(false);
        let ui = native_program(
            format,
            true,
            &read(OutputFragment::Sdr(SdrOutput::display(true)).module())?,
            panel::LIMIT,
        )?;
        let setup = SceneAssets::new(&mut meshes, &mut materials, &[])
            .with_output_programs(OutputPrograms::import(
                format,
                output,
                &read(OutputFragment::ToneNeutral.module())?,
                &read(OutputFragment::Sdr(output).module())?,
            )?)
            .with_display_programs(DisplayPrograms::import(
                ToneCurve::Neutral,
                format,
                |n| -> Result<_> { Ok(read(n)?) },
            )?)
            .with_frame_canvas(
                FrameCanvas::import(
                    format,
                    Some(&read(CanvasFragment::Image.module())?),
                    Some(&read(CanvasFragment::Fill.module())?),
                )?
                .with_surface(ui),
            );
        let mut cfg = WindowRendererConfig::new(2_usize.try_into()?);
        cfg.presentation.max_frames = 1;
        let mut renderer = WindowRenderer::new_configured(
            window,
            backend,
            camera,
            config,
            setup,
            cfg,
            |_| Ok(()),
        )?;
        // Both ground-cover textures use the leaf pair already reserved for trees.
        let mut desc = TreeMap::ALL.map(TreeMap::description).repeat(2);
        desc.extend([ImageDesc::rgba8(PAGE, PAGE); 2]);
        let s = PbrParams::default().samplers;
        if renderer
            .replace_asset_reservations(
                "vegetation",
                &[],
                &desc,
                &[s.base_color, s.normal, s.orm, s.emissive],
            )?
            .is_pending()
        {
            return Err("unexpected pending reservation".into());
        }
        let mut floor = PbrParams::color([0.21, 0.26, 0.23, 1.]);
        floor.factors.emissive_nits = [0.42, 0.46, 0.43];
        let ground = RenderObject::new(
            meshes.create(geometry::floor()?)?,
            materials.create_pbr(floor)?,
        );
        Ok((
            Self {
                meshes,
                materials,
                objects: Vec::with_capacity(5),
                floor: ground,
                plant: Plant::default(),
                inspection: None,
                lines: Vec::with_capacity(4),
                surface: SurfaceRenderer::new(panel::LIMIT),
                page: None,
                sun: Sun::from_lux([-0.47, 0.83, 0.55], [1., 0.96, 0.9], 4.4)?,
                bounds: Bounds::new([-18., -1., -18.], [18., 12., 18.])?,
            },
            renderer,
        ))
    }

    pub fn assets(&mut self) -> SceneAssets<'_> {
        let mut assets = SceneAssets::new(
            &mut self.meshes,
            &mut self.materials,
            std::slice::from_ref(&self.floor),
        );
        for &object in self.plant.parts().chain(&self.lines) {
            assets.add_object(object);
        }
        assets
    }

    pub fn prepare(&mut self, r: &mut WindowRenderer, panel: &Panel, e: &Editor) -> Result<()> {
        let p = e.shown();
        let changed = !self.plant.matches(p);
        let inspect = Inspection::for_view(e.mode, e.lod);
        let geometry = changed || (inspect.is_some() && self.inspection != inspect);
        let glyphs = self
            .page
            .as_ref()
            .is_none_or(|(a, _)| !a.covers(&panel.list));
        if (geometry || glyphs) && !r.wait_idle(Duration::from_secs(20))? {
            return Err("asset change timed out".into());
        }
        if glyphs {
            let atlas =
                GlyphAtlas::prepare(PAGE, PAGE, &panel.layouts).map_err(|_| "glyph capacity")?;
            let image = upload(r, atlas.desc(), atlas.pixels())?;
            self.page = Some((atlas, image));
        }
        if geometry {
            if changed {
                self.plant
                    .prepare(p, r, &mut self.meshes, &mut self.materials)?;
            }
            for o in self.lines.drain(..) {
                self.meshes.remove(o.mesh)?;
                self.materials.remove(o.material)?;
            }
            if let Some(view) = inspect {
                for (mesh, material) in view.parts(p)? {
                    self.lines.push(RenderObject::new(
                        self.meshes.create(mesh)?,
                        self.materials.create_pbr(material)?,
                    ));
                }
            }
            self.inspection = inspect;
            r.prepare_scene(self.assets())?;
        }
        self.objects.clear();
        self.objects.push(self.floor);
        if matches!(e.mode, Mode::Tree | Mode::Bare | Mode::Normals) {
            self.plant
                .select(e.lod, e.mode != Mode::Bare, &mut self.objects);
        }
        if inspect.is_some() {
            self.objects.extend_from_slice(&self.lines);
        }
        self.pose(e, 0.)
    }
    pub fn pose(&mut self, e: &Editor, seconds: f32) -> Result<()> {
        let s = 4. / e.orbit.meters;
        let wind = match e.shown().as_ref() {
            crate::studio::Preview::Herb(h) if e.wind && e.mode != Mode::Proxy => {
                h.asset.kind().sway() * (2.22 * seconds).sin()
            }
            _ => 0.,
        };
        let transform = Transform::new([[s, s * wind, 0., 0.], [0., s, 0., 0.], [0., 0., s, 0.]])?;
        for o in &mut self.objects[1..] {
            o.transform = transform;
        }
        Ok(())
    }

    pub fn set_lighting(&mut self, e: &Editor) -> Result<()> {
        self.sun = Sun::from_lux(e.lighting.direction(&e.orbit), [1., 0.96, 0.9], 4.4)?;
        Ok(())
    }

    pub fn draw(&mut self, frame: &mut Frame<'_>, panel: &Panel) -> Result<()> {
        let input = SceneInput::new(&self.meshes, &self.materials, &self.objects)
            .with_sun(self.sun)
            .with_bounds(self.bounds);
        frame.draw_scene(input, 1.)?;
        let (atlas, image) = self.page.as_ref().ok_or("missing UI atlas")?;
        frame.compose_surface(|g, target, extent, scene, program| {
            let resource = g.import_image("vegetation glyphs", image.snapshot())?;
            let page = g.image_view(resource, 0, 0)?;
            let surface = Surface {
                target,
                extent,
                logical_size: panel.size,
                program,
                atlas: page,
            };
            self.surface
                .record(g, surface, &panel.list, |id| match id {
                    ImageId::Glyph(id) => atlas.resolve(page, id),
                    ImageId::Asset(_) => Some(ResolvedImage {
                        view: scene?,
                        uv: Rect::UNIT,
                    }),
                })?;
            Ok(())
        })
    }

    pub fn close(mut self, runtime: &mut Runtime) -> Result<()> {
        self.meshes.release_gpu(runtime)?;
        self.materials.clear(runtime)?;
        drop(self);
        runtime.collect_released_images()?;
        Ok(())
    }
}
