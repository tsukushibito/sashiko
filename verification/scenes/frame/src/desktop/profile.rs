use super::*;
#[derive(clap::Args)]
#[group(id = "frame_scene_profile")]
pub(super) struct Options {
    #[arg(long)]
    pub(super) scene: Option<Scene>,
    #[command(flatten)]
    pub(super) options: super::Options,
    #[command(flatten)]
    pub(super) measurement: super::measurement::Options,
}
pub(super) fn run(args: Options, assets: &Path, backend: RuntimeConfig) -> Result<()> {
    let scene = args.scene.ok_or("expected --scene")?;
    let extent = if matches!(scene, Scene::Environment(_)) {
        outdoor::EXTENT
    } else {
        SIZE
    };
    measurement::run(
        &args.measurement,
        extent,
        scene.rain(),
        |_, _| Ok(()),
        || open(assets, backend, scene, extent, false, &args.options),
    )
}
