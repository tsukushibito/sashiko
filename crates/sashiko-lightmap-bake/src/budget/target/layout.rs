use super::{Footprint, LIMIT, Result, Size};
use std::cmp::Reverse;
use std::collections::{HashSet, VecDeque};

/// Cost of a candidate page in the consumer's encoding and in its raw capacity budget.
pub struct SurfacePacking<'a> {
    /// Original placement per receiver mesh; split meshes can share one header entry.
    pub mesh_placements: &'a [usize],
    pub max_raw_bytes: Option<u64>,
    /// Returns (stored bytes, raw budget bytes) for an extent and distinct placement count.
    pub page_bytes: &'a dyn Fn(Size, usize) -> Result<(u64, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Slot {
    pub chart: usize,
    pub origin: Size,
    pub rotated: bool,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Sheet {
    pub extent: Size,
    pub slots: Vec<Slot>,
}

impl Sheet {
    fn place(&mut self, chart: usize, fp: Footprint, [x, y]: Size, rotated: bool) {
        self.extent[0] = self.extent[0].max((x + fp.outer[0]).next_power_of_two());
        self.extent[1] = self.extent[1].max((y + fp.outer[1]).next_power_of_two());
        self.slots.push(Slot {
            chart,
            origin: [x + fp.guard, y + fp.guard],
            rotated,
        });
    }
}

fn shelf(order: &[usize], footprints: &[Footprint]) -> Vec<Sheet> {
    let mut pages = Vec::new();
    let mut page = Sheet::default();
    let (mut x, mut y, mut height) = (0usize, 0usize, 0usize);
    for &i in order {
        let fp = footprints[i];
        let [w, h] = fp.outer;
        x = x.next_multiple_of(fp.grid);
        if x + w > LIMIT[0] {
            y += height;
            x = 0;
            height = 0;
        }
        let mut top = y.next_multiple_of(fp.grid);
        if top + h > LIMIT[1] {
            pages.push(std::mem::take(&mut page));
            x = 0;
            y = 0;
            top = 0;
            height = 0;
        }
        page.place(i, fp, [x, top], false);
        x += w;
        height = height.max(top + h - y);
    }
    if !page.slots.is_empty() {
        pages.push(page);
    }
    pages
}

// A sliding maximum and sum score all grid-aligned windows in one pass per orientation.
fn position(
    tops: &[usize],
    fp: Footprint,
    phase: Size,
    grid: usize,
    maxima: &mut VecDeque<usize>,
) -> Option<(usize, usize, usize)> {
    let [w, h] = fp.outer;
    if w > tops.len() || h > LIMIT[1] {
        return None;
    }
    maxima.clear();
    let mut sum = 0;
    let mut best = None;
    for (right, &top) in tops.iter().enumerate() {
        if right >= w {
            sum -= tops[right - w];
            if maxima.front() == Some(&(right - w)) {
                maxima.pop_front();
            }
        }
        while maxima.back().is_some_and(|&i| tops[i] <= top) {
            maxima.pop_back();
        }
        maxima.push_back(right);
        sum += top;
        if right + 1 < w {
            continue;
        }
        let x = right + 1 - w;
        if x % grid != phase[0] {
            continue;
        }
        let peak = tops[maxima[0]];
        let y = peak + (phase[1] + grid - peak % grid) % grid;
        if y + h > LIMIT[1] {
            continue;
        }
        let key = (y + h, y * w - sum, x);
        if best.is_none_or(|b| key < b) {
            best = Some(key);
        }
        if y == 0 {
            break;
        }
    }
    best
}

fn skyline(
    order: &[usize],
    footprints: &[Footprint],
    width: usize,
    phases: Option<&[Size]>,
) -> Option<Vec<Sheet>> {
    let mut sheets = Vec::new();
    let mut sheet = Sheet::default();
    let mut tops = vec![0; width];
    let mut maxima = VecDeque::with_capacity(width);
    for &i in order {
        loop {
            let fp = footprints[i];
            let mut best = None;
            for rotated in [false, true] {
                if rotated && (phases.is_some() || fp.outer[0] == fp.outer[1]) {
                    continue;
                }
                let mut oriented = fp;
                if rotated {
                    oriented.outer.swap(0, 1);
                }
                let (phase, grid) = phases.map_or(([0, 0], fp.grid), |v| (v[i], 4));
                if let Some((bottom, waste, x)) =
                    position(&tops, oriented, phase, grid, &mut maxima)
                {
                    let key = (bottom, waste, rotated, x);
                    if best.is_none_or(|(b, _)| key < b) {
                        best = Some((key, oriented));
                    }
                }
            }
            if let Some(((bottom, _, rotated, x), fp)) = best {
                tops[x..x + fp.outer[0]].fill(bottom);
                sheet.place(i, fp, [x, bottom - fp.outer[1]], rotated);
                break;
            }
            if sheet.slots.is_empty() {
                return None;
            }
            sheets.push(std::mem::take(&mut sheet));
            tops.fill(0);
        }
    }
    if !sheet.slots.is_empty() {
        sheets.push(sheet);
    }
    Some(sheets)
}

pub(super) fn choose(
    sizes: &[Size],
    owners: &[usize],
    policy: &SurfacePacking<'_>,
) -> Result<Vec<Sheet>> {
    let footprints: Vec<_> = sizes.iter().copied().map(Footprint::new).collect();
    let mut order: Vec<_> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| {
        let [w, h] = footprints[i].outer;
        Reverse((h, w))
    });
    let mut winner = shelf(&order, &footprints);
    let score = |sheets: &[Sheet]| -> Result<_> {
        let mut raw = 0u64;
        let mut stored = 0u64;
        let mut turns = 0;
        let mut ids = HashSet::new();
        for sheet in sheets {
            ids.clear();
            for slot in &sheet.slots {
                ids.insert(owners[slot.chart]);
                turns += usize::from(slot.rotated);
            }
            let (encoded, uncompressed) = (policy.page_bytes)(sheet.extent, ids.len())?;
            stored = stored
                .checked_add(encoded)
                .ok_or("surface storage size overflow")?;
            raw = raw
                .checked_add(uncompressed)
                .ok_or("raw surface size overflow")?;
        }
        Ok((
            raw.max(stored)
                .saturating_sub(policy.max_raw_bytes.unwrap_or(u64::MAX)),
            stored,
            sheets.len(),
            turns,
        ))
    };
    let mut best = score(&winner)?;
    // Retain the old 4x4 compression-block phase in the unrotated compact alternative.
    let mut phases = vec![[0; 2]; sizes.len()];
    for slot in winner.iter().flat_map(|s| &s.slots) {
        phases[slot.chart] = slot.origin.map(|n| (n - footprints[slot.chart].guard) % 4);
    }
    let mut consider = |trial: Option<Vec<Sheet>>| -> Result<()> {
        if let Some(trial) = trial {
            let rank = score(&trial)?;
            if rank < best {
                best = rank;
                winner = trial;
            }
        }
        Ok(())
    };
    consider(skyline(&order, &footprints, LIMIT[0], Some(&phases)))?;
    order.sort_by_key(|&i| {
        let [w, h] = footprints[i].outer;
        (Reverse((w.max(h), w.min(h))), i)
    });
    for width in [256, 512, 1024] {
        consider(skyline(&order, &footprints, width, None))?;
    }
    if let Some(cap) = policy.max_raw_bytes
        && best.0 > 0
    {
        let mut extents = std::collections::BTreeMap::new();
        for sheet in &winner {
            *extents.entry(sheet.extent).or_insert(0usize) += 1;
        }
        return Err(format!(
            "surface plan requires {} bytes, exceeding {cap} by {} bytes; {} stored bytes, {} pages (extent: count): {extents:?}",
            cap + best.0,
            best.0, best.1, best.2
        )
        .into());
    }
    Ok(winner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area_cost([w, h]: Size, _: usize) -> Result<(u64, u64)> {
        Ok(((w * h) as u64, (16 * w * h) as u64))
    }

    #[test]
    fn quarter_turn_fits_wide_and_tall_charts_on_one_page() {
        let sizes = [[1020, 1200], [600, 1000], [1, 7], [8, 1]];
        let owners = [0, 0, 1, 2];
        let policy = SurfacePacking {
            mesh_placements: &owners,
            max_raw_bytes: None,
            page_bytes: &area_cost,
        };
        let selected = choose(&sizes, &owners, &policy).unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected, choose(&sizes, &owners, &policy).unwrap());
        let sheet = &selected[0];
        assert!(sheet.slots.iter().any(|s| s.chart == 1 && s.rotated));
        let mut occupied = vec![false; sheet.extent[0] * sheet.extent[1]];
        for slot in &sheet.slots {
            let mut fp = Footprint::new(sizes[slot.chart]);
            if slot.rotated {
                fp.outer.swap(0, 1);
            }
            let [x, y] = slot.origin.map(|n| n - fp.guard);
            assert_eq!([x % fp.grid, y % fp.grid], [0; 2]);
            assert!(x + fp.outer[0] <= sheet.extent[0] && y + fp.outer[1] <= sheet.extent[1]);
            for row in y..y + fp.outer[1] {
                let begin = row * sheet.extent[0] + x;
                for used in &mut occupied[begin..begin + fp.outer[0]] {
                    assert!(!std::mem::replace(used, true));
                }
            }
        }
    }

    #[test]
    fn full_height_strips_and_maximum_pages_keep_every_chart() {
        let sizes = [[1020, 2044], [1, 2044], [1, 2044], [1020, 2044]];
        let owners = [0, 1, 1, 2];
        let policy = SurfacePacking {
            mesh_placements: &owners,
            max_raw_bytes: None,
            page_bytes: &area_cost,
        };
        let pages = choose(&sizes, &owners, &policy).unwrap();
        assert_eq!(pages.len(), 3);
        let mut seen = Vec::new();
        for sheet in pages {
            assert!(sheet.extent[0] <= LIMIT[0] && sheet.extent[1] <= LIMIT[1]);
            for slot in sheet.slots {
                assert!(!slot.rotated);
                let fp = Footprint::new(sizes[slot.chart]);
                for axis in 0..2 {
                    assert!(slot.origin[axis] - fp.guard + fp.outer[axis] <= sheet.extent[axis]);
                }
                seen.push(slot.chart);
            }
        }
        seen.sort_unstable();
        assert_eq!(seen, [0, 1, 2, 3]);
    }

    #[test]
    fn cap_filters_candidates_before_storage_tiebreak() {
        let owners = [0, 1];
        let sizes = [[1020, 1200], [600, 1000]];
        // Separate pages are artificially cheaper to encode, but exceed the raw cap.
        let cost = |[w, h]: Size, placements: usize| {
            Ok((if placements == 2 { 100 } else { 1 }, (w * h) as u64))
        };
        let policy = SurfacePacking {
            mesh_placements: &owners,
            max_raw_bytes: None,
            page_bytes: &cost,
        };
        assert_eq!(choose(&sizes, &owners, &policy).unwrap().len(), 2);
        let cap = SurfacePacking {
            max_raw_bytes: Some(1024 * 2048),
            ..policy
        };
        assert_eq!(choose(&sizes, &owners, &cap).unwrap().len(), 1);
        let tiny = SurfacePacking {
            max_raw_bytes: Some(1),
            ..cap
        };
        assert!(choose(&sizes, &owners, &tiny).is_err());
    }
}
