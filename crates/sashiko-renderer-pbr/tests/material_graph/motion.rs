//! Exercise the mask and the previous stream in the temporal frame graph.
use super::*;
use sashiko_renderer_pbr::{
    Renderer,
    material::PbrMaterial,
    mesh::{ComputeSkinProgram, JointWeights, MeshCapacity, MeshData, Meshes},
    passes::{output::SdrOutput, temporal},
    scene::MotionId,
    view::{CameraView, ViewId},
};

pub(super) fn run(backend: RuntimeConfig) -> PipelineResult<()> {
    for technique in [Technique::ForwardPlus, Technique::VisibilityBuffer] {
        animate(backend, technique)?;
    }
    Ok(())
}

fn animate(backend: RuntimeConfig, technique: Technique) -> PipelineResult<()> {
    let format = backend.shader_format();
    let read = |name: &str| -> PipelineResult<Vec<u8>> {
        Ok(std::fs::read(
            output_assets::root()
                .join(format.asset_directory())
                .join(format!("{name}.{}", format.extension())),
        )?)
    };
    let directory =
        PathBuf::from(std::env::var_os("SASHIKO_MATERIAL_FIXTURE").ok_or("missing fixture")?);
    let view = CameraView {
        id: ViewId(0),
        extent: [64, 64],
        camera: pbr::ViewInput::new(
            [
                [1., 0., 0., 0.],
                [0., -1., 0., 0.],
                [0., 0., 2., 1.],
                [0., 0., -2., 0.],
            ],
            [0.; 3],
            [0., 0., 1.],
            [1., 2.],
            pbr::Projection::Perspective,
        )?,
    };
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 2,
        retired_mesh_versions: 0,
    })?;
    let xy = [[-1., -1.], [-1., 1.], [1., 1.], [1., -1.]];
    let vertices = xy.map(|[x, y]| {
        pbr::PbrVertex::new(
            [1.5 * x, 1.5 * y, 1.5],
            [0., 0., -1.],
            [1., 0., 0., -1.],
            [(1. + x) * 0.5, (1. + y) * 0.5],
        )
        .unwrap()
    });
    let uv1 = xy.map(|[x, y]| [(1. - x) * 0.5, (1. + y) * 0.5]);
    // This projection inverts Y relative to the orthographic fixture.
    let indices = [0, 2, 1, 0, 3, 2];
    let weights = [JointWeights {
        joints: [0; 4],
        weights: [1., 0., 0., 0.],
    }; 4];
    let mut skin = MeshData::skinned_surface_uv1(&vertices, &uv1, &indices, 1, &weights)?;
    if technique == Technique::VisibilityBuffer {
        let kernel =
            ComputeSkinProgram::import_uv1(format, &read(ComputeSkinProgram::UV1_MODULE)?)?;
        skin = skin.with_compute_skin(&kernel)?;
    }
    let mesh = meshes.create(skin)?;
    let pose = meshes.create_pose(mesh)?;
    let temporal = temporal::TemporalPrograms::import(
        format,
        &read(temporal::MOTION_MODULE)?,
        &read(temporal::CLOUD_MODULE)?,
        &read(temporal::MODULE)?,
    )?
    .with_motion_streams(
        format,
        &read("object_motion.vert")?,
        &read("object_motion.frag")?,
        2,
        [meshes.pose_buffer(pose)?],
    )?;

    let rear = meshes.create(MeshData::surface(&vertices, &indices)?)?;
    let t = graph().compile()?;
    let mut materials = Materials::default();
    let mask = materials.insert_pbr(PbrMaterial::pending(&t)?);
    let blue = materials.create_graph(plain().compile()?.instantiate(), |_| unreachable!())?;
    let mut objects = [
        RenderObject::new(rear, blue).with_motion(MotionId {
            instance: 1,
            generation: 0,
        }),
        RenderObject::new(mesh, mask).with_motion(MotionId {
            instance: 2,
            generation: 0,
        }),
    ];
    objects[1].pose = Some(pose);
    objects[0].transform =
        Transform::new([[1.25, 0., 0., 0.], [0., 1.25, 0., 0.], [0., 0., 1., 0.2]])?;
    let assets = SceneAssets::new(&mut meshes, &mut materials, &objects)
        .with_pbr_shaders(library(format, directory)?)
        .with_output_programs(output_assets::load(backend, SdrOutput::capture(false))?)
        .with_temporal_programs(temporal);
    let mut renderer = Renderer::headless_with_programs(
        backend,
        view,
        StandardConfig {
            technique,
            ..StandardConfig::new(view.extent)
        },
        GeometryPrograms::Standard,
        assets,
        2.try_into()?,
        |_| Ok(()),
    )?;
    let image = ImageDesc::rgba8(4, 2);
    renderer.prepare_texture("map", image, t.maps().len())?;
    let mut textures = Vec::new();
    for binding in t.maps() {
        let (id, map) = renderer.upload_texture("map", image, &pixels(&binding.texture.image))?;
        let start = std::time::Instant::now();
        while !renderer.poll_texture_upload(id)? {
            if start.elapsed() > TIMEOUT {
                return Err("motion upload timeout".into());
            }
            std::thread::yield_now();
        }
        textures.push(map);
    }
    let mut it = textures.iter();
    materials.replace_pbr(
        mask,
        PbrMaterial::from_graph(t.instantiate(), |_| {
            Ok(it.next().unwrap().snapshot().clone().into())
        })?,
    )?;
    renderer.prepare_scene(SceneAssets::new(&mut meshes, &mut materials, &objects))?;
    let sun = pbr::Sun::from_lux([0., 0., -1.], [1.; 3], 3.)?;
    for x in [0., 0.125, 0.25, 0., -0.125, 0.] {
        meshes.set_joint_transforms(pose, &[Transform::IDENTITY.with_translation([x, 0., 0.])?])?;
        let mut frame = renderer.begin_frame()?;
        frame.draw_scene(
            SceneInput::new(&meshes, &materials, &objects).with_sun(sun),
            1.,
        )?;
        let ticket = frame.capture()?;
        let mut rgba = [0; 64 * 64 * 4];
        assert!(renderer.read_capture(&ticket, &mut rgba, TIMEOUT)?);
        let pixel = |x: usize| &rgba[(32 * 64 + x) * 4..(32 * 64 + x) * 4 + 3];
        let (hole, surface) = (pixel(6), pixel(48));
        assert!(
            hole[2] > hole[0] && surface[0] > surface[2],
            "x={x}: hole={hole:?} surface={surface:?}"
        );
    }
    let mut runtime = renderer.into_runtime()?;
    meshes.release_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    drop(textures);
    validation::check_validation(runtime)?;
    Ok(())
}
