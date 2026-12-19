use super::*;
use sashiko_renderer::pbr::{Projection, ViewInput};

#[derive(Clone, Copy)]
pub(super) struct Lens {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
}
pub(super) const FOCAL: f32 = 1.84;
impl Lens {
    pub fn look(at: [f32; 3], target: [f32; 3]) -> Self {
        let eye = Vec3::from(at);
        let d = (Vec3::from(target) - eye).normalize_or_zero();
        Self {
            eye,
            yaw: d.x().atan2(-d.z()),
            pitch: d.y().asin(),
        }
    }
    pub fn preset(index: usize) -> Self {
        match index % 6 {
            1 => Self::look([15., 57., 24.], [-3., 0., -9.]),
            2 => Self::look([-5.1, 1.21, 6.35], [-3.55, 0.35, 1.46]),
            3 => Self::look([1.05, 0.62, 3.55], [0.38, 0.57, -3.45]),
            4 => Self::look([-3.45, 4.2, 4.45], [-6.8, 0.57, 0.]),
            5 => Self::look([-11., 7., 14.], [0., 1.1, -8.]),
            _ => Self::look([-3.66, 1.79, 8.16], [-0.42, 0.91, -6.5]),
        }
    }
    pub fn axes(self) -> [Vec3; 3] {
        let (s, c) = self.yaw.sin_cos();
        let (v, h) = self.pitch.sin_cos();
        let forward = Vec3::new(h * s, v, -h * c);
        let right = Vec3::new(c, 0., s);
        [right, right.cross(forward), forward]
    }
    pub fn view(self, [w, h]: [u32; 2]) -> Result<ViewInput> {
        let [r, u, f] = self.axes();
        let near = 0.075;
        let far = 550.;
        let a = far / (far - near);
        let b = -near * a;
        let x = r * (FOCAL * h as f32 / w as f32);
        let y = -u * FOCAL;
        let col = |axis: Vec3| [x.dot(axis), y.dot(axis), a * f.dot(axis), f.dot(axis)];
        let mut t = col(-self.eye);
        t[2] += b;
        Ok(ViewInput::new(
            [col(Vec3::X), col(Vec3::Y), col(Vec3::Z), t],
            self.eye.to_array(),
            f.to_array().map(f64::from),
            [near, far],
            Projection::Perspective,
        )?)
    }
    pub fn scripted(scene: Scene, frame: u32, feet: Vec3) -> Self {
        let t = (frame - 1) as f32 / 64.;
        match scene {
            Scene::Generation => Self::look([11. + 7. * t, 57., 25. - 4. * t], [-3., 0., -9.]),
            Scene::Erosion => Self::look([9., 28., 5.], [-22., 8., -16.]),
            Scene::Edit => Self::preset(4),
            // Cross both shared edges at their common corner, clear of the
            // east-bank cedars, with the ground still visible at each end.
            Scene::Seam => Self::look(
                [-5.6 + t * 11.2, 5.8, 3.2 - t * 6.4],
                [-4.1 + t * 8.2, 0., -2.8 - t * 6.4],
            ),
            Scene::Walk => Self::look(
                (feet + Vec3::Y * 1.55).to_array(),
                (feet + Vec3::new(3.1 - 6.4 * t, 0.4, 4.1)).to_array(),
            ),
            Scene::Water => Self::preset(2),
            _ => Self::preset(0),
        }
    }
}
