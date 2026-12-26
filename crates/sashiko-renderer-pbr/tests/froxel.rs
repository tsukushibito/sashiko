//! Exercise the public frame API, including transparent geometry at its own
//! depth, across the standard native camera pipelines.
#![cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
#[path = "../../sashiko-renderer/tests/support/frame_canvas.rs"]
mod canvas;
#[path = "../examples/support/output_assets.rs"]
mod output_assets;
#[path = "../../sashiko-renderer/examples/support/validation.rs"]
mod validation;

use sashiko_renderer_pbr::{
    PipelineResult, RenderScale, Renderer,
    core::runtime::RuntimeConfig,
    material::{AlphaMode, Materials, graph},
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::{froxel::*, output::SdrOutput},
    pbr::{LocalLight, PbrVertex, PointLight, Projection, SpotLight, Transform, ViewInput},
    pipeline::{SceneAssets, SceneInput, StandardConfig},
    scene::RenderObject,
    techniques::{GeometryPrograms, Technique},
    view::{CameraView, ViewId},
};
use std::time::Duration;

#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOCATOR: sashiko_renderer_pbr::core::measurement::CountingAllocator<std::alloc::System> =
    sashiko_renderer_pbr::core::measurement::CountingAllocator::new(std::alloc::System);

const SIDE: u32 = 33;

fn check(backend: RuntimeConfig, technique: Technique) -> PipelineResult<()> {
    let format = backend.shader_format();
    let read = |name: &str| -> PipelineResult<_> {
        Ok(std::fs::read(
            output_assets::root()
                .join(format.asset_directory())
                .join(format!("{name}.{}", format.extension())),
        )?)
    };
    let a = 100. / 99.;
    let view = CameraView {
        id: ViewId(0),
        extent: [SIDE; 2],
        camera: ViewInput::new(
            [
                [1., 0., 0., 0.],
                [0., -1., 0., 0.],
                [0., 0., a, 1.],
                [0., 0., -a, 0.],
            ],
            [0.; 3],
            [0., 0., 1.],
            [1., 100.],
            Projection::Perspective,
        )?,
    };
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 3,
        retired_mesh_versions: 0,
    })?;
    let mut materials = Materials::default();
    let mut quad = |z: f32, mode, alpha, emission| -> PipelineResult<_> {
        let p = graph::Material::dielectric()
            .base_color([0., 0., 0.])
            .emission_nits(emission)
            .with_coverage(graph::Coverage {
                double_sided: true,
                mode,
                opacity: graph::Scalar::from(alpha),
                ..Default::default()
            });
        let vertices = [[-z, -z, z], [-z, z, z], [z, z, z], [z, -z, z]]
            .map(|pos| PbrVertex::new(pos, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
        let mesh = meshes.create(MeshData::surface(&vertices, &[0, 1, 2, 2, 3, 0])?)?;
        Ok(RenderObject::new(mesh, materials.create_pbr(p, &[])?))
    };
    let near = quad(2., AlphaMode::Blend, 0.5, [0.6, 0., 0.])?.with_transform(Transform::IDENTITY);
    let far = quad(9., AlphaMode::Blend, 0.5, [0.6, 0., 0.])?;
    let wall = quad(6., AlphaMode::Mask, 1., [0., 0.4, 0.])?.with_transform(Transform::IDENTITY);
    let objects = [near, far, wall];
    // Exercise both the sun-only and tiled blend programs without
    // adding light energy to the measured pixels.
    let lights = [LocalLight::Point(PointLight::from_candela(
        [100.; 3], 1., [1.; 3], 1.,
    )?)];
    let settings = FroxelSettings::default().with_capacity(1, 0)?;
    let half = RenderScale::percent(50)?;
    let assets = SceneAssets::new(&mut meshes, &mut materials, &objects)
        .with_lights(&lights)
        .with_pbr_shaders(output_assets::pbr(backend)?)
        .with_output_programs(output_assets::load(backend, SdrOutput::capture(false))?)
        .with_frame_canvas(canvas::load(backend, true, false)?)
        .with_render_scale_options(&[half])
        .with_froxel_programs(FroxelPrograms::import(settings, format, read)?);
    #[cfg(feature = "vfx")]
    let assets = assets.with_vfx_programs(
        sashiko_renderer_pbr::vfx::VfxPrograms::import(
            format,
            read,
            Some(particles::CAPACITY),
            &[particles::CAPACITY],
        )?
        .with_froxel(format, read)?,
    );
    let mut config = StandardConfig::new(view.extent);
    config.clear_color = [0.; 4];
    let mut renderer = Renderer::headless_with_programs(
        backend,
        view,
        config,
        GeometryPrograms::import(technique, format, true, read)?,
        assets,
        2.try_into()?,
        |_plan| {
            #[cfg(feature = "vfx")]
            particles::reserve(_plan)?;
            Ok(())
        },
    )?;
    let medium = FogVolume::new(
        [0.; 3],
        VolumeShape::Sphere { radius: 200. },
        0.,
        0.18,
        [0.; 3],
    )?;
    let input = |objects| SceneInput::new(&meshes, &materials, objects);
    // An abandoned recording must not become the history source.
    {
        let mut frame = renderer.begin_frame()?;
        // A fog-only display has no velocity consumer or motion volume limit.
        frame.set_motion_volumes(
            &[Transform::IDENTITY; sashiko_renderer_pbr::passes::temporal::MAX_MOTION_VOLUMES + 1],
        )?;
        assert!(frame.set_fog_volumes(&[medium; 2]).is_err());
        frame.set_fog_volumes(&[medium])?;
        frame.draw_scene(input(&objects), 1.)?;
        assert!(frame.set_fog_volumes(&[]).is_err());
    }
    let draw = |renderer: &mut Renderer,
                objects: &[RenderObject],
                fog: Option<FogVolume>,
                local: &[LocalLight]|
     -> PipelineResult<[u8; 3]> {
        let mut frame = renderer.begin_frame()?;
        if let Some(v) = fog {
            frame.set_fog_volumes(&[v])?;
        }
        let scene = SceneInput::new(&meshes, &materials, objects);
        frame.draw_scene(scene.with_lights(local), 1.)?;
        let ticket = frame.capture()?;
        let mut pixels = [0; (SIDE * SIDE * 4) as usize];
        assert!(renderer.read_capture(&ticket, &mut pixels, Duration::from_secs(30))?);
        let i = (SIDE * SIDE / 2 * 4) as usize;
        Ok(pixels[i..i + 3].try_into()?)
    };
    let clear = draw(&mut renderer, &[near], None, &[])?;
    let front = draw(&mut renderer, &[near], Some(medium), &lights)?;
    let back = draw(&mut renderer, &[far], Some(medium), &lights)?;
    assert!(
        i32::from(clear[0]) > i32::from(front[0]) + 8
            && i32::from(front[0]) > i32::from(back[0]) + 25,
        "{technique:?} clear {clear:?} near {front:?} far {back:?}"
    );
    let opaque = draw(&mut renderer, &[wall], Some(medium), &lights)?;
    let hidden = draw(&mut renderer, &[wall, far], Some(medium), &lights)?;
    assert_eq!(opaque, hidden);
    let visible = draw(&mut renderer, &[wall, near], Some(medium), &lights)?;
    assert!(
        visible[1] > 0 && visible[1] < opaque[1] && visible[0].abs_diff(front[0]) < 3,
        "{technique:?} near {front:?} wall {opaque:?} composite {visible:?}"
    );
    #[cfg(feature = "vfx")]
    particles::check(&mut renderer, input(&[wall]), medium, opaque)?;
    renderer.set_render_scale(half)?;
    let changed = draw(&mut renderer, &[near], Some(medium), &[])?;
    assert!(changed[0].abs_diff(front[0]) < 3);
    renderer.cut_camera(view.camera)?;
    renderer.set_render_scale(RenderScale::default())?;
    assert_eq!(draw(&mut renderer, &[near], None, &[])?, clear);
    // The light ends before the wall. A tile rejected on opaque depth
    // alone would incorrectly discard its contribution to the air.
    let point = PointLight::from_candela([1.5, 0., 2.], 2.5, [1., 0., 0.], 12.)?;
    let away = SpotLight::new(point, [1., 0., 0.], 0.1, 0.4)?;
    let scatter = FogVolume::new(
        [0.; 3],
        VolumeShape::Sphere { radius: 200. },
        0.,
        0.18,
        [1.; 3],
    )?;
    let lit = draw(
        &mut renderer,
        &[wall],
        Some(scatter),
        &[LocalLight::Point(point)],
    )?;
    renderer.cut_camera(view.camera)?;
    let unlit = draw(
        &mut renderer,
        &[wall],
        Some(scatter),
        &[LocalLight::Spot(away)],
    )?;
    // The display transform may desaturate a bright red towards white.
    // Compare the wall to the unlit reference before testing red gain.
    assert_eq!(unlit, opaque);
    assert!(
        lit[0].saturating_sub(unlit[0]) > 25,
        "{technique:?} point {lit:?} away {unlit:?}"
    );
    #[cfg(feature = "memory-profiling")]
    {
        use sashiko_renderer_pbr::core::measurement::Snapshot;
        // Fill both history slots and alternate volume/light inputs while
        // exercising the whole capture and CPU readback path.
        for i in 0..20 {
            let before = Snapshot::now();
            let volume = FogVolume::new(
                [i as f32 * 0.1, 0., 2.],
                VolumeShape::Sphere { radius: 2. },
                0.5,
                0.18,
                [1.; 3],
            )?;
            let light = if i % 2 == 0 {
                LocalLight::Point(point)
            } else {
                LocalLight::Spot(away)
            };
            draw(
                &mut renderer,
                &[wall, near],
                (i % 3 != 0).then_some(volume),
                &[light],
            )?;
            if i >= 4 {
                let delta = Snapshot::now().since(before);
                assert!(
                    delta.is_allocation_free(),
                    "{technique:?} frame {i}: {delta:?}"
                );
            }
        }
    }
    validation::check_validation(renderer.into_runtime()?)
}

fn all_techniques(backend: RuntimeConfig) -> PipelineResult<()> {
    for technique in [Technique::ForwardPlus, Technique::VisibilityBuffer] {
        eprintln!("testing {technique:?} on {:?}", backend.shader_format());
        check(backend, technique)?;
    }
    Ok(())
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan and requested validation layers"]
fn vulkan_froxel_scene() -> PipelineResult<()> {
    all_techniques(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12 and requested validation layers"]
fn d3d12_froxel_scene() -> PipelineResult<()> {
    all_techniques(RuntimeConfig::D3D12(Default::default()))
}

#[cfg(feature = "vfx")]
mod particles {
    use super::*;
    use sashiko_renderer_pbr::{
        core::{
            capacity::{GraphRequirements, Preparation},
            graph::ImageDesc,
        },
        vfx::VfxLayer,
    };
    use sashiko_vfx::{
        Blend, Emitter, Kind, Sprite, VfxAsset, VfxCapacity, VfxDefinition, VfxLibrary, VfxWorld,
    };
    pub(super) const CAPACITY: VfxCapacity = VfxCapacity {
        instances: 4,
        particles: 32,
        batches: 4,
    };
    const SHEET: ImageDesc = ImageDesc::rgba8(1, 1);

    pub(super) fn reserve(
        p: &mut Preparation,
    ) -> Result<(), sashiko_renderer_pbr::core::graph::GraphError> {
        p.reserve_transient_image("sheet", SHEET)?;
        p.add_graph_requirements(GraphRequirements {
            passes: 1,
            accesses: 1,
            upload_bytes: 4,
            name_bytes: 8,
            ..Default::default()
        })?;
        Ok(())
    }

    pub(super) fn check(
        renderer: &mut Renderer,
        scene: SceneInput<'_>,
        medium: FogVolume,
        wall: [u8; 3],
    ) -> PipelineResult<()> {
        let red = Emitter {
            sprite: "pixel".into(),
            size: [2.; 2],
            color: [[0.5, 0., 0., 1.]; 2],
            lifetime: 4,
            ..Default::default()
        };
        let lib = VfxLibrary::new(VfxAsset {
            atlas: "fixture".into(),
            sprites: [(
                "pixel".into(),
                Sprite {
                    rect: [0., 0., 1., 1.],
                    frames: 1,
                },
            )]
            .into(),
            effects: [
                ("alpha", red.clone()),
                (
                    "add",
                    Emitter {
                        blend: Blend::Additive,
                        ..red.clone()
                    },
                ),
                (
                    "stamp",
                    Emitter {
                        kind: Kind::Decal,
                        normal: [0., 0., -1.],
                        ..red.clone()
                    },
                ),
                (
                    "overlay",
                    Emitter {
                        size: [16.; 2],
                        ..red
                    },
                ),
            ]
            .into_iter()
            .map(|(name, e)| (name.into(), VfxDefinition { emitters: vec![e] }))
            .collect(),
        })?;
        let mut layer = VfxLayer::new(VfxWorld::new(lib.into(), CAPACITY, 60.try_into()?))?;
        let mut capture = |name: &str, z: f32, fog: Option<FogVolume>| -> PipelineResult<[u8; 3]> {
            layer.world.clear();
            let screen = name == "overlay";
            let position = if screen { [16., 16., 0.] } else { [0., 0., z] };
            layer.world.play(name, 0, position, 0)?;
            let mut frame = renderer.begin_frame()?;
            frame.set_fog_volumes(fog.as_slice())?;
            let g = frame.graph();
            let sheet = g.image("sheet", SHEET)?;
            g.upload_image("sheet", sheet, &[255; 4])?;
            let atlas = g.image_view(sheet, 0, 0)?;
            if screen {
                frame.draw_scene(scene, 1.)?;
                frame.draw_vfx_overlay(&mut layer, atlas, [SIDE; 2], None)?;
            } else {
                frame.draw_scene_vfx(scene, 1., &mut layer, atlas)?;
            }
            let ticket = frame.capture()?;
            let mut pixels = [0; (SIDE * SIDE * 4) as usize];
            assert!(renderer.read_capture(&ticket, &mut pixels, Duration::from_secs(30))?);
            let i = (SIDE * SIDE / 2 * 4) as usize;
            Ok(pixels[i..i + 3].try_into()?)
        };
        assert_eq!(capture("alpha", 8., Some(medium))?, wall);
        let clear = capture("alpha", 2., None)?;
        let near = capture("alpha", 2., Some(medium))?;
        let far = capture("alpha", 5., Some(medium))?;
        assert!(
            clear[0] > near[0] && near[0] > far[0] && far[0] > 0,
            "{clear:?} {near:?} {far:?}"
        );
        // Projected decals must be fogged exactly once at opaque depth.
        let stamp = capture("stamp", 6., Some(medium))?;
        assert!(stamp[0] > 0 && stamp[0] < far[0], "{stamp:?} {far:?}");
        let glow = medium.with_emission([0., 0., 0.04])?;
        let alpha = capture("alpha", 2., Some(glow))?;
        let add = capture("add", 2., Some(glow))?;
        // Additive sprites leave the wall and its integrated blue source
        // intact. A fully opaque sprite receives only its foreground fog.
        assert!(
            alpha[2] > 0 && add[2] > alpha[2] && add[1] > alpha[1],
            "{alpha:?} {add:?}"
        );
        assert_eq!(
            capture("overlay", 0., None)?,
            capture("overlay", 0., Some(glow))?
        );
        Ok(())
    }
}
