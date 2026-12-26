#![cfg(feature = "vulkan")]

use sashiko_renderer_pbr::core::{
    graph::{Binding, BindingResource, BufferDesc, GraphPool},
    program::{
        BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
        ManagedProgram, ShaderBinaries, ShaderStages,
    },
    runtime::{ResourceClass, Runtime, RuntimeConfig, WorkingSet},
    vulkan::ValidationMode,
};

#[test]
#[ignore = "requires a Vulkan device with validation"]
fn float_directional_samples_match_reference_and_accumulate_concurrently()
-> Result<(), Box<dyn std::error::Error>> {
    const WORDS: usize = 267;
    const BYTES: u64 = WORDS as u64 * 4;
    let binding = BindingLayout {
        group: 0,
        binding: 0,
        kind: BindingType::StorageReadWrite,
        min_size: BYTES,
        stages: ShaderStages::COMPUTE,
    };
    // SAFETY: Both groups read the same 32 immutable inputs. Group zero owns
    // the per-input outputs. Each shared texel serializes its writers.
    let program = unsafe {
        ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
            entry: "main",
            workgroup_size: [32, 1, 1],
            bindings: &[binding],
            dispatch: DispatchContract {
                workgroups: DispatchWorkgroups::Fixed([2, 1, 1]),
                bytes: &[BYTES],
            },
            shaders: ShaderBinaries::vulkan(
                include_bytes!(
                    "../../../../crates/sashiko-renderer-pbr/shaders/ddgi/adgi-cache-check.spv"
                )
                .as_slice(),
            ),
        })?
    };
    let desc = BufferDesc { size: BYTES };
    let mut runtime = Runtime::new(
        RuntimeConfig::Vulkan(sashiko_renderer_pbr::core::runtime::VulkanConfig {
            validation: ValidationMode::Required,
            ..Default::default()
        }),
        Default::default(),
        WorkingSet {
            compute: std::slice::from_ref(&program),
            resources: &[ResourceClass::Buffer { desc, count: 1 }],
            ..Default::default()
        },
    )?;
    let monitor = runtime.as_vulkan().unwrap().validation_monitor();
    let mut pool = GraphPool::new(Default::default(), 1)?;
    let mut graph = pool.begin()?;
    let buffer = graph.buffer("ADGI samples", desc)?;
    let values: [f32; 32] = std::array::from_fn(|i| match i {
        0 => 0.,
        1 => 0.0001,
        2 => 0.00064,
        3 => 0.00067,
        _ => 1.7_f32.powi(i as i32 - 15),
    });
    let mut upload = [0; WORDS * 4];
    for (dst, value) in upload.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        dst.copy_from_slice(&value.to_le_bytes());
    }
    graph.upload_buffer("inputs", buffer, 0, &upload)?;
    graph.dispatch(
        "accumulate",
        &program,
        &[Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::Buffer {
                buffer,
                offset: 0,
                size: BYTES,
            },
        }],
    )?;
    let token = graph.readback_buffer("directional cache", buffer, 0, BYTES)?;
    let id = runtime.submit(&graph.compile()?)?.id();
    let mut result = runtime
        .wait_for_frame(id, std::time::Duration::from_secs(30))?
        .ok_or("timeout")?;
    result.readback_into(token, &mut upload)?;
    let word = |i: usize| u32::from_le_bytes(upload[4 * i..4 * i + 4].try_into().unwrap());
    let value = |i| f32::from_bits(word(i));
    for (i, v) in values.into_iter().enumerate() {
        let light = 32 + 4 * i;
        assert_eq!(word(light), 1);
        assert_eq!(
            [value(light + 1), value(light + 2), value(light + 3)],
            [v, v * 0.5, v * 0.25]
        );
        let distance = 160 + 3 * i;
        assert_eq!(word(distance), 1);
        assert_eq!([value(distance + 1), value(distance + 2)], [v, v * v]);
    }
    assert_eq!(word(256), 63); // 64 observations with confidence capped at 63.
    let mean = values.iter().sum::<f32>() / 32.;
    for (channel, scale) in [1., 0.5, 0.25].into_iter().enumerate() {
        assert!((value(257 + channel) - mean * scale).abs() < mean * 1e-5);
    }
    assert_eq!(word(260), 10);
    assert!((value(261) - 0.75).abs() < 1e-6);
    assert!((value(262) - 0.75 * 0.75).abs() < 1e-6);
    assert_eq!(word(263), 63);
    assert!((value(264) - (63.0_f32 / 64.).powi(128)).abs() < 1e-6);
    assert!(monitor.report().is_clean(), "{:?}", monitor.report());
    Ok(())
}
