use sashiko_renderer_core::graph::{GraphCapacity, GraphErrorKind, GraphPool};
use sashiko_renderer_pbr::material::{AlphaMode, MaterialArguments, graph as ir};

fn masked() -> MaterialArguments {
    let t = ir::Material::dielectric()
        .with_coverage(ir::Coverage {
            mode: AlphaMode::Mask,
            double_sided: true,
            ..Default::default()
        })
        .compile()
        .unwrap();
    MaterialArguments::new(&t.instantiate()).unwrap()
}

#[test]
fn rejects_invalid_values_and_view_count_before_upload() {
    let mut pool = GraphPool::new(GraphCapacity::default(), 1).unwrap();
    let mut graph = pool.begin().unwrap();
    let bad = ir::MaterialGraph::from(ir::Material::dielectric().roughness(f32::NAN));
    assert!(bad.compile().is_err());
    let t = ir::MaterialGraph::from(ir::Material::dielectric().base_color(ir::texture("paint")))
        .compile()
        .unwrap();
    assert_eq!(
        MaterialArguments::new(&t.instantiate())
            .unwrap()
            .resolve(&mut graph, "bad", &[])
            .unwrap_err()
            .kind(),
        GraphErrorKind::InvalidInput
    );
    let material = masked().upload(&mut graph, "valid").unwrap();
    assert_eq!(material.alpha_mode(), AlphaMode::Mask);
    material.export(&mut graph).unwrap();
    assert_eq!(graph.compile().unwrap().pass_count(), 1);
}

#[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
mod native {
    use super::*;
    use sashiko_renderer_core::{
        capacity::Preparation,
        runtime::{Runtime, RuntimeConfig, RuntimeLimits},
    };
    use sashiko_renderer_pbr::material::LeafCluster;
    use std::{num::NonZeroUsize, time::Duration};

    fn accept_and_retire(config: RuntimeConfig) {
        let limits = RuntimeLimits::default();
        let mut preparation = Preparation::new(NonZeroUsize::MIN);
        preparation.reserve_buffer(masked().desc(), 1).unwrap();
        let linear = sashiko_renderer_core::graph::ImageDesc::rgba8(1, 1);
        let srgb = sashiko_renderer_core::graph::ImageDesc {
            format: sashiko_renderer_core::ImageFormat::Rgba8Srgb,
            ..linear
        };
        preparation.reserve_image(linear, 1).unwrap();
        preparation.reserve_image(srgb, 1).unwrap();
        let mut runtime = Runtime::new(config, limits, preparation.working_set()).unwrap();
        #[cfg(feature = "vulkan")]
        if let Some(vulkan) = runtime.as_vulkan() {
            assert_ne!(vulkan.device_info().device_type, "CPU");
        }
        let mut pool = GraphPool::new(limits.graph, 3).unwrap();
        let mut graph = pool.begin().unwrap();
        let arguments = masked();
        let uniform = arguments.upload(&mut graph, "material").unwrap();
        uniform.export(&mut graph).unwrap();
        let [color, detail] = [srgb, linear].map(|desc| {
            let image = graph.image("atlas", desc).unwrap();
            graph
                .upload_image("pixel", image, &[128, 128, 255, 255])
                .unwrap();
            graph.export_image(image).unwrap();
            image
        });
        let submitted = runtime.submit(&graph.compile().unwrap()).unwrap();
        let mut resident = uniform.accept(&submitted).unwrap();
        // A resident import must still reject a gamma-encoded detail atlas.
        let color = submitted.export_image(color).unwrap();
        let detail = submitted.export_image(detail).unwrap();
        let surface = |normal: sashiko_renderer_core::graph::ImportImage| {
            LeafCluster::new(color.clone().into(), normal.into(), 0.5).material()
        };
        assert_eq!(
            surface(color.clone()).unwrap_err().kind(),
            GraphErrorKind::InvalidInput
        );
        assert!(surface(detail.clone()).is_ok());
        runtime.delete(color.key()).unwrap();
        runtime.delete(detail.key()).unwrap();
        let startup = submitted.id();
        drop(submitted);

        let mut graph = pool.begin().unwrap();
        assert_eq!(resident.alpha_mode(), AlphaMode::Mask);
        let imported = resident.import(&mut graph, "material").unwrap();
        let readback = imported.readback(&mut graph, "factors").unwrap();
        let submitted = runtime.submit(&graph.compile().unwrap()).unwrap();
        assert!(uniform.accept(&submitted).is_err());
        resident.release(&mut runtime).unwrap();
        let mut graph = pool.begin().unwrap();
        assert!(resident.import(&mut graph, "released material").is_err());
        drop(graph);

        let timeout = Duration::from_secs(10);
        drop(runtime.wait_for_frame(startup, timeout).unwrap().unwrap());
        let mut completed = runtime
            .wait_for_frame(submitted.id(), timeout)
            .unwrap()
            .unwrap();
        let mut expected = vec![0; arguments.desc().size as usize];
        for (dst, x) in expected[16..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(arguments.template().defaults())
        {
            *dst = x.to_le_bytes();
        }
        let mut bytes = vec![0; expected.len()];
        completed.readback_into(readback, &mut bytes).unwrap();
        assert_eq!(bytes, expected);
        drop((completed, submitted));

        let strict = cfg!(feature = "development-validation");
        match config {
            #[cfg(feature = "vulkan")]
            RuntimeConfig::Vulkan(_) => {
                let monitor = runtime.as_vulkan().unwrap().validation_monitor();
                drop(runtime);
                let report = monitor.report();
                assert!(report.is_clean(), "{report:#?}");
                if strict {
                    assert_eq!(report.core_validation, Some(true));
                    assert_eq!(report.synchronization_validation, Some(true));
                }
            }
            #[cfg(all(feature = "d3d12", windows))]
            RuntimeConfig::D3D12(_) => {
                let monitor = runtime.as_d3d12().unwrap().validation_monitor();
                drop(runtime);
                let report = monitor.snapshot();
                assert!(report.is_clean(), "{report:#?}");
                assert_eq!(report.debug_layer_enabled, strict);
                assert_eq!(report.gpu_based_validation_enabled, strict);
            }
        }
    }

    #[test]
    #[ignore = "requires real Vulkan or D3D12 devices"]
    fn material_factors_survive_unregistration_while_a_consumer_is_pending() {
        #[cfg(feature = "vulkan")]
        accept_and_retire(RuntimeConfig::Vulkan(Default::default()));
        #[cfg(all(feature = "d3d12", windows))]
        accept_and_retire(RuntimeConfig::D3D12(Default::default()));
    }
}
