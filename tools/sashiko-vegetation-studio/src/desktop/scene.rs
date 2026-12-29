use super::{
    Result,
    editor::{Editor, Mode},
    geometry::{self, Inspection},
    panel::{self, Panel},
};
mod field;
mod gpu;
mod grass;
mod pine;
mod plant;
use grass::Meadow;
use plant::Plant;
use sashiko::{space::OrbitView, window::NativeWindow};
use sashiko_renderer_pbr::{
    Frame, WindowRenderer, WindowRendererConfig,
    canvas::{CanvasFragment, FrameCanvas},
    core::{
        graph::ImageDesc,
        runtime::{ManagedImage, Runtime, RuntimeConfig},
    },
    material::{Materials, graph as ir},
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
use sashiko_vegetation_cook::{Vec3, cooked::TreeMap};
use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

const PAGE: u32 = 1024;

pub fn camera(e: &Editor, extent: [u32; 2], size: [f32; 2]) -> Result<CameraView> {
    let o = &e.orbit;
    if let crate::studio::Preview::Pine(p) = e.shown().as_ref() {
        return super::pine::camera(e, &p.model, extent, size);
    }
    if e.in_field()
        && let crate::studio::Preview::Grass(g) = e.shown().as_ref()
    {
        let (eye, forward) = e
            .meadow
            .walk
            .pose(super::prairie::stride(g.design.stand.side));
        return OrbitView { eye, forward }.view(ViewId(0), extent, 56., [0.025, 420.]);
    }
    if matches!(e.shown().as_ref(), crate::studio::Preview::Grass(_)) {
        let (forward, right, _) = o.axes();
        let distance = 1.72 * o.meters / o.zoom;
        let margin = if e.meadow.clean { 0. } else { panel::WIDTH };
        let offset = distance * 28f32.to_radians().tan() * margin / size[1];
        let center = Vec3::Y * o.pan[1] * o.meters + right * (o.pan[0] * o.meters - offset);
        return OrbitView {
            eye: center - forward * distance,
            forward,
        }
        .view(ViewId(0), extent, 56., [0.0015, 60.]);
    }
    let (forward, right, up) = o.axes();
    let margin = if e.meadow.clean { 0. } else { panel::WIDTH };
    let distance = 10.6 / o.zoom * (size[1] / (size[0] - margin)).max(1.);
    let span = distance * 2. * 14f32.to_radians().tan();
    let offset = span * margin * 0.5 / size[1];
    let center = Vec3::Y * 2. + right * (o.pan[0] * 4. - offset) + up * ((o.pan[1] - 0.5) * 4.);
    OrbitView {
        eye: center - forward * distance,
        forward,
    }
    .view(ViewId(0), extent, 28., [0.024, 480.])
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
    pine: Option<pine::Specimen>,
    meadow: Option<Meadow>,
    reconstruction: sashiko_renderer_pbr::meadow::Programs,
    gpu: Option<gpu::Preview>,
    program: sashiko_renderer_pbr::mesh::ComputeSkinProgram,
    dir: std::path::PathBuf,
    imported: Option<Vec<ImageDesc>>,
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
        dir: std::path::PathBuf,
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
        let reconstruction =
            sashiko_renderer_pbr::meadow::Programs::import(format, |name| Ok(read(name)?))?;
        let program =
            sashiko_renderer_pbr::mesh::ComputeSkinProgram::import(format, &read("skin.comp")?)?;
        let mut config = StandardConfig::new(camera.extent);
        let api = format.asset_directory();
        let review =
            fs::read_to_string(resources.materials.join(format!("materials-{api}.review")))?;
        let pin = include_str!("../../materials.sha256")
            .lines()
            .filter_map(|l| l.split_once(' '))
            .find(|(name, _)| *name == api)
            .ok_or("missing vegetation profile")?
            .1;
        // SAFETY: Only the independently reviewed, compile-time inventory pin authorizes material stages.
        let approved =
            unsafe { sashiko_renderer_pbr::passes::pbr::ReviewedMaterials::pinned(pin, &review) }?;
        let standard = resources.shaders.join(api);
        let local = resources.materials.join(api);
        config.shader_assets = PbrShaderAssets::new(format, move |name| {
            let dir = if name.starts_with("materials/") {
                &local
            } else {
                &standard
            };
            fs::read(dir.join(format!("{name}.{}", format.extension()))).map_err(|e| e.to_string())
        })
        .with_materials(approved, &[])?;
        config.shader_assets.register_graphs(
            ir::MaterialGraph::named_from_json(include_bytes!("../../materials.json"))?
                .into_values(),
        )?;
        config.clear_color = [0.82, 0.88, 0.84, 1.];
        config.fxaa = false;
        config.display = Some(CameraDisplay {
            mode: ExposureMode::Fixed(0.),
            ..Default::default()
        });
        config.shadows = sashiko_renderer_pbr::pbr::DirectionalShadows::Cascades(ShadowSettings {
            resolution: 2048,
            distance: 20.,
            ..Default::default()
        });
        let mut meshes = Meshes::new(MeshCapacity {
            // The .tree format admits 256 material parts. Also keep the
            // editable tree, shared cameras and up to four diagnostic groups.
            meshes: 1 + 3 * (256 + 2) + 1 + sashiko::vegetation::forest::Cards::MESHES + 4,
            retired_mesh_versions: 3 * (256 + 2) + 1 + 4,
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
            .with_meadow_programs(reconstruction.clone())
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
        let renderer = WindowRenderer::new_configured(
            window,
            backend,
            camera,
            config,
            setup,
            cfg,
            |_| Ok(()),
        )?;
        let floor = ir::Material::dielectric()
            .base_color([0.21, 0.26, 0.23])
            .emission_nits([0.42, 0.46, 0.43]);
        let ground = RenderObject::new(
            meshes.create(geometry::floor()?)?,
            materials.create_pbr(floor, &[])?,
        );
        Ok((
            Self {
                meshes,
                materials,
                objects: Vec::with_capacity(field::CAPACITY + 512),
                floor: ground,
                plant: Plant::default(),
                pine: None,
                meadow: None,
                reconstruction,
                gpu: None,
                program,
                dir,
                imported: None,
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
        if self.gpu.is_some() {
            assets = assets.with_meadow_programs(self.reconstruction.clone());
        }
        if let Some(grass) = &self.meadow {
            if let Some(f) = &grass.field {
                f.register(&mut assets);
            }
            for &o in &grass.parts {
                assets.add_object(o);
            }
        }
        if let Some(pine) = &self.pine {
            pine.register(&mut assets);
        }
        for object in self.plant.parts().chain(self.lines.iter().copied()) {
            assets.add_object(object);
        }
        let repeated = self.plant.additional();
        if repeated > 0 {
            assets.reserve_repeated_pbr_instances(repeated.max(field::CAPACITY));
        }
        assets
    }

    // Replacement runs only at the idle document boundary. Reserve both
    // generations, including arbitrary dimensions of imported primitives.
    fn reserve(
        &mut self,
        renderer: &mut WindowRenderer,
        e: &Editor,
        tables: &[ImageDesc],
    ) -> Result<()> {
        let mut images: Vec<_> = if let crate::studio::Preview::Imported(tree) = e.shown().as_ref()
            && tree.woodland.is_none()
        {
            tree.model
                .parts
                .iter()
                .map(|part| {
                    let [w, h] = part.surface.extent;
                    ImageDesc::rgba8_srgb(w, h)
                })
                .collect()
        } else {
            Vec::new()
        };
        images.extend_from_slice(tables);
        if self.imported.as_ref() == Some(&images) {
            return Ok(());
        }
        let mut desc = TreeMap::ALL.map(TreeMap::description).repeat(2);
        desc.extend(sashiko::vegetation::forest::Canopy::descriptions().repeat(2));
        desc.extend([ImageDesc::rgba8(PAGE, PAGE); 2]);
        // Soil, blades, projected plot and optional untrampled verge, plus
        // a fresh set of blade and projection images during replacement.
        desc.extend(grass::descriptions().repeat(7));
        desc.extend(self.imported.iter().flatten().copied());
        desc.extend(images.repeat(2));
        if renderer
            .replace_asset_reservations("vegetation", &[], &desc, &[Default::default()])?
            .is_pending()
        {
            return Err("unexpected pending reservation after preview retirement".into());
        }
        self.imported = Some(images);
        Ok(())
    }

    pub fn prepare(&mut self, r: &mut WindowRenderer, panel: &Panel, e: &Editor) -> Result<()> {
        let p = e.shown();
        let active = if let crate::studio::Preview::Grass(g) = p.as_ref()
            && e.mode == Mode::Tree
            && e.meadow.gpu
            && g.levels.is_some()
        {
            Some(g)
        } else {
            None
        };
        let replace = match (active, &self.gpu) {
            (Some(g), Some(old)) => !old.matches(g, e.in_field()),
            (None, None) => false,
            _ => true,
        };
        let changed = replace
            || if matches!(p.as_ref(), crate::studio::Preview::Pine(_)) {
                self.pine.as_ref().is_none_or(|m| !m.matches(e))
            } else if self.pine.is_some() {
                true
            } else if let crate::studio::Preview::Grass(g) = p.as_ref() {
                self.meadow
                    .as_ref()
                    .is_none_or(|m| !m.matches(g, &e.meadow))
            } else {
                !self.plant.matches(p)
            };
        let inspect = Inspection::for_view(e.mode, e.display_lod());
        let geometry = changed || (inspect.is_some() && self.inspection != inspect);
        let glyphs = self
            .page
            .as_ref()
            .is_none_or(|(a, _)| !a.covers(&panel.list));
        if (geometry || glyphs) && !r.wait_idle(Duration::from_secs(20))? {
            return Err("asset change timed out".into());
        }
        if changed {
            if !matches!(p.as_ref(), crate::studio::Preview::Pine(_))
                && let Some(old) = self.pine.take()
            {
                old.release(&mut self.meshes, &mut self.materials)?;
            }
            if replace && let Some(g) = active {
                let next = gpu::prepare(g, e.in_field())?;
                self.reserve(r, e, &next.tables.each_ref().map(gpu::desc))?;
                self.gpu = Some(gpu::Preview::new(g, e.in_field(), next, r)?);
            } else {
                if replace {
                    self.gpu = None;
                }
                if let crate::studio::Preview::Pine(p) = p.as_ref() {
                    self.reserve(r, e, &pine::descriptions(&p.maps))?;
                } else {
                    let tables = self.gpu.as_ref().map(|a| a.descriptions);
                    self.reserve(r, e, tables.as_ref().map_or(&[], |t| t.as_slice()))?;
                }
            }
        }
        if glyphs {
            let atlas =
                GlyphAtlas::prepare(PAGE, PAGE, &panel.layouts).map_err(|_| "glyph capacity")?;
            let image = upload(r, atlas.desc(), atlas.pixels())?;
            self.page = Some((atlas, image));
        }
        if geometry {
            if matches!(p.as_ref(), crate::studio::Preview::Pine(_)) {
                if let Some(pine) = &mut self.pine {
                    pine.refresh(e, &mut self.meshes, &mut self.materials, &self.program)?;
                } else {
                    self.pine = Some(pine::Specimen::new(
                        e,
                        r,
                        &mut self.meshes,
                        &mut self.materials,
                        &self.program,
                    )?);
                }
                self.objects.clear();
                self.objects
                    .reserve(self.pine.as_ref().unwrap().additional() + 512);
            } else if let crate::studio::Preview::Grass(g) = p.as_ref() {
                if let Some(m) = &mut self.meadow {
                    m.refresh(g, &e.meadow, r, &mut self.meshes, &mut self.materials)?;
                } else {
                    self.meadow = Some(Meadow::new(
                        g,
                        &e.meadow,
                        r,
                        &mut self.meshes,
                        &mut self.materials,
                        self.program.clone(),
                        &self.dir,
                    )?);
                }
            } else if changed {
                self.plant
                    .prepare(p, r, &mut self.meshes, &mut self.materials)?;
                self.objects.reserve(self.plant.additional() + 512);
            }
            for o in self.lines.drain(..) {
                self.meshes.remove(o.mesh)?;
                self.materials.remove(o.material)?;
            }
            if let Some(view) = inspect {
                for (mesh, material) in view.parts(p)? {
                    self.lines.push(RenderObject::new(
                        self.meshes.create(mesh)?,
                        self.materials.create_pbr(material, &[])?,
                    ));
                }
            }
            self.inspection = inspect;
            r.prepare_scene(self.assets())?;
        }
        Ok(())
    }

    pub fn pose(&mut self, e: &Editor, camera: CameraView, seconds: f32) -> Result<()> {
        self.objects.clear();
        if let Some(pine) = &self.pine {
            self.bounds = Bounds::new([-17., -1., -17.], [17., 12., 17.])?;
            if e.site_visible {
                let mut floor = self.floor;
                floor.transform =
                    Transform::new([[3.5, 0., 0., 0.], [0., 1., 0., -0.148], [0., 0., 3.5, 0.]])?;
                self.objects.push(floor);
            }
            return pine.pose(e, seconds, &mut self.meshes, &mut self.objects);
        }
        if matches!(e.shown().as_ref(), crate::studio::Preview::Grass(_)) {
            self.bounds = if e.in_field() {
                Bounds::new([-132., -10., -132.], [132., 12., 132.])?
            } else {
                Bounds::new([-18., -1., -18.], [18., 12., 18.])?
            };
            self.meadow.as_mut().unwrap().pose(
                e,
                camera,
                &mut self.meshes,
                e.meadow.elapsed + e.meadow.values[5],
                &mut self.objects,
            )?;
            if Inspection::for_view(e.mode, 0).is_some() {
                self.objects.extend_from_slice(&self.lines);
            }
            return Ok(());
        }
        self.bounds = Bounds::new([-18., -1., -18.], [18., 12., 18.])?;
        self.objects.push(self.floor);
        let s = 4. / e.orbit.meters;
        let root = if let crate::studio::Preview::Imported(t) = e.shown().as_ref()
            && t.woodland.is_none()
        {
            (Vec3::Y * (e.shown().height() * 0.5) - t.model.canopy.center) * s
        } else {
            Vec3::ZERO
        };
        if matches!(e.mode, Mode::Tree | Mode::Bare | Mode::Normals) {
            let view = sashiko::vegetation::forest::View::new(
                camera.camera.eye().into(),
                e.orbit.axes().0,
                camera.extent[1],
                28f32.to_radians(),
            );
            self.plant
                .select(e, s, root, view, seconds, &mut self.objects)?;
        }
        let first = if e.shown().canopy().is_some() && e.mode != Mode::Bare {
            self.objects.len()
        } else {
            1
        };
        if Inspection::for_view(e.mode, e.display_lod()).is_some() {
            self.objects.extend_from_slice(&self.lines);
        }
        let wind = match e.shown().as_ref() {
            crate::studio::Preview::Herb(h) if e.wind && e.mode != Mode::Proxy => {
                h.asset.kind().sway() * (2.22 * seconds).sin()
            }
            _ => 0.,
        };
        let transform = Transform::new([
            [s, s * wind, 0., root.x()],
            [0., s, 0., root.y()],
            [0., 0., s, root.z()],
        ])?;
        for o in &mut self.objects[first..] {
            o.transform = transform;
        }
        Ok(())
    }

    pub fn set_lighting(&mut self, e: &Editor) -> Result<()> {
        let grass = matches!(e.shown().as_ref(), crate::studio::Preview::Grass(_));
        let mut dir = e.lighting.direction(&e.orbit);
        if grass && e.lighting == super::Lighting::Day {
            let (s, c) = e.meadow.values[6].to_radians().sin_cos();
            let (y, x) = e.meadow.values[7].to_radians().sin_cos();
            dir = [s * x, y, c * x];
        }
        self.sun = Sun::from_lux(
            dir,
            [1., 0.96, 0.9],
            if matches!(e.shown().as_ref(), crate::studio::Preview::Pine(_)) {
                if e.meadow.cloud { 1.1 } else { 5.35 }
            } else if !grass {
                4.4
            } else if e.meadow.cloud {
                1.15
            } else {
                5.1
            },
        )?;
        Ok(())
    }

    pub fn draw(&mut self, frame: &mut Frame<'_>, panel: &Panel) -> Result<()> {
        let input = SceneInput::new(&self.meshes, &self.materials, &self.objects)
            .with_sun(self.sun)
            .with_bounds(self.bounds);
        let input = if let Some(preview) = &mut self.gpu {
            let field = self
                .meadow
                .as_ref()
                .and_then(|m| m.field.as_ref())
                .ok_or("missing GPU stand")?;
            input.with_meadow(preview.draw(frame, field)?)
        } else {
            input
        };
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

    pub fn draw_counts(&self) -> [usize; 6] {
        self.meadow
            .as_ref()
            .and_then(|m| m.field.as_ref())
            .map_or([0; 6], |f| f.counts)
    }
    pub fn close(mut self, runtime: &mut Runtime) -> Result<()> {
        self.meshes.release_gpu(runtime)?;
        self.materials.clear(runtime)?;
        drop(self);
        runtime.collect_released_images()?;
        Ok(())
    }
}
