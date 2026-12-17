//! Real device comparison of both probe orders at 1–3 keys.
#![cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]

use sashiko_lighting::{
    BakeBackend, BakeScene, Lighting, Material, ProbeSettings, ProbeShOrder, Triangle,
};

fn layered_scene() -> BakeScene {
    use sashiko_lighting::{BakeMaterial, Texture};
    use sashiko_renderer::material::graph::{self as ir, Channel, texture};
    let mut mask = texture("mask");
    mask.uv = ir::Uv {
        set: 1,
        offset: [1., 0.],
        scale: [-1., 1.],
        rotation: 0.,
    };
    let paint = ir::Material {
        base_color: texture("base").into(),
        metallic: texture("orm").channel(Channel::B),
        roughness: texture("orm").channel(Channel::G),
        ao: texture("separate").channel(Channel::R),
        ao_strength: 0.75.into(),
        detail_color: Some(texture("detail").into()),
        detail_weight: 0.6.into(),
        emission_nits: [1., 0.4, 0.3].into(),
        ..Default::default()
    };
    let mut g = ir::MaterialGraph::from(paint)
        .mix(
            ir::Material::metal().base_color([0.3; 3]),
            texture("separate").channel(Channel::A),
        )
        .layer(ir::Layer::Sheen(ir::Sheen {
            color: [0.4, 0.6, 0.1].into(),
            roughness: 0.8.into(),
        }))
        .layer(ir::Layer::Coat(ir::Coat::new().weight(0.8).roughness(0.08)));
    g.coverage.mode = ir::AlphaMode::Mask;
    g.coverage.opacity = mask.channel(Channel::A);
    let t = g.compile().unwrap();
    let mut textures = Vec::new();
    let images = t
        .maps()
        .iter()
        .map(|binding| {
            let p = match binding.texture.image.as_str() {
                "mask" => vec![[0.; 4], [1.; 4]],
                "orm" => vec![[0., 0.4, 0.25, 1.]],
                "separate" => vec![[0.25, 0., 0., 0.4]],
                "base" => vec![[0.4, 0.1, 0.6, 1.]],
                "detail" => vec![[0.8, 1., 0.2, 1.]],
                _ => unreachable!(),
            };
            textures.push(Texture::new(p.len(), 1, p).unwrap());
            Some(textures.len() - 1)
        })
        .collect();
    let material = BakeMaterial::from_template(&t, images).unwrap();
    let triangle = Triangle {
        positions: [[-2., 1., -2.], [2., 1., -2.], [0., 1., 2.]],
        uv: [[0.75; 2]; 3],
        uv1: [[0.25; 2]; 3],
        material: 0,
    };
    let scene = BakeScene::from_surfaces(vec![triangle], vec![material], textures).unwrap();
    assert!(scene.project_surface(0, [[0.25; 2], [0.75; 2]]).is_none());
    let p = scene.project_surface(0, [[0.75; 2], [0.25; 2]]).unwrap();
    assert!((p.emission_nits[0] - 0.6 * 0.968).abs() < 1e-6);
    assert!((p.ao - 0.6625).abs() < 1e-6);
    assert!((p.diffuse[0] - 0.4 * 0.88 * 0.75 * 0.6 * 0.85 * (1. - 0.0784 * 0.8)).abs() < 1e-6);
    scene
}

fn compare(backend: BakeBackend) {
    let mut scene = BakeScene::new(
        vec![Triangle {
            positions: [[-1.3, 1., -1.2], [1.7, 1., -1.2], [0.1, 1., 1.7]],
            uv: [[0.; 2]; 3],
            uv1: [[0.; 2]; 3],
            material: 0,
        }],
        vec![Material {
            diffuse: [0.4, 0.1, 0.1],
            emissive_nits: [0.6, 0.2, 0.],
            ..Default::default()
        }],
        vec![],
    )
    .unwrap();
    scene.set_point_lights(vec![
        sashiko_lighting::PointLight::from_candela([0., 0.2, 0.], 8., [1., 0.6, 0.2], 2.).unwrap(),
    ]);
    scene.set_rect_lights(vec![
        sashiko_lighting::RectLight::from_lumens(
            [0., 0.25, 0.],
            [0.4, 0., 0.],
            [0., 0., -0.25],
            [0.2, 0.6, 1.],
            2.,
            6.,
        )
        .unwrap(),
    ]);
    let mut pixels = vec![[0.2, 0.3, 0.7, 1.]; 128];
    pixels[37] = [15., 10., 7., 1.];
    let sky_map = scene
        .add_sky_map(sashiko_lighting::Texture::new(16, 8, pixels).unwrap(), 0.4)
        .unwrap();
    let lights = [[0.25, 0.5, 0.75], [0.1, 0.05, 0.02]].map(|sky| Lighting {
        environment: Some(sky_map),
        sky_rgb_nits: sky,
        sun: sashiko_renderer::pbr::Sun::from_lux([0., 1., 0.], [1.; 3], 1.).unwrap(),
    });
    compare_keys(
        &layered_scene(),
        backend,
        [Lighting::uniform_sky([0.2, 0.3, 0.5])],
    );
    compare_keys(&scene, backend, [lights[1]]);
    compare_keys(&scene, backend, lights);
    compare_keys(
        &scene,
        backend,
        [
            lights[0],
            Lighting::uniform_sky([0.07, 0.9, 0.04]),
            lights[1],
        ],
    );
}

fn compare_keys<const N: usize>(scene: &BakeScene, backend: BakeBackend, lights: [Lighting; N]) {
    let bake = |backend, sh_order| {
        let settings = ProbeSettings {
            backend,
            sh_order,
            rays_per_probe: 64,
            max_depth: 1,
            ..Default::default()
        };
        scene
            .prepare_probe_bake(lights, settings)
            .unwrap()
            .bake()
            .unwrap()
    };
    let [_, l2] = [ProbeShOrder::L1, ProbeShOrder::L2].map(|order| {
        let cpu_probes = bake(BakeBackend::Cpu, order);
        let gpu_probes = bake(backend, order);
        assert_eq!(gpu_probes.sh_order(), order);
        assert_eq!(gpu_probes.scenario_count(), N);
        assert_eq!(cpu_probes.extent(), gpu_probes.extent());
        for (i, (a, b)) in cpu_probes
            .rgba32f()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(gpu_probes.rgba32f().as_chunks::<4>().0)
            .enumerate()
        {
            let (a, b) = (f32::from_le_bytes(*a), f32::from_le_bytes(*b));
            assert!(
                (a - b).abs() < 0.0005,
                "{backend:?} {order:?} {N} keys, atlas word {i}: CPU {a}, GPU {b}"
            );
        }
        gpu_probes
    });
    // This environment is directional. Inspect the high bands in every key,
    // including the unpaired last key written by a second GPU dispatch.
    let (words, _) = l2.rgba32f().as_chunks::<4>();
    let nodes = f32::from_le_bytes(words[4]) as usize;
    let probes = f32::from_le_bytes(words[5]) as usize;
    let header = 2 + N.max(2) + 3 * nodes;
    for key in 0..N {
        assert!(
            (0..probes).any(|probe| {
                let quadratic = header + probe * (2 + 9 * N) + 2 + key * 9 + 4;
                words[4 * quadratic..4 * (quadratic + 5)]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|texel| {
                        texel[..3]
                            .iter()
                            .any(|word| f32::from_le_bytes(*word).abs() > 0.0005)
                    })
            }),
            "no directional quadratic signal in key {key} of {N}"
        );
    }
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a real Vulkan device"]
fn vulkan_matches_cpu() {
    compare(BakeBackend::Vulkan);
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a real D3D12 device"]
fn d3d12_matches_cpu() {
    compare(BakeBackend::D3D12);
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan ray queries"]
fn reflection_capture_preserves_radiance_and_radial_depth() {
    use sashiko_lighting::{ReflectionProbeDesc, ReflectionTracer, Sun};
    use sashiko_renderer::pbr::ReflectionProbes;

    let scene = BakeScene::new(
        vec![Triangle {
            positions: [[-2., 1., -2.], [2., 1., -2.], [0., 1., 2.]],
            uv: [[0.; 2]; 3],
            uv1: [[0.; 2]; 3],
            material: 0,
        }],
        vec![Material {
            diffuse: [0.; 3],
            emissive_nits: [2., 1., 0.5],
            ..Default::default()
        }],
        vec![],
    )
    .unwrap();
    let light = Lighting {
        sun: Sun::OFF,
        environment: None,
        sky_rgb_nits: [0.125; 3],
    };
    for scene in [scene, layered_scene()] {
        let mut tracer = ReflectionTracer::prepare(&scene, light)
            .unwrap()
            .expect("Vulkan Ray Query");
        let captures = [0., 0.75].map(|x| {
            let p = ReflectionProbeDesc {
                position: [x, 0., 0.],
                min: [-2.; 3],
                max: [2.; 3],
                blend_distance: 0.5,
            };
            (p, tracer.capture(p).unwrap())
        });
        tracer.finish().unwrap();
        for (p, readback) in captures {
            let cpu = scene.bake_reflection_capture(p, light).unwrap();
            let gpu = readback.encode().unwrap();
            let expected = ReflectionProbes::decode_capture(&cpu).unwrap();
            let actual = ReflectionProbes::decode_capture(&gpu).unwrap();
            for (a, b) in actual
                .as_chunks::<4>()
                .0
                .iter()
                .zip(expected.as_chunks::<4>().0)
            {
                assert!((f32::from_le_bytes(*a) - f32::from_le_bytes(*b)).abs() < 1e-4);
            }
        }
    }
}
