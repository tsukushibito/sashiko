//! A lateral vein runs from the rib to a tooth on either side. The leaf
//! outline, venation and micro-relief share the same growth coordinates.
use super::*;
use std::f32::consts::{PI, TAU};

pub(super) struct Blade {
    species: Species,
    seed: f32,
    laterals: f32,
    stagger: f32,
    lean: f32,
    tip: f32,
    fullness: f32,
}

pub(super) struct Local {
    pub edge: f32,
    pub vein: f32,
    pub ridge: f32,
    pub relief: f32,
}

impl Blade {
    pub(super) fn grow(species: Species, key: u64) -> Self {
        let n = match species {
            Species::Konara => 8. + (unit(key, 7) * 5.).floor(),
            Species::Arakashi => 9. + (unit(key, 7) * 4.).floor(),
            Species::Yamatsutsuji => 5. + (unit(key, 7) * 3.).floor(),
            Species::Sugi => 0.,
        };
        Self {
            species,
            seed: TAU * unit(key, 12),
            laterals: n,
            stagger: 0.14 + 0.46 * unit(key, 9),
            lean: 0.096 + 0.044 * unit(key, 22),
            tip: 0.76 + 0.10 * unit(key, 23),
            fullness: (unit(key, 24) - 0.5) * 0.13,
        }
    }

    pub(super) fn sample(&self, t: f32, x: f32) -> Option<Local> {
        let d = x.abs();
        if self.species == Species::Sugi {
            let edge = (1. - t).powf(0.63) - d;
            return (edge >= 0.).then_some(Local {
                edge,
                vein: 0.,
                ridge: 0.,
                relief: 0.,
            });
        }
        let side = x.signum();
        let env = (4. * t * (1. - t)).max(0.);
        let tip = ((t - self.tip) / (1. - self.tip)).max(0.);
        let side_seed = self.seed + self.stagger * side;
        let drift = 0.125 * (t * 18. + side_seed).sin() + 0.061 * (t * 38. - side_seed).cos();
        let end = self.laterals * t - 0.5 * side * self.stagger + drift;
        let (width, tooth) = match self.species {
            // Konara has a broad shoulder and a pointed terminal tooth.
            Species::Konara => (
                env.powf(0.67) * (0.458 + 1.12 * t) * (1. - 0.592 * tip.powf(1.35)),
                0.19,
            ),
            // The basal margin of the evergreen oak is entire.
            Species::Arakashi => (
                env.powf(0.84) * (0.821 + 0.384 * t) * (1. - 0.267 * tip),
                0.102 * ((t - 0.44) * 12.).clamp(0., 1.),
            ),
            Species::Yamatsutsuji => (env.powf(0.68) * (0.641 + 0.78 * t) * (1. - 0.118 * tip), 0.),
            Species::Sugi => unreachable!(),
        };
        let w = width * (1. + side * self.fullness * (t * 3.6 + self.seed).sin());
        if d > w * 1.18 {
            return None;
        }
        let q = end - end.floor();
        let tooth = tooth * (0.84 + 0.16 * (end * 1.83 + side_seed).sin()) * (1. - tip);
        let point = (q / 0.16).min((1. - q) / 0.84);
        let edge = w * (1. + tooth * (0.43 - point)) - d;
        if edge < 0. {
            return None;
        }
        // From each tooth trace the lateral backwards towards the petiole.
        // Keep the phase monotone near the base and attach it to the
        // outer tip even when two consecutive teeth differ in size.
        let reach = (0.43 * tooth + 1.) * w;
        let back = (reach - d).max(0.);
        let sweep = self.lean * (0.73 + 0.61 * t + 0.36 * d);
        let vein = (end - back * self.laterals * sweep) * PI;
        let rib = (1. - d * (12.8 + 20. * t)).clamp(0., 1.);
        let tap = (1. - (vein.sin().abs() * 5.1)).max(0.);
        let flank = tap * (0.49 - 0.22 * d) * (1. - rib);
        let ridge = rib * (1.12 - 0.49 * t) + flank;
        // Smooth, shallow ridges over the veins. Keep the intercostal
        // surface quiet rather than alternating bright and dark bands.
        let relief = (2. * vein).sin() * (0.032 + 0.118 * tap);
        Some(Local {
            edge,
            vein,
            ridge,
            relief,
        })
    }
}
