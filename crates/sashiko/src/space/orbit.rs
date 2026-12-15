use crate::math::Vec3;
#[cfg(feature = "physics")]
use crate::physics::{Bodies, PhysicsWorld};

/// Third-person boom. Retract immediately, ease back only into clear space.
/// Use one instance per camera. Positive yaw turns toward +X, positive pitch raises the eye.
#[cfg(feature = "physics")]
pub struct OrbitCamera {
    distance: f32,
    radius: f32,
    current: f32,
}

/// A camera pose shared by authoring tools and physics-based orbit cameras.
#[derive(Clone, Copy, Debug)]
pub struct OrbitView {
    pub eye: Vec3,
    pub forward: Vec3,
}

#[cfg(feature = "physics")]
impl OrbitCamera {
    pub fn new(distance: f32, radius: f32) -> Result<Self, &'static str> {
        if !distance.is_finite() || !(0. < radius && radius < distance) {
            return Err("expected a positive radius smaller than the camera distance");
        }
        Ok(Self {
            distance,
            radius,
            current: distance,
        })
    }

    /// `pivot` should be inside the character at shoulder height. Angles in radians.
    /// `recovery` is the fraction of remaining distance restored this tick (1 for a cut).
    pub fn follow(
        &mut self,
        world: &PhysicsWorld,
        pivot: Vec3,
        yaw: f32,
        pitch: f32,
        recovery: f32,
    ) -> Result<OrbitView, &'static str> {
        if !(0.0..=1.).contains(&recovery)
            || !yaw.is_finite()
            || !pitch.is_finite()
            || !pivot.to_array().into_iter().all(f32::is_finite)
        {
            return Err("invalid camera target, angles or recovery");
        }
        let (sin_y, cos_y) = yaw.sin_cos();
        let (sin_p, cos_p) = pitch.clamp(-1.56, 1.56).sin_cos();
        let forward = Vec3::new(sin_y * cos_p, -sin_p, -cos_y * cos_p);
        let limit = world
            .sweep_ball(pivot, self.radius, -forward * self.distance, Bodies::All)
            .map_or(self.distance, |hit| {
                self.distance * hit.fraction.clamp(0., 1.)
            });
        self.current = (self.current + (limit - self.current) * recovery).min(limit);
        Ok(OrbitView {
            eye: pivot - forward * self.current,
            forward,
        })
    }
}

#[cfg(feature = "rendering")]
impl OrbitView {
    /// Build a symmetric perspective view with the renderer's top-origin Y convention.
    pub fn view(
        self,
        id: sashiko_renderer::pipeline::ViewId,
        extent: [u32; 2],
        fov_y_degrees: f32,
        clip: [f32; 2],
    ) -> sashiko_renderer::pipeline::PipelineResult<sashiko_renderer::pipeline::CameraView> {
        use sashiko_renderer::{
            pbr::{Projection, ViewInput},
            pipeline::CameraView,
        };
        let [near, far] = clip;
        let forward = glam::Vec3::from_array(self.forward.to_array()).normalize_or_zero();
        if extent.contains(&0)
            || !(0. < fov_y_degrees
                && fov_y_degrees < 180.
                && near > 0.
                && near < far
                && far.is_finite())
            || forward.cross(glam::Vec3::Y).length_squared() < f32::EPSILON
        {
            return Err("invalid perspective camera".into());
        }
        let aspect = extent[0] as f32 / extent[1] as f32;
        let mut projection =
            glam::Mat4::perspective_rh(fov_y_degrees.to_radians(), aspect, near, far);
        projection.y_axis.y *= -1.;
        let view = glam::Mat4::look_to_rh(self.eye.to_array().into(), forward, glam::Vec3::Y);
        Ok(CameraView {
            id,
            extent,
            camera: ViewInput::new(
                (projection * view).to_cols_array_2d(),
                self.eye.to_array(),
                forward.as_dvec3().to_array(),
                clip,
                Projection::SymmetricPerspective {
                    vertical_fov_degrees: fov_y_degrees,
                    aspect,
                },
            )?,
        })
    }
}

#[cfg(all(test, feature = "physics"))]
mod tests {
    use super::*;
    use crate::{math::Pose3, physics::BodyKind};

    #[test]
    fn retracts_for_thin_wall_then_recovers_without_snapping() {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let (wall, _) = world
            .add_box(
                Pose3::from_translation(Vec3::Z * 2.),
                Vec3::new(1., 2., 0.01),
                BodyKind::Fixed,
            )
            .unwrap();
        world.synchronize();
        let mut camera = OrbitCamera::new(5., 0.2).unwrap();
        let blocked = camera.follow(&world, Vec3::ZERO, 0., 0., 0.25).unwrap();
        assert!((blocked.eye.z() - 1.79).abs() < 0.001);
        world.remove_body(wall).unwrap();
        world.synchronize();
        let clear = camera.follow(&world, Vec3::ZERO, 0., 0., 0.25).unwrap();
        assert!((2.5..2.7).contains(&clear.eye.z()));
        let side = camera
            .follow(&world, Vec3::ZERO, std::f32::consts::FRAC_PI_2, 0., 1.)
            .unwrap();
        assert!((side.eye.x() + 5.).abs() < 1e-5);
        #[cfg(feature = "rendering")]
        side.view(
            sashiko_renderer::pipeline::ViewId(1),
            [1280, 720],
            60.,
            [0.1, 100.],
        )
        .unwrap();
    }
}
