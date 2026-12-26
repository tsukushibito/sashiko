//! An actual compute producer, four planes sharing one page key, and a
//! second shader that samples the production directory after retirement.
use super::*;
#[path = "generation/kernel.rs"]
mod kernel;
#[path = "generation/lookup.rs"]
mod lookup;
#[path = "generation/throughput.rs"]
mod throughput;
use kernel::Kernel;
use sashiko_asset_renderer::vt::{GpuPage, GpuPageProducer};
use sashiko_renderer_pbr::core::{
    capacity::GraphRequirements,
    graph::{Graph, ImageDesc, ImageHandle},
};

struct Producer {
    kernel: Kernel,
    layout: PageLayout,
}
impl PageProducer for Producer {
    fn layout(&self) -> PageLayout {
        self.layout
    }
    fn produce(&self, key: PageKey, bytes: &mut [u8]) -> io::Result<()> {
        assert_eq!(
            key,
            self.layout.root(),
            "only the pinned root may run on the CPU"
        );
        bytes.fill(29);
        Ok(())
    }
}
impl GpuPageProducer for Producer {
    fn prepare(&self, prep: &mut Preparation) -> PipelineResult<()> {
        self.kernel.prepare(prep)
    }
    fn record(&self, graph: &mut Graph, page: GpuPage) -> PipelineResult<()> {
        let [x, y] = page.key.xy;
        let [w, h] = page.layout.pixels();
        self.kernel.record(
            graph,
            [
                x,
                y,
                page.key.mip.into(),
                page.revision as u32,
                page.layout.side().into(),
                page.layout.gutter().into(),
                w,
                h,
            ],
            &[],
            page.output,
        )
    }
}

fn generated(mut config: RuntimeConfig, side: u16) -> PipelineResult<()> {
    let layout = PageLayout::new([32000; 2], side, 4, 4)?;
    let slots = 4;
    let atlas = AtlasLayout::new(layout, slots)?;
    let budget = layout.bytes() as u64 * 3 + 64;
    let mut plan = VirtualPlan::new(
        TexturePolicy {
            resident_bytes: atlas.bytes() as u64,
            transfer_bytes: budget,
            ..Default::default()
        },
        3,
    );
    let producer = Arc::new(Producer {
        layout,
        kernel: Kernel::load(config.shader_format(), false)?,
    });
    assert!(plan.register_gpu(producer.clone(), slots, 0).is_err());
    let id = plan.register_gpu(producer, slots, 1)?;
    let probe = Kernel::load(config.shader_format(), true)?;
    let mut prep = Preparation::new(NonZeroUsize::new(2).unwrap());
    plan.prepare(&mut prep)?;
    probe.prepare(&mut prep)?;
    prep.add_graph_requirements(GraphRequirements::imports("generated", 1, 1)?)?;
    prep.reserve_readback("stack")?;
    prep.reserve_readback("sample")?;
    prep.reserve_transient_image("dummy", ImageDesc::rg32_uint(1, 1))?;
    prep.add_graph_requirements(GraphRequirements {
        passes: 1,
        accesses: 1,
        upload_bytes: 8,
        name_bytes: 5,
        ..Default::default()
    })?;
    let target = ImageDesc::rgba8(16, 64);
    prep.reserve_transient_image("probe", target)?;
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
    assert!(stream.material_texture(id).is_err());
    assert!(stream.material_planes(id, 3).is_err());
    stream.material_planes(id, 4)?;
    #[cfg(feature = "scene-stream-metrics")]
    let mut state = stream.feedback_state();
    let key = PageKey::leaf([31998, 30001]);
    let next = PageKey::leaf([31999, 30001]);
    let other = PageKey::leaf([1, 2]);
    stream.begin_requests();
    stream.prefetch(id, key, 10)?;
    stream.prefetch(id, next, 5)?;
    stream.prefetch(id, other, 1)?;
    assert_eq!(stream.dispatch()?, 3);
    // Only one page can be generated per update. Supersede both a submitted
    // and a still-queued result without allowing either to publish.
    stream.update(&mut rt, &mut pool)?;
    assert_eq!(stream.stats().generated, 1);
    #[cfg(feature = "scene-stream-metrics")]
    stream.save_feedback_state(&mut state)?;
    assert_eq!(stream.table(id)?.lookup(key), Some((layout.root(), 0)));
    assert_eq!(
        stream.revise_gpu(id, |k| k != other && k != layout.root())?,
        1
    );
    settle(&mut stream, &mut rt, &mut pool, budget)?;
    assert_eq!(stream.stats().published, 1);
    assert_eq!(stream.table(id)?.lookup(key), Some((layout.root(), 0)));
    stream.begin_requests();
    stream.prefetch(id, key, 7)?;
    stream.prefetch(id, next, 5)?;
    assert_eq!(stream.dispatch()?, 2);
    settle(&mut stream, &mut rt, &mut pool, budget)?;
    let stats = stream.stats();
    assert_eq!(stats.generated, 4);
    #[cfg(feature = "scene-stream-metrics")]
    {
        // Later, completed mappings cannot change coverage for an earlier view.
        let pixel = ([key.xy[0] | (key.xy[1] << 16), 1 << 5]).map(u32::to_le_bytes);
        let earlier = stream.inspect_at(Some(&state), pixel.as_flattened(), None)?;
        assert_eq!(
            (earlier.exact, earlier.in_flight, earlier.root_fallback),
            (0, 1, 1)
        );
        assert_eq!(stream.inspect(pixel.as_flattened(), None)?.exact, 1);
    }
    assert_eq!(stats.device_copy_bytes, 4 * layout.bytes() as u64);
    let mut g = pool.begin()?;
    let atlas_image = g.import_image("generated", stream.snapshot(id)?)?;
    let raw = g.readback_image("stack", atlas_image)?;
    let dummy = g.image("dummy", ImageDesc::rg32_uint(1, 1))?;
    g.upload_image("dummy", dummy, &[0; 8])?;
    let result = g.image("probe", target)?;
    let inner = u32::from(layout.inner());
    let [w, h] = layout.pixels();
    let left = next.xy[0] * inner - 8;
    let top = next.xy[1] * inner + 21;
    probe.record(
        &mut g,
        [3, 0, w, h, left, top, 16, 16],
        &[atlas_image, dummy],
        result,
    )?;
    let read = g.readback_image("sample", result)?;
    let receipt = rt.submit(&g.compile()?)?;
    let mut done = rt
        .wait_for_frame(receipt.id(), TIMEOUT)?
        .ok_or("probe timeout")?;
    let mut bytes = vec![0; atlas.bytes()];
    let mut pixels = [0; 4096];
    done.readback_into(raw, &mut bytes)?;
    done.readback_into(read, &mut pixels)?;
    for page in [key, next, other] {
        let (found, slot) = stream.table(id)?.lookup(page).unwrap();
        assert_eq!(found, page);
        let [x0, y0] = atlas.origin(slot).unwrap();
        for plane in 0..4 {
            let side = u32::from(side);
            for y in 0..side {
                for x in 0..side {
                    // A world-edge gutter repeats the last interior texel.
                    let [u, v] = std::array::from_fn(|i| {
                        (page.xy[i] * inner + [x, y][i] - 4).min(layout.pixels()[i] - 1)
                    });
                    let off = 4 * ((y0 + side * plane + y) * atlas.extent()[0] + x0 + x) as usize;
                    assert_eq!(
                        bytes[off..off + 4],
                        [u as u8, v as u8, (plane * 32) as u8, 129]
                    );
                }
            }
        }
    }
    for (i, &rgba) in pixels.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(
            rgba,
            [
                (left + i as u32 % 16) as u8,
                (top + i as u32 / 16 % 16) as u8,
                (i / 256 * 32) as u8,
                129
            ]
        );
    }
    drop((done, stream));
    validation::check_validation(rt)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_generated() -> PipelineResult<()> {
    for side in [128, 256] {
        generated(RuntimeConfig::Vulkan(Default::default()), side)?;
    }
    Ok(())
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_generated() -> PipelineResult<()> {
    for side in [128, 256] {
        generated(RuntimeConfig::D3D12(Default::default()), side)?;
    }
    Ok(())
}
