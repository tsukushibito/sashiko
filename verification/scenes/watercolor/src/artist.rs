//! Prepare the watercolor view independently of the optional comparison renderer.
use crate::{
    control::{Map, wash},
    still::{Extras, Paint, SUN, Still, TARGET},
    studio::Plan,
    wait,
};
use sashiko_renderer::{
    PipelineResult,
    camera::Camera,
    core::{
        capacity::Preparation,
        graph::{Graph, GraphPool, ImageDesc, ImageHandle, SampleCount},
        runtime::Runtime,
    },
    instance::Geometry,
    passes::output::{OutputFragment, SdrOutput, SdrProgram},
    pipeline::{PipelineId, RecordedViews, ViewRenderer},
    view::{CameraView, ViewId},
};
use sashiko_renderer_watercolor::{
    ControlMap, WatercolorCamera, WatercolorLight, WatercolorMaterial, WatercolorMaterials,
    WatercolorPipeline, WatercolorPrograms, WatercolorScene, WatercolorSettings,
};
use std::num::NonZeroUsize;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

const ENCODE: &str = "encode watercolor";

pub type Update<'a> = RecordedViews<'a, WatercolorScene<Extras>>;
pub struct Artist {
    driver: ViewRenderer<WatercolorScene<Extras>>,
    group: PipelineId,
    output: SdrProgram,
    snapshot: Option<SdrProgram>,
    size: [u32; 2],
    materials: WatercolorMaterials,
}

struct Controls {
    petals: ControlMap,
    wall: ControlMap,
    wood: ControlMap,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn shader_root() -> std::path::PathBuf {
    std::env::var_os("SASHIKO_WATERCOLOR_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../crates/sashiko-renderer-watercolor/cooked")
        })
}

fn palette(paint: &Paint, maps: Option<&Controls>) -> WatercolorMaterial {
    let mut m = WatercolorMaterial::new(paint.color);
    match paint.name {
        "porcelain" => {
            m.pigment = [0.51, 0.69, 0.76];
            m.wetness = 0.28;
            m.dilution = 0.74;
            m.dilution_area = 0.52;
            m.granulation = 0.68;
        }
        "cobalt" | "stripe" => {
            m.dilution = 0.12;
            m.cangiante = 0.04;
            m.wetness = 0.22;
        }
        "throat" | "umber" | "pollen" | "twig" | "stems" => {
            m.dilution = 0.13;
            m.cangiante = 0.05;
            m.wetness = 0.;
            m.distortion = 0.48;
        }
        "backdrop" => {
            m.pigment = [0.27, 0.54, 0.58];
            m.control = maps.map(|a| a.wall.clone());
            m.wetness = 0.62;
            m.granulation = 0.83;
            m.turbulence = 1.24;
            m.dilution = 0.06;
            m.density = 0.60;
        }
        "linen" => {
            m.turbulence = 1.5;
            m.granulation = 0.92;
            m.wetness = 0.32;
        }
        "walnut" | "join" => {
            m.control = maps.map(|a| a.wood.clone());
            m.turbulence = 1.16;
            m.dilution = 0.39;
            m.wetness = 0.34;
            m.density = 0.93;
        }
        "olive" | "sage" | "juniper" | "citrus-leaf" | "buds" => {
            m.dilution = 0.22;
            m.wetness = 0.28;
            m.cangiante = 0.13;
        }
        "florets" | "pollen-light" => {
            m.wetness = 0.15;
            m.dilution = 0.82;
        }
        "pear" | "apricot" | "tangerine" => {
            m.dilution = 0.62;
            m.dilution_area = 0.14;
            m.cangiante = 0.15;
            m.turbulence = 1.08;
            m.wetness = 0.39;
            m.granulation = 0.67;
        }
        "fallen" | "peach" => {
            m.wetness = 0.34;
            m.dilution = 0.23;
            m.density = 1.2;
        }
        _ => {
            m.density = 1.22;
            m.dilution = 0.27;
            m.dilution_area = 0.54;
            m.cangiante = 0.08;
            m.turbulence = 1.28;
            m.wetness = 0.37;
            m.control = maps.map(|a| a.petals.clone());
        }
    }
    m
}

fn view(
    extent: [u32; 2],
    camera: Camera,
    settings: WatercolorSettings,
) -> CameraView<WatercolorCamera> {
    CameraView {
        id: ViewId(1),
        extent,
        camera: WatercolorCamera {
            points: Default::default(),
            camera,
            settings,
            light: WatercolorLight {
                direction: SUN,
                center: TARGET.to_array(),
                radius: 4.4,
                ..Default::default()
            },
        },
    }
}

impl Artist {
    pub fn prepare(still: &Still, plan: &Plan<'_>, prep: &mut Preparation) -> PipelineResult<Self> {
        let fmt = plan.api.shader_format();
        let size = plan.size;
        let output = plan.output;
        #[cfg(not(target_arch = "wasm32"))]
        let read = {
            let root = shader_root().join(fmt.asset_directory());
            move |name: &str| -> PipelineResult<Vec<u8>> { Ok(std::fs::read(root.join(name))?) }
        };
        #[cfg(target_arch = "wasm32")]
        let read = |name: &str| -> PipelineResult<Vec<u8>> { plan.stages.read(name) };
        let programs = WatercolorPrograms::import(fmt, &read)?;
        let pipeline = WatercolorPipeline::<Extras>::new(programs, still.objects.len(), 1024)?;
        let mut driver = ViewRenderer::new();
        let group = driver.prepare_pipeline(pipeline, size, NonZeroUsize::MIN, None, prep)?;
        if let Some(ctrl) = plan.map {
            ControlMap::reserve_upload(prep, ctrl.size)?;
            ControlMap::reserve_upload(prep, wash::EXTENT)?;
            ControlMap::reserve_upload(prep, wash::EXTENT)?;
        }
        let mut setup = |encoding: SdrOutput| -> PipelineResult<SdrProgram> {
            let stage = OutputFragment::Sdr(encoding).module();
            let bytes = read(&format!("{stage}.{}", fmt.extension()))?;
            let program = SdrProgram::import(fmt, encoding, &bytes)?;
            prep.reserve_sampler(encoding.sampler());
            prep.reserve_raster_pass(ENCODE, SampleCount::X1, |pass| {
                pass.transient_attachment(ENCODE, ImageDesc::rgba8(size[0], size[1]))?;
                pass.draws(&program.pipeline().program, 1)
            })?;
            Ok(program)
        };
        let snapshot = if output == SdrOutput::display(output.fxaa) {
            Some(setup(SdrOutput::capture(output.fxaa))?)
        } else {
            None
        };
        Ok(Self {
            driver,
            group,
            output: setup(output)?,
            snapshot,
            size,
            materials: WatercolorMaterials::default(),
        })
    }

    pub async fn init(
        &mut self,
        rt: &mut Runtime,
        pool: &mut GraphPool,
        still: &Still,
        camera: Camera,
        map: Option<&Map>,
    ) -> PipelineResult<()> {
        if let Some(id) = self.driver.initialize_pipeline(self.group, rt)? {
            wait(rt, id).await?;
        }
        async fn upload(
            rt: &mut Runtime,
            pool: &mut GraphPool,
            ctrl: &Map,
        ) -> PipelineResult<ControlMap> {
            let (id, image) = ControlMap::upload(rt, pool, ctrl.size, &ctrl.bytes)?;
            wait(rt, id).await?;
            Ok(image)
        }
        let maps = if let Some(ctrl) = map {
            Some(Controls {
                petals: upload(rt, pool, ctrl).await?,
                wall: upload(rt, pool, &wash::backdrop()).await?,
                wood: upload(rt, pool, &wash::tabletop()).await?,
            })
        } else {
            None
        };
        for p in &still.paints {
            self.materials.bind(p.slot, palette(p, maps.as_ref()));
        }
        self.driver.register_view(
            self.group,
            &view(self.size, camera, WatercolorSettings::default()),
        )?;
        self.driver.prepare_all(Geometry::new(
            &still.meshes,
            &self.materials,
            &still.objects,
        ))?;
        Ok(())
    }

    pub fn record(
        &mut self,
        graph: Graph,
        still: &Still,
        camera: Camera,
        settings: WatercolorSettings,
        read: bool,
    ) -> PipelineResult<(Graph, Update<'_>, ImageHandle)> {
        let camera = view(self.size, camera, settings);
        let mut frame = self.driver.begin_host_frame(graph)?;
        let linear = frame
            .draw_scene(
                &camera,
                Geometry::new(&still.meshes, &self.materials, &still.objects),
            )?
            .color;
        let g = frame.graph();
        let image = g.image(ENCODE, ImageDesc::rgba8(self.size[0], self.size[1]))?;
        let encode = if read {
            self.snapshot.as_ref().unwrap_or(&self.output)
        } else {
            &self.output
        };
        encode.write(g, ENCODE, g.image_view(linear, 0, 0)?, image)?;
        let (g, update) = frame.finish_recording()?;
        Ok((g, update, image))
    }
    pub fn clear(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.driver.clear(rt)?;
        self.materials = WatercolorMaterials::default();
        Ok(())
    }
}
