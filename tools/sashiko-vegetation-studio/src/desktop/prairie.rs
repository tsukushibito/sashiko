//! Finite camera test course, independent of game projects. Each tile is an
//! affine plane. A separable height function makes shared edges coincide exactly.
use sashiko_vegetation_cook::Vec3;
pub const EDGE: f32 = 128.;
#[derive(Clone, Copy)]
pub struct Walk {
    pub x: f32,
    pub z: f32,
    pub height: f32,
    pub pitch: f32,
    pub yaw: f32,
}
impl Default for Walk {
    fn default() -> Self {
        Self {
            x: -4.,
            z: 7.,
            height: 1.6,
            pitch: 0.16,
            yaw: -0.32,
        }
    }
}
impl Walk {
    pub fn drag(&mut self, x: f32, y: f32, pan: bool) {
        if pan {
            self.advance(-x * 0.018, y * 0.018, 0.)
        } else {
            self.yaw -= x * 0.005;
            self.pitch = (self.pitch + y * 0.004).clamp(-1.28, 1.545);
        }
    }
    pub fn advance(&mut self, right: f32, forward: f32, rise: f32) {
        let (s, c) = self.yaw.sin_cos();
        self.x = (self.x + right * c - forward * s).clamp(-EDGE + 2., EDGE - 2.);
        self.z = (self.z - right * s - forward * c).clamp(-EDGE + 2., EDGE - 2.);
        self.height = (self.height + rise).clamp(0.3, 60.);
    }
    pub fn pose(&self, size: f32) -> (Vec3, Vec3) {
        let (s, c) = self.yaw.sin_cos();
        let (p, q) = self.pitch.sin_cos();
        (
            Vec3::new(
                self.x,
                Plane::under(self.x, self.z, size).height(self.x, self.z) + self.height,
                self.z,
            ),
            Vec3::new(-s * q, -p, -c * q),
        )
    }
    // Analytic so both endpoints and timing are repeatable at any capture rate.
    pub fn route(&mut self, f: f32) {
        let a = f * std::f32::consts::TAU;
        let t = (1. - a.cos()) * 0.5;
        self.x = -4. + t * 9.;
        self.z = 7. - t * 24.;
        self.yaw = -0.36 + 0.36 * (t * 4.).sin();
        self.pitch = 0.14 + 0.08 * (a * 2.).sin();
        self.height = 0.4 + 1.2 * (0.5 - 0.5 * (t * std::f32::consts::PI).cos());
    }
    pub fn aimed(&self, size: f32) -> [i32; 2] {
        let (eye, dir) = self.pose(size);
        for j in 1..=400 {
            let p = eye + dir * (j as f32 * 0.25);
            if p.x().abs().max(p.z().abs()) >= EDGE - 0.5 * size {
                break;
            }
            if p.y() <= Plane::under(p.x(), p.z(), size).height(p.x(), p.z()) {
                return tile(p.x(), p.z(), size);
            }
        }
        let p = eye + dir * 7.;
        let limit = EDGE - size;
        tile(p.x().clamp(-limit, limit), p.z().clamp(-limit, limit), size)
    }
}
pub fn tile(x: f32, z: f32, size: f32) -> [i32; 2] {
    [x, z].map(|v| (v / size).floor() as i32)
}
pub fn stride(side: f32) -> f32 {
    side * (4. / side).floor()
}

#[derive(Clone, Copy)]
pub struct Plane {
    pub x: f32,
    pub z: f32,
    pub y: f32,
    pub dx: f32,
    pub dz: f32,
}
impl Plane {
    pub fn under(x: f32, z: f32, size: f32) -> Self {
        Self::new(tile(x, z, size), size)
    }
    pub fn new([i, j]: [i32; 2], size: f32) -> Self {
        let x = i as f32 * size;
        let z = j as f32 * size;
        let h = |x: f32, z: f32| {
            2.65 * (x * 0.083).sin()
                + 0.62 * (x * 0.162 + 1.9).sin()
                + 2.95 * (z * 0.067 - 0.9).sin()
                + 0.38 * (z * 0.24).cos()
        };
        let y = h(x, z);
        let dx = (h(x + size, z) - y) / size;
        let dz = (h(x, z + size) - y) / size;
        Self {
            x: x + size * 0.5,
            z: z + size * 0.5,
            y: y + (dx + dz) * size * 0.5,
            dx,
            dz,
        }
    }
    pub fn height(&self, x: f32, z: f32) -> f32 {
        self.y + self.dx * (x - self.x) + self.dz * (z - self.z)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_and_adjacent_edges_share_the_drawn_plane() {
        for n in [1., 2., 3., 4.] {
            let size = stride(n);
            for i in -30..30 {
                let a = Plane::new([i, -4], size);
                let b = Plane::new([i + 1, -4], size);
                for z in [a.z - 1., a.z + 1.] {
                    let x = a.x + 0.5 * size;
                    assert!((a.height(x, z) - b.height(x, z)).abs() < 1e-5);
                }
            }
            let mut walk = Walk::default();
            for i in 0..=50 {
                walk.route(i as f32 / 100.);
                let p = walk.pose(size).0;
                walk.route(1. - i as f32 / 100.);
                assert!((p - walk.pose(size).0).length() < 0.0001);
            }
        }
    }
}
