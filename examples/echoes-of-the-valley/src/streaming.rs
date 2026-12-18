//! The game's streaming policy. Device pools and permanent scenery are separate.
use sashiko::streaming::{
    StreamMemory, StreamPool, StreamReservation, StreamReserveError, StreamUsage,
};

#[cfg(feature = "capture")]
mod report;
#[cfg(feature = "capture")]
pub use report::Diagnostics;

const KIB: u64 = 1024;
pub const MIB: u64 = 1024 * KIB;
pub const CELLS: usize = 9;
pub const DRAW_IO: usize = 2;
pub const AUDIO_IO: usize = 2;
pub const TAILS: usize = 4;
pub const DRAW: StreamMemory = StreamMemory::new(120 * MIB, 96 * MIB);
pub const AMBIENT_PCM: u64 = 48_000 * 8;
pub const AMBIENT_FILE: u64 = 96_000 + 8;

#[cfg(any(all(windows, feature = "desktop"), feature = "audio-review"))]
pub(crate) fn tile_bytes(
    folder: &std::path::Path,
    kind: &str,
    i: usize,
    magic: [u8; 4],
    size: usize,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use std::io::Read;
    let mut file = std::fs::File::open(folder.join(format!("{kind}-{i:02}.tile")))?;
    if file.metadata()?.len() != size as u64 + 8 {
        return Err("invalid region asset length".into());
    }
    let mut header = [0; 8];
    file.read_exact(&mut header)?;
    if header[..4] != magic || header[4..] != (i as u32).to_le_bytes() {
        return Err("region asset header or address mismatch".into());
    }
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub const AMBIENT: StreamMemory = StreamMemory::new(AMBIENT_PCM + AMBIENT_FILE, 0);
// Height grid, collision tree, navigation, static placements and build scratch.
// See profile_collision_loads. A drawing job can outlive its physics tile;
// charge the whole generation conservatively until its last surface is dropped.
// Round the measured preparation + installation to 1 MiB and leave
// a separate allowance for generated scenery and its collider handles.
pub(crate) const SCENERY_BYTES: usize = 256 * KIB as usize;
pub const COLLISION: StreamMemory = StreamMemory::new(MIB + SCENERY_BYTES as u64, 0);
// A footprint can straddle four adjacent collision cells.
pub const FLOOR: StreamMemory = StreamMemory::new(4 * COLLISION.cpu_bytes, 0);
pub const FLOWER_LIMIT: StreamMemory = StreamMemory::new(14 * MIB, 12 * MIB);
// One active set, one full loader (including cancelled replies), one
// replacement layout, and old snapshots held by drawing, I/O or transfer.
// Rapid restarts share the same ceiling and can be deferred until drained.
const GENERATIONS: u64 = (CELLS * 4 + DRAW_IO + 1) as u64;
const AUDIO_BYTES: u64 = AMBIENT_PCM * (TAILS as u64 + 1) + AMBIENT.cpu_bytes * AUDIO_IO as u64;
pub const LIMIT: StreamMemory = StreamMemory::new(
    DRAW.cpu_bytes + GENERATIONS * COLLISION.cpu_bytes + FLOWER_LIMIT.cpu_bytes + AUDIO_BYTES,
    DRAW.gpu_bytes + FLOWER_LIMIT.gpu_bytes,
);

/// The same ledger survives checkpoint changes, including outstanding work
/// from the previous world. No part of the ledger is written into a save.
#[derive(Clone)]
pub struct Streams {
    pool: StreamPool,
    #[cfg(feature = "capture")]
    pub diagnostics: Diagnostics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Collision,
    Patch,
    Flowers,
    Ambient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Loading,
    Uploading,
    Resident,
    Retiring,
}

/// Move this with the actual payload, including across a cancelled request.
pub struct Lease {
    #[cfg(feature = "capture")]
    trace: std::sync::Mutex<report::Trace>,
    owner: StreamReservation,
}

/// Replies, including failed and cancelled work, own the original reservation.
/// An interrupted read is retried. A missing optional asset uses its normal fallback.
pub enum Loaded<T> {
    Complete(T, Lease),
    #[cfg(feature = "capture")]
    Interrupted(Lease),
}

impl<T> Loaded<T> {
    /// Never publish a stale reply, or cancel a newer request for the same cell.
    pub fn accept<U>(
        self,
        regions: &mut sashiko::streaming::Regions<U>,
        request: sashiko::streaming::Request,
    ) -> Option<(T, Lease)> {
        match self {
            Self::Complete(data, lease) if regions.loading(request) => Some((data, lease)),
            Self::Complete(..) => None,
            #[cfg(feature = "capture")]
            Self::Interrupted(_) => {
                regions.cancel(request);
                None
            }
        }
    }
}

impl Lease {
    /// Only call on an I/O worker. Fault injection never holds up the game or mixer.
    pub fn load<T>(self, read: impl FnOnce() -> T) -> Loaded<T> {
        #[cfg(feature = "capture")]
        if self.trace.lock().unwrap().interrupted() {
            return Loaded::Interrupted(self);
        }
        Loaded::Complete(read(), self)
    }

    pub fn stage(&self, stage: Stage) {
        #[cfg(feature = "capture")]
        self.trace.lock().unwrap().move_to(stage);
        #[cfg(not(feature = "capture"))]
        let _ = stage;
    }

    pub fn retain(&mut self, cost: StreamMemory) {
        self.owner.shrink_to(cost);
        #[cfg(feature = "capture")]
        self.trace.get_mut().unwrap().shrink(cost);
    }
}

impl Default for Streams {
    fn default() -> Self {
        Self::new()
    }
}

impl Streams {
    pub fn new() -> Self {
        Self::with_limit(LIMIT)
    }

    /// Reproduce backpressure below the cost of a full nine-cell scene.
    /// The six-cell camp and its shared models can still finish.
    #[cfg(feature = "capture")]
    pub fn constrained(gpu_bytes: u64) -> Self {
        Self::with_limit(StreamMemory::new(100 * MIB, gpu_bytes))
    }

    fn with_limit(limit: StreamMemory) -> Self {
        Self {
            pool: StreamPool::new(limit),
            #[cfg(feature = "capture")]
            diagnostics: Diagnostics::default(),
        }
    }

    pub fn usage(&self) -> StreamUsage {
        self.pool.usage()
    }

    pub fn request(
        &self,
        kind: Kind,
        memory: StreamMemory,
        file_bytes: u64,
        margin: StreamMemory,
    ) -> Result<Option<Lease>, StreamReserveError> {
        let owner = match self.pool.try_reserve_leaving(memory, margin) {
            Ok(owner) => owner,
            Err(StreamReserveError::Busy) => {
                #[cfg(feature = "capture")]
                self.diagnostics.deferred(kind);
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        #[cfg(not(feature = "capture"))]
        let _ = (kind, file_bytes);
        Ok(Some(Lease {
            owner,
            #[cfg(feature = "capture")]
            trace: self.diagnostics.begin(kind, memory, file_bytes).into(),
        }))
    }

    pub(crate) fn terrain(&self) -> Option<Lease> {
        self.request(Kind::Collision, COLLISION, 0, StreamMemory::ZERO)
            .expect("one collision cell fits the valley budget")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Game, Input};
    use std::time::{Duration, Instant};

    #[cfg(feature = "capture")]
    #[test]
    fn interrupted_reply_does_not_cancel_a_new_visit() {
        use sashiko::streaming::{RegionId, Regions};
        let streams = Streams::new();
        streams.diagnostics.configure(0, true);
        let mut slots = Regions::<Lease>::new(1);
        let cell = RegionId { x: 1, z: 2 };
        let read = || {
            streams
                .request(Kind::Ambient, AMBIENT, AMBIENT_FILE, FLOOR)
                .unwrap()
                .unwrap()
                .load(|| 7u8)
        };
        let old = slots.request(cell).unwrap();
        let interrupted = read();
        slots.cancel(old);
        let next = slots.request(cell).unwrap();
        assert_eq!(streams.usage().reserved, AMBIENT);
        assert!(interrupted.accept(&mut slots, old).is_none());
        assert!(slots.loading(next));
        assert_eq!(streams.usage().reserved, StreamMemory::ZERO);
        let (value, lease) = read().accept(&mut slots, next).unwrap();
        assert_eq!(value, 7);
        lease.stage(Stage::Resident);
        slots.publish(next, 0, || Ok::<_, ()>(lease)).unwrap();
        drop(slots.retire(next).unwrap());
        assert!(streams.diagnostics.balanced());
    }

    #[test]
    fn busy_spawn_retries_the_input_without_advancing_time() {
        let streams = Streams::new();
        let pressure = streams.pool.try_reserve(LIMIT).unwrap();
        let mut game = Game::with_streams(Default::default(), streams.clone());
        let input = Input {
            look: [0.25, 0.],
            ..Default::default()
        };
        for _ in 0..4 {
            assert!(!game.tick(input));
        }
        assert_eq!((game.clock, game.yaw, game.world.published), (0, 0., 0));
        assert_eq!(game.traveller.tick(), 0);
        assert!(streams.usage().deferred > 0);
        drop(pressure);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !game.tick(input) {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!((game.clock, game.yaw), (1, 0.25));
        assert_eq!(game.traveller.tick(), 1);
        assert!(game.world.ready(game.player));
    }

    #[test]
    fn four_cells_at_a_corner_beat_speculative_neighbours() {
        let streams = Streams::with_limit(FLOOR);
        let mut world = crate::valley::Valley::with_streams(streams.clone());
        let p = crate::valley::at([50., 50.]);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !world.ready(p) {
            world.update(p, 0);
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(world.published, 4);
        assert!(world.update(p, 1));
        assert_eq!(streams.usage().reserved, FLOOR);
    }

    #[test]
    fn a_new_world_cannot_reuse_a_surface_kept_by_an_old_drawing() {
        let streams = Streams::new();
        let mut game = Game::with_streams(Default::default(), streams.clone());
        let deadline = Instant::now() + Duration::from_secs(5);
        while game.world.published < 6 {
            game.world.update(game.player, 0);
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        let surface = game
            .world
            .surface(crate::valley::id(game.player))
            .unwrap()
            .clone();
        drop(game);
        assert_eq!(streams.usage().reserved, COLLISION);
        let replacement = Game::with_streams(Default::default(), streams.clone());
        let charged = streams.usage().reserved.cpu_bytes;
        assert!(charged > COLLISION.cpu_bytes);
        drop(surface);
        assert_eq!(
            streams.usage().reserved.cpu_bytes,
            charged - COLLISION.cpu_bytes
        );
        drop(replacement);
        while streams.usage().reserved != StreamMemory::ZERO {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    }
}
