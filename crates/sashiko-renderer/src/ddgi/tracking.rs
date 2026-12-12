use super::{DdgiVolume, volume::FRAME_BYTES};
use crate::core::graph::GraphError;

/// Geometry and update budgets for a camera-following near volume and optional
/// coarser far volume. Each level owns a persistent set of probe slots.
#[derive(Clone, Copy, Debug)]
pub struct DdgiTracking {
    pub(crate) near: DdgiVolume,
    pub(crate) far: Option<DdgiVolume>,
    pub(crate) budgets: [u32; 2],
    pub(crate) relocate: bool,
    pub(super) variability: Option<f32>,
    pub(super) adgi: bool,
    pub(super) regional: bool,
    pub(super) sdf_reference: bool,
    pub(super) rough_reflections: bool,
    pub(super) chain_samples: u32,
}

impl DdgiTracking {
    /// Both grids are centered on the supplied near volume at the reference
    /// camera position. A far level has the same counts and an integer scale.
    pub fn new(
        near: DdgiVolume,
        near_budget: u32,
        far: Option<(u32, u32)>,
        relocate: bool,
    ) -> Result<Self, GraphError> {
        let count = near.probe_count();
        let (scale, far_budget) = far.unwrap_or((1, 0));
        if !(1..=count).contains(&near_budget)
            || far.is_some()
                && (!(2..=16).contains(&scale)
                    || !(1..=count).contains(&far_budget)
                    || near.counts.contains(&2)
                    || count > 32767)
        {
            return Err(GraphError::invalid_input(
                "invalid DDGI cascade scale or probe budget",
            ));
        }
        let far = if far.is_some() {
            let mut v = near;
            for i in 0..3 {
                v.origin_bias[i] -=
                    0.5 * (scale - 1) as f32 * near.step_limit[i] * (near.counts[i] - 1) as f32;
            }
            v.step_limit = v.step_limit.map(|n| n * scale as f32);
            v.origin_bias[3] *= scale as f32;
            if !(v.step_limit[3] * v.step_limit[3]).is_normal() {
                return Err(GraphError::invalid_input("unrepresentable DDGI far level"));
            }
            Some(v)
        } else {
            None
        };
        Ok(Self {
            near,
            far,
            budgets: [near_budget, far_budget],
            relocate,
            variability: None,
            adgi: false,
            regional: false,
            sdf_reference: false,
            rough_reflections: false,
            chain_samples: 16,
        })
    }
    /// Enable per-level sleep once all placed probes have been observed and
    /// their mean irradiance coefficient of variation meets the threshold.
    pub fn with_variability(mut self, threshold: f32) -> Result<Self, GraphError> {
        if !(0.0..=1.0).contains(&threshold) {
            return Err(GraphError::invalid_input("DDGI variability threshold"));
        }
        if self.regional {
            return Err(GraphError::invalid_input(
                "regional DDGI requires continuous observation",
            ));
        }
        self.variability = Some(threshold);
        Ok(self)
    }
    /// Use floating-point directional caches and static/dynamic Markov chains. Each
    /// level's update budget sets its number of static chains. Actual ray counts
    /// also depend on scene changes and shadow tests. May be combined with sleep.
    pub fn with_adaptive_sampling(mut self) -> Self {
        self.regional = false;
        self.rough_reflections = false;
        self.adgi = true;
        self
    }
    /// Select guided DDGI with directional RGB history and regional change detection.
    /// A coherent change raises the new-observation weight, with a quadratic
    /// release over two seconds. At full level budgets, probes
    /// can refresh lighting while retaining stable classification and distance
    /// history. Smaller budgets retain their CPU rotation. Software tracing
    /// defaults to staggered observations and one 56-ray lighting batch.
    /// This replaces ADGI or sleep.
    pub fn with_regional_history(mut self) -> Self {
        self.regional = true;
        self.adgi = false;
        self.variability = None;
        self
    }
    /// Match the hardware update schedule when using regional SDF tracing,
    /// including 112-ray bursts. This trades frame time for temporal accuracy.
    /// Choose before preparing the placement and initializing history.
    pub fn with_sdf_reference_schedule(mut self) -> Self {
        self.sdf_reference = true;
        self
    }
    /// Select regional history and cache directional radiance for rough
    /// indirect reflections. Reuses the same rays and persistent buffers.
    /// Allocate the publication image using the resulting image_extent().
    pub fn with_rough_reflections(self) -> Self {
        let mut config = self.with_regional_history();
        config.rough_reflections = true;
        config
    }
    /// Set the number of post-burn-in samples per ADGI chain per frame.
    /// Dynamic samples request groups of deterministic rays, so this is not a ray count.
    pub fn with_adaptive_chain_samples(mut self, samples: u32) -> Result<Self, GraphError> {
        if !(1..=256).contains(&samples) {
            return Err(GraphError::invalid_input("ADGI samples per chain"));
        }
        self.chain_samples = samples;
        Ok(self.with_adaptive_sampling())
    }
    pub(super) fn observes(self) -> bool {
        self.variability.is_some() || self.adgi || self.regional
    }
    /// Persistent zero-initialized storage owned by this tracked atlas.
    pub fn convergence_bytes(self) -> u64 {
        if self.regional {
            // Four level-header vec4s and one RegionalProbe record per physical slot.
            16 * (4 + 250 * u64::from(self.probes()))
        } else if self.observes() {
            4 * (384
                + 3 * u64::from(self.probes())
                + if self.adgi {
                    1106 * u64::from(self.probes()) + 4 * u64::from(self.updates())
                } else {
                    0
                })
        } else {
            0
        }
    }
    pub fn probes(self) -> u32 {
        self.near.probe_count() * (1 + u32::from(self.far.is_some()))
    }
    pub fn updates(self) -> u32 {
        self.budgets.iter().sum()
    }
    pub fn ray_bytes(self) -> u64 {
        if self.adgi {
            // The common buffer bundle requires a nonempty range. ADGI stores
            // samples in the directional caches during tracing.
            4
        } else {
            let rays = u64::from(self.updates()) * super::volume::RAYS_PER_PROBE * 32;
            if self.regional {
                // Before tracing, the selector borrows one uvec2 per physical slot.
                rays.max(self.selection_bytes())
            } else {
                rays
            }
        }
    }
    pub(super) fn selection_bytes(self) -> u64 {
        8 * u64::from(self.probes())
    }
    pub fn atlas_bytes(self) -> u64 {
        u64::from(self.probes()) * u64::from(super::volume::PROBE_TEXELS) * 16
    }
    pub fn frame_bytes(self) -> u64 {
        FRAME_BYTES as u64
            + 4 * u64::from(self.probes() + self.updates())
            + if self.observes() { 177 * 4 } else { 0 }
    }
    pub fn image_extent(self) -> [u32; 2] {
        let [width, mut height] =
            super::volume::image_extent(self.probes(), 1 + u32::from(self.far.is_some()));
        if self.rough_reflections {
            // Aligned 8x8 radiance tiles with a one-texel folded border.
            height += 10 * self.probes().div_ceil(width / 10);
        }
        [width, height]
    }
}

#[derive(Clone, Copy)]
pub struct DdgiCamera {
    /// Positions are absolute world coordinates. Supply the previous accepted
    /// update's anchor, including when retrying after a rejected submission.
    pub previous: [f32; 3],
    pub current: [f32; 3],
}

fn anchor(volume: DdgiVolume, camera: [f32; 3]) -> Result<[i32; 3], GraphError> {
    let mut result = [0; 3];
    for i in 0..3 {
        let step = f64::from(volume.step_limit[i]);
        let center =
            f64::from(volume.origin_bias[i]) + 0.5 * step * f64::from(volume.counts[i] - 1);
        let cell = ((f64::from(camera[i]) - center) / step).round();
        let first = (f64::from(volume.origin_bias[i]) + cell * step) as f32;
        let last = first + volume.step_limit[i] * (volume.counts[i] - 1) as f32;
        if !(-4194304.0..=4194304.0).contains(&cell)
            || !last.is_finite()
            || first - volume.origin_bias[3] >= first
            || last + volume.origin_bias[3] <= last
        {
            return Err(GraphError::invalid_input(
                "unrepresentable DDGI camera anchor",
            ));
        }
        result[i] = cell as i32;
    }
    Ok(result)
}

/// First words describe physical slots (bit 31: reset, low bits: ray lane + 1).
/// Following words map compact ray lanes back to physical slots. Both maps are
/// built in preallocated upload storage. No state advances on record or retry.
pub(super) fn schedule(
    config: DdgiTracking,
    camera: DdgiCamera,
    frame: u32,
    data: &mut [[u8; 4]],
) -> Result<(), GraphError> {
    let (header, maps) = data.split_at_mut(FRAME_BYTES / 4);
    let (slots, lanes) = maps.split_at_mut(config.probes() as usize);
    // Frame, near origin, far origin/step, and near/far ring origins.
    header[1] = u32::from(config.relocate).to_le_bytes();
    header[3] = (1 + u32::from(config.far.is_some())).to_le_bytes();
    let mut row = |word: usize, value: [u32; 4]| {
        for (i, v) in value.into_iter().enumerate() {
            header[word + i] = v.to_le_bytes();
        }
    };
    let mut lane_base = 0;
    for (level, volume) in [Some(config.near), config.far]
        .into_iter()
        .flatten()
        .enumerate()
    {
        let current = anchor(volume, camera.current)?;
        let previous = anchor(volume, camera.previous)?;
        let mut origin = volume.origin_bias;
        let ring: [u32; 3] = std::array::from_fn(|i| {
            origin[i] = (f64::from(origin[i])
                + f64::from(current[i]) * f64::from(volume.step_limit[i]))
                as f32;
            current[i].rem_euclid(volume.counts[i] as i32) as u32
        });
        const EXTENSION: usize = FRAME_BYTES / 4 - 16;
        row(
            if level == 0 { 4 } else { EXTENSION },
            origin.map(f32::to_bits),
        );
        if level == 1 {
            row(EXTENSION + 4, volume.step_limit.map(f32::to_bits));
        }
        let n = volume.probe_count() as usize;
        let budget = config.budgets[level] as usize;
        // Never phase-filter a sparse CPU schedule: the two cycles could
        // permanently exclude some slots. Each cascade decides independently.
        let stagger = u32::from(config.regional && budget == n);
        row(
            EXTENSION + 8 + 4 * level,
            [ring[0], ring[1], ring[2], stagger],
        );
        let base = level * n;
        let local = &mut slots[base..base + n];
        let fair = budget.div_ceil(2);
        let first = (u64::from(frame) * fair as u64 % n as u64) as usize;
        if frame != 0 && current == previous {
            // Without newly exposed cells both halves of the budget are the
            // same circular run. Split at the wrap so both maps are linear.
            let head = budget.min(n - first);
            let tail = budget - head;
            if budget < n {
                local[tail..first].fill([0; 4]);
                local[first + head..].fill([0; 4]);
            }
            for (offset, start, count) in [(0, first, head), (head, 0, tail)] {
                let lane = lane_base + offset;
                let ids = &mut lanes[lane..lane + count];
                for (i, word) in local[start..start + count].iter_mut().enumerate() {
                    *word = ((lane + i + 1) as u32).to_le_bytes();
                }
                for (i, word) in ids.iter_mut().enumerate() {
                    *word = ((base + start + i) as u32).to_le_bytes();
                }
            }
            lane_base += budget;
            continue;
        }
        local.fill([0; 4]);
        for (p, word) in local.iter_mut().enumerate() {
            let mut pos = p as u32;
            let mut fresh = frame == 0;
            for i in 0..3 {
                let size = volume.counts[i];
                let coord = (pos % size + size - ring[i]) % size;
                let before = current[i] - previous[i] + coord as i32;
                fresh |= !(0..size as i32).contains(&before);
                pos /= size;
            }
            if fresh {
                *word = 0x8000_0000u32.to_le_bytes();
            }
        }
        // Guaranteed round-robin progress even during continuous scrolling.
        // Use remaining lanes for newly exposed cells, then ordinary updates.
        let mut used = 0;
        let mut assign = |p: usize, word: &mut [u8; 4]| {
            let lane = lane_base + used;
            *word = (u32::from_le_bytes(*word) | (lane + 1) as u32).to_le_bytes();
            lanes[lane] = ((base + p) as u32).to_le_bytes();
            used += 1;
        };
        for j in 0..fair {
            let p = (first + j) % n;
            assign(p, &mut local[p]);
        }
        let mut left = budget - fair;
        if current != previous {
            for (p, word) in local.iter_mut().enumerate() {
                if left == 0 {
                    break;
                }
                if u32::from_le_bytes(*word) == 0x8000_0000 {
                    assign(p, word);
                    left -= 1;
                }
            }
        }
        for j in fair..n {
            if left == 0 {
                break;
            }
            let p = (first + j) % n;
            if u32::from_le_bytes(local[p]) & 0x7fff_ffff == 0 {
                assign(p, &mut local[p]);
                left -= 1;
            }
        }
        lane_base += budget;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflection_tiles_cross_a_publication_row_without_growing_history() {
        // 210 probes, 204 complete 10x10 tiles per row.
        let grid = DdgiVolume::new([-1.; 3], [1.; 3], [5, 7, 3]).unwrap();
        let layout = DdgiTracking::new(grid, 8, Some((2, 4)), true).unwrap();
        let diffuse = layout.with_regional_history();
        let glossy = layout.with_rough_reflections();
        let [w, h] = diffuse.image_extent();
        assert_eq!(glossy.image_extent(), [w, h + 20]);
        assert_eq!(glossy.atlas_bytes(), diffuse.atlas_bytes());
        assert_eq!(glossy.convergence_bytes(), diffuse.convergence_bytes());
        assert_eq!(glossy.ray_bytes(), diffuse.ray_bytes());
        assert_eq!(glossy.with_adaptive_sampling().image_extent(), [w, h]);
    }

    #[test]
    fn stationary_schedule_wraps_both_levels_and_replaces_stale_entries() {
        let grid = DdgiVolume::new([-1.; 3], [1.; 3], [3; 3]).unwrap();
        let n = grid.probe_count();
        for budget in 1..=n {
            let layout = DdgiTracking::new(grid, budget, Some((2, n + 1 - budget)), true)
                .unwrap()
                .with_regional_history();
            let camera = DdgiCamera {
                current: [1., -1., 2.],
                previous: [1., -1., 2.],
            };
            let mut data = vec![[0xff; 4]; layout.frame_bytes() as usize / 4];
            for frame in (0..=n).chain([u32::MAX]) {
                schedule(layout, camera, frame, &mut data).unwrap();
                let maps = &data[FRAME_BYTES / 4..];
                let (slots, lanes) = maps.split_at(layout.probes() as usize);
                let mut expected = vec![u32::from(frame == 0) << 31; slots.len()];
                let mut lane = 0;
                let rings = data[..FRAME_BYTES / 4].last_chunk::<8>().unwrap();
                for (level, count) in layout.budgets.into_iter().enumerate() {
                    // The other cascade may be full even when this one is sparse.
                    assert_eq!(
                        u32::from_le_bytes(rings[4 * level + 3]),
                        u32::from(count == n)
                    );
                    let first = u64::from(frame) * u64::from(count.div_ceil(2));
                    for j in 0..count {
                        let slot =
                            level as u32 * n + ((first + u64::from(j)) % u64::from(n)) as u32;
                        assert_eq!(u32::from_le_bytes(lanes[lane]), slot);
                        expected[slot as usize] |= lane as u32 + 1;
                        lane += 1;
                    }
                }
                assert!(slots.iter().copied().map(u32::from_le_bytes).eq(expected));
                assert!(lanes[lane..].iter().all(|word| *word == [0xff; 4]));
            }
        }
    }

    #[test]
    fn regional_scratch_covers_unselected_slots_even_at_minimum_ray_budget() {
        let grid = DdgiVolume::new([-1.; 3], [1.; 3], [15; 3]).unwrap();
        let layout = DdgiTracking::new(grid, 1, Some((2, 1)), false).unwrap();
        let regional = layout.with_regional_history();
        assert_eq!(regional.ray_bytes(), 8 * u64::from(layout.probes()));
        assert!(regional.ray_bytes() > layout.ray_bytes());
    }

    #[test]
    fn adaptive_histories_fit_each_configuration_and_reject_invalid_thresholds() {
        let grid = DdgiVolume::new([-1.; 3], [1.; 3], [4; 3]).unwrap();
        let baseline = DdgiTracking::new(grid, 8, Some((2, 4)), true).unwrap();
        assert_eq!(baseline.convergence_bytes(), 0);
        let variable = baseline.with_variability(0.05).unwrap();
        let adaptive = baseline.with_adaptive_sampling();
        let both = adaptive.with_variability(0.05).unwrap();
        let regional = both.with_regional_history();
        assert!(regional.with_variability(0.05).is_err());
        assert_eq!(regional.atlas_bytes(), baseline.atlas_bytes());
        assert_eq!(regional.frame_bytes(), variable.frame_bytes());
        assert_eq!(regional.ray_bytes(), baseline.ray_bytes());
        assert!(regional.convergence_bytes() > variable.convergence_bytes());
        assert_eq!(
            regional.with_adaptive_sampling().convergence_bytes(),
            adaptive.convergence_bytes()
        );
        assert!(both.ray_bytes() < baseline.ray_bytes());
        assert!(adaptive.with_adaptive_chain_samples(0).is_err());
        assert!(adaptive.with_adaptive_chain_samples(257).is_err());
        assert_eq!(adaptive.convergence_bytes(), both.convergence_bytes());
        assert!(both.convergence_bytes() > variable.convergence_bytes());
        assert_eq!(both.frame_bytes(), variable.frame_bytes());
        for threshold in [-0.01, 1.01, f32::INFINITY, f32::NAN] {
            assert!(baseline.with_variability(threshold).is_err());
        }
    }

    #[test]
    fn diagonal_scroll_preserves_world_cells_and_schedules_both_levels() {
        let near = DdgiVolume::new([-1.; 3], [1.; 3], [5; 3]).unwrap();
        let layout = DdgiTracking::new(near, 17, Some((2, 5)), true).unwrap();
        let step = near.step_limit[0];
        let camera = DdgiCamera {
            previous: [0.; 3],
            current: [step, -2. * step, 3. * step],
        };
        let mut data = vec![[0; 4]; layout.frame_bytes() as usize / 4];
        schedule(layout, camera, 9, &mut data).unwrap();
        let snapshot = data.clone();
        schedule(layout, camera, 9, &mut data).unwrap();
        assert_eq!(data, snapshot);
        let maps = &data[FRAME_BYTES / 4..];
        let word = |i: usize| u32::from_le_bytes(maps[i]);
        let changed = (0..125).filter(|&i| word(i) >> 31 != 0).count();
        assert_eq!(changed, 125 - 4 * 3 * 2);
        for lane in 0..22 {
            let physical = word(250 + lane) as usize;
            assert_eq!(physical >= 125, lane >= 17);
            assert_eq!((word(physical) & 0x7fff_ffff) as usize, lane + 1);
        }
        let mut seen = [false; 250];
        for frame in 1..=42 {
            schedule(layout, camera, frame, &mut data).unwrap();
            for p in data[FRAME_BYTES / 4 + 250..].iter() {
                seen[u32::from_le_bytes(*p) as usize] = true;
            }
        }
        assert!(seen.into_iter().all(|v| v));
        let invalid = DdgiCamera {
            current: [f32::NAN; 3],
            ..camera
        };
        assert!(schedule(layout, invalid, 2, &mut data).is_err());
    }
}
