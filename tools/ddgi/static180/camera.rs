//! Both measurement paths draw the same linear Forward receiver.
use sashiko_asset::scene::SceneLoad;
use sashiko_renderer::{
    PipelineResult,
    core::{
        runtime::{RuntimeConfig, VulkanConfig},
        vulkan::ValidationMode,
    },
    passes::pbr::PbrShaderAssets,
    pipeline::{CameraGroup, RendererSetup, StandardConfig},
    techniques::GeometryPrograms,
};

pub fn setup(load: &SceneLoad) -> PipelineResult<(RuntimeConfig, RendererSetup)> {
    let backend = RuntimeConfig::Vulkan(VulkanConfig {
        validation: if std::env::var_os("STATIC180_VALIDATE").is_some() {
            ValidationMode::Required
        } else {
            ValidationMode::Disabled
        },
        ..Default::default()
    });
    let view = load.camera();
    let settings = load.settings();
    let mut config =
        StandardConfig::new(view.extent).with_shader_assets(PbrShaderAssets::from_directory(
            backend.shader_format(),
            "crates/sashiko-renderer/standard-shaders",
        ));
    let [r, g, b] = settings.sky_color;
    config.clear_color = if load.has_film() {
        [0.; 4]
    } else {
        [r, g, b, 1.]
    };
    config.shadows = settings.direct_shadows();
    config.fxaa = settings.fxaa;
    let group = CameraGroup::standard(view, GeometryPrograms::Forward, config);
    let mut setup = RendererSetup::new(group);
    setup.frames_in_flight = 6.try_into()?;
    Ok((backend, setup))
}
