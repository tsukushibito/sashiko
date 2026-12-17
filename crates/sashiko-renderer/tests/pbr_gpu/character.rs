//! Self-contained coverage for native character surfaces in the standard scene.
use sashiko_renderer::{
    PipelineResult,
    material::{
        AlphaMode, CharacterControls, EyeParams, MaterialFactors, Materials, PbrParams, SkinParams,
    },
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::pbr::PbrShaderAssets,
    pbr::{self, LocalLight, PointLight, Transform},
    pipeline::{
        AssetPreparation, CameraGroup, RendererSetup, SceneAssets, SceneInput, StandardConfig,
    },
    scene::RenderObject,
    techniques::{GeometryPrograms, Technique},
    view::{CameraView, IDENTITY, ViewId},
};
use sashiko_renderer_core::{graph::ImageDesc, runtime::RuntimeConfig};
use std::{path::Path, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(60);
const WIDTH: usize = 64;
const HEIGHT: usize = 32;

fn check(backend: RuntimeConfig, technique: Technique) -> PipelineResult<()> {
    let view = CameraView {
        id: ViewId(0),
        extent: [WIDTH as u32, HEIGHT as u32],
        camera: pbr::ViewInput::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            pbr::Projection::Orthographic,
        )?,
    };
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 0,
    })?;
    let vertices = [[-1., -1.], [-1., 1.], [1., 1.], [1., -1.]].map(|[x, y]| {
        pbr::PbrVertex::new(
            [x, y, 0.],
            [0., 0., -1.],
            [1., 0., 0., -1.],
            [(1. + x) * 0.5, (1. + y) * 0.5],
        )
        .unwrap()
    });
    let mesh = meshes.create(MeshData::pbr(&vertices, &[0, 1, 2, 0, 2, 3])?)?;
    let mut materials = Materials::default();
    let skin = materials.create_skin(SkinParams {
        tint: [1., 0.05, 0.05],
        ..Default::default()
    })?;
    let eye = materials.create_eye(EyeParams::default())?;
    let colored = |emissive_nits, alpha, alpha_mode| PbrParams {
        factors: MaterialFactors {
            emissive_nits,
            base_color: [0., 0., 0., alpha],
            double_sided: true,
            alpha_mode,
            ..Default::default()
        },
        ..Default::default()
    };
    let back = materials.create_pbr(colored([0., 0., 2.], 1., AlphaMode::Opaque))?;
    let glass = materials.create_pbr(colored([0., 2., 0.], 0.5, AlphaMode::Blend))?;
    let object = |material, w, x, z| -> PipelineResult<_> {
        let mut part = RenderObject::new(mesh, material);
        part.transform = Transform::new([[w, 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., z]])?;
        part.casts_shadow = material == skin || material == eye;
        Ok(part)
    };
    let mut objects = [
        object(glass, 0.125, -0.125, 0.1)?,
        object(eye, -0.5, 0.5, 0.35)?,
        object(skin, 0.5, -0.5, 0.25)?,
        object(glass, 1., 0., 0.65)?,
        object(back, 1., 0., 0.8)?,
    ];
    let lights = [LocalLight::Point(PointLight::from_candela(
        [0., 0., -0.5],
        4.,
        [1.; 3],
        0.6,
    )?)];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("standard-shaders");
    let format = backend.shader_format();
    let programs = GeometryPrograms::import(technique, format, true, |name| {
        Ok(std::fs::read(
            root.join(format.asset_directory())
                .join(format!("{name}.{}", format.extension())),
        )?)
    })?;
    let mut config = StandardConfig::new(view.extent)
        .with_shader_assets(PbrShaderAssets::from_directory(format, root));
    config.two_pass_occlusion = technique == Technique::ForwardPlus;
    config.shadows = Some(pbr::ShadowSettings {
        resolution: 64,
        distance: 2.,
        ..Default::default()
    });
    let setup = RendererSetup::new(CameraGroup::standard(view, programs, config));
    let mut plan = setup
        .prepare(SceneAssets::new(&mut meshes, &mut materials, &objects).with_lights(&lights))?;
    assert_eq!(plan.scene_limits().max_character_draws, 2);
    let iris_desc = ImageDesc::rgba8(16, 16);
    plan.reserve_texture("iris", iris_desc)?;
    plan.reserve_readback("color", ImageDesc::rgba16_float(WIDTH as _, HEIGHT as _))?;
    plan.reserve_readback("depth", ImageDesc::depth32(WIDTH as _, HEIGHT as _))?;
    let mut renderer = plan.build(backend)?;
    let mut pixels = [255; 16 * 16 * 4];
    for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let d = (i % 16) as f32 - 7.5;
        let color = if d.abs() < 2. {
            [0, 0, 0, 255]
        } else {
            [12, 30, 255, 255]
        };
        pixel.copy_from_slice(&color);
    }
    let (id, iris) = renderer.upload_texture("iris", iris_desc, &pixels)?;
    renderer
        .runtime()
        .wait_for_frame(id, TIMEOUT)?
        .ok_or("iris upload timed out")?;
    materials.update_eye(
        eye,
        EyeParams {
            iris: Some(iris.snapshot().clone().into()),
            ..Default::default()
        },
    )?;
    materials.collect_gpu(renderer.runtime())?;
    renderer.prepare_assets(
        SceneAssets::new(&mut meshes, &mut materials, &objects).with_lights(&lights),
    )?;
    let mut previous = None;
    for (pupil, illuminated) in [(0.1, false), (0.8, false), (0.8, true)] {
        objects[1].character = CharacterControls::default().with_eye(pupil, [0., 0., 0., 1.])?;
        let input = SceneInput::new(&meshes, &materials, &objects)
            .with_bounds(pbr::Bounds::new([-1., -1., 0.], [1., 1., 1.])?)
            .with_lights(if illuminated { &lights } else { &[] })
            .with_sun(pbr::Sun::from_lux([0., 0., -1.], [1.; 3], 3.)?);
        let mut frame = renderer.begin_frame()?;
        let scene = frame.bind_for_view(view.id, input)?;
        let images = frame.draw_view(scene, &view)?;
        let color = frame.graph().readback_image("color", images.color)?;
        let depth = frame
            .graph()
            .readback_image("depth", images.depth.ok_or("missing depth")?)?;
        let id = frame.compile()?.submit()?.id();
        let mut done = renderer
            .runtime()
            .wait_for_frame(id, TIMEOUT)?
            .ok_or("character draw timed out")?;
        let mut rgb = [0; WIDTH * HEIGHT * 8];
        let mut z = [0; WIDTH * HEIGHT * 4];
        done.readback_into(color, &mut rgb)?;
        done.readback_into(depth, &mut z)?;
        let sample = |x: usize| {
            let index = (HEIGHT / 2 * WIDTH + x) * 8;
            let rgb: [f32; 3] = std::array::from_fn(|c| {
                let start = index + 2 * c;
                half::f16::from_le_bytes(rgb[start..start + 2].try_into().unwrap()).to_f32()
            });
            assert!(rgb.iter().all(|c| c.is_finite()));
            rgb
        };
        for (x, expected) in [(8, 0.25), (28, 0.25), (44, 0.35), (60, 0.35)] {
            let offset = (HEIGHT / 2 * WIDTH + x) * 4;
            let actual = f32::from_le_bytes(z[offset..offset + 4].try_into()?);
            assert!(
                (actual - expected).abs() < 0.0001,
                "{technique:?} depth {x}: {actual}"
            );
        }
        let face = sample(8);
        let overlay = sample(28);
        let pupil_color = sample(44);
        let white = sample(60);
        assert!(face[0] > 0.1 && face[0] > face[1] * 2., "skin {face:?}");
        assert!(overlay[1] > face[1] + 0.4, "front glass {overlay:?}");
        assert!(
            white[0] > 0.1 && (white[0] - white[1]).abs() < 0.1,
            "eye {white:?}"
        );
        if let Some((red, blue)) = previous {
            if illuminated {
                assert!(face[0] > red + 0.01, "missing local lighting {face:?}");
            } else {
                assert!(
                    pupil_color[2] + 0.1 < blue,
                    "dilation {pupil_color:?} vs {blue}"
                );
            }
        }
        previous = Some((face[0], pupil_color[2]));
    }
    let mut runtime = renderer.into_runtime()?;
    meshes.release_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    drop(iris);
    super::runtime::check_validation(runtime)
}

fn suite(backend: RuntimeConfig) -> PipelineResult<()> {
    for technique in [
        Technique::Forward,
        Technique::ForwardPlus,
        Technique::Deferred,
        Technique::VisibilityBuffer,
    ] {
        check(backend, technique)?;
    }
    Ok(())
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU"]
fn vulkan_character_surfaces() -> PipelineResult<()> {
    suite(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 GPU"]
fn d3d12_character_surfaces() -> PipelineResult<()> {
    suite(RuntimeConfig::D3D12(Default::default()))
}
