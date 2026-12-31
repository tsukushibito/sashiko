//! Stones have buried skirts and chipped shoulders. Moss hugs the contact mesh.
use super::*;

impl Scatter<'_> {
    pub(super) fn pebble(&mut self, center: Vec3, up: Vec3, seed: u32, shape: Chip) -> Result<()> {
        let tile = seed & 15;
        let along = axis(TAU * unit(seed ^ 49));
        let side = across(along);
        let k = self.mesh.vertices.len() as u32;
        let roll = 0.74 * (unit(seed ^ 54) - 0.5);
        let cant = 0.51 * (unit(seed ^ 83) - 0.5);
        let top = up - side * roll - along * cant;
        let offset = side * (0.42 * shape.width * (unit(seed ^ 15) - 0.5))
            + along * (0.51 * shape.radius * (unit(seed ^ 20) - 0.5));
        self.add(center + offset, shape.lift, top, side, uv(tile, 0., 0.))?;
        let count = shape.facets;
        let fracture = TAU * unit(seed ^ 85);
        for i in 0..count {
            let a = TAU * (i as f32 + 0.47 * unit(seed ^ (121 + i))) / count as f32;
            let (v, u) = a.sin_cos();
            // A broken plane across one end interrupts the rounded profile.
            let cut = ((a - fracture).cos() - 0.62).max(0.);
            let radius = 0.72 + 0.36 * unit(seed ^ (211 + i)) - 0.56 * cut;
            let rim = side * (shape.width * u * radius) + along * (shape.radius * v * radius);
            let away = side * u + along * v;
            let bevel = (shape.bevel + (unit(seed ^ (41 + i)) - 0.5) * 0.34 + cut * 0.29).min(0.94);
            // Leave UV room on steep fractured sides. Mapping the vertical
            // drop to the plan view stretches mineral grains into stripes.
            let shoulder = bevel * (1. - 0.29 * shape.lift / shape.width);
            let tilt =
                0.74 + 0.48 * u * roll + 0.58 * v * cant + 0.39 * (unit(seed ^ (90 + i)) - 0.5)
                    - cut * 0.42;
            let face = top + away * (0.08 + 0.47 * unit(seed ^ (161 + i)) + 1.12 * cut);
            self.add(
                center + rim * bevel + offset * (1. - bevel),
                shape.lift * tilt,
                face,
                side,
                uv(tile, shoulder * u, shoulder * v),
            )?;
            self.add(
                center + rim,
                -0.0015 - shape.width * (0.06 + 0.17 * unit(seed ^ (401 + i))),
                up * (0.18 + 0.21 * unit(seed ^ (90 + i))) + away,
                side,
                uv(tile, u, v),
            )?;
            let j = k + 1 + 2 * i;
            let next = k + 1 + 2 * ((i + 1) % count);
            self.mesh
                .indices
                .extend([k, j, next, j, j + 1, next, j + 1, next + 1, next]);
        }
        // Angular fragments weather out of the same parent rock. Scatter
        // down a short fan, leaving some stones sitting alone in the silt.
        if shape.radius > 0.029 && unit(seed ^ 63) < 0.77 {
            let bearing = TAU * unit(seed ^ 66);
            for i in 0..(3 + seed % 5) {
                let s = hash(seed ^ (321 + i));
                let delta = axis(bearing + (unit(s ^ 413) - 0.5) * 2.7);
                let at = center + delta * (shape.radius * 0.86 + 0.107 * unit(s ^ 61));
                if verge::dry(self.land, at).is_some_and(|c| c < 0.6) {
                    self.grit(at, up, s, tile)?;
                }
            }
        }
        Ok(())
    }

    fn grit(&mut self, center: Vec3, up: Vec3, seed: u32, tile: u32) -> Result<()> {
        let k = self.mesh.vertices.len() as u32;
        let along = axis(TAU * unit(seed ^ 14));
        let side = across(along);
        let length = 0.004 + 0.013 * unit(seed ^ 62);
        let width = length * (0.5 + 0.38 * unit(seed ^ 15));
        self.add(center, width * 0.66, up, side, uv(tile, 0.11, -0.17))?;
        for i in 0..5 {
            let (v, u) = (TAU * (i as f32 + 0.44 * unit(seed ^ i)) / 5.).sin_cos();
            let pos = center + along * (length * v) + side * (width * u);
            let n = up + side * u + along * v;
            self.add(pos, -0.0009, n, side, uv(tile, u, v))?;
            self.mesh
                .indices
                .extend([k, k + 1 + i, k + 1 + (i + 1) % 5]);
        }
        Ok(())
    }

    pub(super) fn quad(&mut self, a: u32, stride: u32) {
        let b = a + stride;
        self.mesh.indices.extend([a, a + 1, b, a + 1, b + 1, b]);
    }

    pub(super) fn moss(&mut self, center: Vec3, up: Vec3, seed: u32, spread: f32) -> Result<()> {
        let along = axis(TAU * unit(seed ^ 49));
        let side = across(along);
        for n in 0..(2 + seed % 3) {
            let s = hash(seed ^ (51 + n));
            let dir = axis(TAU * unit(s ^ 42));
            let right = across(dir);
            let at = if n == 0 {
                center
            } else {
                center
                    + along * ((unit(s ^ 23) - 0.5) * 2.15 * spread)
                    + side * ((unit(s ^ 82) - 0.5) * 1.34 * spread)
            };
            if n > 0 && verge::dry(self.land, at).is_none_or(|c| c > 0.13) {
                continue;
            }
            let length = spread * (0.51 + 0.63 * unit(s ^ 91));
            let width = length * (0.42 + unit(s ^ 73) * 0.5);
            let height = 0.0019 + width * (0.017 + 0.028 * unit(s ^ 43));
            let tile = 32 + s % 12;
            let base = self.mesh.vertices.len() as u32;
            // Sink the outside of each lobe *through* the bed. At a low
            // angle a cutout held even a millimetre above it casts a line.
            let grid = [-1_f32, -0.32, 0.32, 1.];
            for (j, v) in grid.into_iter().enumerate() {
                for (i, u) in grid.into_iter().enumerate() {
                    let k = (j * 4 + i) as u32;
                    let p = at + right * (u * width) + dir * (v * length);
                    let wiggle = unit(s ^ (144 + k));
                    let lift = height * (0.71 + 0.71 * wiggle - 1.51 * (u * u + v * v));
                    let normal = up + right * (u * 0.18) + dir * (v * 0.13);
                    self.add(p, lift, normal, right, uv(tile, u, v))?;
                    if i > 0 && j > 0 {
                        self.quad(base + k - 5, 4);
                    }
                }
            }
            if length > 0.046 {
                for i in 0..(1 + s % 3) {
                    let k = hash(s ^ (669 + i));
                    let p = at
                        + dir * (length * (unit(k ^ 6) - 0.5))
                        + right * (width * (unit(k ^ 76) - 0.5));
                    self.sprigs(p, up, k, height)?;
                }
            }
        }
        Ok(())
    }

    // Root short sprays among the crowded tips. Their azimuth is fixed in
    // world space, and both tips and spaces between stems cast shadows.
    fn sprigs(&mut self, at: Vec3, up: Vec3, seed: u32, bed: f32) -> Result<()> {
        let tile = 44 + seed % 4;
        let dir = axis(TAU * unit(seed ^ 47));
        let side = across(dir);
        let height = bed + 0.007 + 0.010 * unit(seed ^ 74);
        let base = self.mesh.vertices.len() as u32;
        let normal = up - dir * 0.94;
        let width = height * (1.13 + 0.67 * unit(seed ^ 70));
        for v in [-1., 1.] {
            for u in [-1., 1.] {
                let p = at + dir * (v * height * 0.39) + side * (u * width);
                let lift = if v < 0. { -0.001 } else { height };
                self.add(p, lift, normal, side, uv(tile, u, v))?;
            }
        }
        self.quad(base, 2);
        Ok(())
    }
}
