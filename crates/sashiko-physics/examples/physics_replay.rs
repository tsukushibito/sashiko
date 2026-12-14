//! Execute the exact same replay on each target, including wasm32-unknown-unknown.
#[path = "../fixtures/replay.rs"]
mod fixture;

fn main() {
    let states = fixture::replay(None);
    println!(
        "ticks={} digest={:016x}",
        states.len(),
        fixture::digest(&states)
    );
    for (tick, value) in states.into_iter().enumerate() {
        println!("{} {value:016x}", tick + 1);
    }
}

#[cfg(target_arch = "wasm32")]
// SAFETY: The standalone example owns this unique export. Its result points
// to a fixed, read-only array that lives for the duration of the instance.
#[unsafe(no_mangle)]
pub extern "C" fn sashiko_replay_ticks() -> *const u64 {
    static TICKS: std::sync::OnceLock<[u64; fixture::TICKS]> = std::sync::OnceLock::new();
    TICKS.get_or_init(|| fixture::replay(None)).as_ptr()
}
