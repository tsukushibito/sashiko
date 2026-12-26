//! Projected error and screen-door transitions for all parts of an instance.
use crate::pbr::Transform;

/// Per-view hysteresis for a pair of representations. Reset on identity or camera cuts.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScreenLod {
    fine: Option<bool>,
}

#[derive(Clone, Copy, Debug)]
struct LodBlend {
    fine: u8,
    fine_shadow: bool,
}

impl ScreenLod {
    /// Perspective error in screen pixels. The caller supplies a conservative world
    /// error (including model scale) and the current vertical focal length in pixels.
    /// Near-plane intersections and uncertain arithmetic keep the detailed mesh.
    fn select(&mut self, error: f32, focal_pixels: f32, depth: f32, tolerance: f32) -> LodBlend {
        let ratio = error * focal_pixels / (depth * tolerance);
        if !ratio.is_finite() || depth <= 0. || tolerance <= 0. || focal_pixels <= 0. || error < 0.
        {
            self.fine = Some(true);
            return LodBlend {
                fine: 255,
                fine_shadow: true,
            };
        }
        let fine = if ratio > 1.12 {
            true
        } else if ratio < 0.88 {
            false
        } else {
            self.fine.unwrap_or(ratio >= 1.)
        };
        self.fine = Some(fine);
        // Both sides converge at the ends of the blend band. Keep a
        // conservative bias toward the existing mesh inside the deadband.
        let mix = ((ratio - 1.) * 2. + if fine { 0.58 } else { 0.42 }).clamp(0., 1.);
        LodBlend {
            fine: (mix * 255.).round() as u8,
            fine_shadow: fine,
        }
    }
}

/// A decision shared by every part of a model. Levels start at zero (finest).
#[derive(Clone, Copy, Debug)]
pub struct LodSelection {
    level: usize,
    blend: LodBlend,
}

/// Per-view transition for static meshes with visibly different surface normals.
/// The projected-error hysteresis chooses a target. Move between adjacent
/// levels in five draws, so a stationary camera never holds a dither pattern.
/// Use one state per placement and reset it on a cut or loss of visibility.
#[derive(Clone, Copy, Debug)]
pub struct LodFade<const N: usize> {
    history: [ScreenLod; N],
    position: u16,
}

impl<const N: usize> Default for LodFade<N> {
    fn default() -> Self {
        const { assert!(N <= u8::MAX as usize) };
        Self {
            history: [ScreenLod::default(); N],
            // Even 255 transitions (255 * 255) leave this value unused.
            position: u16::MAX,
        }
    }
}

impl<const N: usize> LodFade<N> {
    /// Call once per displayed view. The initial draw starts at full coverage.
    /// The two sides of a reversal reuse the same screen-door ranks.
    pub fn select(
        &mut self,
        errors: [f32; N],
        focal_pixels: f32,
        depth: f32,
        tolerance: f32,
    ) -> LodSelection {
        let choice =
            LodSelection::select(&mut self.history, errors, focal_pixels, depth, tolerance);
        let target = (choice.level as u16 + u16::from(!choice.blend.fine_shadow)) * 255;
        let step = 51;
        self.position = if self.position == u16::MAX || depth <= 0. {
            target
        } else {
            target.clamp(self.position.saturating_sub(step), self.position + step)
        };
        let fine = 255 - (self.position % 255) as u8;
        LodSelection {
            level: usize::from(self.position / 255),
            blend: LodBlend {
                fine,
                fine_shadow: fine >= 128,
            },
        }
    }
}

/// One nonempty level in a distance-faded transition.
#[derive(Clone, Copy, Debug)]
pub struct LodLayer {
    pub level: usize,
    /// Intersect this with the object's own shadow policy.
    pub casts_shadow: bool,
    coverage: u8,
}

impl LodLayer {
    /// Fraction on this side of the common screen door (255 is opaque).
    pub fn coverage(self) -> u8 {
        self.coverage
    }

    /// Adjacent levels occupy opposite ends of the same dither distribution.
    /// The side stays fixed when a level moves between two transition bands.
    #[must_use]
    pub fn transform(self, base: Transform) -> Transform {
        if self.level.is_multiple_of(2) {
            base.with_lod_coverage(self.coverage, false)
        } else {
            base.with_lod_coverage(255 - self.coverage, true)
        }
    }
}

impl LodSelection {
    pub const FINEST: Self = Self::single(0);

    const fn single(level: usize) -> Self {
        Self {
            level,
            blend: LodBlend {
                fine: 255,
                fine_shadow: true,
            },
        }
    }

    /// Select from N + 1 levels using N increasing world-space errors (including
    /// the model scale), positive view depth and vertical focal length in pixels.
    /// The first active transition wins if artist-specified bands overlap.
    /// Keep a separate history per instance and view, even while culled.
    pub fn select<const N: usize>(
        history: &mut [ScreenLod; N],
        errors: [f32; N],
        focal_pixels: f32,
        depth: f32,
        tolerance: f32,
    ) -> Self {
        for (level, (state, error)) in history.iter_mut().zip(errors).enumerate() {
            let blend = state.select(error, focal_pixels, depth, tolerance);
            if blend.fine != 0 {
                return Self { level, blend };
            }
        }
        Self::single(N)
    }

    /// Split the remaining coverage exactly, including at the last visible
    /// pixel. Only one surviving level owns the shadow map draw.
    pub fn layers(self, coverage: u8) -> impl Iterator<Item = LodLayer> {
        let fine = ((u16::from(self.blend.fine) * u16::from(coverage) + 127) / 255) as u8;
        let coarse = coverage - fine;
        let fine_shadow = coarse == 0 || (fine != 0 && self.blend.fine_shadow);
        [
            LodLayer {
                level: self.level,
                coverage: fine,
                casts_shadow: fine_shadow,
            },
            LodLayer {
                level: self.level + 1,
                coverage: coarse,
                casts_shadow: !fine_shadow,
            },
        ]
        .into_iter()
        .filter(|layer| layer.coverage != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_fade_settles_reverses_and_keeps_one_shadow() {
        let mut state = LodFade::default();
        let mut sample = |depth: f32| {
            let s = state.select([1., 4.], 100., depth, 1.);
            for c in [0, 1, 17, 112, 255] {
                let layers = s.layers(c);
                let mut coverage = 0_u16;
                let mut shadows = 0;
                for l in layers {
                    assert!(l.level <= 2);
                    coverage += u16::from(l.coverage);
                    shadows += usize::from(l.casts_shadow);
                }
                assert_eq!(coverage, u16::from(c));
                assert_eq!(shadows, usize::from(c != 0));
            }
            (s.level, s.blend.fine)
        };
        // A first encounter at the crossover and nearby noise do not dither.
        for d in [100., 105., 96., 109.] {
            assert_eq!(sample(d), (0, 255));
        }
        assert_eq!(sample(130.), (0, 204));
        assert_eq!(sample(104.), (0, 153));
        assert_eq!(sample(85.), (0, 204));
        assert_eq!(sample(99.), (0, 255));
        // Traverse both thresholds. Each frame advances one fifth of one level.
        for n in 1..=10 {
            assert_eq!(sample(500.), (n / 5, 255 - ((n % 5) * 51) as u8));
        }
        assert_eq!(sample(400.), (2, 255));
        assert_eq!(sample(400.), (2, 255));
        assert_eq!(sample(300.), (1, 51));
        assert_eq!(sample(-0.1), (0, 255));
    }

    #[test]
    fn lod_holds_shadow_owner_across_noise_and_converges_on_a_cut() {
        let mut lod = ScreenLod::default();
        let fine = lod.select(1., 100., 10., 2.);
        assert_eq!(fine.fine, 255);
        for d in [49., 52., 48., 51.] {
            let b = lod.select(1., 100., d, 2.);
            assert!(b.fine_shadow && b.fine > 0 && b.fine < 255);
        }
        let far = lod.select(1., 100., 120., 2.);
        assert!(!far.fine_shadow && far.fine == 0);
        assert!(!lod.select(1., 100., 49., 2.).fine_shadow);
        assert_eq!(lod.select(1., 100., -1., 2.).fine, 255);
        assert_eq!(lod.select(f32::NAN, 100., 10., 2.).fine, 255);
    }

    #[test]
    fn overlapping_bands_pick_the_more_detailed_pair() {
        let mut history = [ScreenLod::default(); 2];
        let selection = LodSelection::select(&mut history, [1., 1.1], 100., 100., 1.);
        assert!(selection.layers(255).map(|l| l.level).eq([0, 1]));
        let single = LodSelection::select(&mut [], [], 100., 100., 1.);
        assert!(single.layers(255).map(|l| l.level).eq([0]));
    }

    #[test]
    fn distance_fade_and_lod_blend_share_coverage_and_one_shadow() {
        for fine in 0..=255 {
            for coverage in 0..=255 {
                for fine_shadow in [false, true] {
                    let selection = LodSelection {
                        level: 1,
                        blend: LodBlend { fine, fine_shadow },
                    };
                    let mut total = 0u16;
                    let mut shadows = 0;
                    for layer in selection.layers(coverage) {
                        assert!(layer.coverage > 0);
                        shadows += usize::from(layer.casts_shadow);
                        total += u16::from(layer.coverage);
                    }
                    assert_eq!(total, u16::from(coverage));
                    assert_eq!(shadows, usize::from(coverage != 0));
                }
            }
        }
    }

    #[test]
    fn middle_level_keeps_its_dither_side_across_bands() {
        let mut states = [ScreenLod::default(); 2];
        let mut sample = |depth| {
            LodSelection::select(&mut states, [1., 4.], 100., depth, 1.)
                .layers(96)
                .find(|l| l.level == 1)
                .unwrap()
        };
        for depth in [100., 200., 400.] {
            let layer = sample(depth);
            let t = Transform::IDENTITY;
            assert_eq!(
                layer.transform(t),
                t.with_lod_coverage(255 - layer.coverage, true)
            );
        }
        assert_eq!(sample(200.).coverage, 96);
    }
}
