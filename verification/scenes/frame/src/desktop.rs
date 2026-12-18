use crate::scene::{Sample, Scene};
use clap::Parser;
use sashiko::window::{KeyCode, WindowControls, WindowHost};
use sashiko_renderer::{
    CapturePlane, Frame, PipelineResult as Result, WindowRenderer, WindowRendererConfig,
    core::runtime::RuntimeConfig,
    material::{Materials, graph as ir},
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::{
        froxel::{FroxelPrograms, FroxelSettings},
        output::{DisplayPrograms, OutputFragment, OutputPrograms, SdrOutput, ToneCurve},
        post::{PostProcessProfile, PostProcessPrograms, PostProcessSettings},
        temporal,
    },
    pbr::{Bounds, PbrVertex, Projection, ShadowSettings, Sun, Transform, ViewInput},
    pipeline::{SceneAssets, SceneInput, StandardConfig},
    scene::{MotionId, RenderObject},
    view::{CameraView, ViewId},
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

mod profile;
mod quality;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    assets: PathBuf,
    #[arg(long)]
    vulkan: bool,
    #[arg(long, requires = "inspect_stdio", conflicts_with = "scene")]
    visual_qa: Option<PathBuf>,
    #[arg(long, requires = "visual_qa")]
    inspect_stdio: bool,
    #[arg(long)]
    mute: bool,
    #[command(flatten)]
    measurement: profile::Options,
}

struct Controls;
impl WindowControls for Controls {
    fn key(&mut self, _: KeyCode, _: bool) {}
}

const WAIT: Duration = Duration::from_secs(if cfg!(feature = "development-validation") {
    300
} else {
    45
});
const SIZE: [u32; 2] = [256, 160];

pub fn run() -> Result<()> {
    let args = Args::parse();
    let backend = if args.vulkan {
        RuntimeConfig::Vulkan(Default::default())
    } else {
        RuntimeConfig::D3D12(Default::default())
    };
    if let Some(root) = args.visual_qa {
        quality::run(&root, &args.assets, backend)
    } else {
        profile::run(args.measurement, &args.assets, backend)
    }
}

struct Stage {
    scene: Scene,
    meshes: Meshes,
    materials: Materials,
    objects: Vec<RenderObject>,
    post: PostProcessProfile,
    sun: Sun,
    bounds: Bounds,
}

fn camera(x: f32) -> Result<ViewInput> {
    Ok(ViewInput::new(
        [
            [1., 0., 0., 0.],
            [0., -1., 0., 0.],
            [0., 0., 2., 1.],
            [-x, 0., -2., 0.],
        ],
        [x, 0., 0.],
        [0., 0., 1.],
        [1., 2.],
        Projection::Perspective,
    )?)
}

fn open(
    assets: &Path,
    backend: RuntimeConfig,
    scene: Scene,
    extent: [u32; 2],
    quality: bool,
) -> Result<(WindowHost<Controls>, WindowRenderer, Stage)> {
    let host = WindowHost::open("Sashiko frame verification", extent, Controls, WAIT)?;
    let window = host.window();
    if <[u32; 2]>::from(window.inner_size()) != extent {
        return Err("window size differs from the requested sample grid".into());
    }
    window.set_resizable(false);
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 0,
    })?;
    let mut materials = Materials::default();
    let vertices = [[-1., -1., 0.], [-1., 1., 0.], [1., -1., 0.], [1., 1., 0.]]
        .map(|p| PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
    let mesh = meshes.create(MeshData::pbr(&vertices, &[0, 2, 1, 2, 3, 1])?)?;
    let mut objects = Vec::new();
    let colors = [
        [0.24, 0.37, 0.56, 1.],
        [0.85, 0.45, 0.08, 1.],
        // Only the coverage mask should change between the two LODs.
        [0.85, 0.45, 0.08, 1.],
    ];
    for (i, color) in colors.into_iter().enumerate() {
        if i == 2 && scene != Scene::Lod {
            break;
        }
        let [r, g, b, _] = color;
        let params = ir::Material::dielectric()
            .base_color([r, g, b])
            .with_coverage(ir::Coverage {
                double_sided: true,
                ..Default::default()
            });
        let mut object =
            RenderObject::new(mesh, materials.create_pbr(params, &[])?).with_motion(MotionId {
                instance: i as u64,
                generation: 0,
            });
        object.casts_shadow = scene == Scene::Shadow && i != 0;
        objects.push(object);
    }

    let post = PostProcessProfile::new(
        PostProcessSettings {
            auto_exposure: false,
            // The diagnostic object and sun planes extend the opaque AO surfaces.
            gtao: 0.5,
            ..Default::default()
        },
        vec![],
    )?;
    let fmt = backend.shader_format();
    let shaders = assets.join("shaders");
    let root = shaders.join(fmt.asset_directory());
    let read = |name: &str| -> Result<Vec<u8>> {
        let path = root.join(format!("{name}.{}", fmt.extension()));
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()).into())
    };
    let temporal = temporal::TemporalPrograms::import(
        fmt,
        &read(temporal::MOTION_MODULE)?,
        &read(temporal::CLOUD_MODULE)?,
        &read(temporal::MODULE)?,
    )?
    .with_object_motion(
        fmt,
        &read("object_motion.vert")?,
        &read("object_motion.frag")?,
        objects.len(),
        &[],
    )?;
    let output = SdrOutput::display(false);
    let programs = OutputPrograms::import(
        fmt,
        output,
        &read(OutputFragment::ToneNeutral.module())?,
        &read(OutputFragment::Sdr(output).module())?,
    )?;
    // SAFETY: The frame profile fixes one opaque two-sided graph. Its
    // independently reviewed hashes authorize the inventory and every stage.
    let pbr = unsafe {
        sashiko_renderer::passes::pbr::PbrShaderAssets::from_reviewed_directory(
            fmt,
            &shaders,
            include_str!("../materials.sha256"),
        )?
    };
    let mut config = StandardConfig::new(extent);
    config.shadows = Some(ShadowSettings {
        resolution: 64,
        distance: 2.,
        ..Default::default()
    });
    let mut wc = WindowRendererConfig::new(2usize.try_into()?);
    wc.capture = quality.then_some(CapturePlane::Quality);
    let renderer = WindowRenderer::new_configured(
        window,
        backend,
        CameraView {
            id: ViewId(0),
            extent,
            camera: camera(0.)?,
        },
        config,
        SceneAssets::new(&mut meshes, &mut materials, &objects)
            .with_pbr_shaders(pbr)
            .with_output_programs(programs)
            .with_display_programs(DisplayPrograms::import(ToneCurve::Neutral, fmt, read)?)
            .with_temporal_programs(temporal)
            .with_froxel_programs(FroxelPrograms::import(
                FroxelSettings::default().with_capacity(1, 0)?,
                fmt,
                read,
            )?)
            .with_post_programs(PostProcessPrograms::import(&post, fmt, read)?),
        wc,
        |_| Ok(()),
    )?;
    let stage = Stage {
        scene,
        meshes,
        materials,
        objects,
        post,
        sun: Sun::from_lux([0.25, 0.05, -1.], [1.; 3], 12.)?,
        bounds: Bounds::new([-4.; 3], [4.; 3])?,
    };
    Ok((host, renderer, stage))
}

impl Stage {
    fn update(&mut self, renderer: &mut WindowRenderer, tick: u32, quality: bool) -> Result<()> {
        let Sample {
            offset,
            eye,
            cut,
            fine,
            sun,
        } = self.scene.sample(tick);
        if cut {
            renderer.cut_camera(camera(eye)?)?;
        }
        // Keep incident light on the receiver constant as the shadow moves.
        let lux = 12. * (1. + sun * sun + 0.05 * 0.05).sqrt();
        self.sun = Sun::from_lux([sun, 0.05, -1.], [1.; 3], lux)?;
        for (i, object) in self.objects.iter_mut().enumerate() {
            let (scale, x, z) = if i == 0 {
                (2.5, 0., 1.8)
            } else {
                (0.55, offset, 1.35)
            };
            let mut t = Transform::new([[scale, 0., 0., x], [0., scale, 0., 0.], [0., 0., 1., z]])?;
            if i != 0 && self.scene == Scene::Lod {
                t = t.with_lod_coverage(fine, i == 2);
            }
            if quality {
                t = t.with_capture_token(i as u32 + 1)?;
            }
            object.transform = t;
        }
        Ok(())
    }

    fn draw(&self, frame: &mut Frame<'_>) -> Result<()> {
        frame.set_display_delta(Duration::from_secs_f64(1. / 60.));
        frame.set_post_process(self.post.camera([0.; 3]))?;
        frame.draw_scene(
            SceneInput::new(&self.meshes, &self.materials, &self.objects)
                .with_sun(self.sun)
                .with_bounds(self.bounds),
            1.,
        )?;
        Ok(())
    }
}

mod validation {
    use sashiko_renderer::core as sashiko_renderer_core;
    include!("../../../../crates/sashiko-renderer/examples/support/validation.rs");
}
use validation::check_validation as close;
