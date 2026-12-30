//! One shoe pose for both the visible hunter and the route survey.
use super::*;

pub struct Sole {
    pub center: Vec3,
    pub tangent: Vec3,
    pub normal: Vec3,
    pub lift: f32,
    support: [Option<f32>; 5],
}

const TOE: f32 = 0.11;
const EDGE: f32 = 0.057;

impl Sole {
    // Only search the immediate support. A bridge deck can be metres
    // above the river bed and a ledge can have another shelf below it.
    pub fn at(h: &Hunter, side: f32, ground: &impl Ground) -> Self {
        let f = forward(h.facing);
        let right = f.cross(Vec3::Y);
        let step = (h.speed / 2.8).min(1.);
        // A triangular stride cancels forward travel during stance.
        // Limit lateral travel while dodging or strafing with the bow.
        let stride = (-side * h.gait.sin()).asin() / h.stride_rate() * step;
        let drift = h.travel * stride;
        let anchor = h.feet
            + right * (side * 0.129 + drift.dot(right).clamp(-0.058, 0.058))
            + f * drift.dot(f);
        let lift = (-h.gait.cos() * side).max(0.) * step * 0.165;
        Self::plant(anchor, f, lift, |p| {
            ground
                .hit(p + Vec3::Y * 0.33, -Vec3::Y * 0.72)
                .map(|v| v.y())
        })
    }

    fn plant(p: Vec3, front: Vec3, lift: f32, probe: impl Fn(Vec3) -> Option<f32>) -> Self {
        let right = front.cross(Vec3::Y);
        let support = [
            p,
            p + front * TOE,
            p - front * TOE,
            p + right * EDGE,
            p - right * EDGE,
        ]
        .map(probe);
        let mid = support[0].unwrap_or(p.y());
        let [_, toe, heel, r, l] = support.map(|h| h.unwrap_or(mid));
        let pitch = ((toe - heel) / (2. * TOE)).clamp(-0.66, 0.66);
        let roll = ((r - l) / (2. * EDGE)).clamp(-0.48, 0.48);
        let tangent = (front + Vec3::Y * pitch).normalize_or_zero();
        let normal = (right + Vec3::Y * roll).cross(tangent).normalize_or_zero();
        let height = mid
            .max(toe - TOE * pitch)
            .max(heel + TOE * pitch)
            .max(r - EDGE * roll)
            .max(l + EDGE * roll)
            .clamp(p.y() - 0.27, p.y() + 0.27);
        Self {
            center: Vec3::new(p.x(), height, p.z()),
            tangent,
            normal,
            lift,
            support,
        }
    }

    // Signed minimum clearance at the five probes. A rocking foot may
    // be supported at its toe or edge instead of the middle of the sole.
    pub fn clearance(&self) -> Option<f32> {
        let level = self.normal.y();
        let f = flat(self.tangent).normalize_or_zero();
        let pitch = -self.normal.dot(f) / level;
        let roll = -self.normal.dot(f.cross(Vec3::Y)) / level;
        let offsets = [0., pitch * TOE, -pitch * TOE, roll * EDGE, -roll * EDGE];
        self.support
            .iter()
            .zip(offsets)
            .filter_map(|(&h, d)| h.map(|y| self.center.y() + d - y))
            .reduce(f32::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plants_on_crossfall_and_keeps_contact_over_a_ridge() {
        let up = Vec3::Y;
        let shoe = Sole::plant(up * 4., -Vec3::Z, 0., |p| {
            Some(4.1 - 0.41 * p.z() + 0.29 * p.x())
        });
        assert!((shoe.center.y() - 4.1).abs() < 1e-5);
        assert!(shoe.tangent.y() > 0.34 && shoe.normal.x() < -0.23);
        assert!(shoe.tangent.dot(shoe.normal).abs() < 1e-6);
        assert!(shoe.clearance().unwrap().abs() < 1e-5);
        let ridge = Sole::plant(Vec3::ZERO, Vec3::X, 0., |p| Some(0.11 - p.x().abs()));
        assert!((ridge.center.y() - 0.11).abs() < 1e-6);
        assert_eq!(ridge.clearance(), Some(0.));
        let missing = Sole::plant(Vec3::ZERO, Vec3::X, 0., |_| None);
        assert_eq!(missing.clearance(), None);
    }

    #[test]
    fn stance_foot_stays_on_one_plank_as_the_body_advances() {
        let mut h = Hunter::new(Vec3::ZERO, 0.);
        h.travel = -Vec3::Z;
        h.speed = 3.15;
        let left = Sole::at(&h, 1., &crate::rehearsal::CLEAR);
        h.feet += h.travel * 0.05;
        h.gait += 0.05 * h.stride_rate();
        let next = Sole::at(&h, 1., &crate::rehearsal::CLEAR);
        assert_eq!(next.lift, 0.);
        assert!((next.center - left.center).length() < 1e-6);
        assert!(Sole::at(&h, -1., &crate::rehearsal::CLEAR).lift > 0.15);
    }
}
