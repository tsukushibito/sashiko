//! Focus tracking and passable foliage along the third-person arm.
use super::*;
use sashiko::landscape::TerrainRuntime;

/// Sweeping this sphere along the arm also protects the near plane corners.
pub(super) const RADIUS: f32 = 0.16;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// While following tracks, pull back as the stag rounds a bend. Estimate
/// horizontal screen position from the normal arm, so the framing change
/// does not feed back into the next estimate or steer the hunter.
pub(super) fn pursuit(brow: Vec3, yaw: f32) -> f32 {
    let f = forward(yaw);
    let ahead = brow.dot(f);
    let side = brow.dot(f.cross(Vec3::Y)) - SHOULDER;
    let span = side.abs() / (ahead + BOOM).max(1.);
    let near = ((24. - brow.length()) / 6.).clamp(0., 1.);
    ease((span - 0.4) / 0.42) * (0.5 * ahead).clamp(0., 1.) * near
}

/// On a downward shot the arm is parallel to the sight line. Keep room
/// below the bow for the feet without shifting the reticle or its ray.
pub(super) fn downhill(zoom: f32, pitch: f32) -> f32 {
    0.62 * zoom.max(0.).powi(2) * ease(-pitch / 0.2)
}

/// Start drawing the camera in before the arm crosses a trunk or a corner.
/// This only adjusts range. The actual sweep still wins on every update,
/// including when the player changes direction faster than anticipated.
pub(super) fn approach(
    ground: &impl Ground,
    pivot: Vec3,
    eye: Vec3,
    travel: Vec3,
    yaw_step: f32,
) -> f32 {
    if ground.boom(pivot, eye, 1.25) == eye {
        return f32::INFINITY;
    }
    let arm = eye - pivot;
    let full = arm.length();
    let mut limit = f32::INFINITY;
    // Extrapolate less than a quarter second of *resolved* movement. Keep
    // the first four samples a tick apart so a thin post cannot pass
    // between them. A little extra clearance covers the wider intervals.
    for ticks in [1., 2., 3., 4., 6., 8., 10., 12., 14.] {
        let allowance = ticks * 0.26;
        if allowance >= limit.min(full) {
            break;
        }
        let from = pivot + travel * ticks;
        let (s, c) = (yaw_step * ticks).sin_cos();
        let to = from
            + Vec3::new(
                arm.x() * c - arm.z() * s,
                arm.y(),
                arm.x() * s + arm.z() * c,
            );
        let stop = ground.boom(from, to, RADIUS + 0.008 * ticks);
        if stop != to {
            limit = limit.min(allowance + (stop - from).length());
        }
    }
    // Leave room for a sudden turn even at rest. The shorter probes are
    // wider. Offset their start by the added radius to avoid reaching
    // farther into the space in front of the hunter.
    let dir = arm.normalize_or_zero();
    for allowance in [0.5, 1.5, 2.5, 3.5] {
        let length = limit.min(full) - allowance;
        if length <= 0. {
            break;
        }
        let extra = allowance * 0.14;
        let from = pivot + dir * extra;
        let to = from + dir * length;
        let stop = ground.boom(from, to, RADIUS + extra);
        if stop != to {
            limit = limit.min(allowance + (stop - from).length());
        }
    }
    // Only an actual obstruction can push the eye into the head.
    limit.max(0.6)
}

/// Limit the angular acceleration on target acquisition and release it
/// as the reticle catches up. Manual mouse input bypasses this filter.
#[derive(Default)]
pub struct Pan {
    yaw: f32,
    pitch: f32,
}

impl Pan {
    pub fn follow(&mut self, from: [f32; 2], goal: [f32; 2], rate: f32) -> [f32; 2] {
        let axis = |v: &mut f32, delta: f32, limit: f32| {
            let error = delta.sin().atan2(delta.cos());
            // Equivalent angles either side of a full turn differ by a
            // few ULPs in f32. Settle instead of alternating tiny steps.
            if error.abs() < 1e-6 {
                *v = 0.;
                return 0.;
            }
            let target = if error.abs() < 0.003 {
                error
            } else {
                (error * 0.39).clamp(-limit, limit)
            };
            let gain = limit * 0.27;
            *v += (target - *v).clamp(-gain, gain);
            // A target can cross the reticle during a dodge. Never let
            // residual motion carry the bow through the new aim point.
            *v = (*v).clamp(error.min(0.), error.max(0.));
            *v
        };
        [
            axis(&mut self.yaw, goal[0] - from[0], rate),
            axis(&mut self.pitch, goal[1] - from[1], rate * 0.49),
        ]
    }
}

struct Crown {
    center: Vec3,
    radius: f32,
}

#[derive(Default)]
pub struct Brush {
    crowns: Vec<Crown>,
    widest: f32,
}

impl Brush {
    pub fn new(ground: &TerrainRuntime) -> Self {
        let mut brush = Self::default();
        for tree in &ground.scene.plants {
            if tree.trunk > 0. || !ground.scene.woodland.contains_key(&tree.asset) {
                continue;
            }
            let Some(y) = ground.detail.height(tree.xz) else {
                continue;
            };
            // Inscribe the dense core of the local shrub stock, leaving
            // the sparse tips free to brush the edge of the picture.
            let [x, z] = tree.xz;
            let radius = tree.scale * 0.87;
            brush.widest = brush.widest.max(radius);
            brush.crowns.push(Crown {
                center: Vec3::new(x, y + 0.98 * tree.scale, z),
                radius,
            });
        }
        brush
            .crowns
            .sort_unstable_by(|a, b| a.center.x().total_cmp(&b.center.x()));
        brush
    }

    pub(super) fn limit(&self, pivot: Vec3, end: Vec3) -> f32 {
        let arm = end - pivot;
        let dir = arm.normalize_or_zero();
        let margin = self.widest + 1.24;
        let min = pivot.x().min(end.x()) - margin;
        let max = pivot.x().max(end.x()) + margin;
        let first = self.crowns.partition_point(|c| c.center.x() < min);
        let full = arm.length();
        let mut length = f32::INFINITY;
        for crown in &self.crowns[first..] {
            if crown.center.x() > max {
                break;
            }
            let v = crown.center - pivot;
            let t = v.dot(dir);
            if t <= 0. || t > full + margin {
                continue;
            }
            let r = crown.radius + 0.19;
            let side = (v - dir * t).length();
            if side < r + 1.05 {
                // Never let a passable bush pin the camera at the
                // hunter's head. Walls and solid trunks still take priority.
                // A tangent sphere intersection can pop a full metre in
                // one turn. Ease in before reaching the crown and use
                // the inner parabola as a conservative contact surface.
                let weight = ((r + 1.05 - side) / 1.05).clamp(0., 1.) * t.min(1.);
                let stop = (t - r + 0.45 * side * side / r).max(1.55);
                if stop < full {
                    length = length.min(full + (stop - full) * weight);
                }
            }
        }
        length
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rehearsal::CLEAR;

    #[test]
    fn a_fleeing_stag_widens_the_view_only_near_the_edge_ahead() {
        let bend = Vec3::new(9., 0., -5.);
        assert_eq!(pursuit(bend, 0.), 1.);
        assert_eq!(pursuit(-bend, 0.), 0.);
        assert_eq!(pursuit(bend * 3., 0.), 0.);
        assert_eq!(pursuit(bend, heading(bend)), 0.);
        assert!(pursuit(Vec3::new(6., 0., -5.), 0.) < pursuit(bend, 0.));
    }

    #[test]
    fn the_extra_setback_only_applies_to_a_lowered_bow() {
        assert_eq!(downhill(-1., -0.5), 0.);
        assert_eq!(downhill(1., 0.1), 0.);
        assert_eq!(downhill(0.5, -0.2), 0.155);
        assert_eq!(downhill(1., -0.4), 0.62);
    }

    /// A thin post beside the line of sight, still outside the near plane.
    struct Post;
    impl Ground for Post {
        fn stand(&self, xz: [f32; 2]) -> Result<Vec3> {
            CLEAR.stand(xz)
        }
        fn walk(&self, feet: Vec3, step: Vec3) -> Vec3 {
            feet + step
        }
        fn hit(&self, origin: Vec3, delta: Vec3) -> Option<Vec3> {
            CLEAR.hit(origin, delta)
        }
        fn brush(&self) -> Brush {
            Brush::default()
        }
        fn boom(&self, pivot: Vec3, goal: Vec3, radius: f32) -> Vec3 {
            let delta = goal - pivot;
            let direction = delta.normalize_or_zero();
            let center = Vec3::new(0.86, 0., 1.8);
            let t = (center - pivot).dot(direction);
            let offset = (center - pivot - direction * t).length();
            let r = radius + 0.2;
            if t <= 0. || offset >= r {
                goal
            } else {
                let hit = t - (r * r - offset * offset).sqrt();
                pivot + direction * hit.clamp(0., delta.length())
            }
        }
    }

    #[test]
    fn running_or_turning_towards_a_post_prepares_the_camera_before_impact() {
        let end = Vec3::Z * 4.35;
        assert_eq!(Post.boom(Vec3::ZERO, end, RADIUS), end);
        let range = |travel, turn| approach(&Post, Vec3::ZERO, end, travel, turn);
        let away = range(-Vec3::X * 0.095, 0.05);
        let across = range(Vec3::X * 0.095, 0.);
        let turn = range(Vec3::ZERO, -0.055);
        assert!(across < away && across < end.length());
        assert!(turn < away && turn < end.length());
        let shift = Vec3::X * 4.;
        assert!(approach(&Post, shift, shift + end, Vec3::ZERO, -0.055).is_infinite());
    }

    #[test]
    fn acquisition_takes_the_short_arc_and_settles_on_the_target() {
        let mut pan = Pan::default();
        let mut from = [3.1, 0.];
        let goal = [-2.62, -0.22];
        for frame in 0..45 {
            let [x, y] = pan.follow(from, goal, 0.068);
            if frame == 0 {
                assert!(x > 0. && x < 0.022)
            }
            assert!(
                (0.0..=0.068).contains(&x) && (-0.034..=0.0).contains(&y),
                "{frame} {x} {y}"
            );
            from[0] += x;
            from[1] += y;
        }
        assert!((from[0] - goal[0] - std::f32::consts::TAU).abs() < 1e-5);
        assert!((from[1] - goal[1]).abs() < 1e-5);
        assert_eq!(pan.follow(from, goal, 0.068), [0.; 2]);
    }

    #[test]
    fn leaves_behind_or_beside_the_arm_do_not_retract_it() {
        let brush = Brush {
            crowns: vec![Crown {
                center: Vec3::Z * 3.,
                radius: 0.8,
            }],
            widest: 0.8,
        };
        let end = Vec3::Z * 4.;
        assert!((brush.limit(Vec3::ZERO, end) - 2.01).abs() < 0.001);
        assert!(brush.limit(Vec3::ZERO, -end).is_infinite());
        let offset = Vec3::X * 2.1;
        assert!(brush.limit(offset, end + offset).is_infinite());
        assert_eq!(brush.limit(Vec3::Z * 2., end), 1.55);
    }
}
