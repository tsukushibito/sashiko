//! Apply a complete brush against one immutable terrain snapshot.
use sashiko_terrain::TerrainEdits;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Brush {
    Raise,
    Lower,
    Flatten,
    Smooth,
    Restore,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub center: [f32; 2],
    pub radius: f32,
    /// Maximum change at full pressure, in metres.
    pub strength: f32,
    pub brush: Brush,
}

/// Prepare a complete stroke against an immutable snapshot. A failed stroke
/// or exhausted budget leaves the previous edit history intact.
pub fn sculpt(
    terrain: &mut TerrainEdits,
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
    let target = terrain.height([x, z], &base);
    let mut next = terrain.samples().collect::<Vec<_>>();
    let span = |v: f32| ((v - radius).ceil() as i16)..=((v + radius).floor() as i16);
    for i in span(x) {
        for j in span(z) {
            let p = [i, j];
            let a = 1. - (f32::from(i) - x).hypot(f32::from(j) - z) / radius;
            if a <= 0. || !allowed(p) {
                continue;
            }
            let old = terrain.offset(p);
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
                    .map(|q| base(q) + terrain.offset(q))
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
    let next = TerrainEdits::from_samples(next)?;
    let changed = *terrain != next;
    *terrain = next;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smoothing_uses_pre_stroke_heights_and_budget_is_atomic() {
        let mut t = TerrainEdits::default();
        let stamp = |t: &mut TerrainEdits, brush, radius, budget| {
            sculpt(
                t,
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
        assert!(TerrainEdits::from_samples(vec![([1, 0], 1), ([1, 0], 2)]).is_err());
    }
}
