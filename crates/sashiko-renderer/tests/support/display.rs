use sashiko_renderer::{
    core::runtime::RuntimeConfig,
    passes::output::{DisplayPrograms, ToneCurve},
    pipeline::PipelineResult,
};

pub fn neutral(config: RuntimeConfig) -> PipelineResult<DisplayPrograms> {
    let format = config.shader_format();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/sashiko-renderer/standard-shaders")
        .join(format.asset_directory());
    DisplayPrograms::import(ToneCurve::Neutral, format, |name| {
        Ok(std::fs::read(
            root.join(format!("{name}.{}", format.extension())),
        )?)
    })
}
