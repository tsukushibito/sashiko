//! Direct native acceptance for a six-map, masked surface with a shared
//! coverage prefix, independent UV1, GGX coating and a Charlie substrate.
#![cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]

#[path = "material_graph/motion.rs"]
mod motion;
#[path = "../examples/support/output_assets.rs"]
mod output_assets;
#[path = "../examples/support/validation.rs"]
mod validation;

#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOCATOR: sashiko_renderer_core::measurement::CountingAllocator<std::alloc::System> =
    sashiko_renderer_core::measurement::CountingAllocator::new(std::alloc::System);

use sashiko_material::{MaterialGraph, Scope};
use sashiko_renderer::{
    PipelineResult,
    material::{ArgumentLayout, MaterialProjection, Materials},
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::pbr::{PbrShaderAssets, ReviewedMaterials},
    pbr::{self, LocalLight, PointLight, Transform},
    pipeline::{
        AssetCandidate, AssetPreparation, CameraGroup, RendererSetup, SceneAssets, SceneInput,
        StandardConfig, UploadBudget,
    },
    scene::RenderObject,
    shader_assets::ShaderFormat,
    techniques::{GeometryPrograms, Technique},
    view::{CameraView, IDENTITY, ViewId},
};
use sashiko_renderer_core::{graph::ImageDesc, runtime::RuntimeConfig};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

const W: usize = 64;
const H: usize = 32;
const TIMEOUT: Duration = Duration::from_secs(60);
fn graph() -> MaterialGraph {
    MaterialGraph::from_json(include_bytes!("material_graph/paint.material.json")).unwrap()
}
fn plain() -> MaterialGraph {
    MaterialGraph::from_json(include_bytes!("material_graph/plain.material.json")).unwrap()
}

// The same surface is also a distant program on the larger vertex layout.
// No extra shader bytes are needed, only a second raster input stride.
fn wide_plain() -> PipelineResult<sashiko_material::MaterialTemplate> {
    let mut authored = plain();
    let sashiko_material::Node::Surface { material } = &mut authored.nodes[0] else {
        unreachable!()
    };
    let mut map = sashiko_material::texture("micro");
    map.uv.set = 1;
    material.detail_normal = Some(map.into());
    let plan = authored.plan_lods_with(|_, _, _| Some([0.5, 0.5, 1., 1.]))?;
    let levels = plan.compile()?;
    let far = levels
        .distant()
        .ok_or("expected a cheaper untextured surface")?;
    assert_eq!(far.shader_key(), plain().compile()?.shader_key());
    assert!(far.requires_uv1_layout() && !far.uses_uv1());
    assert!(sashiko_renderer::material::StandardProjection::new(far).is_none());
    Ok(far.clone())
}

fn library(format: ShaderFormat, directory: PathBuf) -> PipelineResult<PbrShaderAssets> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("standard-shaders");
    let approved = match format {
        ShaderFormat::SpirV => include_str!("material_graph/materials-vulkan.review"),
        ShaderFormat::Dxil => include_str!("material_graph/materials-d3d12.review"),
        ShaderFormat::Wgsl => return Err("native material expected".into()),
    };
    // SAFETY: This inventory was reviewed for this fixture's graph, immutable
    // stage templates and compiler ABI. Only bytes matching it are imported.
    let inventory = unsafe { ReviewedMaterials::new(approved) };
    let assets = PbrShaderAssets::new(format, move |name| {
        let dir = if name.starts_with("materials/") {
            &directory
        } else {
            &root
        };
        let path = dir
            .join(format.asset_directory())
            .join(format!("{name}.{}", format.extension()));
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    });
    Ok(assets.with_materials(
        inventory,
        &[graph().compile()?, plain().compile()?, wide_plain()?],
    )?)
}

fn pixels(name: &str) -> [u8; 32] {
    let mut p = [0; 32];
    for (i, rgba) in p.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        rgba.copy_from_slice(&match name {
            "albedo" => [238, 52, 12, if i % 4 == 0 { 0 } else { 255 }],
            "normal" | "wet_normal" => [128, 128, 255, 255],
            "details" => [230, 230, 230, 255],
            "wear" => [if i % 4 >= 2 { 255 } else { 0 }, 0, 0, 255],
            "a" => [180, 0, 0, 255],
            _ => panic!("unknown texture"),
        });
    }
    p
}

// The two rows in each fixture texture are identical. Evaluate repeat-filtered
// samples at the raster pixel center, including the reversed second UV set.
fn reference(
    t: &sashiko_material::MaterialTemplate,
    x: usize,
    wet: f32,
    panel: Option<pbr::RectLight>,
) -> PipelineResult<[f32; 3]> {
    let u = (x as f32 + 0.5) / W as f32;
    let mut surface = t.instantiate();
    surface.set(Scope::Instance, "wet", &[wet])?;
    let mut evaluator = t.reference();
    let mut response = |light| -> PipelineResult<[f32; 3]> {
        let evaluation = evaluator
            .evaluate(
                &surface,
                [[u, 0.5], [1. - u, 0.5]],
                sashiko_material::Directions {
                    light,
                    ..Default::default()
                },
                |binding, uv| {
                    let texels = pixels(&binding.texture.image);
                    let p = uv[0] * 4. - 0.5;
                    let a = p.floor() as i32;
                    let w = p - a as f32;
                    std::array::from_fn(|c| {
                        let at =
                            |i: i32| f32::from(texels[i.rem_euclid(4) as usize * 4 + c]) / 255.;
                        at(a) * (1. - w) + at(a + 1) * w
                    })
                },
            )?
            .ok_or("unexpected CPU coverage rejection")?;
        Ok(evaluation.direct)
    };
    let Some(panel) = panel else {
        return Ok(response([0., 0., 1.])?.map(|v| v * 3.));
    };
    // Integrate the pointwise CPU BRDF over the emitting face, independently
    // of the GPU's fitted LTC. The emitting face is axis aligned in this fixture.
    let [cx, cy, cz] = panel.center();
    let [[du, _, _], [_, dv, _]] = panel.half_edges();
    let dx = cx - (2. * u - 1.);
    let dy = cy + 1. / H as f32;
    let dz = 0.35 - cz;
    let nearest = (dx.abs() - du).max(0.).powi(2) + (dy.abs() - dv).max(0.).powi(2) + dz * dz;
    let window = (1. - (nearest / panel.range().powi(2)).powi(2))
        .max(0.)
        .powi(2);
    const GRID: usize = 32;
    let coord = |i| (2. * i as f32 + 1.) / GRID as f32 - 1.;
    let mut sum = [0.; 3];
    for j in 0..GRID {
        for i in 0..GRID {
            let dx = dx + du * coord(i);
            let dy = dy + dv * coord(j);
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            let value = response([dx, dy, dz].map(|v| v / distance))?;
            let solid_angle = dz / distance.powi(3) * panel.area() / (GRID * GRID) as f32;
            for c in 0..3 {
                sum[c] += panel.rgb_nits()[c] * window * solid_angle * value[c];
            }
        }
    }
    Ok(sum)
}

fn render(
    backend: RuntimeConfig,
    technique: Technique,
    virtual_pages: bool,
) -> PipelineResult<Vec<[f32; 3]>> {
    let view = CameraView {
        id: ViewId(0),
        extent: [W as _, H as _],
        camera: pbr::ViewInput::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            pbr::Projection::Orthographic,
        )?,
    };
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 2,
        retired_mesh_versions: 0,
    })?;
    let xy = [[-1., -1.], [-1., 1.], [1., 1.], [1., -1.]];
    let vertices = xy.map(|[x, y]| {
        pbr::PbrVertex::new(
            [x, y, 0.],
            [0., 0., -1.],
            [1., 0., 0., -1.],
            [(1. + x) * 0.5, (1. + y) * 0.5],
        )
        .unwrap()
    });
    let uv1 = xy.map(|[x, y]| [(1. - x) * 0.5, (1. + y) * 0.5]);
    let mesh = meshes.create(MeshData::pbr_uv1(&vertices, &uv1, &[0, 1, 2, 0, 2, 3])?)?;
    let background = meshes.create(MeshData::pbr(&vertices, &[0, 1, 2, 0, 2, 3])?)?;
    let t = graph().compile()?;
    assert_eq!(t.maps().len(), 6);
    assert_eq!(
        ArgumentLayout::for_template(&t, MaterialProjection::Surface)?.bytes,
        176
    );
    let mut materials = Materials::default();
    let lights = [LocalLight::Point(PointLight::from_candela(
        [0., 0., -0.5],
        4.,
        [1.; 3],
        0.6,
    )?)];
    let emitter = pbr::RectLight::from_lumens(
        [0.515625, 0., -0.5],
        [0.09, 0., 0.],
        [0., 0.09, 0.],
        [1.; 3],
        1.,
        4.,
    )?;
    let panel = [LocalLight::Rect(emitter)];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("standard-shaders");
    let format = backend.shader_format();
    let programs = GeometryPrograms::import(technique, format, true, |name| {
        Ok(std::fs::read(
            root.join(format.asset_directory())
                .join(format!("{name}.{}", format.extension())),
        )?)
    })?;
    let directory = PathBuf::from(
        std::env::var_os("SASHIKO_MATERIAL_FIXTURE")
            .ok_or("set SASHIKO_MATERIAL_FIXTURE to the material cook output")?,
    );
    let mut cfg = StandardConfig::new(view.extent).with_shader_assets(library(format, directory)?);
    cfg.two_pass_occlusion = technique == Technique::ForwardPlus;
    cfg.shadows = Some(pbr::ShadowSettings {
        resolution: 64,
        distance: 2.,
        ..Default::default()
    });
    if virtual_pages {
        use sashiko_renderer::passes::virtual_shadow::{MeshletOptions, VirtualShadowPrograms};
        cfg.virtual_shadows = Some(VirtualShadowPrograms::import(
            format,
            false,
            Some(MeshletOptions {
                max_groups: 2,
                cull: true,
                sort: true,
            }),
            |name| -> PipelineResult<_> {
                Ok(std::fs::read(
                    root.join(format.asset_directory())
                        .join(format!("{name}.{}", format.extension())),
                )?)
            },
        )?);
    }
    let mut setup = RendererSetup::new(CameraGroup::standard(view, programs, cfg));
    setup.additional_objects = 2;
    let blue = materials.create_graph(plain().compile()?.instantiate(), |_| unreachable!())?;
    let mut assets = SceneAssets::new(&mut meshes, &mut materials, &[]).with_lights(&lights);
    assets.preload_material(blue);
    assets.preload_mesh(mesh);
    assets.preload_mesh(background);
    let mut plan = setup.prepare(assets)?;
    let image = ImageDesc::rgba8(4, 2);
    for _ in t.maps() {
        plan.reserve_texture("material map", image)?;
    }
    plan.reserve_readback("color", ImageDesc::rgba16_float(W as _, H as _))?;
    plan.reserve_readback("depth", ImageDesc::depth32(W as _, H as _))?;
    let mut renderer = plan.build(backend)?;
    let mut textures = Vec::new();
    for binding in t.maps() {
        let (id, map) =
            renderer.upload_texture("material map", image, &pixels(&binding.texture.image))?;
        renderer
            .runtime()
            .wait_for_frame(id, TIMEOUT)?
            .ok_or("material upload timeout")?;
        textures.push(map);
    }
    let mut it = textures.iter();
    let h = materials.create_graph(t.instantiate(), |_| {
        Ok(it.next().unwrap().snapshot().clone().into())
    })?;
    let mut object = RenderObject::new(mesh, h);
    object.transform = Transform::new([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.35]])?;
    object.casts_shadow = true;
    // A constant, untextured material is visible through part of the hole.
    let alternate = wide_plain()?;
    let wide = materials.create_graph(alternate.instantiate(), |_| unreachable!())?;
    let mut rear = RenderObject::new(background, blue);
    rear.casts_shadow = false;
    rear.transform =
        Transform::new([[0.875, 0., 0., 0.125], [0., 1., 0., 0.], [0., 0., 1., 0.55]])?;
    let mut objects = [object, rear];
    if technique == Technique::ForwardPlus {
        // Only the immutable background needs a transfer. The mutable paint
        // is frame-local and the mesh and original background are resident.
        let mut change = AssetCandidate::new(
            &meshes,
            &materials,
            &[
                object,
                RenderObject {
                    mesh,
                    material: wide,
                    ..rear
                },
            ],
        )?;
        let size =
            ArgumentLayout::for_template(&alternate, MaterialProjection::Surface)?.bytes as u64;
        let mut budget = UploadBudget {
            bytes: size - 1,
            submissions: 1,
        };
        assert!(
            renderer
                .poll_candidate(&mut change, &mut meshes, &mut materials, &mut budget)?
                .is_pending()
        );
        assert_eq!((budget.bytes, budget.submissions), (size - 1, 1));
        budget.bytes = size;
        let _ = renderer.poll_candidate(&mut change, &mut meshes, &mut materials, &mut budget)?;
        assert_eq!((budget.bytes, budget.submissions), (0, 0));
        // The next selection reuses the accepted revision, including any
        // outstanding transfer fence, without resubmitting the upload.
        renderer.cancel_candidate(&mut change, &mut meshes, &mut materials, Default::default())?;
    }
    let mut assets = SceneAssets::new(&mut meshes, &mut materials, &objects).with_lights(&lights);
    assets.preload_pair(mesh, wide);
    renderer.prepare_assets(assets)?;
    let mut samples = Vec::with_capacity(10);
    for (index, (wet, local)) in [
        (0., &[][..]),
        (1., &[][..]),
        (1., &lights),
        (0., &lights),
        (1., &lights),
        (0., &[][..]),
        (0., &panel),
        (1., &panel),
    ]
    .into_iter()
    .enumerate()
    {
        #[cfg(feature = "memory-profiling")]
        let before = sashiko_renderer_core::measurement::Snapshot::now();
        if index.is_multiple_of(2) {
            objects[1] = rear;
        } else {
            objects[1] = RenderObject {
                mesh,
                material: wide,
                ..rear
            };
        }
        materials.set_parameter(h, Scope::Instance, "wet", &[wet])?;
        let scene = SceneInput::new(&meshes, &materials, &objects)
            .with_bounds(pbr::Bounds::new([-1., -1., 0.], [1., 1., 1.])?)
            .with_lights(local)
            .with_sun(pbr::Sun::from_lux([0., 0., -1.], [1.; 3], 3.)?);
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
            .ok_or("material render timeout")?;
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
        let at = |x: usize| {
            let i = (H / 2 * W + x) * 8;
            std::array::from_fn(|c| {
                half::f16::from_le_bytes(rgb[i + 2 * c..i + 2 * c + 2].try_into().unwrap()).to_f32()
            })
        };
        for (x, expected) in [(2, 1.), (8, 0.55), (24, 0.35), (48, 0.35)] {
            let i = (H / 2 * W + x) * 4;
            let actual = f32::from_le_bytes(z[i..i + 4].try_into()?);
            assert!(
                (actual - expected).abs() < 1e-5,
                "{technique:?} depth {x}: {actual}"
            );
        }
        let worn: [f32; 3] = at(24);
        if let Some(path) = std::env::var_os("SASHIKO_MATERIAL_CAPTURE") {
            let suffix = if virtual_pages { "-virtual" } else { "" };
            let file =
                PathBuf::from(path).join(format!("{format:?}-{technique:?}{suffix}-{index}"));
            std::fs::write(file.with_extension("rgba16"), rgb)?;
            std::fs::write(file.with_extension("d32"), z)?;
        }
        let rear: [f32; 3] = at(8);
        assert!(
            rear[2] > rear[0] + 0.25,
            "missing untextured background {rear:?}"
        );
        let paint: [f32; 3] = at(48);
        eprintln!("{format:?} {technique:?} #{index} wet={wet} paint={paint:?} worn={worn:?}");
        assert!(
            worn[1] > worn[0] && paint[0] > paint[1],
            "UV1 reverses the wear mask"
        );
        if index < 2 {
            for (x, actual) in [(24, worn), (48, paint)] {
                let expected = reference(&t, x, wet, None)?;
                for (a, b) in actual.into_iter().zip(expected) {
                    assert!(
                        (a - b).abs() <= 0.004 * b.max(1.),
                        "{technique:?} x={x} GPU {actual:?} vs reference {expected:?}"
                    );
                }
            }
        }
        if index >= 6 {
            for (offset, x, rgb) in [(0, 48, paint), (1, 24, worn)] {
                let expected = reference(&t, x, wet, Some(emitter))?;
                let sun: [f32; 3] = samples[2 * (index - 6) + offset];
                let actual: [f32; 3] = std::array::from_fn(|c| rgb[c] - sun[c]);
                eprintln!(
                    "{format:?} {technique:?} rect x={x} wet={wet} GPU={actual:?} CPU={expected:?}"
                );
                for (channel, (gpu, cpu)) in actual.into_iter().zip(expected).enumerate() {
                    // Allow for the LTC fit and subtraction of two rounded FP16 values.
                    let rounding = rgb[channel].max(sun[channel]) / 1024.;
                    assert!(
                        (gpu - cpu).abs() <= 0.08 * cpu + rounding,
                        "panel x={x} wet={wet}: {actual:?} vs {expected:?}"
                    );
                }
            }
        }
        if !(3..6).contains(&index) {
            samples.push(paint);
            samples.push(worn);
        } else if index >= 4 {
            let previous = if local.is_empty() { 0 } else { 4 };
            assert_eq!(paint, samples[previous]);
            assert_eq!(worn, samples[previous + 1]);
        }
    }
    assert!(samples[2][0] > samples[0][0] + 0.1, "wet coating missing");
    assert!(samples[4][0] > samples[2][0], "local light missing");
    let mut runtime = renderer.into_runtime()?;
    meshes.release_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    drop(textures);
    validation::check_validation(runtime)?;
    Ok(samples)
}

fn suite(backend: RuntimeConfig) -> PipelineResult<()> {
    let reference = render(backend, Technique::VisibilityBuffer, false)?;
    for (method, virtual_pages) in [
        (Technique::ForwardPlus, false),
        (Technique::Deferred, false),
        (Technique::Forward, false),
        (Technique::VisibilityBuffer, true),
        (Technique::Forward, true),
    ] {
        let target = render(backend, method, virtual_pages)?;
        for (&a, &b) in reference.as_flattened().iter().zip(target.as_flattened()) {
            assert!((a - b).abs() <= 0.002, "{method:?} {a} vs {b}");
        }
    }
    Ok(())
}
#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU and the reviewed cooked material fixture"]
fn vulkan_still() -> PipelineResult<()> {
    render(
        RuntimeConfig::Vulkan(Default::default()),
        Technique::ForwardPlus,
        false,
    )?;
    Ok(())
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 GPU and the reviewed cooked material fixture"]
fn d3d12_still() -> PipelineResult<()> {
    render(
        RuntimeConfig::D3D12(Default::default()),
        Technique::ForwardPlus,
        false,
    )?;
    Ok(())
}
#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU and the reviewed cooked material fixture"]
fn vulkan_motion() -> PipelineResult<()> {
    motion::run(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 GPU and the reviewed cooked material fixture"]
fn d3d12_motion() -> PipelineResult<()> {
    motion::run(RuntimeConfig::D3D12(Default::default()))
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU and the reviewed cooked material fixture"]
fn vulkan_material() -> PipelineResult<()> {
    suite(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 GPU and the reviewed cooked material fixture"]
fn d3d12_material() -> PipelineResult<()> {
    suite(RuntimeConfig::D3D12(Default::default()))
}
