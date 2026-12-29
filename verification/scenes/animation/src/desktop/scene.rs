#[path = "../../../../../crates/sashiko-renderer-pbr/examples/support/procedural.rs"]
mod procedural;
use super::{Player, Result, hud::Hud, stage};
use crate::{
    Resources,
    lab::{Bank, MODELS, Mode},
};
use sashiko::{animation::MeshBinding, window::NativeWindow};
use sashiko_renderer_pbr::pipeline::AssetPreparation;
use sashiko_renderer_pbr::{
    Frame, WindowRenderer, WindowRendererConfig,
    canvas::{CanvasFragment, FrameCanvas},
    core::{
        graph::ImageDesc,
        runtime::{ManagedImage, Runtime, RuntimeConfig},
    },
    material::{AlphaMode, Materials, graph as ir},
    mesh::{MeshCapacity, Meshes, SkinPoseId},
    passes::output::{
        CameraDisplay, DisplayPrograms, ExposureMode, OutputFragment, OutputPrograms, SdrOutput,
        ToneCurve,
    },
    pbr::{Bounds, LocalLight, PointLight, ShadowSettings, Sun, Transform},
    pipeline::{SceneAssets, SceneInput, StandardConfig},
    scene::RenderObject,
    view::CameraView,
};
use std::{
    fs,
    io::BufReader,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

struct Skin {
    binding: MeshBinding,
    object: RenderObject,
    pose: SkinPoseId,
    palette: Vec<Transform>,
}

pub struct Scene {
    meshes: Meshes,
    materials: Materials,
    images: Vec<ManagedImage>,
    skins: Vec<Skin>,
    lights: [LocalLight; 2],
    sun: Sun,
    bounds: Bounds,
    prepared: Vec<RenderObject>,
    visible: Vec<RenderObject>,
    stage: stage::Stage,
    hud: Hud,
}

fn albedo(folder: &Path, name: &str) -> Result<(ImageDesc, Vec<u8>)> {
    let path = folder.join(format!("{name}.png"));
    let mut reader = png::Decoder::new(BufReader::new(fs::File::open(path)?)).read_info()?;
    let info = reader.info();
    if info.color_type != png::ColorType::Rgba
        || info.bit_depth != png::BitDepth::Eight
        || info.width > 4096
        || info.height > 4096
    {
        return Err("expected a bounded RGBA8 albedo".into());
    }
    let mut bytes = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("PNG exceeds size limit")?
    ];
    let info = reader.next_frame(&mut bytes)?;
    Ok((ImageDesc::rgba8_srgb(info.width, info.height), bytes))
}

fn upload(
    renderer: &mut WindowRenderer,
    folder: &Path,
    glyphs: (ImageDesc, Vec<u8>),
) -> Result<Vec<ManagedImage>> {
    let mut raw = MODELS
        .into_iter()
        .map(|name| albedo(folder, name))
        .collect::<Result<Vec<_>>>()?;
    raw.push(glyphs);
    let desc = raw.iter().map(|(d, _)| *d).collect::<Vec<_>>();
    if renderer
        .replace_asset_reservations("motion lab", &[], &desc, &[Default::default()])?
        .is_pending()
    {
        return Err("expected idle window at setup".into());
    }
    let mut images = Vec::new();
    for (d, bytes) in raw {
        renderer.check_texture_support(d, true)?;
        let (ticket, image) = renderer.upload_texture_mips("motion lab", d, 0..1, &bytes)?;
        let start = Instant::now();
        while !renderer.poll_texture_upload(ticket)? {
            if start.elapsed() > Duration::from_secs(30) {
                return Err("texture upload timed out".into());
            }
            std::thread::yield_now();
        }
        images.push(image);
    }
    Ok(images)
}

impl Scene {
    pub fn new(
        bank: &Bank,
        assets: &Resources,
        window: Arc<NativeWindow>,
        backend: RuntimeConfig,
        camera: CameraView,
    ) -> Result<(Self, WindowRenderer)> {
        let dir = assets.path("shaders", "crates/sashiko-renderer-pbr/standard-shaders");
        let canvas = assets.path("shaders", "crates/sashiko-renderer-pbr/canvas-shaders");
        let format = backend.shader_format();
        let read = |name: &str| {
            let folder = if name.starts_with("canvas") {
                &canvas
            } else {
                &dir
            };
            fs::read(
                folder
                    .join(format.asset_directory())
                    .join(format!("{name}.{}", format.extension())),
            )
        };
        let mut config = StandardConfig::new(camera.extent);
        config.shader_assets = procedural::load(format, dir.clone())?;
        config.clear_color = [0.027, 0.043, 0.071, 1.];
        config.fxaa = true;
        config.display = Some(CameraDisplay {
            mode: ExposureMode::Fixed(0.),
            ..Default::default()
        });
        config.shadows = sashiko_renderer_pbr::pbr::DirectionalShadows::Cascades(ShadowSettings {
            resolution: 1536,
            distance: 14.,
            ..Default::default()
        });
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 12,
            retired_mesh_versions: 0,
        })?;
        let mut materials = Materials::default();
        let output = SdrOutput::display(true);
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
            .with_frame_canvas(FrameCanvas::import(
                format,
                Some(&read(CanvasFragment::Image.module())?),
                Some(&read(CanvasFragment::Fill.module())?),
            )?);
        let mut window_config = WindowRendererConfig::new(2_usize.try_into()?);
        window_config.presentation.max_frames = 1;
        let mut renderer = WindowRenderer::new_configured(
            window,
            backend,
            camera,
            config,
            setup,
            window_config,
            |_| Ok(()),
        )?;
        let font = assets.path(
            "NotoSansJP-Regular.otf",
            "crates/sashiko-ui/fonts/NotoSansJP-Regular.otf",
        );
        let (hud, atlas) = Hud::load(&font)?;
        let folder = assets.characters();
        let images = upload(&mut renderer, &folder, atlas)?;
        let mut prepared = Vec::new();
        let mut skins = Vec::new();
        for (i, set) in bank.sets.iter().enumerate() {
            let binding = set.load_mesh(|name| fs::read(folder.join(name)))?;
            let base = ir::texture("base");
            let mut coverage = ir::Coverage {
                double_sided: true,
                ..Default::default()
            };
            if i == 1 {
                coverage.mode = AlphaMode::Mask;
                coverage.opacity = base.clone().channel(ir::Channel::A);
                coverage.cutoff = 0.33;
            }
            let params = ir::Material::dielectric()
                .base_color(base.clone())
                .roughness(0.81)
                .emission_nits(base.color([0.25, 0.27, 0.31]))
                .with_coverage(coverage);
            let map = images[i].snapshot().clone().into();
            let mesh = meshes.create(binding.mesh_data()?)?;
            let pose = meshes.create_pose(mesh)?;
            let mut object =
                RenderObject::new(mesh, materials.create_pbr(params, &[("base", map)])?);
            object.pose = Some(pose);
            prepared.push(object);
            let palette = vec![Transform::IDENTITY; binding.palette_len()];
            skins.push(Skin {
                binding,
                object,
                pose,
                palette,
            });
        }
        let stage = stage::Stage::new(bank, &mut meshes, &mut materials, &mut prepared)?;
        let mut scene = Self {
            meshes,
            materials,
            images,
            skins,
            prepared,
            hud,
            stage,
            visible: Vec::with_capacity(stage::capacity(bank)),
            lights: [
                LocalLight::Point(PointLight::from_candela(
                    [2.4, 2.8, -1.8],
                    8.,
                    [0.55, 0.82, 1.],
                    32.,
                )?),
                LocalLight::Point(PointLight::from_candela(
                    [1.8, 1.4, 3.2],
                    8.,
                    [0.97, 0.92, 0.86],
                    10.,
                )?),
            ],
            sun: Sun::from_lux([-0.48, 0.78, 0.52], [1., 0.94, 0.87], 4.)?,
            bounds: Bounds::new([-12., -1., -12.], [12., 5., 12.])?,
        };
        renderer.prepare_scene(scene.assets())?;
        Ok((scene, renderer))
    }

    pub fn assets(&mut self) -> SceneAssets<'_> {
        let mut a = SceneAssets::new(&mut self.meshes, &mut self.materials, &self.prepared)
            .with_lights(&self.lights);
        a.reserve_pbr_instances(self.visible.capacity());
        a
    }

    pub fn update(&mut self, player: &Player<'_>, view: CameraView) -> Result<()> {
        let objects = &mut self.visible;
        objects.clear();
        self.stage.floor(objects);
        let range = match player.lab.mode {
            Mode::Human => 0..2,
            Mode::Quadruped => 2..4,
            Mode::Target => 1..2,
        };
        for i in range {
            let actor = &player.lab.actors[i];
            let skin = &mut self.skins[i];
            skin.binding.write_palette(&actor.pose, &mut skin.palette)?;
            self.meshes.set_joint_transforms(skin.pose, &skin.palette)?;
            let pose = self.stage.actor(player, view, i, objects)?;
            objects.push(skin.object.with_transform(pose));
        }
        Ok(())
    }

    pub fn draw(&mut self, frame: &mut Frame<'_>, player: &Player<'_>) -> Result<()> {
        let input = SceneInput::new(&self.meshes, &self.materials, &self.visible)
            .with_sun(self.sun)
            .with_bounds(self.bounds)
            .with_lights(&self.lights);
        frame.draw_scene(input, 1.)?;
        self.hud.draw(frame, self.images[4].snapshot(), player)
    }

    pub fn close(mut self, runtime: &mut Runtime) -> Result<()> {
        self.meshes.release_gpu(runtime)?;
        self.materials.clear(runtime)?;
        drop(self);
        runtime.collect_released_images()?;
        Ok(())
    }
}
