//! The same two-layer material, mask and untextured background as material_graph.
#![cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "webgpu"))]
#[path = "material_graph/fixture.rs"]
mod fixture;
use fixture::*;
use sashiko_material::Scope;
use sashiko_renderer_pbr::{
    PipelineResult,
    core::{graph::ImageDesc, webgpu::CanvasTarget},
    material::Materials,
    passes::pbr::{PbrShaderAssets, ReviewedMaterials},
    pbr::{self, Transform},
    pipeline::{
        AssetCandidate, AssetPreparation, CameraGroup, RendererSetup, SceneAssets, SceneInput,
        StandardConfig, UploadBudget,
    },
    scene::RenderObject,
    shader_assets::ShaderFormat,
    techniques::{GeometryPrograms, Technique},
};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);
#[wasm_bindgen(inline_js = "
export function canvas(){return document.createElement('canvas');}
export async function stages(){
    let response=await fetch('/material-stages.json');
    if(!response.ok) throw Error('Missing pre-cooked fixture');
    return await response.text();
}
")]
extern "C" {
    fn canvas() -> web_sys::HtmlCanvasElement;
    async fn stages() -> String;
}

#[wasm_bindgen_test]
async fn forward_plus_material() {
    render().await.unwrap();
}

async fn render() -> PipelineResult<()> {
    let sources: HashMap<String, String> = serde_json::from_str(&stages().await)?;
    let t = graph().compile()?;
    let plain = plain().compile()?;
    // SAFETY: The test pins its reviewed compiler output independently of
    // the WGSL bytes served by the test host.
    let review =
        unsafe { ReviewedMaterials::new(include_str!("material_graph/materials-webgpu.review")) };
    let format = ShaderFormat::Wgsl;
    let shaders = PbrShaderAssets::new(format, move |name| {
        sources
            .get(name)
            .map(|s| s.as_bytes().to_vec())
            .ok_or_else(|| format!("missing {name}"))
    })
    .with_materials(review, &[t.clone(), plain.clone()])?;
    let (view, mut meshes, mesh, background) = scene_geometry()?;
    let mut cfg = StandardConfig::new(view.extent).with_shader_assets(shaders);
    cfg.shadows = sashiko_renderer_pbr::pbr::DirectionalShadows::Cascades(pbr::ShadowSettings {
        resolution: 64,
        distance: 2.,
        ..Default::default()
    });
    let programs = GeometryPrograms::metadata(Technique::ForwardPlus, false);
    let mut setup = RendererSetup::new(CameraGroup::standard(view, programs, cfg));
    setup.additional_objects = 2;
    let mut materials = Materials::default();
    let blue = materials.create_graph(plain.instantiate(), |_| unreachable!())?;
    let mut assets = SceneAssets::new(&mut meshes, &mut materials, &[]);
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
    let target = CanvasTarget::attach(
        canvas(),
        Default::default(),
        Default::default(),
        Default::default(),
    )
    .await?;
    let mut renderer = plan.build_webgpu(&target, Default::default()).await?;
    let mut maps = Vec::new();
    for binding in t.maps() {
        let (id, map) =
            renderer.upload_texture("material map", image, &pixels(&binding.texture.image))?;
        drop(renderer.runtime().wait_for_webgpu_frame(id).await?);
        maps.push(map);
    }
    let mut it = maps.iter();
    let h = materials.create_graph(t.instantiate(), |_| {
        Ok(it.next().unwrap().snapshot().clone().into())
    })?;
    // Prepare with an opaque placeholder. Only the image replacement below
    // opens the masked hole checked against the reference color and depth.
    let image_for = |name| {
        let slot = t
            .maps()
            .iter()
            .position(|m| m.texture.image == name)
            .unwrap();
        maps[slot].snapshot().clone().into()
    };
    assert!(
        materials
            .set_image(h, "unknown", image_for("wear"))
            .is_err()
    );
    materials.set_image(h, "albedo", image_for("wear"))?;
    let mut object = RenderObject::new(mesh, h);
    object.transform = Transform::new([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.35]])?;
    object.casts_shadow = true;
    let mut rear = RenderObject::new(background, blue);
    rear.casts_shadow = false;
    rear.transform =
        Transform::new([[0.875, 0., 0., 0.125], [0., 1., 0., 0.], [0., 0., 1., 0.55]])?;
    let objects = [object, rear];
    let mut candidate = AssetCandidate::new(&meshes, &materials, &objects)?;
    // Both meshes and the background were preloaded. Only the mutable,
    // frame-local coat is new, so no staging upload should be necessary.
    let mut budget = UploadBudget {
        bytes: 1,
        submissions: 1,
    };
    assert!(
        renderer
            .poll_candidate(&mut candidate, &mut meshes, &mut materials, &mut budget)?
            .is_ready()
    );
    renderer.commit_candidate(
        &mut candidate,
        &mut meshes,
        &mut materials,
        Default::default(),
    )?;
    for wet in [0., 1.] {
        materials.set_parameter(h, Scope::Instance, "wet", &[wet])?;
        if wet == 0. {
            materials.set_image(h, "albedo", image_for("albedo"))?;
        }
        let scene = SceneInput::new(&meshes, &materials, &objects)
            .with_bounds(pbr::Bounds::new([-1., -1., 0.], [1., 1., 1.])?)
            .with_sun(pbr::Sun::from_lux([0., 0., -1.], [1.; 3], 3.)?);
        let mut frame = renderer.begin_frame()?;
        let input = frame.bind_for_view(view.id, scene)?;
        let images = frame.draw_view(input, &view)?;
        let color = frame.graph().readback_image("color", images.color)?;
        let depth = frame
            .graph()
            .readback_image("depth", images.depth.ok_or("missing depth")?)?;
        let id = frame.compile()?.submit()?.id();
        let mut done = renderer.runtime().wait_for_webgpu_frame(id).await?;
        let mut rgb = [0; W * H * 8];
        let mut z = [0; W * H * 4];
        done.readback_into(color, &mut rgb)?;
        done.readback_into(depth, &mut z)?;
        for (x, expected) in [(2, 1.), (8, 0.55), (24, 0.35), (48, 0.35)] {
            let i = (H / 2 * W + x) * 4;
            let actual = f32::from_le_bytes(z[i..i + 4].try_into()?);
            assert!((actual - expected).abs() < 1e-5, "depth {x}: {actual}");
        }
        for x in [24, 48] {
            let i = (H / 2 * W + x) * 8;
            let rgb: [f32; 3] = std::array::from_fn(|c| {
                half::f16::from_le_bytes(rgb[i + 2 * c..i + 2 * c + 2].try_into().unwrap()).to_f32()
            });
            let expected = reference(&t, x, wet, None)?;
            console_log!("material x={x} wet={wet} GPU={rgb:?} CPU={expected:?}");
            for (a, b) in rgb.into_iter().zip(expected) {
                assert!(
                    (a - b).abs() <= 0.004 * b.max(1.),
                    "x={x} GPU {rgb:?} vs reference {expected:?}"
                );
            }
        }
    }
    Ok(())
}
