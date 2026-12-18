use crate::texture::Image;
use sashiko_vegetation_cook::{Vec3, Vertex};

pub(crate) struct Panel<'a> {
    pub pixels: &'a mut [[u8; 4]],
    pub depth: Vec<f32>,
    pub offset: usize,
    pub width: usize,
    pub side: usize,
    pub shaded: bool,
}
impl Panel<'_> {
    pub fn draw(&mut self, v: [Vertex; 3], p: [Vec3; 3], image: &Image) {
        let range = |axis: usize| {
            let [a, b, c] = p.map(|q| q[axis]);
            a.min(b).min(c).floor() as usize..(a.max(b).max(c).ceil() as usize).min(self.side)
        };
        let div = (p[1] - p[0]).cross(p[2] - p[0]).z();
        if div.abs() < 1e-7 {
            return;
        }
        let sun = Vec3::new(-0.53, 0.74, 0.42);
        let light = v.map(|k| 0.72 + 0.28 * k.normal.dot(sun));
        for y in range(1) {
            for x in range(0) {
                let d = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 0.) - p[0];
                let b = d.cross(p[2] - p[0]).z() / div;
                let c = (p[1] - p[0]).cross(d).z() / div;
                let a = 1. - b - c;
                if a.min(b).min(c) < 0. {
                    continue;
                }
                let interp = |f: [f32; 3]| a * f[0] + b * f[1] + c * f[2];
                let z = interp(p.map(Vec3::z));
                let depth = &mut self.depth[y * self.side + x];
                if z < *depth {
                    continue;
                }
                let uv = |i: usize| {
                    ((interp(v.map(|v| v.uv[i])).rem_euclid(1.) * image.side as f32) as usize)
                        % image.side
                };
                let [r, g, b, alpha] = image.at(uv(0), uv(1));
                if alpha < crate::texture::TWIG_ALPHA {
                    continue;
                }
                let shade = if self.shaded { interp(light) } else { 1. };
                let [r, g, b] = [r, g, b].map(|n| (n as f32 * shade) as u8);
                self.pixels[self.offset + y * self.width + x] = [r, g, b, 255];
                *depth = z;
            }
        }
    }
}
