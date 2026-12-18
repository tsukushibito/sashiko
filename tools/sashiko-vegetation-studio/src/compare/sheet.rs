//! Headless orthographic contact sheets; no window, GPU or generated lighting.
use crate::{
    Result,
    raster::Panel,
    texture::{Maps, save_png},
};
use sashiko_vegetation_cook::{Vec3, tree::Level};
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
            side: SIDE,
            shaded: true,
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
