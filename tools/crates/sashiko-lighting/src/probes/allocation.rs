use super::{BakeScene, Cell, Lighting, ProbeSettings, Vec3, coords};
use rayon::prelude::*;
use sashiko_renderer_pbr::pbr::ReflectionProbes;
use std::collections::{BinaryHeap, HashSet};

/// Offline caps on encoded probe data and GPU payload at peak atlas residency.
#[derive(Clone, Copy, Debug)]
pub struct ProbeBudget {
    pub stored_bytes: u64,
    pub resident_bytes: u64,
}

impl Default for ProbeBudget {
    fn default() -> Self {
        Self {
            stored_bytes: 32 << 20,
            resident_bytes: 64 << 20,
        }
    }
}

impl ProbeBudget {
    /// Digest, box, blend distance and up to eight world-space receiver points in JSON.
    pub const CAPTURE_RECORD_BYTES: usize = 1024;

    /// Two complete images can coexist during a change of the resident set.
    pub fn reflection_residency(count: usize, slots: usize) -> u64 {
        let images = if count > slots { 2 } else { 1 };
        images
            * (ReflectionProbes::WIDTH * (2 + ReflectionProbes::SCENARIO_ROWS * slots) * 16) as u64
            + ReflectionProbes::METADATA_BYTES as u64
    }
    pub fn resident_slots(self, count: usize, diffuse: u64) -> Option<usize> {
        (1..=count.min(ReflectionProbes::MAX_COUNT))
            .rev()
            .find(|&n| {
                diffuse.saturating_add(Self::reflection_residency(count, n)) <= self.resident_bytes
            })
    }
}

#[derive(Clone, Copy)]
struct Usage {
    stored: u64,
    resident: u64,
}

fn usage(budget: ProbeBudget, texels: usize, captures: usize) -> Option<Usage> {
    if texels > 256 * 16384 {
        return None;
    }
    let diffuse = (if texels > 256 {
        texels.next_multiple_of(256)
    } else {
        texels
    }) as u64
        * 16;
    let slots = budget.resident_slots(captures, diffuse)?;
    // Reserve space for the bounded receiver samples and box metadata, including
    // room for their longest serialized spelling. The cooker checks the encoded catalog too.
    let stored = 8
        + texels as u64 * 16
        + 96
        + captures as u64
            * (ReflectionProbes::CAPTURE_BYTES as u64 + ProbeBudget::CAPTURE_RECORD_BYTES as u64);
    (stored <= budget.stored_bytes).then_some(Usage {
        stored,
        resident: diffuse + ProbeBudget::reflection_residency(captures, slots),
    })
}

fn marginal(gain: f64, old: Usage, new: Usage, cap: ProbeBudget) -> f64 {
    let stored = new.stored.saturating_sub(old.stored) as f64
        / (cap.stored_bytes - old.stored).max(1) as f64;
    let resident = new.resident.saturating_sub(old.resident) as f64
        / (cap.resident_bytes - old.resident).max(1) as f64;
    gain / stored.max(resident).max(f64::EPSILON)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn plan<const N: usize>(
    scene: &BakeScene,
    lights: &[Lighting; N],
    settings: ProbeSettings,
    receivers: &[bool],
    origin: Vec3,
    length: f32,
    budget: ProbeBudget,
    gains: &[f64],
) -> Result<(HashSet<Cell>, usize), Box<dyn std::error::Error>> {
    let span = 1u32 << settings.max_depth;
    let scale = length / span as f32;
    let root = Cell {
        origin: [0; 3],
        span,
    };
    let stride = 2 + settings.sh_order.coefficient_count() * N;
    let mut texels = 2 + N.max(2) + 3 + 8 * stride;
    let mut count = 1;
    let mut used = usage(budget, texels, count).ok_or_else(|| {
        let minimum_stored = 8 + texels * 16 + 96 + ReflectionProbes::CAPTURE_BYTES + ProbeBudget::CAPTURE_RECORD_BYTES;
        let minimum_resident = texels as u64 * 16 + ProbeBudget::reflection_residency(1, 1);
        format!("minimum probe layout needs {minimum_stored} stored bytes (including catalog reserve) and {minimum_resident} resident bytes")
    })?;
    // Establish broad reflection coverage before competing for the last bytes.
    // Reserve up to half the storage for the prefix that accounts for most
    // of the measured improvement. Remaining detail competes per marginal cost.
    let coverage = gains.iter().sum::<f64>() * 0.85;
    let mut covered = gains[0];
    while covered < coverage && count < gains.len() {
        let Some(next) = usage(budget, texels, count + 1) else {
            break;
        };
        if next.stored > budget.stored_bytes / 2 {
            break;
        }
        covered += gains[count];
        count += 1;
        used = next;
    }
    let mut splits = HashSet::new();
    let mut corners: HashSet<_> = (0..8).map(|i| coords(root.origin, span, i)).collect();
    let score = |cell: Cell, fields: &super::refinement::PilotFields| {
        let size = cell.span as f32 * scale;
        let lo = std::array::from_fn(|a| origin[a] + scale * cell.origin[a] as f32);
        if cell.span <= 1 || size <= settings.spacing || !scene.intersects_geometry(lo, size) {
            return 0.;
        }
        let gain = if size > 8. * settings.spacing.max(scale) {
            1.
        } else {
            scene.probe_cell_gain(
                lo,
                size,
                lights,
                receivers,
                cell.span == 2 || size * 0.5 <= settings.spacing,
                settings.sh_order,
                Some(fields),
            )
        };
        gain * f64::from(size / length).powi(2)
    };
    let mut queue = BinaryHeap::new();
    // Score a frontier in parallel. Commit splits in descending measured gain
    // and enqueue newly exposed children for the next scoring batch.
    let mut pending = vec![root];
    loop {
        if !pending.is_empty() && (pending.len() >= 128 || queue.is_empty()) {
            let fields = Default::default();
            let scores: Vec<_> = pending
                .par_iter()
                .map(|&cell| score(cell, &fields))
                .collect();
            for (cell, gain) in pending.drain(..).zip(scores) {
                if gain > 0. {
                    queue.push((gain.to_bits(), cell));
                }
            }
        }
        let reflection = gains.get(count).and_then(|&g| {
            usage(budget, texels, count + 1).map(|u| (marginal(g, used, u, budget), u))
        });
        let split = queue.peek().copied().and_then(|(g, c)| {
            let half = c.span / 2;
            let keys: [_; 27] = std::array::from_fn(|i| {
                [
                    c.origin[0] + (i % 3) as u32 * half,
                    c.origin[1] + (i / 3 % 3) as u32 * half,
                    c.origin[2] + (i / 9) as u32 * half,
                ]
            });
            let next = texels + 24 + keys.iter().filter(|k| !corners.contains(*k)).count() * stride;
            usage(budget, next, count)
                .map(|u| (marginal(f64::from_bits(g), used, u, budget), keys, next, u))
        });
        if let Some((rank, u)) = reflection
            && rank > split.as_ref().map_or(0., |v| v.0)
        {
            count += 1;
            used = u;
            continue;
        }
        let Some((_, cell)) = queue.pop() else { break };
        let Some((_, keys, next, u)) = split else {
            continue;
        };
        texels = next;
        used = u;
        corners.extend(keys);
        splits.insert(cell);
        for i in 0..8 {
            let half = cell.span / 2;
            pending.push(Cell {
                origin: coords(cell.origin, half, i),
                span: half,
            });
        }
    }
    Ok((splits, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_include_padded_diffuse_rows_and_both_streaming_images() {
        let texels = 257;
        let diffuse = 512 * 16;
        let one = ProbeBudget::reflection_residency(1, 1);
        let atlas = one - ReflectionProbes::METADATA_BYTES as u64;
        let peak = diffuse + one + atlas;
        let cap = ProbeBudget {
            stored_bytes: u64::MAX,
            resident_bytes: peak,
        };
        assert_eq!(cap.resident_slots(3, diffuse), Some(1));
        let used = usage(cap, texels, 3).unwrap();
        assert_eq!(used.resident, peak);
        assert!(
            usage(
                ProbeBudget {
                    resident_bytes: peak - 1,
                    ..cap
                },
                texels,
                3
            )
            .is_none()
        );
        assert!(
            usage(
                ProbeBudget {
                    stored_bytes: used.stored - 1,
                    ..cap
                },
                texels,
                3
            )
            .is_none()
        );
        assert!(
            usage(
                ProbeBudget {
                    stored_bytes: used.stored,
                    ..cap
                },
                texels,
                3
            )
            .is_some()
        );
    }
}
