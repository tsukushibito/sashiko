#![cfg(feature = "vulkan")]

use sashiko_renderer::core::{
    graph::{Binding, BindingResource, BufferDesc, GraphPool},
    program::{
        BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
        ManagedProgram, ShaderBinaries, ShaderStages,
    },
    runtime::{ResourceClass, Runtime, RuntimeConfig, WorkingSet},
    vulkan::ValidationMode,
};

fn code(value: f64, beta: f64, gamma: f64, max: u32, floor: bool) -> u32 {
    let scaled = ((gamma * value).ln_1p() / beta).clamp(0., 1.) * f64::from(max);
    (if floor {
        scaled.floor()
    } else {
        scaled.round()
    }) as u32
}

#[test]
#[ignore = "requires a Vulkan device with validation"]
fn packed_directional_samples_match_reference_and_accumulate_concurrently()
-> Result<(), Box<dyn std::error::Error>> {
    const WORDS: usize = 99;
    const BYTES: u64 = WORDS as u64 * 4;
    let binding = BindingLayout {
        group: 0,
        binding: 0,
        kind: BindingType::StorageReadWrite,
        min_size: BYTES,
        stages: ShaderStages::COMPUTE,
    };
    // SAFETY: One group of 32 invocations reads and writes the disjoint ranges
    // specified by the fixture. Its two shared destinations use only atomics.
    let program = unsafe {
        ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
            entry: "main",
            workgroup_size: [32, 1, 1],
            bindings: &[binding],
            dispatch: DispatchContract {
                workgroups: DispatchWorkgroups::Fixed([1, 1, 1]),
                bytes: &[BYTES],
            },
            shaders: ShaderBinaries::vulkan(
                include_bytes!("../../sashiko-renderer/shaders/ddgi/adgi-cache-check.spv")
                    .as_slice(),
            ),
        })?
    };
    let desc = BufferDesc { size: BYTES };
    let mut runtime = Runtime::new(
        RuntimeConfig::Vulkan(sashiko_renderer::core::runtime::VulkanConfig {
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
    let token = graph.readback_buffer("packed words", buffer, 0, BYTES)?;
    let id = runtime.submit(&graph.compile()?)?.id();
    let mut result = runtime
        .wait_for_frame(id, std::time::Duration::from_secs(30))?
        .ok_or("timeout")?;
    result.readback_into(token, &mut upload)?;
    let word = |i: usize| u32::from_le_bytes(upload[4 * i..4 * i + 4].try_into().unwrap());
    for (i, v) in values.into_iter().enumerate() {
        let x = f64::from(v);
        let light = code(x, 5., 15., 511, true)
            | (code(x * 0.5, 5., 15., 511, true) << 9)
            | (code(x * 0.25, 5., 15., 255, true) << 18);
        assert_eq!(word(32 + i), light | (1 << 26), "light {v}");
        let depth = code(x, 5., 15., 8191, false) | (code(x * x, 8., 20., 8191, false) << 13);
        assert_eq!(word(64 + i), depth | (1 << 26), "moments {v}");
    }
    assert_eq!(word(96) >> 26, 32);
    assert_eq!(word(97) >> 26, 10);
    assert_eq!(word(98) >> 26, 63);
    assert!((word(98) & 511) < code(1., 5., 15., 511, true));
    assert!(monitor.report().is_clean(), "{:?}", monitor.report());
    Ok(())
}
