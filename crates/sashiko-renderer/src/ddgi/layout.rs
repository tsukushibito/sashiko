//! Buffer footprints and the tracked observation key. GLSL shares the word
//! offsets and strides in layout.glsl. Byte counts include unselected slots.
use super::{DdgiObservation, DdgiTracking};
use crate::core::graph::GraphError;

include!(concat!(env!("OUT_DIR"), "/ddgi_layout.rs"));

const WORD: u64 = 4;
const VEC4: u64 = 4 * WORD;
const RAY_BYTES: u64 = 2 * VEC4;
const REGIONAL_HEADER: u64 = 4 * VEC4; // detector[2], clockState[2]
// Two guide arrays, per-direction history, signal and schedule.
const REGIONAL_RECORD: u64 =
    (2 * REGIONAL_GUIDE_VECTORS + REGIONAL_HISTORY_VECTORS + 2) as u64 * VEC4;
// ADGI stores an 8x8 irradiance cache, 16x16 distances and eight feedback directions.
const ADGI_WORDS: u64 = (LIGHT_CACHE_BASE + 64 * LIGHT_STRIDE + 256 * DEPTH_STRIDE + 8) as u64;

// Offsets within Frame, in words. The final four vec4s are written by the
// camera schedule. Publication and receiver sampling only read this prefix.
pub(super) const NEAR_ORIGIN: usize = 4;
const SKY: usize = 16;
const SUN: usize = SKY + 4 + MAX_PANELS * 16;
pub(super) const FAR_ORIGIN: usize = SUN + 8;
pub(super) const FRAME_BYTES: usize = (FAR_ORIGIN + 16) * 4;

// The observation key retains the original ABI. Directional lighting was
// appended after the sampling fields. Keep the intervening reserved words.
const NEAR_KEY: usize = SUN - SKY;
const FAR_KEY: usize = NEAR_KEY + 4;
const SUN_KEY: usize = 166;
const _: () = assert!(TAIL_WORDS == KEY_WORDS + 1 && FAR_KEY + 7 == VIEW);

pub(super) fn atlas_bytes(probes: u32) -> u64 {
    u64::from(probes) * PROBE_TEXELS as u64 * VEC4
}

pub(super) fn ray_bytes(updates: u32, stride: usize) -> u64 {
    u64::from(updates) * stride as u64 * RAY_BYTES
}

impl DdgiTracking {
    /// Persistent zero-initialized storage owned by this tracked atlas.
    pub fn convergence_bytes(self) -> u64 {
        let n = u64::from(self.probes());
        if self.regional() {
            return REGIONAL_HEADER + REGIONAL_RECORD * n;
        }
        if !self.observes() {
            return 0;
        }
        let words = 2 * CONTROL_WORDS as u64 + OBSERVATION_WORDS as u64 * n;
        let cache = if self.adaptive() {
            ADGI_WORDS * n + CHAIN_WORDS as u64 * u64::from(self.updates())
        } else {
            0
        };
        (words + cache) * WORD
    }

    /// Capacity for hardware tracing, also sufficient before Auto selects a
    /// route. PreparedDdgi::ray_bytes gives the exact selected footprint.
    pub fn ray_bytes(self) -> u64 {
        self.ray_storage(false)
    }

    pub(super) fn ray_storage(self, sdf: bool) -> u64 {
        if self.adaptive() {
            // ADGI stores observations in its directional caches. The common
            // buffer bundle still needs a nonempty range.
            return WORD;
        }
        let stride = if sdf && self.regional() {
            SDF_REGIONAL_RAYS
        } else {
            RAYS_PER_PROBE
        };
        let bytes = ray_bytes(self.updates(), stride);
        if self.regional() {
            bytes.max(self.selection_bytes())
        } else {
            bytes
        }
    }

    pub(super) fn selection_bytes(self) -> u64 {
        // One uvec2 per physical slot, reused for rays after selection.
        2 * WORD * u64::from(self.probes())
    }

    pub fn atlas_bytes(self) -> u64 {
        atlas_bytes(self.probes())
    }

    pub fn frame_bytes(self) -> u64 {
        let maps = u64::from(self.probes() + self.updates());
        let tail = if self.observes() {
            TAIL_WORDS as u64
        } else {
            0
        };
        FRAME_BYTES as u64 + WORD * (maps + tail)
    }
}

// Exact equality avoids missed wakeups caused by hash collisions. Elapsed
// time is recorded in the key but excluded from the variability comparison.
pub(super) fn write_observation(
    data: &mut [[u8; 4]],
    config: DdgiTracking,
    obs: DdgiObservation,
) -> Result<(), GraphError> {
    if !obs.delta_seconds.is_finite() || obs.delta_seconds <= 0. {
        return Err(GraphError::invalid_input("DDGI time step"));
    }
    let (frame, key) = data.split_at_mut(data.len() - TAIL_WORDS);
    key[..NEAR_KEY].copy_from_slice(&frame[SKY..SUN]);
    key[NEAR_KEY..FAR_KEY].copy_from_slice(&frame[NEAR_ORIGIN..NEAR_ORIGIN + 4]);
    key[FAR_KEY..FAR_KEY + 4].copy_from_slice(&frame[FAR_ORIGIN..FAR_ORIGIN + 4]);
    // Seed, panel count and caller-supplied scene generation.
    key[FAR_KEY + 4..VIEW].copy_from_slice(&[
        frame[2],
        frame[15],
        obs.scene_revision.to_le_bytes(),
    ]);
    for (dst, &value) in key[VIEW..VIEW + 16]
        .iter_mut()
        .zip(obs.view_projection.as_flattened())
    {
        if !value.is_finite() {
            return Err(GraphError::invalid_input("DDGI view projection"));
        }
        *dst = value.to_le_bytes();
    }
    key[NEAR_BUDGET] = config.budgets[0].to_le_bytes();
    key[UPDATE_COUNT] = config.updates().to_le_bytes();
    key[ADAPTIVE] = u32::from(config.adaptive()).to_le_bytes();
    key[DELTA_SECONDS] = obs.delta_seconds.to_le_bytes();
    if config.adaptive() {
        key[CHAIN_SAMPLES] = config.chain_samples.to_le_bytes();
    }
    key[SUN_KEY..SUN_KEY + 8].copy_from_slice(&frame[SUN..FAR_ORIGIN]);
    key[KEY_WORDS] = config.variability().unwrap_or(-1.).to_le_bytes();
    Ok(())
}
