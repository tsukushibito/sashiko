//! Headless render, capture and interactive preview host for the character studio.
#[path = "character-rendering-lab/assets.rs"]
mod assets;
#[path = "character-rendering-lab/benchmark.rs"]
mod benchmark;
#[path = "character-rendering-lab/capture.rs"]
mod capture;
#[path = "character-rendering-lab/options.rs"]
mod options;
mod validation {
    use sashiko_renderer::core as sashiko_renderer_core;
    include!("../../../../crates/sashiko-renderer/examples/support/validation.rs");
}

use assets::Studio;
use glam::{Mat4, Vec3};
use options::{Mode, Options};
use sashiko_asset::AssetPackage;
use sashiko_renderer::{
    core::{
        graph::{ImageDesc, PassHandle},
        runtime::FrameId,
    },
    passes::pbr::PbrShaderAssets,
    pbr::{Bounds, Projection, ShadowSettings, Sun, ViewInput},
    pipeline::{
        CameraGroup, CameraView, GeometryPrograms, PipelineResult, RendererSetup, SceneInput,
        SceneRenderer, StandardConfig, ViewId,
    },
};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, time::Duration};

const WAIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Model {
    Ira,
    Lee,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Variant {
    Pbr,
    Skin,
    #[default]
    Extended,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Shot {
    name: String,
    model: Model,
    eye: [f32; 3],
    target: [f32; 3],
    fov: f32,
    light: [f32; 3],
    #[serde(default = "one")]
    ambient: f32,
    #[serde(default)]
    variant: Variant,
    #[serde(default)]
    gaze: [f32; 2],
    #[serde(default)]
    fixation: Option<[f32; 3]>,
    #[serde(default = "neutral")]
    pupil: f32,
    #[serde(default = "enabled")]
    diffusion: bool,
    #[serde(default = "enabled")]
    sclera_diffusion: bool,
    #[serde(default = "enabled")]
    transmission: bool,
    #[serde(default = "enabled")]
    dual_lobe: bool,
    #[serde(default = "enabled")]
    refraction: bool,
    #[serde(default = "enabled")]
    contact: bool,
    #[serde(default)]
    masked: bool,
    #[serde(default = "single")]
    heads: usize,
}
fn neutral() -> f32 {
    0.5
}
fn single() -> usize {
    1
}
fn enabled() -> bool {
    true
}
fn one() -> f32 {
    1.
}

impl Shot {
    fn camera(&self, extent: [u32; 2]) -> PipelineResult<CameraView> {
        let eye = Vec3::from(self.eye);
        let target = Vec3::from(self.target);
        let aspect = extent[0] as f32 / extent[1] as f32;
        if !(0.05..2.8).contains(&self.fov)
            || !(0.0..=16.).contains(&self.ambient)
            || (eye - target).cross(Vec3::Y).length_squared() < 1e-9
        {
            return Err("invalid camera or ambient level".into());
        }
        let mut projection = Mat4::perspective_rh(self.fov, aspect, 0.01, 5.);
        projection.y_axis.y *= -1.;
        let matrix = projection * Mat4::look_at_rh(eye, target, Vec3::Y);
        let camera = ViewInput::new(
            matrix.to_cols_array_2d(),
            self.eye,
            (target - eye).as_dvec3().normalize().to_array(),
            [0.01, 5.],
            Projection::SymmetricPerspective {
                vertical_fov_degrees: self.fov.to_degrees(),
                aspect,
            },
        )?;
        Ok(CameraView {
            id: ViewId(0),
            camera,
            extent,
        })
    }

    fn sun(&self) -> PipelineResult<Sun> {
        let [yaw, pitch, energy] = self.light;
        Ok(Sun::from_rgb_lux(
            [
                yaw.sin() * pitch.cos(),
                pitch.sin(),
                yaw.cos() * pitch.cos(),
            ],
            [0.984, 1., 0.912].map(|x| x * energy * std::f32::consts::PI),
        )?)
    }
}

fn build(
    scene: &mut Studio,
    options: &Options,
    package: &AssetPackage,
) -> PipelineResult<SceneRenderer> {
    let backend = options.backend()?;
    let format = backend.shader_format();
    let root = std::env::var_os("SASHIKO_EXAMPLE_SHADER_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/sashiko-renderer/standard-shaders")
        });
    let programs = GeometryPrograms::import(
        options.technique,
        format,
        !options.lights.is_empty(),
        |name| {
            Ok(std::fs::read(
                root.join(format.asset_directory())
                    .join(format!("{name}.{}", format.extension())),
            )?)
        },
    )?;
    let shaders = PbrShaderAssets::from_directory(format, root);
    let mut config = StandardConfig::new(options.extent).with_shader_assets(shaders);
    config.clear_color = [assets::CHARCOAL, assets::CHARCOAL, assets::CHARCOAL, 1.];
    config.shadows = options.shadows.then_some(ShadowSettings {
        resolution: 2048,
        distance: 1.8,
        depth_padding: 0.02,
        ..Default::default()
    });
    let initial = scene.manifest.shots[0].camera(options.extent)?;
    let mut setup = RendererSetup::new(CameraGroup::standard(initial, programs, config));
    setup.additional_lights = options.lights.len();
    if options.benchmark() {
        setup.frames_in_flight = std::num::NonZeroUsize::new(2).unwrap();
    }
    let mut plan = setup.prepare(scene.assets())?;
    if !options.benchmark() {
        plan.reserve_readback(
            "portrait",
            ImageDesc::rgba16_float(options.extent[0], options.extent[1]),
        )?;
    }
    let mut renderer = plan.build(backend)?;
    scene.upload(&mut renderer, package)?;
    Ok(renderer)
}

struct Submission {
    id: FrameId,
    read: Option<PassHandle>,
    passes: usize,
    uploads: Option<usize>,
}

fn submit(
    renderer: &mut SceneRenderer,
    scene: &Studio,
    shot: &Shot,
    options: &Options,
) -> PipelineResult<Submission> {
    let camera = shot.camera(options.extent)?;
    let env = scene.environment(shot.ambient);
    let mut scratch = scene.instance_buffer();
    let parts = scene.pose(shot, &mut scratch)?;
    let mut input = SceneInput::new(&scene.meshes, &scene.materials, parts)
        .with_lights(&options.lights)
        .with_bounds(Bounds::new([-0.54, -0.31, -0.23], [0.54, 0.2, 0.12])?)
        .with_sun(shot.sun()?);
    input.environment = Some(&env);
    let mut frame = renderer.begin_frame()?;
    let bound = frame.bind_for_view(camera.id, input)?;
    let view = frame.draw_view(bound, &camera)?;
    let read = if options.benchmark() {
        frame.graph().export_frame_image(view.color)?;
        None
    } else {
        Some(frame.graph().readback_image("portrait", view.color)?)
    };
    #[cfg(feature = "memory-profiling")]
    let uploads = Some(frame.graph().inline_upload_bytes());
    #[cfg(not(feature = "memory-profiling"))]
    let uploads = None;
    let frame = frame.compile()?;
    let passes = frame.pass_count();
    let id = frame.submit()?.id();
    Ok(Submission {
        id,
        read,
        passes,
        uploads,
    })
}

fn draw(
    renderer: &mut SceneRenderer,
    scene: &Studio,
    shot: &Shot,
    opts: &Options,
) -> PipelineResult<Vec<u8>> {
    let Submission { id, read, .. } = submit(renderer, scene, shot, opts)?;
    let read = read.ok_or("missing capture")?;
    let mut done = renderer
        .runtime()
        .wait_for_frame(id, WAIT)?
        .ok_or("capture timeout")?;
    let mut bytes = vec![0; done.readback_len(read)?];
    done.readback_into(read, &mut bytes)?;
    Ok(bytes)
}

fn main() -> PipelineResult<()> {
    let Some(options) = Options::parse()? else {
        return Ok(());
    };
    std::fs::create_dir_all(&options.output)?;
    let package = AssetPackage::open(&options.package)?;
    let mut scene = Studio::load(&package)?;
    let mut renderer = build(&mut scene, &options, &package)?;
    if options.benchmark() {
        benchmark::run(&options, &mut renderer, &scene)?;
    } else {
        capture::run(&options, &mut renderer, &scene)?;
    }
    let mut runtime = renderer.into_runtime()?;
    scene.meshes.release_gpu(&mut runtime)?;
    scene.materials.clear(&mut runtime)?;
    drop(scene);
    validation::check_validation(runtime)
}
