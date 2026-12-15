//! Headless orthographic contact sheets; no window, GPU or generated lighting.
use crate::{
    Result,
    texture::{Image, Maps, save_png},
};
use sashiko_vegetation::*;
use std::path::Path;

const SIDE: usize = 512;

pub(super) fn save(path: &Path, levels: &[&Level], maps: &Maps, yaw: f32) -> Result<Vec<usize>> {
    let width = levels.len() * SIDE;
    let mut coverage = Vec::with_capacity(levels.len());
    let right = Vec3::new(yaw.cos(), 0., yaw.sin());
    let front = right.cross(Vec3::Y);
    let mut span = 0.0_f32;
    let mut top = 0.0_f32;
    let mut bottom = 0.0_f32;
    for l in levels {
        for v in l.wood.vertices.iter().chain(&l.foliage.vertices) {
            span = span.max(v.position.dot(right).abs());
            top = top.max(v.position.y());
            bottom = bottom.min(v.position.y());
        }
    }
    let scale = SIDE as f32 * 0.91 / (top - bottom).max(span * 2.);
    let mut pixels = vec![[241, 240, 235, 255]; width * SIDE * 2];
    for (i, l) in levels.iter().enumerate() {
        let mut frame = Panel {
            pixels: &mut pixels,
            width,
            depth: vec![f32::NEG_INFINITY; SIDE * SIDE],
            offset: i * SIDE,
        };
        for (mesh, image, masked) in [
            (&l.wood, &maps.bark, false),
            (&l.foliage, &maps.twigs, true),
        ] {
            let project = |p: Vec3| {
                Vec3::new(
                    p.dot(right) * scale + SIDE as f32 * 0.5,
                    SIDE as f32 * 0.5 - (p.y() - (top + bottom) * 0.5) * scale,
                    p.dot(front),
                )
            };
            for &idx in mesh.indices.as_chunks::<3>().0 {
                let v = idx.map(|i| mesh.vertices[i as usize]);
                frame.draw(v, v.map(|v| project(v.position)), image);
            }
            if !masked {
                for y in 0..SIDE {
                    let j = y * width + i * SIDE;
                    frame.pixels.copy_within(j..j + SIDE, j + SIDE * width);
                }
                frame.offset += SIDE * width;
            }
        }
        coverage.push(frame.depth.iter().filter(|v| v.is_finite()).count());
    }
    save_png(path, width, 2 * SIDE, pixels.as_flattened())?;
    Ok(coverage)
}

struct Panel<'a> {
    pixels: &'a mut [[u8; 4]],
    depth: Vec<f32>,
    offset: usize,
    width: usize,
}
impl Panel<'_> {
    fn draw(&mut self, v: [Vertex; 3], p: [Vec3; 3], image: &Image) {
        let range = |axis: usize| {
            let [a, b, c] = p.map(|q| q[axis]);
            a.min(b).min(c).floor() as usize..(a.max(b).max(c).ceil() as usize).min(SIDE)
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
                let depth = &mut self.depth[y * SIDE + x];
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
                let shade = interp(light);
                let [r, g, b] = [r, g, b].map(|n| (n as f32 * shade) as u8);
                self.pixels[self.offset + y * self.width + x] = [r, g, b, 255];
                *depth = z;
            }
        }
    }
}
