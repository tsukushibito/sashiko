//! Focus tracking and passable foliage along the third-person arm.
use super::*;
use sashiko::landscape::TerrainRuntime;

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
