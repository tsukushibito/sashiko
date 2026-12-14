//! Execute the exact same replay on each target, including wasm32-unknown-unknown.
#[path = "../fixtures/replay.rs"]
mod fixture;

fn main() {
    let states = fixture::replay(None, |world| {
        if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--resume")) {
            use std::io::Read;
            let mut snapshot = vec![0; world.snapshot_size()];
            std::io::stdin().read_exact(&mut snapshot).unwrap();
            let expected = world.state_hash();
            world.restore_bytes(&snapshot, &[]).unwrap();
            assert_eq!(world.state_hash(), expected, "checkpoint mismatch");
        }
    });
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
mod transfer {
    use super::fixture;
    use std::sync::OnceLock;
    struct Replay {
        ticks: [u64; fixture::TICKS],
        checkpoint: Vec<u8>,
    }
    fn run() -> &'static Replay {
        static RESULT: OnceLock<Replay> = OnceLock::new();
        RESULT.get_or_init(|| {
            let mut checkpoint = Vec::new();
            let ticks = fixture::replay(None, |world| {
                checkpoint.resize(world.snapshot_size(), 0);
                world.write_snapshot(&mut checkpoint).unwrap();
            });
            Replay { ticks, checkpoint }
        })
    }

    // SAFETY: The standalone example owns these unique export names. Both
    // regions are read-only and live for the duration of the Wasm instance.
    #[unsafe(no_mangle)]
    pub extern "C" fn sashiko_replay_ticks() -> *const u64 {
        run().ticks.as_ptr()
    }

    // SAFETY: See sashiko_replay_ticks.
    #[unsafe(no_mangle)]
    pub extern "C" fn sashiko_replay_checkpoint() -> *const u8 {
        run().checkpoint.as_ptr()
    }

    // SAFETY: See sashiko_replay_ticks.
    #[unsafe(no_mangle)]
    pub extern "C" fn sashiko_replay_checkpoint_size() -> usize {
        run().checkpoint.len()
    }
}
