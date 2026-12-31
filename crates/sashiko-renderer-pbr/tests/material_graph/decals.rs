//! Independent projected surface fixture. A single sheet stays at z=0.35
//! for every draw; all visible changes must come from the material.
use super::*;
use sashiko_material::{
    MaterialGraph,
    decal::{self, Atlas, Projector, Texel},
};
use sashiko_renderer_pbr::material::MaterialTexture;

fn atlas() -> PipelineResult<Atlas> {
    let red = [0.7, 0.04, 0.02];
    let tile = |color, normal, rough, metal| {
        vec![Texel::new(color, 1., [normal, 0.], rough, metal); 32 * 32]
    };
    let tiles = [
        tile(red, 0., 0.8, 0.),
        tile([0.04, 0.64, 0.09], 0., 0.8, 0.),
        tile(red, 0.68, 0.8, 0.),
        tile(red, 0., 0.28, 0.),
        tile(red, 0., 0.8, 1.),
        tile([0.5; 3], 0., 0.82, 0.),
    ];
    let patch = |x, tile| Projector {
        center: [x, 0., 0.35],
        normal: [0., 0., -1.],
        size: [0.18, 1.],
        half_depth: 0.05,
        receivers: 1,
        tile,
        ..Default::default()
    };
    let marks = [
        Projector {
            size: [0.58, 1.],
            ..patch(-0.5, 0)
        },
        Projector {
            sequence: 2,
            ..patch(-0.5, 1)
        },
        Projector {
            normal: [0., 0., 1.],
            ..patch(-0.125, 0)
        },
        Projector {
            center: [0., 0., 0.7],
            ..patch(0., 0)
        },
        patch(0.25, 2),
        patch(0.5, 3),
        patch(0.75, 4),
        // A neutral film darkens the existing substrate. Match the roughness
        // to isolate the colour transfer from the specular highlight.
        Projector {
            stain: 1.,
            f0: 0.0204,
            ..patch(0.125, 5)
        },
    ];
    Ok(Atlas::pack(32, &tiles, &marks, 0.25)?)
}

fn run(backend: RuntimeConfig, technique: Technique) -> PipelineResult<Vec<[f32; 3]>> {
    let (view, mut meshes, _, mesh) = scene_geometry()?;
    let graph = MaterialGraph::from_json(include_bytes!("decal.material.json"))?;
    let format = backend.shader_format();
    let directory = PathBuf::from(
        std::env::var_os("SASHIKO_DECAL_FIXTURE").ok_or("set SASHIKO_DECAL_FIXTURE")?,
    );
    let review = match format {
        ShaderFormat::SpirV => include_str!("decals-vulkan.review"),
        ShaderFormat::Dxil => include_str!("decals-d3d12.review"),
        ShaderFormat::Wgsl => return Err("requires a native backend".into()),
    };
    // SAFETY: These pinned stages are the native outputs of the reviewed
    // projector and graph compiler for this exact one-map material.
    let library = reviewed_library(
        format,
        directory,
        unsafe { ReviewedMaterials::new(review) },
        &[graph.compile()?],
    )?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("standard-shaders");
    let programs = GeometryPrograms::import(technique, format, true, |name| {
        Ok(std::fs::read(
            root.join(format.asset_directory())
                .join(format!("{name}.{}", format.extension())),
        )?)
    })?;
    let mut cfg = StandardConfig::new(view.extent).with_shader_assets(library);
    cfg.two_pass_occlusion = technique == Technique::ForwardPlus;
    cfg.shadows = pbr::DirectionalShadows::Cascades(pbr::ShadowSettings {
        resolution: 64,
        distance: 2.,
        ..Default::default()
    });
    let setup = RendererSetup::new(CameraGroup::standard(view, programs, cfg));
    let mut materials = Materials::default();
    let handle = materials.reserve_pbr(graph)?;
    let mut surface = RenderObject::new(mesh, handle);
    surface.transform = Transform::new([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.35]])?;
    surface.casts_shadow = false;
    let objects = [surface];
    let mut plan = setup.prepare(SceneAssets::new(&mut meshes, &mut materials, &objects))?;
    let atlas = atlas()?;
    let [w, h] = atlas.extent;
    let desc = ImageDesc::rgba8(w, h).with_mip_levels(atlas.levels);
    plan.reserve_texture("projectors", desc)?;
    plan.reserve_readback("color", ImageDesc::rgba16_float(W as _, H as _))?;
    plan.reserve_readback("depth", ImageDesc::depth32(W as _, H as _))?;
    let mut renderer = plan.build(backend)?;
    let (upload, texture) = renderer.upload_texture("projectors", desc, &atlas.pixels)?;
    renderer
        .runtime()
        .wait_for_frame(upload, TIMEOUT)?
        .ok_or("decal upload timeout")?;
    let image = MaterialTexture::new(texture.snapshot().clone(), 0..atlas.levels)?;
    materials.bind_pbr(handle, &[(decal::ATLAS, image)])?;
    renderer.prepare_assets(SceneAssets::new(&mut meshes, &mut materials, &objects))?;
    let mut samples = Vec::with_capacity(64);
    let mut partial = None;
    for (index, (mask, last, opacity, light)) in [
        (2., 2., 1., 3.),
        (1., 1., 1., 3.),
        (1., 2., 1., 3.),
        (2., 2., 1., 3.),
        (1., 2., 1., 0.),
        (1., 1.5, 1., 3.),
        (1., 2., 0.5, 3.),
        (1., 2., 0., 3.),
        (1., 2., 1., 3.),
    ]
    .into_iter()
    .enumerate()
    {
        #[cfg(feature = "memory-profiling")]
        let before = sashiko_renderer_core::measurement::Snapshot::now();
        materials.set_parameter(handle, Scope::Instance, decal::RECEIVER, &[mask])?;
        materials.set_parameter(
            handle,
            Scope::Instance,
            decal::SEQUENCE,
            &[1., last, opacity],
        )?;
        let scene = SceneInput::new(&meshes, &materials, &objects)
            .with_bounds(pbr::Bounds::new([-1., -1., 0.], [1., 1., 1.])?)
            .with_sun(pbr::Sun::from_lux([0., 0., -1.], [1.; 3], light)?);
        let mut frame = renderer.begin_frame()?;
        let input = frame.bind_for_view(view.id, scene)?;
        let images = frame.draw_view(input, &view)?;
        let color = frame.graph().readback_image("color", images.color)?;
        let depth = frame
            .graph()
            .readback_image("depth", images.depth.ok_or("missing depth")?)?;
        let id = frame.compile()?.submit()?.id();
        let mut done = renderer
            .runtime()
            .wait_for_frame(id, TIMEOUT)?
            .ok_or("decal draw timeout")?;
        let mut rgb = [0; W * H * 8];
        let mut z = [0; W * H * 4];
        done.readback_into(color, &mut rgb)?;
        done.readback_into(depth, &mut z)?;
        drop(done);
        #[cfg(feature = "memory-profiling")]
        if index >= 3 {
            let delta = sashiko_renderer_core::measurement::Snapshot::now().since(before);
            assert!(delta.is_allocation_free(), "{technique:?} {delta:?}");
        }
        for &d in z.as_chunks::<4>().0 {
            assert!((f32::from_le_bytes(d) - 0.35).abs() < 1e-5);
        }
        assert!(
            rgb.as_chunks::<2>()
                .0
                .iter()
                .all(|&c| half::f16::from_le_bytes(c).is_finite())
        );
        let [plain, red, top, back, deep, clear, tilt, wet, metal] =
            [2, 10, 16, 28, 32, 36, 40, 48, 56].map(|x: usize| {
                let i = (H / 2 * W + x) * 8;
                std::array::from_fn::<_, 3, _>(|k| {
                    half::f16::from_le_bytes([rgb[i + 2 * k], rgb[i + 2 * k + 1]]).to_f32()
                })
            });
        assert_eq!(back, plain);
        assert_eq!(deep, plain);
        if light == 0. {
            assert!(red.into_iter().chain(top).chain(clear).all(|c| c < 0.001));
        } else if mask == 2. {
            assert_eq!([red, top, clear, tilt, wet, metal], [plain; 6]);
        } else {
            assert!(red[0] > red[2] + 0.25 && plain[2] > plain[0]);
            if last == 1. || opacity == 0. {
                assert_eq!(top, red)
            } else if last == 1.5 || opacity == 0.5 {
                assert!(top[1] > red[1] + 0.12 && top[0] < red[0] - 0.12);
                assert_eq!(*partial.get_or_insert(top), top);
            } else {
                assert!(top[1] > top[0] + 0.25)
            }
            for i in [1, 2] {
                let ratio = (clear[i] - clear[0]) / (plain[i] - plain[0]);
                assert!((ratio - 0.5).abs() < 0.015, "film {clear:?} vs {plain:?}");
            }
            assert!(tilt[0] < red[0] * 0.9, "normal {tilt:?} vs {red:?}");
            assert!(wet[1] > red[1] + 0.1, "roughness {wet:?} vs {red:?}");
            assert!(
                (metal[0] - red[0]).abs() > 0.05,
                "metal {metal:?} vs {red:?}"
            );
        }
        samples.extend([plain, red, top, clear, tilt, wet, metal]);
        if let Some(path) = std::env::var_os("SASHIKO_MATERIAL_CAPTURE") {
            std::fs::write(
                PathBuf::from(path).join(format!("decal-{format:?}-{technique:?}-{index}.rgba16")),
                rgb,
            )?;
        }
    }
    let mut runtime = renderer.into_runtime()?;
    meshes.release_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    drop(texture);
    validation::check_validation(runtime)?;
    Ok(samples)
}

fn verify(backend: RuntimeConfig) -> PipelineResult<()> {
    let raster = run(backend, Technique::ForwardPlus)?;
    let compute = run(backend, Technique::VisibilityBuffer)?;
    for (&x, &y) in raster.as_flattened().iter().zip(compute.as_flattened()) {
        assert!((x - y).abs() <= 0.002, "{x} vs {y}");
    }
    Ok(())
}
#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan and the native decal fixture"]
fn vulkan_decals() -> PipelineResult<()> {
    verify(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12 and the native decal fixture"]
fn d3d12_decals() -> PipelineResult<()> {
    verify(RuntimeConfig::D3D12(Default::default()))
}
