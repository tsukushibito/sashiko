use super::*;

pub use sashiko::landscape::render::{FOCAL, Lens};
pub(super) const PLUMES: usize = 18;
pub(super) const VERGE_SHADOW: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(super) enum GrassRoute {
    Diagonal,
    Verge,
    Retreat,
    Rise,
    Inside,
    Outside,
}
impl GrassRoute {
    // Same patch as the close-up of the summer roots and autumn plumes.
    // The two static cameras straddle its former 4.5 m caster boundary.
    // Use the actual terrain elevation of the one-metre cell for both.
    pub fn verge(self, ground: &Ground, tick: u32) -> Result<Lens> {
        let floor = ground
            .detail
            .height([-5.5, 4.5])
            .ok_or("verge outside terrain")?;
        Ok(self.at(floor, tick))
    }

    fn at(self, floor: f32, tick: u32) -> Lens {
        let t = tick.saturating_sub(1).min(240) as f32 / 240.;
        let (z, y, yaw, pitch) = match self {
            Self::Verge => (7.2 - 6.4 * t, 1.37, -0.22, -0.34),
            Self::Retreat => (0.45 + 14. * t, 0.64 + 1.12 * t, -0.09, -0.36 + 0.25 * t),
            Self::Rise => {
                // Stay above the valley walls. The centre travels through
                // the overhead L2 extension, both distant cuts and the ground.
                let d = 14. + 94. * t * t;
                return Lens::look([-5.5, floor + 0.8 * d, 4.5 + 0.6 * d], [-5.5, floor, 4.5]);
            }
            Self::Inside | Self::Outside => {
                let dz = (4.5_f32.powi(2) - 1.25_f32.powi(2) - 1.37_f32.powi(2)).sqrt();
                let offset = if self == Self::Inside { -0.001 } else { 0.001 };
                (dz + offset, 1.37, -0.22, -0.34)
            }
            Self::Diagonal => unreachable!("the diagonal follows the ground"),
        };
        Lens {
            eye: Vec3::new(-4.25, floor + y, 4.5 + z),
            yaw,
            pitch,
        }
    }
}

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
    Valley,
    EastWall,
    WestSpur,
    RoadCut,
    UnderShelf,
    OnShelf,
    RavinePass,
    /// Traverse both ways continuously, even during long profiling runs.
    RavineLoop,
    Quarry,
    Specimen,
    Mineral,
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
            Self::Valley => Lens::preset(5),
            Self::Quarry => Lens::look([1.4, 6.8, 13.5], [0., 1., -3.]),
            Self::Specimen => Lens::look([-1.25, 1.37, 4.45], [-1.8, 1.3, 0.]),
            Self::Mineral => Lens::look([-1.56, 1.29, 1.77], [-1.67, 1.18, 0.64]),
            Self::EastWall => Lens::look([9., 6., -25.], [24.5, 11., -40.]),
            Self::WestSpur => Lens::look([-13., 6.7, -14.], [-19., 8.2, -19.]),
            Self::RoadCut => Lens::look([-11.8, 5.1, -83.], [-14., 5.5, -95.]),
            Self::UnderShelf => Lens::look([16.5, 3.91, -40.], [12., 4.93, -43.]),
            Self::OnShelf => Lens::look([16.5, 12.2, -40.], [14.8, 9.9, -41.]),
            Self::RavinePass | Self::RavineLoop => {
                // Preserve the original 241-frame pass and hold. The loop
                // avoids counting a stationary tail as part of a moving test.
                let frame = n.saturating_sub(1);
                let offset = if matches!(self, Self::RavineLoop) {
                    240 - (frame % 480).abs_diff(240)
                } else {
                    frame.min(240)
                };
                let t = offset as f32 / 240.;
                let u = t * t * (3. - 2. * t);
                Lens::look(
                    [-11. + 20. * u, 7. - u, 14. - 39. * u],
                    [24.5 * u, 1.1 + 9.9 * u, -8. - 32. * u],
                )
            }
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
pub(super) trait Presets {
    fn preset(i: usize) -> Self;
    fn scripted(scene: Scene, frame: u32, feet: Vec3) -> Self;
    fn place_on(&mut self, ground: &Ground);
    fn close_to(&mut self, ground: &Ground, clearance: f32);
    fn set_preset_height(&mut self, ground: &Ground, choice: Option<usize>);
}
impl Presets for Lens {
    fn set_preset_height(&mut self, ground: &Ground, choice: Option<usize>) {
        match choice {
            Some(10 | 12..=16) => self.close_to(ground, 0.4),
            Some(17) => self.close_to(ground, 0.3),
            Some(PLUMES) => self.close_to(ground, 1.35),
            Some(19) => self.close_to(ground, 0.6),
            Some(VERGE_SHADOW) => {
                // Retain the interactive terrain's placement and floor
                // clearance if the stand has moved since the comparison.
                if let Ok(reference) = GrassRoute::Inside.verge(ground, 1) {
                    let p = self.eye;
                    let floor = ground.detail.height([p.x(), p.z()]).unwrap_or(0.);
                    self.eye = Vec3::new(p.x(), reference.eye.y().max(floor + 0.18), p.z());
                } else {
                    self.close_to(ground, 1.37);
                }
            }
            _ => {}
        }
    }
    fn place_on(&mut self, ground: &Ground) {
        let g = ground.detail.base().grid();
        let [lo, hi] = g.bounds();
        let offset = |i: usize, d: f32| {
            ((lo[i] + hi[i]) * 0.5 + d).clamp(lo[i] + g.spacing(), hi[i] - g.spacing())
        };
        let x = offset(0, self.eye.x());
        let z = offset(1, self.eye.z());
        let floor = ground.detail.height([x, z]).unwrap_or_default();
        self.eye = Vec3::new(x, self.eye.y().max(floor + 0.18), z);
    }
    fn close_to(&mut self, ground: &Ground, clearance: f32) {
        let p = self.eye;
        self.eye = Vec3::new(
            p.x(),
            ground.detail.height([p.x(), p.z()]).unwrap_or(p.y()) + clearance,
            p.z(),
        );
    }
    fn preset(index: usize) -> Self {
        match index {
            // The same western verge, first at the roots and then against the afternoon sun.
            17 => Self::look([-5.6, 0.3, 4.1], [-6.2, 0.13, 4.4]),
            PLUMES => Self::look([-5.6, 1.35, 4.1], [-6.6, 1.52, 4.6]),
            19 => Self::look([-4.15, 0.6, 3.95], [-5.55, 0.08, 4.18]),
            VERGE_SHADOW => GrassRoute::Inside.at(0., 1),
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
    fn scripted(scene: Scene, frame: u32, feet: Vec3) -> Self {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ravine_loop_reverses_without_duplicating_a_frame() {
        for n in [1, 7, 120, 240, 241] {
            let p = Survey::RavinePass.lens(n);
            for i in [n, 482 - n, n + 480] {
                let q = Survey::RavineLoop.lens(i);
                assert_eq!((p.eye, p.yaw, p.pitch), (q.eye, q.yaw, q.pitch));
            }
        }
        assert_ne!(
            Survey::RavineLoop.lens(241).eye,
            Survey::RavineLoop.lens(242).eye
        );
        assert_eq!(
            Survey::RavinePass.lens(241).eye,
            Survey::RavinePass.lens(661).eye
        );
    }

    #[test]
    fn verge_moves_both_ways_through_the_former_shadow_limit() {
        let distance = |r: GrassRoute, n| (r.at(0.41, n).eye - Vec3::new(-5.5, 0.41, 4.5)).length();
        let near = distance(GrassRoute::Inside, 1);
        let far = distance(GrassRoute::Outside, 1);
        let lens = Lens::preset(VERGE_SHADOW);
        assert_eq!(lens.eye, GrassRoute::Inside.at(0., 1).eye);
        assert!((distance(GrassRoute::Rise, 1) - 14.).abs() < 1e-4);
        assert!((distance(GrassRoute::Rise, 241) - 108.).abs() < 1e-4);
        assert!(near < 4.5 && far > 4.5 && far - near <= 0.002);
        assert!(distance(GrassRoute::Verge, 1) > far && distance(GrassRoute::Verge, 241) < near);
        assert!(
            distance(GrassRoute::Retreat, 1) < near && distance(GrassRoute::Retreat, 241) > 12.
        );
        assert_eq!(
            distance(GrassRoute::Verge, 241),
            distance(GrassRoute::Verge, 960)
        );
    }
}
