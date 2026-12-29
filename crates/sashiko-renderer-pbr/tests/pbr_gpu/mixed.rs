use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{BufferDesc, GraphCapacity, GraphPool, SampleCount},
    program::ManagedRasterProgram,
    runtime::{Runtime, RuntimeConfig, RuntimeLimits},
};
use sashiko_renderer_pbr::{
    material::{AlphaMode, MaterialDefinition, Materials, Parameter, UnlitParams, Value, graph},
    mesh::{MeshCapacity, MeshData, Meshes, unlit::Vertex},
    model::LodSelection,
    pbr,
    pipeline::{SceneInput, StandardConfig, StandardPipeline, ViewRenderer},
    scene::RenderObject,
    techniques::{GeometryPrograms, Technique},
    view::{CameraView, IDENTITY, ViewId},
};
use std::{error::Error, num::NonZeroUsize, time::Duration};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[path = "../../examples/support/toon.rs"]
mod toon;
use toon::toon;
fn linear_rgb(bytes: &[u8], x: usize) -> [f32; 3] {
    pixel_rgb(bytes, 32 * 8 + x)
}

fn pixel_rgb(bytes: &[u8], pixel: usize) -> [f32; 3] {
    let start = pixel * 8;
    std::array::from_fn(|i| {
        let j = start + i * 2;
        let bits = u16::from_le_bytes([bytes[j], bytes[j + 1]]);
        if bits == 0 {
            0.
        } else {
            (1. + f32::from(bits & 1023) / 1024.) * 2f32.powi(i32::from(bits >> 10) - 15)
        }
    })
}

fn quad(pbr: bool, baked: Option<f32>) -> Result<MeshData> {
    let points = [[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]]
        .map(|[x, y, z]| baked.map_or([x, y, z], |depth| [x * 0.25, y, depth]));
    let indices = [0, 1, 2, 2, 3, 0];
    if pbr {
        let vertices = points
            .map(|p| pbr::PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
        Ok(MeshData::surface(&vertices, &indices)?)
    } else {
        Ok(MeshData::unlit(
            &points.map(|position| Vertex {
                position,
                color: [1.; 4],
            }),
            &indices,
        )?)
    }
}
// Identical outward normals and opposite winding on either side of the
// diagonal. A change of raster face must only affect the reference material.
fn leaf_card() -> Result<MeshData> {
    let vertices = [
        [-1., -1., 0.5],
        [1., -1., 0.5],
        [1., 1., 0.5],
        [-1., 1., 0.5],
    ]
    .map(|p| pbr::PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., -1.], [0.5; 2]).unwrap());
    Ok(MeshData::surface(&vertices, &[0, 1, 2, 2, 0, 3])?)
}

fn check(mut config: RuntimeConfig, technique: Technique) -> Result<()> {
    let opaque = toon(config, false)?;
    let blend = toon(config, true)?;
    let slot = |name: &str, group, binding, default| Parameter::Binding {
        name: name.into(),
        group,
        binding,
        default,
    };
    let textured = MaterialDefinition::new(
        ManagedRasterProgram::textured_mesh_hdr(),
        None,
        AlphaMode::Opaque,
        vec![
            Parameter::Constant {
                name: "color".into(),
                word: 16,
                default: Value::Color([1.; 4]),
            },
            slot("offset", 0, 0, None),
            slot("albedo", 1, 0, None),
            slot(
                "filter",
                1,
                1,
                Some(Value::Sampler(
                    sashiko_renderer_core::program::SamplerDescriptor::NearestClamp,
                )),
            ),
        ],
    )?;
    let mut materials = Materials::default();
    let brick = |mode, alpha: f32| {
        let (base, opacity) = if mode == AlphaMode::Mask {
            let tex = graph::texture("paint");
            (
                tex.clone().color([0.; 3]),
                tex.scaled(graph::Channel::A, alpha),
            )
        } else {
            ([0.; 3].into(), alpha.into())
        };
        graph::Material::dielectric()
            .base_color(base)
            .emission_nits([1., 0., 0.])
            .with_coverage(graph::Coverage {
                mode,
                opacity,
                double_sided: true,
                ..Default::default()
            })
    };
    let floor = materials.create_pbr(brick(AlphaMode::Opaque, 1.), &[])?;
    let glass = materials.create_pbr(brick(AlphaMode::Blend, 0.5), &[])?;
    let unlit = materials.create_unlit(UnlitParams {
        color: [0., 0., 1., 1.],
    })?;
    let green = materials.create_custom(&opaque, &[("color", Value::Color([0., 0.6, 0., 1.]))])?;
    let blue = materials.create_custom(&blend, &[("color", Value::Color([0., 0., 1., 0.5]))])?;
    let format = config.shader_format();
    let programs = GeometryPrograms::import(technique, format, true, |name| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/sashiko-renderer-pbr/standard-shaders");
        Ok(std::fs::read(
            root.join(format.asset_directory())
                .join(format!("{name}.{}", format.extension())),
        )?)
    })?;
    let mut shaders = super::procedural::load(
        format,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/sashiko-renderer-pbr/standard-shaders"),
    )?;
    let tex = graph::texture("paint");
    let regular = graph::Material::dielectric()
        .base_color(tex.clone().color([1.; 3]))
        .with_coverage(graph::Coverage {
            mode: AlphaMode::Mask,
            opacity: tex.scaled(graph::Channel::A, 1.),
            double_sided: true,
            ..Default::default()
        });
    shaders.register_graphs([
        brick(AlphaMode::Opaque, 1.),
        brick(AlphaMode::Blend, 0.5),
        brick(AlphaMode::Mask, 1.),
        regular.clone(),
    ])?;
    let mut standard = StandardPipeline::new(
        programs,
        StandardConfig {
            technique,
            shader_assets: shaders.clone(),
            depth_prepass: true,
            two_pass_occlusion: technique == Technique::ForwardPlus,
            batch_instances: true,
            front_to_back: true,
            shadow_front_to_back: true,
            display: None,
            fxaa: false,
            extent: [32, 16],
            clear_color: [0.; 4],
            shadows: if technique == Technique::ForwardPlus {
                pbr::DirectionalShadows::Cascades(pbr::ShadowSettings {
                    resolution: 32,
                    ..Default::default()
                })
            } else {
                Default::default()
            },
            samples: SampleCount::X1,
        },
        pbr::SceneLimits {
            max_indirect_shadow_capsules: 0,
            max_lightmapped_draws: 0,
            max_character_draws: 0,
            frames_in_flight: NonZeroUsize::MIN,
            max_draws: 8,
            max_visibility_groups: None,
            max_materials: 8,
            max_shadowed_rect_lights: 2,
            max_local_lights: 2,
            max_shadow_casters: 1,
            max_transforms: 2,
        },
        &[opaque, blend, textured.clone()],
    )?;
    // Exercise shadow history with parallel object classification.
    if technique == Technique::ForwardPlus {
        standard.set_scene_jobs(
            sashiko_jobs::JobSystem::new(4.try_into().unwrap())?.into(),
            NonZeroUsize::MIN,
        );
    }
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 5,
        retired_mesh_versions: 4,
    })?;
    let pbr_mesh = meshes.create(quad(true, None)?)?;
    let card_mesh = meshes.create(leaf_card()?)?;
    let mesh = meshes.create(quad(false, None)?)?;
    let glass_mesh = meshes.create(quad(true, Some(0.3))?)?;
    let blue_mesh = meshes.create(quad(false, Some(0.2))?)?;
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    let mut scene = ViewRenderer::new();
    let group = scene.prepare_pipeline(standard, [32, 16], NonZeroUsize::MIN, None, &mut prep)?;
    meshes.reserve(&mut prep)?;
    // The low-level pipeline has no SceneAssets from which to infer leases.
    for size in shaders.material_argument_sizes() {
        prep.reserve_buffer(BufferDesc { size: *size as u64 }, 8)?;
    }
    prep.reserve_buffer(
        BufferDesc {
            size: sashiko_renderer_pbr::material::SPECIAL_ARGUMENT_BYTES as u64,
        },
        1,
    )?;
    let offset_desc = BufferDesc { size: 16 };
    let map_desc = sashiko_renderer_core::graph::ImageDesc::rgba8(1, 1);
    prep.reserve_buffer(offset_desc, 1)?;
    prep.reserve_image(map_desc, 3)?;
    let atlas_desc = sashiko_renderer_core::graph::ImageDesc::rgba8(8, 8);
    prep.reserve_image(atlas_desc, 1)?;
    // Classification adds a group table, list and indirect arguments to
    // the same frame as the resident materials and custom uniforms.
    config.fit_preparation(&prep, 0, 0)?;
    let limits = prep.runtime_limits(RuntimeLimits::default())?;
    let capacity = limits.graph;
    let mut pool = GraphPool::new(capacity, 1)?;
    let mut runtime = Runtime::new(config, limits, prep.working_set())?;
    let id = scene.initialize_pipeline(group, &mut runtime)?.unwrap();
    drop(
        runtime
            .wait_for_frame(id, Duration::from_secs(10))?
            .ok_or("default upload timed out")?,
    );
    // The resident uniform retains the startup upload's provenance. Keep its
    // graph storage separate from the slot recycled by normal frames.
    let mut startup = GraphPool::new(capacity, 1)?;
    let mut graph = startup.begin()?;
    let offset = graph.buffer("vertex offset", offset_desc)?;
    graph.upload_buffer("zero offset", offset, 0, &[0; 16])?;
    graph.export_buffer(offset)?;
    let mut map = |pixel: &[u8]| -> Result<_> {
        let image = graph.image("swatch", map_desc)?;
        graph.upload_image("color", image, pixel)?;
        graph.export_image(image)?;
        Ok(image)
    };
    let cyan = map(&[0, 255, 255, 255])?;
    let yellow = map(&[255, 255, 0, 255])?;
    let leaf_detail = map(&[128, 128, 255, 192])?;
    // The quad uses UV (0,0). Only the lower-right cell of a 2x2
    // atlas samples the opaque centre. Both boundary texels are padded.
    let atlas = graph.image("masked atlas", atlas_desc)?;
    let mut tiles = [0u8; 8 * 8 * 4];
    for y in 2..6 {
        for x in 2..6 {
            tiles[(y * 8 + x) * 4 + 3] = 255;
        }
    }
    graph.upload_image("atlas cells", atlas, &tiles)?;
    graph.export_image(atlas)?;
    let plan = graph.compile()?;
    let pending = runtime.submit(&plan)?;
    let offset = pending.export_buffer(offset)?;
    let cyan = pending.export_image(cyan)?;
    let yellow = pending.export_image(yellow)?;
    let leaf_detail = pending.export_image(leaf_detail)?;
    let atlas = pending.export_image(atlas)?;
    drop(
        runtime
            .wait_for_frame(pending.id(), Duration::from_secs(10))?
            .ok_or("texture upload timed out")?,
    );
    drop((pending, plan));
    materials.update_pbr(
        floor,
        brick(AlphaMode::Mask, 1.),
        &[("paint", cyan.clone().into())],
    )?;
    let swatch = materials.create_custom(
        &textured,
        &[
            ("offset", Value::Uniform(offset.clone())),
            ("albedo", Value::Texture(cyan.clone())),
        ],
    )?;
    let cluster = materials.insert_pbr(
        sashiko_renderer_pbr::material::LeafCluster::new(
            yellow.clone().into(),
            leaf_detail.clone().into(),
            0.33,
        )
        .material()?,
    );
    let regular = materials.create_pbr(regular, &[("paint", yellow.clone().into())])?;
    materials.prepare_samplers(
        &mut runtime,
        [floor, glass, unlit, green, blue, swatch, regular, cluster],
    )?;
    let mut bytes = [0u8; 32 * 16 * 8];
    let input = pbr::ViewInput::new(
        IDENTITY,
        [0., 0., -1.],
        [0., 0., 1.],
        [1., 2.],
        pbr::Projection::Orthographic,
    )?;
    if let Some(id) = meshes.prepare_gpu(&mut runtime, &mut GraphPool::new(capacity, 1)?)? {
        drop(
            runtime
                .wait_for_frame(id, Duration::from_secs(10))?
                .ok_or("mesh upload timeout")?,
        );
    }
    if let Some(id) = materials.prepare_gpu(&mut runtime, &mut GraphPool::new(capacity, 1)?)? {
        drop(
            runtime
                .wait_for_frame(id, Duration::from_secs(10))?
                .ok_or("material upload timeout")?,
        );
    }
    let view = CameraView {
        id: ViewId(1),
        extent: [32, 16],
        camera: input,
    };
    scene.register_view(group, &view)?;
    let shadow_light = [pbr::LocalLight::shadowed_rect(pbr::RectLight::from_lumens(
        [0., 2., 0.],
        [1., 0., 0.],
        [0., 0., 1.],
        [1.; 3],
        0.,
        5.,
    )?)];
    for index in 0..4 {
        #[cfg(feature = "memory-profiling")]
        let before = sashiko_renderer_core::measurement::Snapshot::now();
        let draw = |mesh, mat, width, x, z| -> Result<RenderObject> {
            let transform =
                pbr::Transform::new([[width, 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., z]])?;
            Ok(RenderObject {
                transform,
                casts_shadow: mat == green,
                ..RenderObject::new(mesh, mat)
            })
        };
        let mut draws = [
            draw(blue_mesh, blue, 1., 0., 0.)?,
            draw(mesh, unlit, 1., 0., 0.8)?,
            draw(mesh, green, 0.55, 0., 0.4)?,
            draw(glass_mesh, glass, 1., 0., 0.)?,
            draw(pbr_mesh, floor, 1., 0., 0.5)?,
            // Multiple primitives of one model share a transform.
            draw(pbr_mesh, floor, 1., 0., 0.5)?,
            draw(mesh, unlit, 0.1, -0.7, 0.2)?,
            draw(mesh, swatch, 0.1, 0.8, 0.2)?,
        ];
        if index % 2 == 1 {
            draws.swap(0, 3);
        }
        let input = SceneInput::new(&meshes, &materials, &draws)
            .with_lights(&shadow_light)
            .with_bounds(pbr::Bounds::new([-1., -1., 0.], [1., 1., 1.])?)
            .with_sun(pbr::Sun::from_lux([0., 0., -1.], [1.; 3], 0.)?);
        if index <= 1 {
            scene.prepare_scene(group, input)?;
        }
        let mut recording = scene.begin_frame(&mut pool)?;
        let input = recording.bind_scene(group, input)?;
        recording.draw_view(input, &view)?;
        let output = recording
            .update::<sashiko_renderer_pbr::pipeline::StandardPipeline>(view.id)
            .unwrap();
        assert_eq!(output.reused_rectangle_shadows(), Some(index >= 2));
        if technique == Technique::ForwardPlus && index >= 2 {
            assert_eq!(output.reused_shadows(), Some([true; 4]));
        }
        let images = output.scene;
        let graph = recording.graph();
        let final_depth = graph.readback_image("final depth", images.depth.unwrap())?;
        let read = graph.readback_image("mixed hdr", images.hdr)?;
        let shadows = images
            .shadows
            .map(|maps| graph.readback_image("mixed caster depth", maps[3]))
            .transpose()?;
        let pending = recording.submit(&mut runtime)?;
        if index == 0 {
            materials.update_custom(swatch, &[("albedo", Value::Texture(yellow.clone()))])?;
            materials.update_custom(green, &[("color", Value::Color([0., 0.3, 0., 1.]))])?;
        }
        let mut frame = runtime
            .wait_for_frame(pending.id(), Duration::from_secs(10))?
            .ok_or("mixed frame timed out")?;
        frame.readback_into(read, &mut bytes)?;
        let mut raw = [0u8; 32 * 16 * 4];
        frame.readback_into(final_depth, &mut raw)?;
        let start = (32 * 8 + 9) * 4;
        assert!((f32::from_le_bytes(raw[start..start + 4].try_into()?) - 0.4).abs() < 0.0001);
        if let Some(read) = shadows {
            let mut depth = [0; 32 * 32 * 4];
            frame.readback_into(read, &mut depth)?;
            assert!(
                depth
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| f32::from_le_bytes(*pixel) < 1.0),
                "custom caster wrote no depth"
            );
        }
        drop((frame, pending));
        #[cfg(feature = "memory-profiling")]
        if index >= 2 {
            let delta = sashiko_renderer_core::measurement::Snapshot::now().since(before);
            assert!(delta.is_allocation_free(), "{delta:?}");
        }
        let pixel = |x| linear_rgb(&bytes, x);
        let green = if index == 0 { 2. / 3. } else { 1. / 3. };
        for (x, expected) in [
            (1, [1., 0., 0.]),
            (
                28,
                if index == 0 {
                    [0., 1., 1.]
                } else {
                    [1., 1., 0.]
                },
            ),
            (4, [0., 0., 1.]),
            (9, [0., green, 0.]),
            (16, [0.25, green * 0.25, 0.5]),
        ] {
            let actual = pixel(x);
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(a, e)| (a - e).abs() < 0.012),
                "{technique:?} frame {index} x={x}: {actual:?} expected {expected:?}"
            );
        }
    }
    // A single textured caster under the first panel, well outside the second panel's range.
    let panel = |x, flux| -> Result<_> {
        Ok(pbr::LocalLight::shadowed_rect(pbr::RectLight::from_lumens(
            [x, 3., 0.],
            [0.5, 0., 0.],
            [0., 0., 0.5],
            [1.; 3],
            flux,
            6.,
        )?))
    };
    let near = panel(0., 10.)?;
    let far = panel(40., 20.)?;
    let replacement = panel(-40., 20.)?;
    let oriented = [near, far];
    let reordered = [far, panel(0., 5.)?];
    let replaced = [replacement, near];
    for step in 0..13 {
        let shift = if matches!(step, 3 | 5..=12) { 1.0 } else { 0.0 };
        let objects = [
            RenderObject::new(pbr_mesh, floor).with_transform(pbr::Transform::new([
                [0.2, 0., 0., shift],
                [0., 0.2, 0., 0.],
                [0., 0., 0.2, 0.2],
            ])?),
        ];
        let lights = match step {
            0 | 1 => &oriented[..],
            6 => &oriented[..1],
            7..=12 => &replaced[..],
            _ => &reordered[..],
        };
        let input = SceneInput::new(&meshes, &materials, &objects)
            .with_lights(lights)
            .with_bounds(pbr::Bounds::new([-2.; 3], [2.; 3])?);
        scene.prepare_scene(group, input)?;
        let mut frame = scene.begin_frame(&mut pool)?;
        let modified = if matches!(step, 8 | 10) {
            let g = frame.graph();
            let image = g.import_image("modified alpha coverage", &cyan)?;
            let alpha = if step == 8 { 0 } else { 192 };
            g.upload_image("edit coverage", image, &[0, 255, 255, alpha])?;
            g.export_image(image)?;
            Some(image)
        } else {
            None
        };
        frame.draw_scene(&view, input)?;
        let faces = frame
            .update::<sashiko_renderer_pbr::pipeline::StandardPipeline>(view.id)
            .unwrap()
            .rendered_rectangle_faces();
        match step {
            0 => assert_eq!(faces, 10),
            1 | 2 | 4 | 6 | 9 | 12 => assert_eq!(faces, 0, "step {step}"),
            7 => assert_eq!(faces, 5),
            _ => assert_eq!(faces, 1, "step {step}"),
        }
        // Abandon the first pose edit and the first alpha upload.
        if step == 3 || step == 8 {
            continue;
        }
        let submission = frame.submit(&mut runtime)?;
        if let Some(image) = modified {
            let updated = submission.export_image(image)?;
            assert_ne!(updated.revision(), cyan.revision());
            materials.rebind_mips(floor, 0, updated.into())?;
        }
        drop(
            runtime
                .wait_for_frame(submission.id(), Duration::from_secs(10))?
                .ok_or("shadow frame timed out")?,
        );
        if modified.is_some()
            && let Some(id) =
                materials.prepare_gpu(&mut runtime, &mut GraphPool::new(capacity, 1)?)?
        {
            drop(
                runtime
                    .wait_for_frame(id, Duration::from_secs(10))?
                    .ok_or("mask update timed out")?,
            );
        }
    }
    {
        let mut sample = |material, z| -> Result<[f32; 2]> {
            let mut card = RenderObject::new(card_mesh, material);
            card.casts_shadow = false;
            let objects = [card];
            let input = SceneInput::new(&meshes, &materials, &objects)
                .with_bounds(pbr::Bounds::new([-1., -1., 0.], [1., 1., 1.])?)
                .with_sun(pbr::Sun::from_lux(
                    [0., 0., z],
                    [1.; 3],
                    std::f32::consts::PI,
                )?);
            scene.prepare_scene(group, input)?;
            let mut frame = scene.begin_frame(&mut pool)?;
            frame.draw_scene(&view, input)?;
            let hdr = frame
                .update::<sashiko_renderer_pbr::pipeline::StandardPipeline>(view.id)
                .unwrap()
                .scene
                .hdr;
            let read = frame
                .graph()
                .readback_image("two-sided leaf response", hdr)?;
            let pending = frame.submit(&mut runtime)?;
            let mut rgba = [0; 32 * 16 * 8];
            runtime
                .wait_for_frame(pending.id(), Duration::from_secs(10))?
                .ok_or("leaf response timeout")?
                .readback_into(read, &mut rgba)?;
            Ok([4, 27].map(|x| linear_rgb(&rgba, x)[1]))
        };
        let reference = sample(regular, -1.)?;
        assert!(
            (reference[0] - reference[1]).abs() > 0.6,
            "ordinary two-sided {reference:?}"
        );
        let lit = sample(cluster, -1.)?;
        let backlit = sample(cluster, 1.)?;
        assert!(
            (lit[0] - lit[1]).abs() < 0.02 && lit[0] > 0.7,
            "front {lit:?}"
        );
        assert!(
            (backlit[0] - backlit[1]).abs() < 0.02 && (0.5..0.7).contains(&backlit[0]),
            "transmission {backlit:?}"
        );
    }
    {
        // A missing discard in camera depth or the ID pass punches black holes in the rear
        // surface. Verify both the visible color and the stored camera depth.
        let at = |z| pbr::Transform::new([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., z]]);
        let mut rear = RenderObject::new(mesh, unlit).with_transform(at(0.75)?);
        rear.casts_shadow = false;
        let blend = LodSelection::select(&mut Default::default(), [0.25, 1.], 100., 100., 1.);
        for (alpha, cell, visible) in [
            (1., None, true),
            (0., None, false),
            (1., Some((1, 1)), true),
            (1., Some((0, 1)), false),
        ] {
            let mut mask = brick(AlphaMode::Mask, alpha);
            mask.coverage.cutoff = 0.33;
            let (image, tile) = if let Some((x, y)) = cell {
                (atlas.clone(), pbr::AtlasTile::new(2, x, y)?)
            } else {
                (yellow.clone(), pbr::AtlasTile::FULL)
            };
            materials.update_pbr(floor, mask, &[("paint", image.into())])?;
            // Every sample below waits for its frame before editing again.
            // Reclaim superseded uniforms within the same material budget.
            materials.collect_gpu(&mut runtime)?;
            if let Some(id) = materials
                .prepare_gpu(&mut runtime, &mut GraphPool::new(capacity, 1)?)
                .map_err(|e| format!("coverage upload for atlas cell {cell:?}: {e:?}"))?
            {
                drop(
                    runtime
                        .wait_for_frame(id, Duration::from_secs(10))?
                        .ok_or("coverage upload timed out")?,
                );
            }
            for (selection, coverage) in [(LodSelection::FINEST, 128), (blend, 255), (blend, 128)] {
                let mut objects = vec![rear];
                for layer in selection.layers(coverage) {
                    let depth = if layer.level == 2 { 0.5 } else { 0.25 };
                    let mut object = RenderObject::new(pbr_mesh, floor)
                        .with_transform(layer.transform(at(depth)?.with_atlas_tile(tile)));
                    object.casts_shadow = false;
                    objects.push(object);
                }
                let input = SceneInput::new(&meshes, &materials, &objects)
                    .with_bounds(pbr::Bounds::new([-1., -1., 0.], [1.; 3])?)
                    .with_sun(pbr::Sun::from_lux([0., 0., -1.], [1.; 3], 0.)?);
                scene.prepare_scene(group, input)?;
                let mut frame = scene.begin_frame(&mut pool)?;
                frame.draw_scene(&view, input)?;
                let scene = frame
                    .update::<sashiko_renderer_pbr::pipeline::StandardPipeline>(view.id)
                    .unwrap()
                    .scene;
                let color = frame.graph().readback_image("covered color", scene.hdr)?;
                let depth = frame
                    .graph()
                    .readback_image("covered depth", scene.depth.unwrap())?;
                let pending = frame.submit(&mut runtime).map_err(|e| {
                    format!(
                        "coverage {coverage}, alpha {alpha}, {} draws: {e:?}",
                        objects.len()
                    )
                })?;
                let mut done = runtime
                    .wait_for_frame(pending.id(), Duration::from_secs(10))?
                    .ok_or("coverage frame timed out")?;
                done.readback_into(color, &mut bytes)?;
                let mut raw = [0; 32 * 16 * 4];
                done.readback_into(depth, &mut raw)?;
                let mut covered = [0_usize; 2];
                for (pixel, &depth) in raw.as_chunks::<4>().0.iter().enumerate() {
                    let z = f32::from_le_bytes(depth);
                    let [red, _, blue] = pixel_rgb(&bytes, pixel);
                    if z == 0.25 || z == 0.5 {
                        assert!(red > 0.99 && blue < 0.01);
                        covered[usize::from(z == 0.5)] += 1;
                    } else {
                        assert_eq!(z, 0.75);
                        assert!(red < 0.01 && blue > 0.99);
                    }
                }
                if !visible {
                    assert_eq!(covered, [0, 0]);
                } else {
                    // Full overlap must leave no holes. With a distance fade,
                    // both levels share the same approximate half-screen budget.
                    let total = covered.iter().sum::<usize>();
                    if coverage == 255 {
                        assert_eq!(total, 512);
                    } else {
                        assert!((240..=272).contains(&total), "coverage {covered:?}");
                    }
                    assert!(covered[0] > 0);
                    assert_eq!(covered[1] > 0, objects.len() == 3);
                }
            }
        }
    }
    if technique == Technique::ForwardPlus {
        let floor_quad = RenderObject::new(pbr_mesh, floor).with_transform(
            pbr::Transform::new([[0.5, 0., 0., 0.], [0., 0.5, 0., 0.], [0., 0., 1., 0.5]])?
                .with_atlas_tile(pbr::AtlasTile::new(2, 1, 1)?),
        );
        draw_after_resize(
            shaders.clone(),
            &mut scene,
            &mut runtime,
            &mut pool,
            SceneInput::new(&meshes, &materials, &[floor_quad]),
            view,
        )?;
    }
    scene.clear(&mut runtime)?;
    meshes.release_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    for key in [
        offset.key(),
        cyan.key(),
        yellow.key(),
        leaf_detail.key(),
        atlas.key(),
    ] {
        runtime.delete(key)?;
    }
    super::runtime::check_validation(runtime)
}

/// The new extent is absent from the initial working set. Reuse the mesh and
/// resident material registrations without refreshing or uploading either.
fn draw_after_resize(
    shaders: sashiko_renderer_pbr::passes::pbr::PbrShaderAssets,
    scene: &mut ViewRenderer,
    runtime: &mut Runtime,
    pool: &mut GraphPool,
    input: SceneInput<'_>,
    previous_view: CameraView,
) -> Result<()> {
    let old_group = scene.pipeline_for_view(previous_view.id)?;
    let view = CameraView {
        extent: [23, 13],
        ..previous_view
    };
    let n = NonZeroUsize::MIN;
    let limits = pbr::SceneLimits {
        max_indirect_shadow_capsules: 0,
        max_lightmapped_draws: 0,
        max_character_draws: 0,
        frames_in_flight: n,
        max_draws: 1,
        max_visibility_groups: None,
        max_materials: 1,
        max_shadowed_rect_lights: 0,
        max_local_lights: 0,
        max_shadow_casters: 0,
        max_transforms: 1,
    };
    let mut prep = Preparation::new(n);
    let next = scene.prepare_pipeline(
        StandardPipeline::forward_plus(view.extent, limits, shaders)?,
        view.extent,
        n,
        None,
        &mut prep,
    )?;
    runtime.prepare_working_set(prep.working_set())?;
    input
        .materials
        .prepare_samplers(runtime, input.objects.iter().map(|object| object.material))?;
    scene.reconfigure_view(next, &view, runtime)?;
    scene.remove_pipeline(old_group, runtime)?;
    if let Some(id) = scene.initialize_pipeline(next, runtime)? {
        runtime
            .wait_for_frame(id, Duration::from_secs(10))?
            .ok_or("resize setup timed out")?;
    }
    scene.prepare_scene(next, input)?;
    let mut frame = scene.begin_frame(pool)?;
    let hdr = frame
        .draw_view(frame.bind_scene(next, input)?, &view)?
        .color;
    let read = frame.graph().readback_image("resized HDR", hdr)?;
    let pending = frame.submit(runtime)?;
    let mut completed = runtime
        .wait_for_frame(pending.id(), Duration::from_secs(10))?
        .ok_or("resized frame timed out")?;
    let mut pixels = [0; 23 * 13 * 8];
    completed.readback_into(read, &mut pixels)?;
    // The selected opaque atlas cell emits exactly one unit of red.
    assert_eq!(pixel_rgb(&pixels, 23 * 6 + 11), [1., 0., 0.]);
    assert_eq!(&pixels[..6], &[0; 6]);
    drop((completed, pending));
    Ok(())
}
#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires real Vulkan GPU"]
fn vulkan_mixed_materials() -> Result<()> {
    for t in [Technique::ForwardPlus, Technique::VisibilityBuffer] {
        check(RuntimeConfig::Vulkan(Default::default()), t)?
    }
    Ok(())
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires real D3D12 GPU"]
fn d3d12_mixed_materials() -> Result<()> {
    for t in [Technique::ForwardPlus, Technique::VisibilityBuffer] {
        check(RuntimeConfig::D3D12(Default::default()), t)?
    }
    Ok(())
}

/// A full material set shares one upload submission. Updating one entry must
/// fit a Graph with space for exactly one factors buffer and upload pass.
fn residency(config: RuntimeConfig) -> Result<()> {
    let mut materials = Materials::default();
    let mut handles = Vec::new();
    for i in 0..100 {
        handles.push(materials.create_pbr(
            graph::Material::dielectric().base_color([i as f32 / 100., 0., 0.]),
            &[],
        )?);
    }
    let desc = sashiko_renderer_pbr::material::PbrMaterial::resident_layout(
        &graph::MaterialGraph::from(graph::Material::dielectric()).compile()?,
    )?
    .unwrap();
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    prep.reserve_buffer(desc, 101)?;
    let mut runtime = Runtime::new(
        config,
        RuntimeLimits {
            resource_capacity: 101,
            frames: 1,
            results: 1,
            ..Default::default()
        },
        prep.working_set(),
    )?;
    let mut pool = GraphPool::new(GraphCapacity::default(), 1)?;
    let id = materials
        .prepare_gpu(&mut runtime, &mut pool)?
        .expect("initial upload");
    drop(
        runtime
            .wait_for_frame(id, Duration::from_secs(15))?
            .ok_or("upload timed out")?,
    );
    assert!(materials.prepare_gpu(&mut runtime, &mut pool)?.is_none());
    let mut single = GraphPool::new(
        GraphCapacity {
            resources: 1,
            passes: 1,
            upload_bytes: desc.size as usize,
            ..Default::default()
        },
        1,
    )?;
    let keep = materials.snapshot(handles[25])?;
    materials.update_pbr(
        handles[25],
        graph::Material::dielectric().base_color([0., 1., 0.]),
        &[],
    )?;
    let id = materials
        .prepare_gpu(&mut runtime, &mut single)?
        .expect("changed factors upload");
    materials.collect_gpu(&mut runtime)?;
    drop(
        runtime
            .wait_for_frame(id, Duration::from_secs(15))?
            .ok_or("update timed out")?,
    );
    assert!(materials.prepare_gpu(&mut runtime, &mut single)?.is_none());
    drop(keep);
    materials.collect_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    super::runtime::check_validation(runtime)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires real Vulkan GPU"]
fn vulkan_material_residency() -> Result<()> {
    residency(RuntimeConfig::Vulkan(
        sashiko_renderer_core::runtime::VulkanConfig {
            staging_ranges: 128,
            ..Default::default()
        },
    ))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires real D3D12 GPU"]
fn d3d12_material_residency() -> Result<()> {
    residency(RuntimeConfig::D3D12(
        sashiko_renderer_core::runtime::D3D12Config {
            buffer_count: 128,
            ..Default::default()
        },
    ))
}
