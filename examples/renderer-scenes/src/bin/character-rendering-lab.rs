//! Headless render, capture and interactive preview host for the character studio.
#[path = "character-rendering-lab/assets.rs"]
mod assets;
#[path = "character-rendering-lab/capture.rs"]
mod capture;

use assets::Studio;
use glam::{Mat4, Vec3};
use sashiko_asset::AssetPackage;
use sashiko_renderer::{
    core::{
        graph::ImageDesc,
        runtime::{Runtime, RuntimeConfig},
    },
    passes::pbr::PbrShaderAssets,
    pbr::{Bounds, Projection, ShadowSettings, Sun, ViewInput},
    pipeline::{
        CameraGroup, CameraView, GeometryPrograms, PipelineResult, RendererSetup, SceneInput,
        SceneRenderer, StandardConfig, Technique, ViewId,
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

struct Options {
    package: PathBuf,
    output: PathBuf,
    technique: Technique,
    api: String,
    filter: String,
    extent: [u32; 2],
    preview: bool,
}

impl Options {
    fn parse() -> PipelineResult<Self> {
        let mut values = std::env::args().skip(1);
        let mut assets = None;
        let mut output = None;
        let mut technique = Technique::Forward;
        let mut api = String::from("vulkan");
        let mut filter = String::new();
        let mut extent = [1920, 1080];
        let mut preview = false;
        while let Some(key) = values.next() {
            if key == "--preview" {
                preview = true;
                continue;
            }
            let value = values.next().ok_or("expected flag value")?;
            match key.as_str() {
                "--assets" => assets = Some(PathBuf::from(value)),
                "--output" => output = Some(PathBuf::from(value)),
                "--technique" => {
                    technique = match value.as_str() {
                        "forward" => Technique::Forward,
                        "forward-plus" => Technique::ForwardPlus,
                        "deferred" => Technique::Deferred,
                        _ => return Err("expected forward, forward-plus or deferred".into()),
                    }
                }
                "--api" => api = value,
                "--shot" => filter = value,
                "--width" => {
                    let w: u32 = value.parse()?;
                    if !(160..=3840).contains(&w) || !w.is_multiple_of(16) {
                        return Err("expected width 160..3840 divisible by 16".into());
                    }
                    extent = [w, w * 9 / 16];
                }
                _ => return Err(format!("unknown option: {key}").into()),
            }
        }
        Ok(Self {
            package: assets.ok_or("--assets required")?,
            output: output.ok_or("--output required")?,
            technique,
            api,
            filter,
            extent,
            preview,
        })
    }

    fn backend(&self) -> PipelineResult<RuntimeConfig> {
        let strict = cfg!(feature = "development-validation");
        match self.api.as_str() {
            "vulkan" => {
                use sashiko_renderer::core::{runtime::VulkanConfig, vulkan::ValidationMode};
                Ok(RuntimeConfig::Vulkan(VulkanConfig {
                    validation: if strict {
                        ValidationMode::Required
                    } else {
                        ValidationMode::Disabled
                    },
                    ..Default::default()
                }))
            }
            #[cfg(all(windows, feature = "d3d12"))]
            "d3d12" => {
                use sashiko_renderer::core::{d3d12::D3D12ValidationMode, runtime::D3D12Config};
                Ok(RuntimeConfig::D3D12(D3D12Config {
                    validation: if strict {
                        D3D12ValidationMode::Required
                    } else {
                        D3D12ValidationMode::Disabled
                    },
                    ..Default::default()
                }))
            }
            _ => Err("select an enabled backend (vulkan or d3d12)".into()),
        }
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
    let programs = GeometryPrograms::import(options.technique, format, false, |name| {
        Ok(std::fs::read(
            root.join(format.asset_directory())
                .join(format!("{name}.{}", format.extension())),
        )?)
    })?;
    let shaders = PbrShaderAssets::from_directory(format, root);
    let mut config = StandardConfig::new(options.extent).with_shader_assets(shaders);
    config.clear_color = [assets::CHARCOAL, assets::CHARCOAL, assets::CHARCOAL, 1.];
    config.shadows = Some(ShadowSettings {
        resolution: 2048,
        distance: 1.8,
        depth_padding: 0.02,
        ..Default::default()
    });
    let initial = scene.manifest.shots[0].camera(options.extent)?;
    let setup = RendererSetup::new(CameraGroup::standard(initial, programs, config));
    let images = scene.images()?;
    let mut plan = setup.prepare(scene.assets())?;
    for &(_, desc) in &images {
        plan.reserve_texture("character", desc)?;
    }
    plan.reserve_readback(
        "portrait",
        ImageDesc::rgba16_float(options.extent[0], options.extent[1]),
    )?;
    let mut renderer = plan.build(backend)?;
    scene.upload(&mut renderer, package, images)?;
    Ok(renderer)
}

fn draw(
    renderer: &mut SceneRenderer,
    scene: &Studio,
    shot: &Shot,
    extent: [u32; 2],
) -> PipelineResult<Vec<u8>> {
    let camera = shot.camera(extent)?;
    let env = scene.environment(shot.ambient);
    let parts = match shot.model {
        Model::Ira => &scene.parts[..5],
        Model::Lee => &scene.parts[5..],
    };
    let mut input = SceneInput::new(&scene.meshes, &scene.materials, parts)
        .with_bounds(Bounds::new([-0.24, -0.31, -0.23], [0.24, 0.2, 0.12])?)
        .with_sun(shot.sun()?);
    input.environment = Some(&env);
    let mut frame = renderer.begin_frame()?;
    let bound = frame.bind_for_view(camera.id, input)?;
    let view = frame.draw_view(bound, &camera)?;
    let read = frame.graph().readback_image("portrait", view.color)?;
    let id = frame.compile()?.submit()?.id();
    let mut done = renderer
        .runtime()
        .wait_for_frame(id, WAIT)?
        .ok_or("capture timeout")?;
    let mut bytes = vec![0; done.readback_len(read)?];
    done.readback_into(read, &mut bytes)?;
    Ok(bytes)
}

fn check(runtime: Runtime) -> PipelineResult<()> {
    let strict = cfg!(feature = "development-validation");
    if let Some(vulkan) = runtime.as_vulkan() {
        let monitor = vulkan.validation_monitor();
        drop(runtime);
        let report = monitor.report();
        if !report.is_clean()
            || strict
                && (report.core_validation != Some(true)
                    || report.synchronization_validation != Some(true))
        {
            return Err(format!("Vulkan validation: {report:#?}").into());
        }
        return Ok(());
    }
    #[cfg(all(windows, feature = "d3d12"))]
    if let Some(d3d12) = runtime.as_d3d12() {
        let monitor = d3d12.validation_monitor();
        drop(runtime);
        let report = monitor.snapshot();
        if !report.is_clean()
            || report.debug_layer_enabled != strict
            || report.gpu_based_validation_enabled != strict
            || strict && !report.teardown_checked
        {
            return Err(format!("D3D12 validation: {report:#?}").into());
        }
        return Ok(());
    }
    Err("unexpected character renderer backend".into())
}

fn main() -> PipelineResult<()> {
    let options = Options::parse()?;
    std::fs::create_dir_all(&options.output)?;
    let package = AssetPackage::open(&options.package)?;
    let mut scene = Studio::load(&package)?;
    let mut renderer = build(&mut scene, &options, &package)?;
    capture::run(&options, &mut renderer, &scene)?;
    let mut runtime = renderer.into_runtime()?;
    scene.meshes.release_gpu(&mut runtime)?;
    scene.materials.clear(&mut runtime)?;
    drop(scene);
    check(runtime)
}
