//! A tree can matter even behind the camera. Clip its entire shadow ray
//! against the four sides of the view before emitting any render objects.
pub(super) mod layer;
use super::{CameraView, Sun, Vec3, shadows};
use sashiko_renderer_pbr::pbr::Projection;

pub(super) struct Visibility {
    eye: Vec3,
    sides: [(Vec3, f32); 4],
    guard: f32,
    forward: Vec3,
    to_sun: f32,
    distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Contribution {
    None,
    CameraOnly,
    Caster,
}

impl Visibility {
    pub(super) fn new(view: CameraView, sun: Sun) -> Option<Self> {
        let Projection::SymmetricPerspective {
            vertical_fov_degrees,
            aspect,
        } = view.camera.projection()
        else {
            return None;
        };
        let m = view.camera.clip_from_world();
        let row = |i: usize| Vec3::new(m[0][i], m[1][i], m[2][i]);
        // Widen each side by two pixels for projection jitter and rounding.
        let forward = row(3);
        let [x, y] = view.extent.map(|n| forward * (1. + 4. / n as f32));
        let light = Vec3::from_array(sun.direction());
        let sides = [x + row(0), x - row(0), y + row(1), y - row(1)].map(|n| {
            let n = n.normalize_or_zero();
            (n, n.dot(light))
        });
        // Even a sphere about the eye containing the far split fits the
        // following radius. Leave extra texels for snapping, PCF and bias.
        let settings = shadows();
        let half = (vertical_fov_degrees.to_radians() * 0.5).tan();
        let radius = settings.distance * (1. + half * half * (1. + aspect * aspect)).sqrt();
        let guard = (5. + settings.normal_offset_texels) * 2. * radius / settings.resolution as f32;
        Some(Self {
            eye: view.camera.eye().into(),
            sides,
            guard,
            forward,
            to_sun: forward.dot(light),
            distance: settings.distance,
        })
    }

    pub(super) fn intersects(&self, center: Vec3, radius: f32) -> bool {
        let offset = center - self.eye;
        self.sides.iter().all(|(n, _)| n.dot(offset) >= -radius)
    }

    pub(super) fn test(&self, center: Vec3, radius: f32) -> Contribution {
        // Every potential receiver lies along center - t * light, t >= 0,
        // expanded by the prototype sphere. t = 0 includes the camera pass.
        let offset = center - self.eye;
        let mut enter = 0f32;
        let mut exit = f32::INFINITY;
        for &(normal, slope) in &self.sides {
            let d = normal.dot(offset) + radius + self.guard;
            if slope > 0. {
                exit = exit.min(d / slope);
            } else if slope < 0. {
                enter = enter.max(d / slope);
            } else if d < 0. {
                return Contribution::None;
            }
            if exit < enter {
                return Contribution::None;
            }
        }
        // Camera visibility extends beyond the last cascade. Check the
        // nearest possible receiver along the clipped ray separately.
        let nearest = if self.to_sun > 0. { exit } else { enter };
        let depth = self.forward.dot(offset) - self.to_sun * nearest;
        if depth <= self.distance + radius + self.guard {
            Contribution::Caster
        } else if enter == 0. {
            Contribution::CameraOnly
        } else {
            Contribution::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko::space::OrbitView;
    use sashiko_renderer_pbr::view::ViewId;

    fn perspective(light: [f32; 3]) -> Visibility {
        let pose = OrbitView {
            eye: Vec3::ZERO,
            forward: -Vec3::Z,
        };
        let view = pose.view(ViewId(0), [1080; 2], 90., [0.1, 300.]).unwrap();
        Visibility::new(view, Sun::from_lux(light, [1.; 3], 1000.).unwrap()).unwrap()
    }

    #[test]
    fn side_light_keeps_offscreen_casters_only_on_the_sunward_side() {
        let side = perspective([1., 0., 0.]);
        assert_eq!(
            side.test(Vec3::new(30., 0., -10.), 1.),
            Contribution::Caster
        );
        assert_eq!(side.test(Vec3::new(-30., 0., -10.), 1.), Contribution::None);
        assert_eq!(
            side.test(Vec3::new(-12., 0., -10.), 3.),
            Contribution::Caster
        );
        assert_eq!(
            side.test(Vec3::new(0., 0., -120.), 1.),
            Contribution::CameraOnly
        );
        assert_eq!(side.test(Vec3::new(0., 0., 30.), 1.), Contribution::None);
    }

    #[test]
    fn a_shadow_can_cross_the_eye_plane() {
        let light = Vec3::new(0.3, 0.45, 1.).normalize_or_zero();
        let view = perspective(light.to_array());
        for z in [5., 30., 90.] {
            for dir in [-0.999, 0., 0.999] {
                let receiver = Vec3::new(z * dir, -z * dir, -z);
                for t in [0., 15., 70.] {
                    assert_eq!(view.test(receiver + light * t, 0.1), Contribution::Caster);
                }
            }
        }
        assert_eq!(view.test(Vec3::new(-150., 0., 2.), 2.), Contribution::None);
    }
}
