use sashiko_math::Vec3;

/// Two-link solve in world metres. Supply a ground contact plus the shoe offset
/// as the target. The caller applies the result to the display pose only.
pub struct LegIk {
    thigh: f32,
    shin: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct LegPose {
    pub knee: Vec3,
    pub ankle: Vec3,
    /// The target was outside the reachable range of the two bones.
    pub limited: bool,
}

impl LegIk {
    pub fn new(thigh: f32, shin: f32) -> Result<Self, &'static str> {
        if thigh > 0. && shin > 0. && (thigh + shin).is_finite() {
            Ok(Self { thigh, shin })
        } else {
            Err("expected two positive finite bone lengths")
        }
    }

    /// `bend` points toward the preferred knee side. Return None for an
    /// undefined target direction or bend plane so animation can retain its pose.
    pub fn solve(&self, hip: Vec3, target: Vec3, bend: Vec3) -> Option<LegPose> {
        let delta = target - hip;
        let distance = delta.length();
        let axis = delta.normalize_or_zero();
        let side = axis.cross(bend).cross(axis).normalize_or_zero();
        if side == Vec3::ZERO || !distance.is_finite() {
            return None;
        }
        let reach = distance.clamp((self.thigh - self.shin).abs(), self.thigh + self.shin);
        let (a, b, d) = (
            f64::from(self.thigh),
            f64::from(self.shin),
            f64::from(reach),
        );
        let along = ((a - b) * (a + b) + d * d) / (2. * d);
        let height = (a * a - along * along).max(0.).sqrt();
        let knee = hip + axis * (along as f32) + side * (height as f32);
        let ankle = hip + axis * reach;
        Some(LegPose {
            knee,
            ankle,
            limited: distance != reach,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plant_and_limit_without_stretching_the_leg() {
        let leg = LegIk::new(0.5, 0.4).unwrap();
        let hip = Vec3::Y;
        for target in [Vec3::Y * 0.2, Vec3::Y * 0.99, -Vec3::Y] {
            let pose = leg.solve(hip, target, Vec3::Z).unwrap();
            assert!(((pose.knee - hip).length() - 0.5).abs() < 1e-5);
            assert!(((pose.ankle - pose.knee).length() - 0.4).abs() < 1e-5);
            if target.y() == 0.2 {
                assert!(pose.knee.z() > 0. && !pose.limited);
                assert!((pose.ankle - target).length() < 1e-5);
            } else {
                assert!(pose.limited);
            }
        }
        assert!(leg.solve(hip, Vec3::ZERO, Vec3::Y).is_none());
        assert!(leg.solve(hip, hip, Vec3::Z).is_none());
    }
}
