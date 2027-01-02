use super::{Light, Player, Result, hud::Hud, models::Preview, stage};
use crate::{
    Resources,
    lab::{Bank, Mode},
};
use sashiko::{animation::ModelPose, window::NativeWindow};
use sashiko_asset_renderer::model::ModelAssets;
use sashiko_renderer_pbr::pipeline::AssetPreparation;
use sashiko_renderer_pbr::{
    Frame, WindowRenderer, WindowRendererConfig,
    canvas::{CanvasFragment, FrameCanvas},
    core::{
        graph::ImageDesc,
        runtime::{ManagedImage, Runtime, RuntimeConfig},
    },
    passes::output::{
        CameraDisplay, DisplayPrograms, ExposureMode, OutputFragment, OutputPrograms, SdrOutput,
        ToneCurve,
    },
    pbr::{Bounds, LocalLight, PointLight, ShadowSettings, Sun},
    pipeline::{EnvironmentMaps, SceneAssets, SceneInput, StandardConfig},
    scene::RenderObject,
    view::CameraView,
};
use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Scene {
    assets: ModelAssets,
    glyphs: ManagedImage,
    models: Vec<ModelPose>,
    sky: Option<(EnvironmentMaps, [ManagedImage; 3])>,
    lights: [LocalLight; 2],
    sun: Sun,
    bounds: Bounds,
    prepared: Vec<RenderObject>,
    visible: Vec<RenderObject>,
    stage: stage::Stage,
    hud: Hud,
}

fn upload(renderer: &mut WindowRenderer, desc: ImageDesc, bytes: &[u8]) -> Result<ManagedImage> {
    renderer.prepare_texture("motion lab", desc, 1)?;
    renderer.check_texture_support(desc, true)?;
    let (ticket, image) = renderer.upload_texture_mips("motion lab", desc, 0..1, bytes)?;
    let start = Instant::now();
    while !renderer.poll_texture_upload(ticket)? {
        if start.elapsed() > Duration::from_secs(30) {
            return Err("texture upload timed out".into());
        }
        std::thread::yield_now();
    }
    Ok(image)
}

// A broad sky gradient, with a darker lower hemisphere for ground bounce.
// The diffuse convolution of a linear gradient scales its slope by 2/3.
fn sky(
    renderer: &mut WindowRenderer,
    tint: [f32; 3],
    lux: f32,
) -> Result<(EnvironmentMaps, [ManagedImage; 3])> {
    let map = |scale: f32, slope: f32| {
        let mut bytes = [255u8; 16 * 4];
        for (i, pixel) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let up = ((i as f32 + 0.5) * std::f32::consts::PI / 16.).cos();
            pixel[..3].copy_from_slice(
                &tint.map(|c| (255. * scale * c * (1. + slope * up)).round() as u8),
            );
        }
        bytes
    };
    let desc = ImageDesc::rgba8(1, 16);
    let diffuse = upload(renderer, desc, &map(0.625, 0.6))?;
    let reflection = upload(renderer, desc, &map(0.625 / std::f32::consts::PI, 0.9))?;
    // Neutral specular response, as in the character rendering lab.
    let brdf = upload(renderer, ImageDesc::rgba8(1, 1), &[255, 0, 0, 255])?;
    let maps = EnvironmentMaps {
        irradiance: diffuse.snapshot().clone(),
        reflection: reflection.snapshot().clone(),
        brdf_lut: brdf.snapshot().clone(),
        nits_per_unit: lux / 0.625,
        yaw_radians: 0.,
        max_prefilter_lod: 0,
    };
    Ok((maps, [diffuse, reflection, brdf]))
}

fn configuration(
    camera: CameraView,
    batch: &sashiko::animation::ModelLoad,
    format: sashiko_renderer_pbr::shader_assets::ShaderFormat,
    dir: &std::path::Path,
    preview: Option<&Preview>,
) -> Result<StandardConfig> {
    let mut config = StandardConfig::new(camera.extent);
    // SAFETY: The application pins the reviewed native material inventory
    // independently of the catalog, including for local preview builds.
    config.shader_assets = unsafe {
        sashiko_renderer_pbr::passes::pbr::PbrShaderAssets::from_reviewed_directory(
            format,
            dir,
            preview
                .and(option_env!("SASHIKO_LAB_PREVIEW_PINS"))
                .unwrap_or(include_str!("../../materials.sha256")),
        )?
    };
    config.clear_color = [0.027, 0.043, 0.071, 1.];
    config.fxaa = true;
    config.display = Some(CameraDisplay {
        mode: ExposureMode::Fixed(0.),
        ..Default::default()
    });
    let mut shadows = ShadowSettings {
        resolution: 1536,
        distance: 14.,
        ..Default::default()
    };
    if preview.is_some_and(|p| p.distance.is_some() || p.fov != super::DEFAULT_FOV) {
        // Keep the receiver clear of the neighbouring PCF taps on grazing faces.
        shadows.normal_offset_texels = 2.5;
        shadows.depth_bias_texels = 1.25;
        shadows.distance = camera.camera.near_far()[1].max(14.);
    }
    config.shadows = sashiko_renderer_pbr::pbr::DirectionalShadows::Cascades(shadows);
    config
        .shader_assets
        .register_templates(&batch.material_templates().cloned().collect::<Vec<_>>())?;
    Ok(config)
}

/// Verify the packaged catalog and approved native shader variants without a window.
pub(super) fn check(
    bank: &Bank,
    camera: CameraView,
    mut models: super::models::Models,
    preview: Option<&Preview>,
) -> Result<()> {
    use sashiko_renderer_pbr::{
        pipeline::{CameraGroup, RendererSetup},
        shader_assets::ShaderFormat,
        techniques::GeometryPrograms,
    };
    let dir = models.shaders;
    let batch = &mut models.batch;
    if let Some(pose) = preview.and_then(|p| p.workspace.as_ref()) {
        models.poses[0].update(&mut batch.meshes, pose)?;
    }
    let mut objects = Vec::new();
    let _stage = stage::Stage::new(bank, &mut batch.meshes, &mut batch.materials, &mut objects)?;
    for format in [ShaderFormat::SpirV, ShaderFormat::Dxil] {
        let config = configuration(camera, batch, format, &dir, preview)?;
        let mut setup = RendererSetup::new(CameraGroup::standard(
            camera,
            GeometryPrograms::Standard,
            config,
        ));
        setup.additional_lights = 2;
        let mut scene = SceneAssets::new(&mut batch.meshes, &mut batch.materials, &objects);
        scene.reserve_pbr_instances(stage::capacity(bank));
        for pose in &models.poses {
            scene.add_model(&pose.instance);
        }
        setup.prepare(scene)?;
        println!("{} model plan OK", format.asset_directory());
    }
    Ok(())
}

impl Scene {
    pub fn new(
        bank: &Bank,
        assets: &Resources,
        window: Arc<NativeWindow>,
        backend: RuntimeConfig,
        camera: CameraView,
        models: super::models::Models,
        preview: Option<&Preview>,
    ) -> Result<(Self, WindowRenderer)> {
        let super::models::Models {
            mut batch, poses, ..
        } = models;
        let dir = models.shaders;
        let format = backend.shader_format();
        let read = |name: &str| {
            let folder = &dir;
            fs::read(
                folder
                    .join(format.asset_directory())
                    .join(format!("{name}.{}", format.extension())),
            )
        };
        let config = configuration(camera, &batch, format, &dir, preview)?;
        let output = SdrOutput::display(true);
        let mut prepared = Vec::new();
        let stage =
            stage::Stage::new(bank, &mut batch.meshes, &mut batch.materials, &mut prepared)?;
        let count = poses
            .iter()
            .map(|p| p.instance.draws(&camera).len())
            .sum::<usize>();
        let light = preview.and_then(|p| p.light);
        let lights = [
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
        ];
        let mut setup = SceneAssets::new(&mut batch.meshes, &mut batch.materials, &prepared)
            .with_lights(&lights)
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
        setup.reserve_pbr_instances(stage::capacity(bank) + count);
        for pose in &poses {
            setup.add_model(&pose.instance);
        }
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
        let glyphs = upload(&mut renderer, atlas.0, &atlas.1)?;
        let (sun, sky) = match light {
            None => (
                Sun::from_lux([-0.48, 0.78, 0.52], [1., 0.94, 0.87], 4.)?,
                None,
            ),
            Some(Light::Sun) => (
                Sun::from_lux([-0.52, 0.72, 0.65], [1., 0.94, 0.86], 5.)?,
                Some(sky(&mut renderer, [0.68, 0.83, 1.], 0.95)?),
            ),
            Some(Light::Overcast) => (Sun::OFF, Some(sky(&mut renderer, [0.91, 0.96, 1.], 3.6)?)),
            Some(Light::Evening) => (
                Sun::from_lux([-0.85, 0.21, 0.53], [1., 0.47, 0.20], 3.4)?,
                Some(sky(&mut renderer, [0.46, 0.63, 1.], 1.25)?),
            ),
        };
        let assets = batch.upload(&mut renderer)?;
        let mut scene = Self {
            assets,
            glyphs,
            models: poses,
            sky,
            prepared,
            hud,
            stage,
            visible: Vec::with_capacity(stage::capacity(bank) + count),
            lights,
            sun,
            bounds: if let Some(p) = preview {
                let extent = sashiko::math::Vec3::new(1., 1., 1.) * (2. * p.radius);
                Bounds::new(
                    (p.center - extent).to_array(),
                    (p.center + extent).to_array(),
                )?
            } else {
                Bounds::new([-12., -1., -12.], [12., 5., 12.])?
            },
        };
        renderer.prepare_scene(scene.assets())?;
        Ok((scene, renderer))
    }

    pub fn assets(&mut self) -> SceneAssets<'_> {
        let mut a = SceneAssets::new(
            &mut self.assets.meshes,
            &mut self.assets.materials,
            &self.prepared,
        )
        .with_lights(&self.lights);
        for model in &self.models {
            a.add_model(&model.instance);
        }
        a.reserve_pbr_instances(self.visible.capacity());
        a
    }

    pub fn update(&mut self, player: &Player<'_>, view: CameraView) -> Result<()> {
        let objects = &mut self.visible;
        objects.clear();
        if let Some(p) = &player.preview {
            let model = &mut self.models[0];
            if let Some(pose) = &p.workspace {
                model.update(&mut self.assets.meshes, pose)?;
            }
            objects.extend(model.instance.draws(&view));
            return Ok(());
        }
        self.stage.floor(objects);
        let range = match player.lab.mode {
            Mode::Human => 0..2,
            Mode::Quadruped => 2..4,
            Mode::Target => 1..2,
        };
        for i in range {
            let actor = &player.lab.actors[i];
            let model = &mut self.models[i];
            model.update(&mut self.assets.meshes, &actor.pose)?;
            model.instance.transform = self.stage.actor(player, view, i, objects)?;
            objects.extend(model.instance.draws(&view));
        }
        Ok(())
    }

    pub fn draw(&mut self, frame: &mut Frame<'_>, player: &Player<'_>) -> Result<()> {
        let mut input = SceneInput::new(&self.assets.meshes, &self.assets.materials, &self.visible)
            .with_sun(self.sun)
            .with_bounds(self.bounds);
        if let Some((maps, _)) = &self.sky {
            input.environment = Some(maps);
        } else {
            input = input.with_lights(&self.lights);
        }
        frame.draw_scene(input, 1.)?;
        if player.preview.is_some() {
            return Ok(());
        }
        self.hud.draw(frame, self.glyphs.snapshot(), player)
    }

    pub fn close(mut self, runtime: &mut Runtime) -> Result<()> {
        self.assets.meshes.release_gpu(runtime)?;
        self.assets.materials.clear(runtime)?;
        drop(self);
        runtime.collect_released_images()?;
        Ok(())
    }
}
