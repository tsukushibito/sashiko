//! Sparse Y-up terrain edits. Inputs are in grid coordinates, elevations in metres.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "world-cook",
    derive(Deserialize, Serialize),
    serde(rename_all = "snake_case")
)]
pub enum Brush {
    Raise,
    Lower,
    Flatten,
    Smooth,
    Restore,
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    feature = "world-cook",
    derive(Deserialize, Serialize),
    serde(deny_unknown_fields)
)]
pub struct Stroke {
    pub center: [f32; 2],
    pub radius: f32,
    /// Maximum change at full pressure, in metres.
    pub strength: f32,
    pub brush: Brush,
}

/// Sorted, unique lattice points with signed centimetre offsets. A single
/// lattice spans every patch so a seam has exactly one editable sample.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TerrainEdits(Vec<([i16; 2], i16)>);

impl TerrainEdits {
    /// Import a canonical lattice. Preserve strict ordering for binary search.
    pub fn from_samples(samples: Vec<([i16; 2], i16)>) -> Result<Self, &'static str> {
        let edits = Self(samples);
        if !edits.valid(usize::MAX, |_| true) {
            return Err("expected unique nonzero samples sorted by lattice address");
        }
        Ok(edits)
    }

    pub fn samples(&self) -> impl Iterator<Item = ([i16; 2], i16)> + '_ {
        self.0.iter().copied()
    }
    pub fn valid(&self, budget: usize, allowed: impl Fn([i16; 2]) -> bool) -> bool {
        self.0.len() <= budget
            && self.0.windows(2).all(|p| p[0].0 < p[1].0)
            && self.samples().all(|(point, d)| d != 0 && allowed(point))
    }
    pub fn offset(&self, point: [i16; 2]) -> f32 {
        self.0
            .binary_search_by_key(&point, |p| p.0)
            .map_or(0., |i| f32::from(self.0[i].1) * 0.01)
    }

    /// Sample along the same diagonal as HeightGrid.
    pub fn height(&self, [x, z]: [f32; 2], base: impl Fn([i16; 2]) -> f32) -> f32 {
        let a = x.floor();
        let b = z.floor();
        let (u, v) = (x - a, z - b);
        let sample = |x: f32, z: f32| {
            let p = [x as i16, z as i16];
            base(p) + self.offset(p)
        };
        let l = sample(a + 1., b);
        let r = sample(a, b + 1.);
        if u + v <= 1. {
            sample(a, b) * (1. - u - v) + l * u + r * v
        } else {
            sample(a + 1., b + 1.) * (u + v - 1.) + l * (1. - v) + r * (1. - u)
        }
    }

    /// Prepare a complete stroke against an immutable snapshot. A failed stroke
    /// or exhausted budget leaves the previous edit history intact.
    pub fn apply(
        &mut self,
        stroke: Stroke,
        budget: usize,
        max_cm: i16,
        base: impl Fn([i16; 2]) -> f32,
        allowed: impl Fn([i16; 2]) -> bool,
    ) -> Result<bool, &'static str> {
        let Stroke {
            center: [x, z],
            radius,
            strength,
            brush,
        } = stroke;
        if ![x, z].iter().all(|v| v.is_finite() && v.abs() <= 32767.)
            || !(0.0..=128.).contains(&radius)
            || radius == 0.
            || max_cm <= 0
            || !strength.is_finite()
            || strength <= 0.
        {
            return Err("invalid terrain brush");
        }
        let target = self.height([x, z], &base);
        let mut next = self.0.clone();
        let span = |v: f32| ((v - radius).ceil() as i16)..=((v + radius).floor() as i16);
        for i in span(x) {
            for j in span(z) {
                let p = [i, j];
                let a = 1. - (f32::from(i) - x).hypot(f32::from(j) - z) / radius;
                if a <= 0. || !allowed(p) {
                    continue;
                }
                let old = self.offset(p);
                let y = base(p) + old;
                let change = match brush {
                    Brush::Raise => strength,
                    Brush::Lower => -strength,
                    Brush::Flatten => target - y,
                    Brush::Restore => -old,
                    Brush::Smooth => {
                        [
                            [i.saturating_sub(1), j],
                            [i.saturating_add(1), j],
                            [i, j.saturating_sub(1)],
                            [i, j.saturating_add(1)],
                        ]
                        .map(|q| base(q) + self.offset(q))
                        .iter()
                        .sum::<f32>()
                            * 0.25
                            - y
                    }
                };
                if !change.is_finite() {
                    return Err("invalid terrain sample");
                }
                let metres = old + change.clamp(-strength, strength) * a * a * (3. - 2. * a);
                let cm = ((metres * 100.).round() as i16).clamp(-max_cm, max_cm);
                match next.binary_search_by_key(&p, |v| v.0) {
                    Ok(k) if cm == 0 => {
                        next.remove(k);
                    }
                    Ok(k) => next[k].1 = cm,
                    Err(k) if cm != 0 => next.insert(k, (p, cm)),
                    _ => {}
                }
            }
        }
        if next.len() > budget {
            return Err("terrain edit budget exceeded");
        }
        let changed = self.0 != next;
        self.0 = next;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smoothing_uses_pre_stroke_heights_and_budget_is_atomic() {
        let mut t = TerrainEdits::default();
        let stamp = |t: &mut TerrainEdits, brush, radius, budget| {
            t.apply(
                Stroke {
                    center: [0.; 2],
                    radius,
                    strength: 2.,
                    brush,
                },
                budget,
                300,
                |_| 0.,
                |_| true,
            )
        };
        assert_eq!(stamp(&mut t, Brush::Raise, 1., 1), Ok(true));
        assert_eq!(t.height([0.25, 0.25], |_| 0.), 1.);
        assert_eq!(t.height([0.75, 0.75], |_| 0.), 0.);
        assert!(stamp(&mut t, Brush::Lower, 3., 1).is_err());
        assert_eq!(t.offset([0, 0]), 2.);
        stamp(&mut t, Brush::Smooth, 2., 8).unwrap();
        assert_eq!(t.offset([0, 0]), 0.);
        assert_eq!(t.offset([1, 0]), 0.25);
        assert_eq!(t.offset([-1, 0]), 0.25);
        stamp(&mut t, Brush::Restore, 2., 8).unwrap();
        assert!(t.offset([1, 0]) < 0.25);
        assert!(!TerrainEdits(vec![([1, 0], 1), ([1, 0], 2)]).valid(2, |_| true));
    }
}
