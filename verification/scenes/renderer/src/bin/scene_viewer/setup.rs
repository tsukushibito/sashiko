//! Tie a cooked scene to the viewer's backend, output and camera programs.
use sashiko_asset::scene::{DisplayScene, SceneLoad, SceneShaders};
use sashiko_renderer::{
    Frame, PipelineResult, Renderer,
    core::runtime::{Runtime, RuntimeConfig},
    passes::{
        output::{
            CameraDisplay, DisplayPrograms, ExposureMode, FilmProgram, OutputFragment,
            OutputPrograms, SdrOutput, ToneCurve,
        },
        pbr::{PbrShaderAssets, ReviewedMaterials},
        virtual_shadow::VirtualShadowPrograms,
    },
    pipeline::{SceneAssets, StandardConfig},
    shader_assets::ShaderFormat,
    techniques::{GeometryPrograms, Technique},
};
use std::path::Path;

pub(super) enum Display<'a> {
    Reference,
    Game(Option<&'a Path>),
}

/// Project display recipe. An absent fixed EV enables histogram metering.
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct DisplayRecipe {
    curve: Option<String>,
    fixed_ev: Option<f32>,
    #[serde(rename = "capture")]
    _capture: Option<serde::de::IgnoredAny>,
    compensation_ev: f32,
}

struct ProjectDisplay {
    settings: CameraDisplay,
    agx_lut: Option<Vec<u8>>,
}

impl ProjectDisplay {
    fn read(directory: &Path, recipe: Option<&Path>) -> PipelineResult<Self> {
        let default_path = directory.join("display.json");
        let path = recipe.unwrap_or(&default_path);
        let recipe: DisplayRecipe = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && recipe.is_none() => {
                DisplayRecipe::default()
            }
            Err(e) => return Err(e.into()),
        };
        let curve = match recipe.curve.as_deref().unwrap_or("neutral") {
            "neutral" => ToneCurve::Neutral,
            "agx" => ToneCurve::AgX,
            _ => return Err("expected neutral or agx display curve".into()),
        };
        let settings = CameraDisplay {
            curve,
            mode: recipe
                .fixed_ev
                .map_or(ExposureMode::Auto, ExposureMode::Fixed),
            compensation_ev: recipe.compensation_ev,
        };
        settings.validate()?;
        let agx_lut = if curve == ToneCurve::AgX {
            let lut_path = path.with_file_name("agx-base.rgba16f");
            Some(match std::fs::read(lut_path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    std::fs::read(directory.join("agx-base.rgba16f"))?
                }
                result => result?,
            })
        } else {
            None
        };
        Ok(Self { settings, agx_lut })
    }
}

struct Programs {
    format: ShaderFormat,
    shaders: SceneShaders,
}

impl Programs {
    fn open(package: &Path, backend: RuntimeConfig) -> PipelineResult<Self> {
        let format = backend.shader_format();
        let shaders = SceneShaders::open(&package.join("shaders"), format)?;
        Ok(Self { format, shaders })
    }

    fn geometry(&self, technique: Option<Technique>) -> PipelineResult<GeometryPrograms> {
        let Some(technique) = technique else {
            return Ok(GeometryPrograms::Standard);
        };
        // The viewer uses sunlight and baked lighting, with no runtime local lights.
        if technique != Technique::Deferred {
            return Ok(GeometryPrograms::metadata(technique, false));
        }
        let alternate = std::env::var_os("SASHIKO_EXAMPLE_SHADER_ROOT")
            .map(|root| SceneShaders::open(Path::new(&root), self.format))
            .transpose()?;
        let library = alternate.as_ref().unwrap_or(&self.shaders);
        GeometryPrograms::import(technique, self.format, false, |name| library.read(name))
    }

    fn frame_assets<'a>(
        self,
        scene: &'a mut SceneLoad,
        display: Option<&'a ProjectDisplay>,
        output: SdrOutput,
    ) -> PipelineResult<(StandardConfig, SceneAssets<'a>)> {
        let Self { format, shaders } = self;
        let programs = OutputPrograms::import(
            format,
            output,
            &shaders.read(OutputFragment::ToneNeutral.module())?,
            &shaders.read(OutputFragment::Sdr(output).module())?,
        )?;
        let mut config = StandardConfig::new(scene.camera().extent);
        let settings = scene.settings();
        let [r, g, b] = settings.sky_color;
        let film = scene.has_film();
        config.display = display.map(|d| d.settings);
        config.fxaa = settings.fxaa;
        config.clear_color = if film { [0.; 4] } else { [r, g, b, 1.] };
        config.shadows = settings.direct_shadows();
        if settings.virtual_shadows && config.shadows.is_some() {
            config.virtual_shadows = Some(VirtualShadowPrograms::import(
                format,
                false,
                None,
                |name| shaders.read(name),
            )?);
        }
        let templates: Vec<_> = scene.material_templates().cloned().collect();
        let mut assets = scene.assets().with_output_programs(programs);
        if film {
            assets = assets.with_film_program(FilmProgram::import(
                format,
                &shaders.read(FilmProgram::MODULE)?,
            )?);
        }
        if let Some(display) = display {
            assets.agx_lut = display.agx_lut.as_deref();
            assets = assets.with_display_programs(DisplayPrograms::import(
                display.settings.curve,
                format,
                |name| shaders.read(name),
            )?);
        }
        let inventory = if templates.is_empty() {
            None
        } else {
            let (key, pin) = match format {
                ShaderFormat::SpirV => (
                    "SASHIKO_MATERIALS_VULKAN_SHA256",
                    option_env!("SASHIKO_MATERIALS_VULKAN_SHA256"),
                ),
                ShaderFormat::Dxil => (
                    "SASHIKO_MATERIALS_D3D12_SHA256",
                    option_env!("SASHIKO_MATERIALS_D3D12_SHA256"),
                ),
                ShaderFormat::Wgsl => {
                    return Err("generated scene materials require a native backend".into());
                }
            };
            let pin = pin.ok_or_else(|| {
                format!("review the generated shader inventory and build scene-viewer with {key}")
            })?;
            Some((pin, shaders.material_inventory()?))
        };
        config.shader_assets = PbrShaderAssets::new(format, move |name| {
            shaders.read(name).map_err(|e| e.to_string())
        });
        if let Some((pin, text)) = inventory {
            // SAFETY: The application build pins the reviewed inventory, never
            // a digest read at runtime. Each selected binary is checked separately.
            let approved = unsafe { ReviewedMaterials::pinned(pin, &text) }?;
            config.shader_assets = config.shader_assets.with_materials(approved, &templates)?;
        }
        Ok((config, assets))
    }
}

pub(super) fn headless(
    super::Viewer {
        backend,
        material_lod,
    }: super::Viewer,
    package: &Path,
    mut load: SceneLoad,
    display: Display<'_>,
    technique: Option<Technique>,
) -> PipelineResult<(DisplayScene, Renderer)> {
    let display = match display {
        Display::Reference => None,
        Display::Game(recipe) => Some(ProjectDisplay::read(package, recipe)?),
    };
    let frames = load.frame_slots();
    let camera = load.camera();
    let output = SdrOutput::capture(load.settings().fxaa);
    let library = Programs::open(package, backend)?;
    let programs = library.geometry(technique)?;
    let (config, assets) = library.frame_assets(&mut load, display.as_ref(), output)?;
    let mut renderer = Renderer::headless_with_programs(
        backend,
        camera,
        config,
        programs,
        assets,
        frames,
        |_| Ok(()),
    )?;
    let mut scene = load.upload(&mut renderer, Renderer::load_surface_lighting)?;
    scene.set_material_lod(material_lod);
    renderer.prepare_scene(scene.assets())?;
    Ok((scene, renderer))
}

#[cfg(all(windows, any(feature = "vulkan", feature = "d3d12")))]
pub(super) fn window(
    super::Viewer {
        backend,
        material_lod,
    }: super::Viewer,
    technique: Technique,
    package: &Path,
    mut load: SceneLoad,
    window: std::sync::Arc<winit::window::Window>,
) -> PipelineResult<(DisplayScene, sashiko_renderer::WindowRenderer, f32)> {
    use sashiko_renderer::{WindowRenderer, WindowRendererConfig};
    let display = ProjectDisplay::read(package, None)?;
    let mut frames = load.frame_slots();
    if load.settings().virtual_shadows {
        frames = frames.max(2.try_into()?);
    }
    let camera = load.camera();
    let output = SdrOutput::display(load.settings().fxaa);
    let (mut config, assets) =
        Programs::open(package, backend)?.frame_assets(&mut load, Some(&display), output)?;
    config.technique = technique;
    let mut renderer = WindowRenderer::new_configured(
        window,
        backend,
        camera,
        config,
        assets,
        WindowRendererConfig::new(frames),
        |_| Ok(()),
    )?;
    let mut scene = load.upload(&mut renderer, WindowRenderer::load_surface_lighting)?;
    scene.set_material_lod(material_lod);
    renderer.prepare_scene(scene.assets())?;
    Ok((scene, renderer, display.settings.compensation_ev))
}

pub(super) fn draw(scene: &DisplayScene, frame: &mut Frame<'_>) -> PipelineResult<()> {
    if let Some(film) = scene.film_output(frame.scene_view()) {
        frame.draw_film(scene.input(), film)?;
    } else {
        frame.draw_scene(scene.input(), 1.)?;
    }
    Ok(())
}

pub(super) fn finish(scene: DisplayScene, mut runtime: Runtime) -> PipelineResult<()> {
    scene.release(&mut runtime)?;
    super::backend::validation::check_validation(runtime)
}
