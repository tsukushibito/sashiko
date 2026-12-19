use super::*;
use sashiko_renderer::pbr::{Projection, ViewInput};

#[derive(Clone, Copy)]
pub(super) struct Lens {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
}
pub(super) const FOCAL: f32 = 1.84;

/// Absolute coordinates keep before/after captures registered when new ruts
/// change the surface. The editor's close view instead follows the ground.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(super) enum Survey {
    Meadow,
    Strip,
    Sweep,
    Approach,
    Road,
    Shoulder,
    Bank,
    Pool,
    Stream,
    Overhead,
    Grazing,
    Sky,
    Ford,
    Rut,
    Wade,
    Pan,
}
impl Survey {
    /// Horizontal motor input, independent of the lens. The rain sequence
    /// takes the first steps into the rut only once a real pool has formed.
    pub fn walk(self, n: u32) -> Option<([f32; 2], Vec3)> {
        match self {
            Self::Ford => Some((
                [-2.77, -3.62],
                Vec3::X * if (15..216).contains(&n) { 0.027 } else { 0. },
            )),
            Self::Wade => Some((
                [-4.79, 5.03],
                -Vec3::Z * if (99..196).contains(&n) { 0.031 } else { 0. },
            )),
            _ => None,
        }
    }
    pub fn lens(self, n: u32) -> Lens {
        match self {
            Self::Meadow => Lens::look([-7.62, 0.733, 0.17], [-8.07, 0.33, 0.]),
            Self::Strip => Lens::look([-17., 8.8, 0.], [-7.4, 0.33, 0.]),
            Self::Sweep => {
                let z = -6. + 12. * (n - 1) as f32 / 240.;
                Lens::look([-7.22, 1.15 - z * 0.018, z], [-8.26, 0.33 - z * 0.018, z])
            }
            Self::Approach => {
                let t = (n - 1) as f32 / 240.;
                let u = t * t * (3. - 2. * t);
                let z = 7.8 - 7.25 * u;
                let x = -4.04 - 0.65 * u;
                let h = 1.55 - 1.15 * u;
                Lens::look(
                    [x, 0.33 - 0.018 * z + h, z],
                    [x + 0.15, 0.33, z - 0.39 - 3.45 * (1. - u)],
                )
            }
            Self::Road => Lens::look([-4.45, 0.726, 0.], [-4.57, 0.33, -0.14]),
            Self::Shoulder => Lens::look([-5.17, 0.75, -0.4], [-5.38, 0.36, -0.88]),
            Self::Bank => Lens::look([-2.39, 0.813, -2.9], [-2.03, 0.3, -3.55]),
            Self::Pool => Lens::look([-4.18, 0.87, 5.37], [-4.58, 0.2, 3.66]),
            Self::Overhead => Lens::look([-1.79, 2.53, -3.5], [-1.79, 0.21, -3.501]),
            Self::Grazing => Lens::look([-1.47, 0.69, 1.91], [-0.47, 0.32, -6.27]),
            Self::Sky => Lens::look([-1.47, 0.69, 1.91], [-0.47, 6.42, -6.27]),
            Self::Ford => {
                let x = -2.77 + 0.027 * n.saturating_sub(14).min(201) as f32;
                Lens::look([x - 0.52, 1.36, -3.30], [x + 0.16, 0.21, -3.62])
            }
            Self::Rut => Lens::look([-4.26, 0.735, 4.37], [-4.95, 0.26, 3.13]),
            Self::Wade => {
                let z = 5.03 - 0.031 * n.saturating_sub(98).min(97) as f32;
                Lens::look([-4.53, 1.15, z + 0.44], [-4.78, 0.22, z - 0.12])
            }
            Self::Pan => {
                let u = (n - 1) as f32 / 240.;
                let a = (u * std::f32::consts::PI).sin();
                Lens::look(
                    [-2.73 + 1.51 * a, 0.94 + 0.42 * a, 0.9 - 6.5 * u],
                    [-1.15, 0.16, -3.61 - 3.46 * u],
                )
            }
            Self::Stream => Lens::look([-3.56, 1.83, 6.7], [-3.15, 0.1, 2.15]),
        }
    }
}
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
    pub fn close_to(&mut self, ground: &Ground) {
        let p = self.eye;
        self.eye = Vec3::new(
            p.x(),
            ground.detail.height([p.x(), p.z()]).unwrap() + 0.4,
            p.z(),
        );
    }
    pub fn preset(index: usize) -> Self {
        match index {
            10 => Survey::Meadow.lens(1),
            11 => Survey::Strip.lens(1),
            12..=16 => {
                let z = (index as f32 - 14.) * 3.;
                Self::look(
                    [-7.62, 0.733 - z * 0.018, z + 0.17],
                    [-8.07, 0.33 - z * 0.018, z],
                )
            }
            6 => Survey::Road.lens(1),
            7 => Survey::Shoulder.lens(1),
            8 => Survey::Bank.lens(1),
            9 => Survey::Pool.lens(1),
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
