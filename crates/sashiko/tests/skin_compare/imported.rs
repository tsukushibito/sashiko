//! After the standard shader cook, run from the checkout root in PowerShell.
//! ```powershell
//! $dir = "crates/sashiko/tests/skin_compare"
//! foreach ($api in "vulkan","d3d12") {
//!     cargo run --locked -p sashiko-asset-cook -- shader material --backend $api --profile "$dir/profile.json" --material "$dir/rigged.material.json" --output target/skin-material
//! }
//! ```
//! SASHIKO_SKIN_MATERIAL can point at an alternate output directory.
use super::{Result, RuntimeConfig, ShaderFormat, rigged, validation};
use sashiko::animation::{DrawableModel, ModelLoad};
use sashiko_renderer_pbr::{
    PipelineResult,
    core::graph::ImageDesc,
    mesh::{ComputeSkinProgram, MeshCapacity},
    passes::{
        pbr::{PbrShaderAssets, ReviewedMaterials},
        virtual_shadow::{MeshletOptions, VirtualShadowPrograms},
    },
    pbr::{Bounds, DirectionalShadows, ShadowSettings, Sun},
    pipeline::{CameraGroup, RendererSetup, SceneAssets, SceneInput, StandardConfig},
    techniques::GeometryPrograms,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

fn run(api: RuntimeConfig, plan_only: bool) -> Result<()> {
    let format = api.shader_format();
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let standard = base
        .join("crates/sashiko-renderer-pbr/standard-shaders")
        .join(format.asset_directory());
    let read = |name: &str| -> PipelineResult<_> {
        Ok(std::fs::read(
            standard.join(format!("{name}.{}", format.extension())),
        )?)
    };
    let rigged::Fixture {
        store,
        rigged,
        reference,
        motion,
        pose,
        view,
    } = rigged::fixture()?;
    let kernel = ComputeSkinProgram::import_uv1(format, &read(ComputeSkinProgram::UV1_MODULE)?)?;
    let mut batch = ModelLoad::new(
        store,
        MeshCapacity {
            meshes: 2,
            retired_mesh_versions: 0,
        },
    )?
    .with_compute(None, Some(kernel));
    let animated = DrawableModel::load(&mut batch, &rigged, Some(motion.rig()), |_| None)?;
    let still = DrawableModel::load(&mut batch, &reference, None, |_| None)?;
    let mut actor = animated.instantiate(&mut batch.meshes)?;
    let reference = still.instantiate(&mut batch.meshes)?;
    actor.update(&mut batch.meshes, &pose)?;
    assert_eq!(batch.meshes.pose_buffer(actor.poses()[0])?.size, 64 * 56);
    let objects: Vec<_> = actor
        .instance
        .draws(&view)
        .chain(reference.instance.draws(&view))
        .collect();
    assert_eq!(objects.len(), 4);
    assert_eq!(objects[0].material, objects[3].material);
    // Ray geometry and DDGI address the actual posed vertices, excluding
    // workgroup padding and ignoring the larger compute input stride.
    let rays = batch.meshes.ray_layout(objects[0].mesh, true)?;
    assert_eq!((rays.stride, rays.vertices, rays.triangles), (56, 4, 2));
    let approval = match format {
        ShaderFormat::SpirV => include_str!("materials-vulkan.review"),
        ShaderFormat::Dxil => include_str!("materials-d3d12.review"),
        ShaderFormat::Wgsl => unreachable!(),
    };
    // SAFETY: Pinned output of the reviewed material compiler for this
    // graph, its coverage projection and the adjacent native profile.
    let inventory = unsafe { ReviewedMaterials::new(approval) };
    let root = std::env::var_os("SASHIKO_SKIN_MATERIAL")
        .map(PathBuf::from)
        .unwrap_or_else(|| base.join("target/skin-material"))
        .join(format.asset_directory());
    let common = standard.clone();
    let shaders = PbrShaderAssets::new(format, move |name| {
        let dir = if name.starts_with("materials/") {
            &root
        } else {
            &common
        };
        let path = dir.join(format!("{name}.{}", format.extension()));
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    })
    .with_materials(
        inventory,
        &batch.material_templates().cloned().collect::<Vec<_>>(),
    )?;
    let mut cfg = StandardConfig::new(view.extent).with_shader_assets(shaders);
    let settings = ShadowSettings {
        resolution: 64,
        distance: 2.,
        ..Default::default()
    };
    cfg.shadows = if format == ShaderFormat::SpirV {
        DirectionalShadows::virtual_map(
            settings,
            VirtualShadowPrograms::import(
                format,
                false,
                Some(MeshletOptions {
                    max_groups: 2,
                    cull: true,
                    sort: true,
                }),
                read,
            )?,
        )
    } else {
        DirectionalShadows::Cascades(settings)
    };
    let setup = RendererSetup::new(CameraGroup::standard(
        view,
        GeometryPrograms::ForwardPlus(None),
        cfg,
    ));
    let mut plan = setup.prepare(SceneAssets::new(
        &mut batch.meshes,
        &mut batch.materials,
        &objects,
    ))?;
    plan.reserve_readback("color", ImageDesc::rgba16_float(64, 32))?;
    if plan_only {
        return Ok(());
    }
    let mut renderer = plan.build(api)?;
    let mut assets = batch.upload(&mut renderer)?;
    for part in &rigged.primitives {
        for &image in &part.images {
            assert!(assets.image(image).is_some());
        }
    }
    renderer.prepare_assets(SceneAssets::new(
        &mut assets.meshes,
        &mut assets.materials,
        &objects,
    ))?;
    let mut frames = Vec::new();
    for object in &objects {
        let scene = SceneInput::new(
            &assets.meshes,
            &assets.materials,
            std::slice::from_ref(object),
        )
        .with_bounds(Bounds::new([-1., -1., 0.], [1., 1., 1.])?)
        .with_sun(Sun::from_lux([0., 0., -1.], [1.; 3], 3.)?);
        let mut frame = renderer.begin_frame()?;
        let input = frame.bind_for_view(view.id, scene)?;
        let images = frame.draw_view(input, &view)?;
        let color = frame.graph().readback_image("color", images.color)?;
        let id = frame.compile()?.submit()?.id();
        let mut done = renderer
            .runtime()
            .wait_for_frame(id, Duration::from_secs(30))?
            .ok_or("rigged render timeout")?;
        let mut data = vec![0; 64 * 32 * 8];
        done.readback_into(color, &mut data)?;
        frames.push(data);
    }
    let mut runtime = renderer.into_runtime()?;
    assets.meshes.release_gpu(&mut runtime)?;
    assets.materials.clear(&mut runtime)?;
    drop(assets);
    validation::check_validation(runtime)?;
    // Identical positions are exactly representable. Compare every HDR pixel.
    let [posed, normal, roughness, cpu] = frames.as_slice() else {
        unreachable!()
    };
    assert!(
        posed == cpu,
        "compute skin differs from CPU-posed static mesh"
    );
    let pixel = |x: usize| {
        let offset = (16 * 64 + x) * 8;
        &posed[offset..offset + 6]
    };
    assert_eq!(pixel(6), [0; 6], "masked UV0");
    assert_ne!(pixel(24), [0; 6], "surface must be lit");
    assert_ne!(pixel(24), pixel(48), "roughness gradient on UV1");
    for (name, variant) in [("normal", normal), ("roughness", roughness)] {
        let changed = posed
            .as_chunks::<8>()
            .0
            .iter()
            .zip(variant.as_chunks::<8>().0)
            .filter(|(a, b)| a[..6] != b[..6])
            .count();
        assert!(changed > 256, "{name} map changed only {changed} pixels");
    }
    Ok(())
}

#[test]
#[ignore = "requires reviewed cooked model shaders, no GPU"]
fn cooked_shader_model_plans() -> Result<()> {
    #[cfg(feature = "vulkan")]
    run(RuntimeConfig::Vulkan(Default::default()), true)?;
    #[cfg(feature = "d3d12")]
    run(RuntimeConfig::D3D12(Default::default()), true)?;
    Ok(())
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU and the reviewed model shaders"]
fn vulkan_imported_model() -> Result<()> {
    run(RuntimeConfig::Vulkan(Default::default()), false)
}
#[cfg(feature = "d3d12")]
#[test]
#[ignore = "requires a D3D12 GPU and the reviewed model shaders"]
fn d3d12_imported_model() -> Result<()> {
    run(RuntimeConfig::D3D12(Default::default()), false)
}
