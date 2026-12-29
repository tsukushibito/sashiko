//! Optional comparison driver. The watercolor crate never sees this material model.
use crate::{
    still::{SUN, Still},
    studio::Plan,
    wait,
};
use sashiko_renderer::{
    PipelineResult,
    camera::Camera,
    core::{
        capacity::Preparation,
        graph::{BufferDesc, Graph, GraphPool, ImageHandle},
        runtime::Runtime,
    },
    passes::output::{OutputFragment, OutputPrograms, PreparedOutput, SdrOutput},
    view::ViewId,
};
use sashiko_renderer_pbr::{
    material::{Materials, PbrMaterial, graph},
    passes::pbr::PbrShaderAssets,
    pbr::{Bounds, SceneLimits, ShadowSettings, Sun},
    pipeline::{
        PipelineId, RecordedViews, SceneInput, StandardConfig, StandardPipeline, ViewRenderer,
    },
    techniques::GeometryPrograms,
    view::CameraView,
};
use std::num::NonZeroUsize;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

pub struct Reference {
    driver: ViewRenderer,
    group: PipelineId,
    snapshot: Option<PreparedOutput>,
    materials: Materials,
    size: [u32; 2],
}

fn setup(
    still: &Still,
    plan: &Plan<'_>,
    prep: &mut Preparation,
    mut assets: PbrShaderAssets,
    read: impl Fn(OutputFragment) -> PipelineResult<Vec<u8>>,
) -> PipelineResult<Reference> {
    let fmt = plan.api.shader_format();
    let size = plan.size;
    let output = plan.output;
    let mut materials = Materials::default();
    let mut graphs = Vec::new();
    for paint in &still.paints {
        let surface = graph::Material::dielectric()
            .base_color(paint.color)
            .roughness(if paint.name == "porcelain" {
                0.28
            } else {
                0.65
            })
            .emission_nits(paint.color.map(|v| v * 0.24))
            .with_coverage(graph::Coverage {
                double_sided: true,
                ..Default::default()
            });
        materials.insert_pbr_at(paint.slot, PbrMaterial::bind(surface.clone(), &[])?)?;
        graphs.push(surface);
    }
    assets.register_graphs(graphs)?;
    let count = still.objects.len();
    let limits = SceneLimits {
        frames_in_flight: prep.frames_in_flight(),
        max_draws: count,
        max_materials: count,
        max_shadow_casters: count,
        max_transforms: count,
        max_visibility_groups: None,
        max_local_lights: 0,
        max_shadowed_rect_lights: 0,
        max_character_draws: 0,
        max_lightmapped_draws: 0,
        max_indirect_shadow_capsules: 0,
    };
    for &bytes in assets.material_argument_sizes() {
        prep.reserve_buffer(BufferDesc { size: bytes as u64 }, count)?;
    }
    let mut config = StandardConfig::new(size).with_shader_assets(assets);
    config.shadows = sashiko_renderer_pbr::pbr::DirectionalShadows::Cascades(ShadowSettings {
        // Favor the middle of the composition, where the cloth and the vase
        // are close to grazing angles for the light.
        resolution: 2048,
        distance: 15.,
        split_lambda: 0.24,
        depth_bias_texels: 1.3,
        slope_bias_texels: 2.8,
        ..Default::default()
    });
    config.clear_color = [0.8, 0.81, 0.78, 1.];
    let pipeline = StandardPipeline::new(GeometryPrograms::Standard, config, limits, &[])?;

    let programs = OutputPrograms::import(
        fmt,
        output,
        &read(OutputFragment::ToneNeutral)?,
        &read(OutputFragment::Sdr(output))?,
    )?;
    let snapshot = if output == SdrOutput::display(output.fxaa) {
        let capture = SdrOutput::capture(output.fxaa);
        let pair = OutputPrograms::import(
            fmt,
            capture,
            &read(OutputFragment::ToneNeutral)?,
            &read(OutputFragment::Sdr(capture))?,
        )?;
        Some(PreparedOutput::prepare_with_programs(prep, size, pair)?)
    } else {
        None
    };
    let mut driver = ViewRenderer::new();
    let group = driver.prepare_pipeline(pipeline, size, NonZeroUsize::MIN, Some(programs), prep)?;
    Ok(Reference {
        driver,
        materials,
        group,
        snapshot,
        size,
    })
}

fn view(extent: [u32; 2], input: Camera) -> CameraView {
    CameraView {
        id: ViewId(2),
        extent,
        camera: input.into(),
    }
}
fn input<'a>(still: &'a Still, materials: &'a Materials) -> PipelineResult<SceneInput<'a>> {
    Ok(SceneInput::new(&still.meshes, materials, &still.objects)
        .with_sun(Sun::from_lux(SUN, [1., 0.96, 0.88], 3.8)?)
        .with_bounds(Bounds::new([-11., -2., -3.], [11., 11., 6.])?))
}

impl Reference {
    pub fn prepare(still: &Still, plan: &Plan<'_>, prep: &mut Preparation) -> PipelineResult<Self> {
        let fmt = plan.api.shader_format();
        #[cfg(not(target_arch = "wasm32"))]
        let (assets, read) = {
            let root = std::env::var_os("SASHIKO_EXAMPLE_SHADER_ROOT")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| {
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../../crates/sashiko-renderer-pbr/standard-shaders")
                });
            // SAFETY: only the independently reviewed two-sided constant surface is requested.
            let assets = unsafe {
                PbrShaderAssets::from_reviewed_directory(
                    fmt,
                    &root,
                    include_str!(
                        "../../../../crates/sashiko-renderer-pbr/tests/material_graph/procedural.sha256"
                    ),
                )?
            };
            let read = move |f: OutputFragment| -> PipelineResult<Vec<u8>> {
                Ok(std::fs::read(
                    root.join(fmt.asset_directory()).join(format!(
                        "{}.{}",
                        f.module(),
                        fmt.extension()
                    )),
                )?)
            };
            (assets, read)
        };
        #[cfg(target_arch = "wasm32")]
        let (assets, read) = {
            use sashiko_renderer_pbr::passes::pbr::ReviewedMaterials;
            // SAFETY: web/materials.json selects the two-sided opaque emissive
            // Forward+ template and its depth/shadow passes. Pins live in the
            // executable independently of all downloaded WGSL.
            let approved =
                unsafe { ReviewedMaterials::new(include_str!("../web/materials-webgpu.review")) };
            let stages = plan.stages.clone();
            let assets = PbrShaderAssets::new(fmt, move |name| {
                stages
                    .read(&format!("pbr/{name}.wgsl"))
                    .map_err(|e| e.to_string())
            })
            .with_materials(approved, &[])?;
            let read = |f: OutputFragment| plan.stages.read(&format!("{}.wgsl", f.module()));
            (assets, read)
        };
        setup(still, plan, prep, assets, read)
    }
    pub async fn init(
        &mut self,
        rt: &mut Runtime,
        pool: &mut GraphPool,
        still: &Still,
        camera: Camera,
    ) -> PipelineResult<()> {
        if let Some(id) = self.driver.initialize_pipeline(self.group, rt)? {
            wait(rt, id).await?;
        }
        self.materials
            .prepare_samplers(rt, still.paints.iter().map(|p| p.slot))?;
        if let Some(id) = self.materials.prepare_gpu(rt, pool)? {
            wait(rt, id).await?;
        }
        self.driver
            .register_view(self.group, &view(self.size, camera))?;
        self.driver.prepare_all(input(still, &self.materials)?)?;
        Ok(())
    }
    pub fn record(
        &mut self,
        graph: Graph,
        still: &Still,
        camera: Camera,
        read: bool,
    ) -> PipelineResult<(Graph, RecordedViews<'_>, ImageHandle)> {
        let camera = view(self.size, camera);
        let mut frame = self.driver.begin_host_frame(graph)?;
        let hdr = frame
            .draw_scene(&camera, input(still, &self.materials)?)?
            .color;
        let color = if let (true, Some(output)) = (read, &self.snapshot) {
            let g = frame.graph();
            output
                .add_passes(g, g.image_view(hdr, 0, 0)?, 1.)?
                .sdr
                .raw_image()
        } else {
            frame.write_output(camera.id, hdr, 1., None)?.raw_image()
        };
        let (graph, update) = frame.finish_recording()?;
        Ok((graph, update, color))
    }
    pub fn clear(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.driver.clear(rt)?;
        self.materials.clear(rt)?;
        Ok(())
    }
}
