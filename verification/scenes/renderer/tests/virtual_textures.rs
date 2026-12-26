//! Opt-in native acceptance of the public virtual texture APIs.
#![cfg(all(
    feature = "scene-viewer",
    not(target_arch = "wasm32"),
    any(feature = "vulkan", all(windows, feature = "d3d12"))
))]

#[path = "virtual_textures/generation.rs"]
mod generation;
#[path = "virtual_textures/pbr.rs"]
mod pbr;
mod validation {
    use sashiko_renderer_pbr::core as sashiko_renderer_core;
    include!("../../../../crates/sashiko-renderer/examples/support/validation.rs");
}

use sashiko_asset::vt::{AtlasLayout, PageKey, PageLayout, PageProducer, TexturePolicy};
use sashiko_asset_renderer::vt::{VirtualPlan, VirtualTextures};
use sashiko_renderer_pbr::{
    PipelineResult,
    core::{
        capacity::Preparation,
        graph::{GraphCapacity, GraphPool},
        runtime::{Runtime, RuntimeConfig},
    },
};
use std::{
    io,
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOC: sashiko_renderer_pbr::core::measurement::CountingAllocator<std::alloc::System> =
    sashiko_renderer_pbr::core::measurement::CountingAllocator::new(std::alloc::System);

const TIMEOUT: Duration = Duration::from_secs(30);
struct TestSurface(PageLayout);
impl PageProducer for TestSurface {
    fn layout(&self) -> PageLayout {
        self.0
    }
    fn produce(&self, p: PageKey, out: &mut [u8]) -> io::Result<()> {
        self.0.compose(p, out, |[u, v], color| {
            color.copy_from_slice(&[(u * 60.) as u8, (v * 80.) as u8, p.mip, 255]);
        })
    }
}
fn settle(
    stream: &mut VirtualTextures,
    rt: &mut Runtime,
    pool: &mut GraphPool,
    budget: u64,
) -> PipelineResult<()> {
    let end = Instant::now() + TIMEOUT;
    while stream.has_work() {
        if Instant::now() > end {
            return Err("VT worker or transfer timeout".into());
        }
        let before = stream.stats().transfer_bytes;
        stream.update(rt, pool)?;
        assert!(stream.stats().transfer_bytes - before <= budget);
        std::thread::yield_now();
    }
    Ok(())
}

fn cycle(mut config: RuntimeConfig) -> PipelineResult<()> {
    let l = PageLayout::new([4, 3], 128, 4, 1)?;
    let atlas = AtlasLayout::new(l, 3)?;
    let budget = 65540;
    let mut plan = VirtualPlan::new(
        TexturePolicy {
            resident_bytes: atlas.bytes() as u64,
            transfer_bytes: budget,
            ..Default::default()
        },
        2,
    );
    let source = Arc::new(TestSurface(l));
    let id = plan.register(source.clone(), 3)?;
    assert!(plan.register(source.clone(), 1).is_err());
    let mut prep = Preparation::new(NonZeroUsize::new(2).unwrap());
    plan.prepare(&mut prep)?;
    prep.reserve_readback("VT inspection")?;
    config.fit_preparation(&prep, 1 << 20, 1 << 20)?;
    let mut runtime = Runtime::new(
        config,
        prep.runtime_limits(Default::default())?,
        prep.working_set(),
    )?;
    let mut pool = GraphPool::new(prep.graph_capacity(GraphCapacity::default())?, 2)?;
    let mut stream = plan.load(&mut runtime, &mut pool, TIMEOUT)?.unwrap();
    assert_eq!(stream.stats().resident_bytes, atlas.bytes() as u64);
    for at in [[0, 0], [2, 0], [0, 1], [2, 1], [0, 0]] {
        stream.begin_requests();
        for x in 0..2 {
            let page = PageKey::leaf([at[0] + x, at[1]]);
            stream.prefetch(id, page, 1)?;
            assert_eq!(stream.table(id)?.lookup(page), Some((l.root(), 0)));
        }
        assert_eq!(stream.dispatch()?, 2);
        settle(&mut stream, &mut runtime, &mut pool, budget)?;
        let mut g = pool.begin()?;
        let image = g.import_image("VT inspection", stream.snapshot(id)?)?;
        let read = g.readback_image("VT inspection", image)?;
        let sent = runtime.submit(&g.compile()?)?;
        let mut bytes = vec![0; atlas.bytes()];
        runtime
            .wait_for_frame(sent.id(), TIMEOUT)?
            .ok_or("VT readback timeout")?
            .readback_into(read, &mut bytes)?;
        let width = atlas.extent()[0] as usize;
        let offset = |[x, y]: [u32; 2]| (x as usize + width * y as usize) * 4;
        let table = stream.table(id)?;
        assert_eq!(table.resident().count(), 3);
        for p in l.pages() {
            let address = offset(atlas.entry(p)?);
            let value = u16::from_le_bytes(bytes[address..address + 2].try_into()?);
            let (selected, slot) = table.lookup(p).unwrap();
            assert_eq!(value, if selected == p { slot + 1 } else { 0 });
            if value == 0 {
                continue;
            }
            let origin = offset(atlas.origin(slot).unwrap());
            let mut tile = vec![0; l.bytes()];
            source.produce(p, &mut tile)?;
            for (y, line) in tile.as_chunks::<512>().0.iter().enumerate() {
                let i = origin + y * width * 4;
                assert_eq!(&bytes[i..i + 512], line);
            }
        }
    }
    assert_eq!(stream.stats().evicted, 8);
    assert_eq!(stream.stats().published, 10);
    drop(stream);
    validation::check_validation(runtime)
}

struct InterruptedRead {
    layout: PageLayout,
    key: PageKey,
    interrupt: AtomicBool,
    notify: Option<mpsc::Sender<()>>,
}
impl InterruptedRead {
    fn once(layout: PageLayout, key: PageKey) -> Self {
        Self {
            layout,
            key,
            interrupt: AtomicBool::new(true),
            notify: None,
        }
    }
}
impl PageProducer for InterruptedRead {
    fn layout(&self) -> PageLayout {
        self.layout
    }
    fn produce(&self, key: PageKey, out: &mut [u8]) -> io::Result<()> {
        if key == self.key && self.interrupt.swap(false, Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if let Some(tx) = &self.notify
            && key == PageKey::leaf([2, 0])
        {
            // The first two jobs have reached the response queue.
            tx.send(()).unwrap();
        }
        TestSurface(self.layout).produce(key, out)
    }
}

fn pipelined(mut config: RuntimeConfig) -> PipelineResult<()> {
    let layout = PageLayout::new([4, 1], 128, 4, 1)?;
    let budget = layout.bytes() as u64 + 4;
    let (sent, ready) = mpsc::channel();
    let mut plan = VirtualPlan::new(
        TexturePolicy {
            resident_bytes: 1 << 20,
            transfer_bytes: budget,
            ..Default::default()
        },
        3,
    );
    let missing = PageKey::leaf([3, 0]);
    let mut source = InterruptedRead::once(layout, missing);
    source.notify = Some(sent);
    let id = plan.register(Arc::new(source), 4)?;
    let mut prep = Preparation::new(NonZeroUsize::new(2).unwrap());
    plan.prepare(&mut prep)?;
    config.fit_preparation(&prep, plan.staging_bytes(), 1 << 20)?;
    let mut rt = Runtime::new(
        config,
        prep.runtime_limits(Default::default())?,
        prep.working_set(),
    )?;
    let mut pool = GraphPool::new(prep.graph_capacity(GraphCapacity::default())?, 2)?;
    let mut stream = plan.load(&mut rt, &mut pool, TIMEOUT)?.unwrap();
    stream.begin_requests();
    for x in 0..3 {
        stream.prefetch(id, PageKey::leaf([x, 0]), 3 - x)?;
    }
    assert_eq!(stream.dispatch()?, 3);
    ready.recv_timeout(TIMEOUT)?;
    stream.update(&mut rt, &mut pool)?;
    assert_eq!(stream.stats().uploaded, 1);
    assert_eq!(stream.stats().published, 0);
    let first = stream.pending_frame().unwrap();
    let done = rt.wait_for_frame(first, TIMEOUT)?.ok_or("copy timeout")?;
    assert!(stream.observe(&done));
    assert!(!stream.observe(&done));
    drop(done);
    assert!(stream.has_work());

    // Exhaust the graph pool. No publication or copy may be lost on retry.
    let held = [pool.begin()?, pool.begin()?];
    stream.update(&mut rt, &mut pool)?;
    assert_eq!(stream.stats().deferred, 1);
    assert_eq!(stream.table(id)?.resident().count(), 1);
    drop(held);
    let before = stream.stats().transfer_bytes;
    stream.update(&mut rt, &mut pool)?;
    assert_eq!(stream.stats().transfer_bytes - before, budget);
    assert_eq!(stream.stats().uploaded, 2);
    assert_eq!(stream.stats().published, 1);
    let table = stream.table(id)?;
    assert_eq!(
        table.lookup(PageKey::leaf([0, 0])).unwrap().0,
        PageKey::leaf([0, 0])
    );
    assert_eq!(
        table.lookup(PageKey::leaf([1, 0])),
        Some((layout.root(), 0))
    );
    settle(&mut stream, &mut rt, &mut pool, budget)?;
    assert_eq!(stream.stats().transfer_bytes, 3 * budget);
    assert_eq!(stream.table(id)?.resident().count(), 4);

    // A failed read preserves every victim. Re-demanding the same page
    // eventually succeeds without a busy retry loop or a lost worker buffer.
    stream.begin_requests();
    stream.prefetch(id, missing, 1)?;
    assert_eq!(stream.dispatch()?, 1);
    settle(&mut stream, &mut rt, &mut pool, budget)?;
    assert_eq!(stream.stats().failed, 1);
    assert_eq!(stream.stats().evicted, 0);
    assert_eq!(stream.table(id)?.lookup(missing), Some((layout.root(), 0)));
    for delay in 1..=8 {
        stream.begin_requests();
        stream.prefetch(id, missing, 1)?;
        assert_eq!(stream.dispatch()?, usize::from(delay == 8));
    }
    settle(&mut stream, &mut rt, &mut pool, budget)?;
    assert_eq!(stream.stats().evicted, 1);
    assert_eq!(stream.table(id)?.lookup(missing).unwrap().0, missing);
    drop(stream);
    validation::check_validation(rt)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_pipelined() -> PipelineResult<()> {
    pipelined(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_pipelined() -> PipelineResult<()> {
    pipelined(RuntimeConfig::D3D12(Default::default()))
}

fn revisions(mut config: RuntimeConfig) -> PipelineResult<()> {
    use sashiko_asset::vt::{LayerStack, PageUse, RuntimeLayer, Source};
    let layout = PageLayout::new([4, 2], 128, 4, 1)?;
    let atlas = AtlasLayout::new(layout, 3)?;
    let budget = 2 << 20;
    let mut plan = VirtualPlan::new(
        TexturePolicy {
            resident_bytes: budget,
            transfer_bytes: budget,
            ..Default::default()
        },
        3,
    );
    let near = PageKey::leaf([0, 0]);
    let base: Source = Arc::new(InterruptedRead::once(layout, near));
    let old = Arc::new(LayerStack::new(base.clone(), vec![])?);
    let id = plan.register(old.clone(), 3)?;
    let mut prep = Preparation::new(NonZeroUsize::new(2).unwrap());
    plan.prepare(&mut prep)?;
    prep.reserve_readback("VT revision")?;
    config.fit_preparation(&prep, 1 << 20, 1 << 20)?;
    let mut rt = Runtime::new(
        config,
        prep.runtime_limits(Default::default())?,
        prep.working_set(),
    )?;
    let mut pool = GraphPool::new(prep.graph_capacity(Default::default())?, 2)?;
    let mut stream = plan.load(&mut rt, &mut pool, TIMEOUT)?.unwrap();
    let far = PageKey::leaf([3, 1]);
    let update = |value| -> io::Result<_> {
        let tint = RuntimeLayer::new([0.2; 2], [0.8; 2], move |_, p| p[0] = value)?;
        Ok(Arc::new(LayerStack::new(base.clone(), vec![tint])?))
    };
    stream.begin_requests();
    stream.prefetch(id, near, 2)?;
    stream.prefetch(id, far, 1)?;
    assert_eq!(stream.dispatch()?, 2);
    // Failure from the obsolete revision must not throttle the new one.
    let first = update(181)?;
    // Only the pending leaf and pinned root have old content.
    assert_eq!(stream.revise(id, &old, first.clone())?, 2);
    assert!(stream.revise(id, &old, first.clone()).is_err());
    settle(&mut stream, &mut rt, &mut pool, budget)?;
    assert_eq!(stream.table(id)?.status(near)?, PageUse::Missing);
    assert_eq!(stream.stats().failed, 0);
    assert_eq!(stream.stats().published, 1);
    let stable = stream.table(id)?.lookup(far);
    let mut previous = None;
    for (current, red) in [(first, 181), (update(217)?, 217)] {
        if let Some(ref prior) = previous {
            assert_eq!(stream.revise(id, prior, current.clone())?, 2);
        }
        stream.begin_requests();
        stream.prefetch(id, near, 1)?;
        stream.prefetch(id, far, 1)?;
        assert_eq!(stream.dispatch()?, 2);
        settle(&mut stream, &mut rt, &mut pool, budget)?;
        assert_eq!(stream.table(id)?.lookup(far), stable);
        assert_eq!(stream.stats().evicted, 0);
        let mut g = pool.begin()?;
        let image = g.import_image("VT revision", stream.snapshot(id)?)?;
        let read = g.readback_image("VT revision", image)?;
        let frame = rt.submit(&g.compile()?)?;
        let mut data = vec![0; atlas.bytes()];
        rt.wait_for_frame(frame.id(), TIMEOUT)?
            .ok_or("revision timeout")?
            .readback_into(read, &mut data)?;
        for (key, offset) in [(near, 64), (layout.root(), 19)] {
            let (resolved, slot) = stream.table(id)?.lookup(key).unwrap();
            assert_eq!(resolved, key);
            let [x, y] = atlas.origin(slot).unwrap();
            let pixel = (y + offset) * atlas.extent()[0] + x + offset;
            assert_eq!(data[pixel as usize * 4], red);
        }
        previous = Some(current);
    }
    drop(stream);
    validation::check_validation(rt)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_revisions() -> PipelineResult<()> {
    revisions(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_revisions() -> PipelineResult<()> {
    revisions(RuntimeConfig::D3D12(Default::default()))
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_cache() -> PipelineResult<()> {
    cycle(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_cache() -> PipelineResult<()> {
    cycle(RuntimeConfig::D3D12(Default::default()))
}
