//! Profile a single generated page under eviction. Include its final
//! publication in the GPU total, with readback and setup outside the loop.
use super::*;
use sashiko_renderer_pbr::core::profiling::{GpuTiming, PassProfiler};

fn duration(time: GpuTiming) -> PipelineResult<f64> {
    let GpuTiming::Available { elapsed, .. } = time else {
        return Err("missing generation timestamp".into());
    };
    Ok(elapsed.as_secs_f64() * 1e6)
}

fn run(mut config: RuntimeConfig, side: u16, planes: u8) -> PipelineResult<()> {
    let layout = PageLayout::new([32000; 2], side, 4, planes)?;
    let slots = 4;
    let atlas = AtlasLayout::new(layout, slots)?;
    let budget = layout.bytes() as u64 + 64;
    let mut plan = VirtualPlan::new(
        TexturePolicy {
            resident_bytes: atlas.bytes() as u64,
            transfer_bytes: budget,
            ..Default::default()
        },
        1,
    );
    let id = plan.register_gpu(
        Arc::new(Producer {
            layout,
            kernel: Kernel::load(config.shader_format(), false)?,
        }),
        slots,
        1,
    )?;
    let mut prep = Preparation::new(NonZeroUsize::new(2).unwrap());
    plan.prepare(&mut prep)?;
    config.fit_preparation(
        &prep,
        plan.staging_bytes() + 4096,
        atlas.bytes() as u64 + 65536,
    )?;
    let mut rt = Runtime::new(
        config,
        prep.runtime_limits(Default::default())?,
        prep.working_set(),
    )?;
    let mut pool = GraphPool::new(prep.graph_capacity(Default::default())?, 2)?;
    let mut stream = plan.load(&mut rt, &mut pool, TIMEOUT)?.unwrap();
    let profile = PassProfiler::new(4, 32, 2048);
    rt.set_pass_profiler(Some(profile.clone()))?;
    rt.set_profiling(true)?;
    let mut totals = Vec::with_capacity(120);
    let mut generates = Vec::with_capacity(120);
    #[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
    let mut memory = sashiko_renderer_pbr::core::measurement::Snapshot::default();
    for i in 0..132 {
        #[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
        let start = sashiko_renderer_pbr::core::measurement::Snapshot::now();
        let key = PageKey::leaf([(i * 257) % 32000, (i * 193) % 32000]);
        stream.begin_requests();
        stream.prefetch(id, key, 1)?;
        assert_eq!(stream.dispatch()?, 1);
        settle(&mut stream, &mut rt, &mut pool, budget)?;
        assert_eq!(stream.table(id)?.lookup(key).unwrap().0, key);
        let mut total = 0.;
        let mut generation = None;
        while let Some(sample) = profile.take() {
            total += duration(sample.total())?;
            for (name, time) in sample.passes() {
                if name == "vt_generate.comp" {
                    assert!(generation.replace(duration(time)?).is_none());
                }
            }
        }
        if i >= 12 {
            totals.push(total);
            generates.push(generation.ok_or("missing generator dispatch")?);
            #[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
            memory
                .accumulate(sashiko_renderer_pbr::core::measurement::Snapshot::now().since(start));
        }
    }
    #[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
    assert!(memory.is_allocation_free(), "{memory:?}");
    let stats = stream.stats();
    assert_eq!(stats.generated, 132);
    assert_eq!(stats.published, 132);
    assert_eq!(stats.evicted, 129);
    assert_eq!(stats.device_copy_bytes, 132 * layout.bytes() as u64);
    for (name, mut times) in [("compute", generates), ("total", totals)] {
        times.sort_by(f64::total_cmp);
        println!(
            "generate {:?} side={side} planes={planes} {name} n={} p50_us={:.3} p95_us={:.3}",
            config.shader_format(),
            times.len(),
            times[60],
            times[113]
        );
    }
    drop(stream);
    validation::check_validation(rt)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan, run serially"]
fn vulkan_generation_times() -> PipelineResult<()> {
    for side in [128, 256] {
        for planes in [1, 4] {
            run(RuntimeConfig::Vulkan(Default::default()), side, planes)?;
        }
    }
    Ok(())
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12, run serially"]
fn d3d12_generation_times() -> PipelineResult<()> {
    for side in [128, 256] {
        for planes in [1, 4] {
            run(RuntimeConfig::D3D12(Default::default()), side, planes)?;
        }
    }
    Ok(())
}
