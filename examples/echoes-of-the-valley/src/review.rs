use crate::valley::world;
use sashiko_world_review_core::{Project, Viewpoint};
use sashiko_world_review_tools::cli;
use std::path::PathBuf;

/// Resolve the project from the launcher, never from the review document.
pub fn project(root: PathBuf) -> Project {
    Project {
        game: root.join("examples/echoes-of-the-valley"),
        root,
        title: "残響の谷",
        kinds: &["tree", "fir", "boulder", "bush"],
        masked_kinds: &["tree", "fir", "bush"],
        viewpoint: Viewpoint {
            eye: [39., 11., 209.],
            yaw: 0.26,
            pitch: -0.25,
            fov_y: 58.,
            extent: [1280, 720],
            tick: 240,
            terrain_only: false,
            layer: Default::default(),
            overhead: false,
        },
        grid: world::grid(),
        limits: world::LIMITS,
        terrain: world::TERRAIN_RULES,
        edit: world::edit,
        bake: world::bake,
        prepare_assets: Some(world::forest::publish),
        positions: world::positions,
    }
}

pub fn checkout() -> Project {
    let game = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    project(game.parent().unwrap().parent().unwrap().to_owned())
}

struct Valley;
impl cli::Display for Valley {
    #[cfg(all(windows, feature = "review"))]
    fn gui(&self, project: &Project, options: cli::GuiOptions) -> std::io::Result<()> {
        crate::desktop::review::studio::run(project, options)
            .map_err(|e| std::io::Error::other(e.to_string()))
    }
    #[cfg(all(windows, feature = "review"))]
    fn render(
        &self,
        assets: &std::path::Path,
        backend: &str,
        request: sashiko_world_review_core::RenderRequest,
    ) -> std::io::Result<()> {
        crate::desktop::review::run(
            assets,
            request,
            crate::desktop::review::Options {
                vulkan: backend == "vulkan",
                ..Default::default()
            },
        )
        .map_err(|e| std::io::Error::other(e.to_string()))
    }
}

pub fn main() -> std::process::ExitCode {
    cli::main("valley-review", &checkout(), &Valley)
}
