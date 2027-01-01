//! Measure a cooked set without disk I/O or mesh allocation in the timed region.
//! The optional first argument is a path to a model manifest.
use sashiko::animation::{AnimationLibrary, LocalPose, MotionManifest};
use sashiko::asset::Digest;
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use std::{
    collections::HashMap, fs, hint::black_box, mem::size_of, path::PathBuf, sync::Arc,
    time::Instant,
};

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

const BUDGET: usize = 4_000_000;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> Result<()> {
    let path = std::env::args_os()
        .skip(1)
        .find(|v| v != "--bench")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/characters/traveller.json")
        });
    let dir = path.parent().ok_or("missing asset directory")?;
    let data = fs::read(&path)?;
    let manifest = MotionManifest::parse(&data)?;
    let mut files = HashMap::new();
    let mut shared = AnimationLibrary::new(BUDGET);
    let first = shared.prepare(&manifest, &[], |name| {
        let rig = dir.join(format!("{name}.srig"));
        let bytes: Arc<[u8]> = fs::read(if rig.exists() {
            rig
        } else {
            dir.join(format!("{name}.sclip"))
        })?
        .into();
        files.insert(name.to_owned(), bytes.clone());
        Ok(bytes)
    })?;
    let names: Vec<_> = manifest.names().collect();
    println!(
        "{} clips, {} joints, {} encoded bytes, {} resident pose bytes",
        names.len(),
        first.rig().skeleton().joint_count(),
        files.values().map(|b| b.len()).sum::<usize>(),
        (BUDGET - shared.remaining_samples()) * size_of::<LocalPose>()
    );
    let read = |key: Digest| Ok(files[&key].as_ref());
    for mode in ["one", "all", "shared", "incremental"] {
        let mut times = [0; 31];
        let mut requests = [0; 31];
        for (ns, bytes) in times.iter_mut().zip(&mut requests) {
            let mut fresh = AnimationLibrary::new(BUDGET);
            let before = HeapSnapshot::now();
            let start = Instant::now();
            let set = match mode {
                "one" => fresh.prepare(&MotionManifest::parse(&data)?, &names[..1], read)?,
                "all" => fresh.prepare(&MotionManifest::parse(&data)?, &[], read)?,
                "shared" => {
                    shared.prepare::<&[u8]>(&manifest, &[], |_| panic!("duplicate read"))?
                }
                _ => {
                    let manifest = MotionManifest::parse(&data)?;
                    for name in &names[1..] {
                        black_box(fresh.prepare(&manifest, &[*name], read)?);
                    }
                    fresh.prepare(&manifest, &names[..1], read)?
                }
            };
            *ns = start.elapsed().as_nanos();
            *bytes = HeapSnapshot::now().since(before).events[..3]
                .iter()
                .map(|e| e.bytes)
                .sum::<u64>();
            if mode == "shared" {
                for &name in &names {
                    assert!(Arc::ptr_eq(first.clip(name)?, set.clip(name)?));
                }
            } else if mode != "one" {
                assert_eq!(fresh.remaining_samples(), shared.remaining_samples());
            }
            black_box(set);
        }
        times.sort_unstable();
        requests.sort_unstable();
        println!(
            "{mode} p50={} p95={} ns, {} bytes requested",
            times[15], times[29], requests[15]
        );
    }
    Ok(())
}
