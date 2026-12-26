//! Controlled GPU lookup comparison. This fixture intentionally keeps the
//! original dense reference out of the production shader and stream.
use super::*;
use sashiko_asset::vt::AtlasMapping;
use sashiko_renderer_pbr::core::{
    capacity::{ResourceClass, WorkingSet},
    profiling::{GpuTiming, PassProfiler},
};

const W: u32 = 1920;
const H: u32 = 1080;
const CASES: [(&str, u32); 4] = [
    ("flat", 0),
    ("integer", 1),
    ("hierarchy", 2),
    ("integer-tree", 4),
];
struct Fixture {
    atlas: (ImageDesc, Vec<u8>),
    table: (ImageDesc, Vec<u8>),
    start: u32,
}

fn fixture() -> PipelineResult<Fixture> {
    let l = PageLayout::new([256; 2], 128, 4, 1)?;
    let a = AtlasLayout::new(l, 16 * 9 + 1)?;
    let mut rgba = a.initialize(&TestSurface(l))?;
    let [w, h] = a.extent();
    let row = w as usize * 4;
    let start = a.directory_bytes() / 4;
    let mut mapping = AtlasMapping::new(a, 1);
    let mut dense = vec![0u16; l.page_count()];
    dense[l.index(l.root())?] = 1;
    for i in 0..144u16 {
        let key = PageKey::leaf([100 + u32::from(i % 16), 100 + u32::from(i / 16)]);
        let slot = i + 1;
        let [x, y] = a.origin(slot).unwrap();
        for v in 0..128 {
            let off = ((y + v) * w + x) as usize * 4;
            for (u, p) in rgba[off..off + 512]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                *p = [u as u8, v as u8, slot as u8, 255];
            }
        }
        // Directory entry zero is absent. Physical slot zero is the root.
        dense[l.index(key)?] = slot + 1;
        for edit in mapping.patches(a, key, slot + 1)? {
            let off = (edit.origin[1] * w + edit.origin[0]) as usize * 4;
            rgba[off..off + 4].copy_from_slice(&a.encode(edit.value)[..4]);
        }
        mapping.accept();
    }
    // The extra rows in this fixture hold the old flat reference. They
    // precede the reversed hierarchical directory so its addresses are intact.
    let split = rgba.len() - a.directory_bytes();
    let extra = dense.len().div_ceil(w as usize);
    let end = rgba.len();
    rgba.resize(end + extra * row, 0);
    rgba.copy_within(split..end, split + extra * row);
    let mut table = vec![0; ((start + dense.len()) * 4).next_multiple_of(2048)];
    let height = h as usize + extra;
    for word in 0..start + dense.len() {
        let at = (height - 1 - word / w as usize) * row + (word % w as usize) * 4;
        if word >= start {
            rgba[at..at + 4].copy_from_slice(&a.encode(dense[word - start])[..4]);
        }
        table[word * 4..word * 4 + 4].copy_from_slice(&rgba[at..at + 4]);
    }
    Ok(Fixture {
        atlas: (ImageDesc::rgba8(w, height as u32), rgba),
        table: (
            ImageDesc::rg32_uint(256, (table.len() / 2048) as u32),
            table,
        ),
        start: start as u32,
    })
}

fn run(mut config: RuntimeConfig) -> PipelineResult<()> {
    let fixture = fixture()?;
    let kernel = Kernel::load(config.shader_format(), true)?;
    let mut prep = Preparation::new(NonZeroUsize::new(1).unwrap());
    let size = fixture.atlas.1.len().max(fixture.table.1.len());
    for desc in [fixture.atlas.0, fixture.table.0] {
        prep.add_working_set(WorkingSet {
            resources: &[ResourceClass::Image { desc, count: 1 }],
            ..Default::default()
        })?;
    }
    prep.add_graph_requirements(GraphRequirements {
        resources: 2,
        initial_ranges: 2,
        accesses: 1,
        passes: 1,
        upload_bytes: size,
        name_bytes: 128,
        ..Default::default()
    })?;
    prep.reserve_transient_image("result", ImageDesc::rgba8(W, H))?;
    prep.reserve_readback("check")?;
    kernel.prepare(&mut prep)?;
    config.fit_preparation(&prep, 2 * size as u64, 16 << 20)?;
    let mut rt = Runtime::new(
        config,
        prep.runtime_limits(Default::default())?,
        prep.working_set(),
    )?;
    let mut pool = GraphPool::new(prep.graph_capacity(Default::default())?, 1)?;
    let mut images = Vec::new();
    for (desc, data) in [fixture.atlas, fixture.table] {
        let (id, owner) = rt.upload_texture(&mut pool, "lookup", desc, &data)?;
        rt.wait_for_frame(id, TIMEOUT)?
            .ok_or("test upload timeout")?;
        images.push(owner);
    }
    let profile = PassProfiler::new(4, 16, 1024);
    rt.set_pass_profiler(Some(profile.clone()))?;
    rt.set_profiling(true)?;
    let mut reference = vec![0u8; (W * H * 4) as usize];
    let mut check = reference.clone();
    for (route, offset) in [("resident", 0), ("partial", 960)] {
        let mut times = CASES.map(|_| Vec::with_capacity(120));
        for pass in 0..132 {
            for step in 0..CASES.len() {
                let i = (step + pass) % CASES.len();
                let (_, mode) = CASES[i];
                let mut graph = pool.begin()?;
                let a = graph.import_image("lookup", images[0].snapshot())?;
                let t = graph.import_image("lookup", images[1].snapshot())?;
                let out = graph.image("result", ImageDesc::rgba8(W, H))?;
                kernel.record(
                    &mut graph,
                    [
                        mode,
                        fixture.start,
                        30720,
                        30720,
                        12000 + offset,
                        12000,
                        W,
                        H,
                    ],
                    &[a, t],
                    out,
                )?;
                graph.export_frame_image(out)?;
                let read = (pass == 0)
                    .then(|| graph.readback_image("check", out))
                    .transpose()?;
                let frame = rt.submit(&graph.compile()?)?;
                let mut done = rt
                    .wait_for_frame(frame.id(), TIMEOUT)?
                    .ok_or("lookup timeout")?;
                if let Some(handle) = read {
                    done.readback_into(handle, &mut check)?;
                    if i == 0 {
                        // Establish the expected physical slot independently
                        // of both table layouts before using this as a reference.
                        for (j, pixel) in check.as_chunks::<4>().0.iter().enumerate() {
                            let x = j as u32 % W + offset;
                            let y = j as u32 / W;
                            if x < W {
                                let slot = 1 + (y / 120) * 16 + x / 120;
                                assert_eq!(
                                    *pixel,
                                    [(4 + x % 120) as u8, (4 + y % 120) as u8, slot as u8, 255]
                                );
                            } else {
                                // The pinned TestSurface writes the mip into B.
                                assert_eq!([pixel[2], pixel[3]], [8, 255]);
                            }
                        }
                        reference.copy_from_slice(&check);
                    } else {
                        let n = reference.iter().zip(&check).filter(|(a, b)| a != b).count();
                        assert_eq!(n, 0, "{} {route} channel mismatches", CASES[i].0);
                    }
                }
                drop(done);
                let sample = profile.take().ok_or("missing lookup measurement")?;
                let (_, time) = sample
                    .passes()
                    .find(|(name, _)| *name == "vt_probe.comp")
                    .ok_or("missing probe pass")?;
                let GpuTiming::Available { elapsed, .. } = time else {
                    return Err("invalid GPU timestamp".into());
                };
                if pass >= 12 {
                    times[i].push(elapsed.as_secs_f64() * 1e6);
                }
            }
        }
        for ((label, _), mut us) in CASES.into_iter().zip(times) {
            us.sort_by(f64::total_cmp);
            println!(
                "lookup {:?} {route} {label} n={} p50_us={:.3} p95_us={:.3}",
                config.shader_format(),
                us.len(),
                us[60],
                us[113]
            );
        }
    }
    drop(images);
    validation::check_validation(rt)
}
#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_lookup() -> PipelineResult<()> {
    run(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_lookup() -> PipelineResult<()> {
    run(RuntimeConfig::D3D12(Default::default()))
}
