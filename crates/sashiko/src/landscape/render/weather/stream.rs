//! Integrate a small, fixed world grid around the listener. Dry bars
//! contribute nothing. The far ring enters and leaves at zero gain.
use super::*;
use crate::terrain::StreamReach;

pub(super) fn levels(ground: &Ground, reach: StreamReach, lens: Lens) -> ([f32; 2], f32) {
    const PITCH: f32 = 2.25;
    const STEPS: i32 = 6;
    const RANGE: f32 = PITCH * STEPS as f32;
    let [x, z] = [lens.eye.x(), lens.eye.z()];
    if reach.margin([x, z]) <= -RANGE {
        return ([0.; 2], 0.);
    }
    let [u, v] = [x, z].map(|p| (p / PITCH).round());
    let right = lens.axes()[0];
    let mut mix = Mix::default();
    for j in -STEPS..=STEPS {
        for i in -STEPS..=STEPS {
            let point = [(u + i as f32) * PITCH, (v + j as f32) * PITCH];
            let edge = (reach.margin(point) / PITCH).clamp(0., 1.);
            if edge <= 0. || (point[0] - x).hypot(point[1] - z) >= RANGE {
                continue;
            }
            let Some(q) = ground.query(point) else {
                continue;
            };
            if q.river_depth <= 0. {
                continue;
            }
            let offset = Vec3::new(point[0], q.elevation + q.river_depth, point[1]) - lens.eye;
            let rolloff = (1. - offset.dot(offset) / (RANGE * RANGE)).max(0.);
            let speed = q.flow[0].hypot(q.flow[1]);
            mix.add(
                offset,
                right,
                speed,
                q.river_depth,
                rolloff * rolloff * edge,
            );
        }
    }
    mix.output()
}

#[derive(Default)]
struct Mix {
    energy: f32,
    breaking: f32,
    moment: f32,
}

impl Mix {
    fn add(&mut self, offset: Vec3, right: Vec3, speed: f32, depth: f32, gain: f32) {
        let dist2 = 5. + offset.dot(offset);
        let power = gain * speed.min(3.) * (depth * 16.).clamp(0., 1.) / dist2;
        let froude = speed / (9.81 * depth.max(0.055)).sqrt();
        self.energy += power;
        self.breaking += power * ((froude - 0.34) * 1.2).clamp(0., 1.);
        self.moment += power * offset.dot(right) / dist2.sqrt();
    }

    fn output(self) -> ([f32; 2], f32) {
        (
            [0.48 * self.energy.sqrt(), 0.77 * self.breaking.sqrt()].map(|x| x.min(1.)),
            self.moment / self.energy.max(0.001),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calm_pool_riffle_and_both_banks_sound_different() {
        let test = |x, speed, depth| {
            let mut m = Mix::default();
            m.add(Vec3::new(x, -1., 0.), Vec3::X, speed, depth, 1.);
            m.output()
        };
        assert_eq!(test(1., 0., 0.3), ([0.; 2], 0.));
        assert_eq!(test(1., 2., 0.), ([0.; 2], 0.));
        let (pool, _) = test(2., 0.6, 0.5);
        let (rapid, pan) = test(2., 1.9, 0.22);
        assert!(pool[0] > 0. && pool[1] == 0.);
        assert!(rapid[0] > pool[0] && rapid[1] > 0. && pan > 0.);
        assert_eq!(test(-2., 1.9, 0.22), (rapid, -pan));
        assert!(test(9., 1.9, 0.22).0[0] < rapid[0]);
    }
}
