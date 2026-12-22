//! Persistent grass overrides in world space. Releasing a channel removes its
//! constraint, so later edits to the underlying soil are visible immediately.
use crate::{TerrainGrid, valid_asset_id};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meadow {
    /// Primary stand, short turf and tall grass, in that order.
    pub stands: [String; 3],
    pub seed: u32,
    /// Optional world-space spacing of primary stand patches. The other
    /// two stands fill the gaps according to their usual habitat weights.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_size_m: Option<f32>,
    #[serde(default)]
    pub strokes: Vec<GrassStroke>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrassStroke {
    pub path: Vec<[f32; 2]>,
    pub radius: f32,
    pub paint: GrassPaint,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrassPaint {
    Density(Option<u8>),
    Cogon(Option<u8>),
    Exclude(bool),
    Reset,
}
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct GrassOverride {
    pub density: Option<u8>,
    pub cogon: Option<u8>,
    pub excluded: bool,
}
impl GrassStroke {
    pub fn bounds(&self) -> [[f32; 2]; 2] {
        let mut b = [[f32::INFINITY; 2], [f32::NEG_INFINITY; 2]];
        for p in &self.path {
            for (i, x) in p.iter().enumerate() {
                b[0][i] = b[0][i].min(x - self.radius);
                b[1][i] = b[1][i].max(x + self.radius);
            }
        }
        b
    }
    pub fn touches(&self, p: [f32; 2]) -> bool {
        let Some(mut a) = self.path.first().copied() else {
            return false;
        };
        for &b in &self.path {
            let (x, z) = (p[0] - a[0], p[1] - a[1]);
            let (u, v) = (b[0] - a[0], b[1] - a[1]);
            let t = ((x * u + z * v) / (u * u + v * v).max(1e-12)).clamp(0., 1.);
            if (x - u * t).powi(2) + (z - v * t).powi(2) <= self.radius * self.radius {
                return true;
            }
            a = b;
        }
        false
    }
}
impl GrassOverride {
    pub fn apply(&mut self, paint: GrassPaint) {
        match paint {
            GrassPaint::Density(v) => self.density = v,
            GrassPaint::Cogon(v) => self.cogon = v,
            GrassPaint::Exclude(v) => self.excluded = v,
            GrassPaint::Reset => *self = Self::default(),
        }
    }
}
impl Meadow {
    pub fn at(&self, p: [f32; 2]) -> GrassOverride {
        let mut out = GrassOverride::default();
        for stroke in &self.strokes {
            if stroke.touches(p) {
                out.apply(stroke.paint);
            }
        }
        out
    }
    pub(crate) fn validate(&self, g: TerrainGrid) -> Result<(), &'static str> {
        if !self.stands.iter().all(|s| valid_asset_id(s))
            || self
                .patch_size_m
                .is_some_and(|v| !(1.0..=512.).contains(&v))
            || self.strokes.len() > 4096
            || self.strokes.iter().any(|s| {
                !(0.01..=512.).contains(&s.radius)
                    || !(1..=4096).contains(&s.path.len())
                    || s.path.iter().any(|&p| !g.contains(p))
                    || matches!(
                        s.paint,
                        GrassPaint::Density(Some(101..)) | GrassPaint::Cogon(Some(101..))
                    )
            })
        {
            return Err("invalid grass stand or brush");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reset_follows_the_current_ground_without_destroying_other_channels() {
        let mut m = Meadow {
            stands: ["mixed-grass", "turf", "cogon"].map(str::to_owned),
            seed: 42,
            patch_size_m: None,
            strokes: vec![],
        };
        let p = [0., 0.4];
        let mut push = |paint| {
            m.strokes.push(GrassStroke {
                path: vec![[-3., 0.], [3., 0.]],
                radius: 0.5,
                paint,
            });
            m.at(p)
        };
        use GrassPaint::*;
        push(Density(Some(20)));
        push(Cogon(Some(100)));
        assert!(push(Exclude(true)).excluded);
        assert_eq!(push(Exclude(false)).density, Some(20));
        assert_eq!(push(Density(None)).cogon, Some(100));
        assert_eq!(push(Reset), GrassOverride::default());
        assert!(!m.strokes[0].touches([4., 0.]));
    }
}
