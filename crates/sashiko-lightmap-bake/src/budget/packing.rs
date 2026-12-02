use super::geometry::Island;
use crate::Result;

pub(super) type Size = [usize; 2];
pub(super) fn bytes([mut w, mut h]: Size) -> usize {
    let mut total = 0;
    loop {
        total += w * h * 8;
        if (w, h) == (1, 1) {
            return total;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
}

fn pages() -> Vec<Size> {
    let mut all: Vec<Size> = Vec::with_capacity(169);
    for i in 0..=12 {
        for j in 0..=12 {
            all.push([1 << i, 1 << j]);
        }
    }
    all.sort_by_key(|&[w, h]| (w * h, w.abs_diff(h), h));
    all
}

// Lowest skyline placement includes one guard texel on each side.
pub(super) fn pack(sizes: &[Size], [width, height]: Size) -> Option<Vec<Size>> {
    let mut order: Vec<_> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse((sizes[i][1], sizes[i][0])));
    let mut tops = vec![0usize; width];
    let mut origins = vec![[0; 2]; sizes.len()];
    for i in order {
        let [w, h] = sizes[i].map(|n| n + 2);
        if w > width || h > height {
            return None;
        }
        let mut best = None;
        let mut x = 0;
        while x + w <= width {
            let y = *tops[x..x + w].iter().max()?;
            if y + h <= height && best.is_none_or(|(_, by)| y < by) {
                best = Some((x, y));
            }
            if y == 0 {
                break;
            }
            // Only a fall in the skyline can improve the maximum.
            x += 1;
            while x + w <= width && tops[x] >= tops[x - 1] {
                x += 1;
            }
        }
        let (x, y) = best?;
        tops[x..x + w].fill(y + h);
        origins[i] = [x + 1, y + 1];
    }
    Some(origins)
}
pub(super) fn page(n: usize, budget: usize) -> Result<Size> {
    let all = pages();
    let fits = |&[w, h]: &Size| (w / 3) * (h / 3) >= n;
    let min = all
        .iter()
        .filter(|p| fits(p))
        .map(|&p| bytes(p))
        .min()
        .ok_or("minimum chart layout exceeds 4096 per axis")?;
    // Prefer maximum base area and then the most compact aspect ratio.
    all.into_iter()
        .filter(|&p| bytes(p) <= budget && fits(&p))
        .max_by_key(|&[w, h]| (w * h, std::cmp::Reverse(w.abs_diff(h)), w))
        .ok_or_else(|| {
            format!("texture budget {budget} B is too small; minimum layout requires {min} B")
                .into()
        })
}

pub(super) fn metric_size(c: &Island, density: f32) -> Size {
    let corrected = c.extent * (c.area / c.projected_area).sqrt();
    corrected
        .to_array()
        .map(|v| (v * density).round().clamp(1., 4096.) as usize)
}

pub(super) fn area_layout(charts: &[Island], page: Size) -> Vec<Size> {
    let density =
        (page[0] as f32 * page[1] as f32 / charts.iter().map(|c| c.area).sum::<f32>()).sqrt();
    let (mut lo, mut hi) = (0., density * 2.);
    let mut best = vec![[1, 1]; charts.len()];
    for _ in 0..18 {
        let mid = (lo + hi) * 0.5;
        let sizes: Vec<_> = charts.iter().map(|c| metric_size(c, mid)).collect();
        if pack(&sizes, page).is_some() {
            lo = mid;
            best = sizes;
        } else {
            hi = mid;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_budget() {
        assert_eq!(bytes([256, 256]), 699048);
        assert_eq!(page(42, 699048).unwrap(), [256, 256]);
        assert!(bytes(page(42, 699047).unwrap()) <= 699047);
        assert!(page(1, bytes([4, 4]) - 1).is_err());
        assert_eq!(page(1, bytes([4, 4])).unwrap(), [4, 4]);
    }
}
