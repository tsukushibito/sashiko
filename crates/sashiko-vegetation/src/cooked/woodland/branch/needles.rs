//! Dense close-up geometry, shared by the specimen and the game.
//! The local frame is independent of which tree instance owns a shoot.
use super::*;
use crate::grass::blade::radial;
use std::f32::consts::TAU;

/// A lateral axis and all of its individual awl-shaped leaves.
pub struct Spur {
    pub base: Vec3,
    pub tip: Vec3,
    pub leaves: Vec<Needle>,
}

#[derive(Clone, Copy)]
pub struct Needle {
    pub base: Vec3,
    pub span: Vec3,
    pub right: Vec3,
    pub roll: f32,
    pub arch: f32,
    pub cell: usize,
}

pub(crate) const MAX_SPURS: usize = 16;
pub(crate) const MAX_LEAVES: usize = 160;

fn vector(v: Vec3) -> bool {
    v.to_array().into_iter().all(|x| x.abs() <= 16.)
}

impl Spur {
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if !vector(self.base)
            || !vector(self.tip)
            || (self.tip - self.base).length() < 1e-5
            || !(1..=MAX_LEAVES).contains(&self.leaves.len())
        {
            return Err(INVALID);
        }
        for leaf in &self.leaves {
            if !vector(leaf.base)
                || !vector(leaf.span)
                || !vector(leaf.right)
                || !matches!(leaf.cell, 0 | 1 | 4 | 5)
                || !(-1.0..=1.0).contains(&leaf.roll)
                || !(-0.5..=0.5).contains(&leaf.arch)
                || leaf
                    .right
                    .normalize_or_zero()
                    .cross(leaf.span.normalize_or_zero())
                    .length()
                    < 0.5
            {
                return Err(INVALID);
            }
        }
        Ok(())
    }
}

pub fn model(spurs: &[Spur]) -> Result<Mesh, Error> {
    if !(1..=MAX_SPURS).contains(&spurs.len()) {
        return Err(INVALID);
    }
    let mut mesh = Mesh::default();
    for twig in spurs {
        twig.validate()?;
        rachis(&mut mesh, twig);
        for leaf in &twig.leaves {
            leaf.emit(&mut mesh);
        }
    }
    crate::model::validate(&mesh)?;
    Ok(mesh)
}

// A slender green axis below the individual needles. The small terminal
// leaves wrap around the tip, hiding the end face.
fn rachis(mesh: &mut Mesh, twig: &Spur) {
    let f = (twig.tip - twig.base).normalize_or_zero();
    let id = twig.leaves[0].cell;
    let first = mesh.vertices.len() as u32;
    for k in 0..4 {
        let n = radial(f, k as f32 * TAU / 4.);
        for t in [0., 1.] {
            let position = twig.base + (twig.tip - twig.base) * t + n * (0.0027 - 0.0015 * t);
            mesh.vertices.push(Vertex {
                position,
                normal: n,
                uv: [
                    ((id % 4) as f32 + 0.3 + 0.10 * k as f32) * 0.25,
                    ((id / 4) as f32 + 0.84 - 0.66 * t) * 0.25,
                ],
                tangent: tangent_frame(n, n.cross(f), -1.),
                wind: [0., 0.18 * t],
            });
        }
    }
    for k in 0..4 {
        let a = first + k * 2;
        let b = first + ((k + 1) % 4) * 2;
        mesh.indices.extend([a, b, a + 1, b, b + 1, a + 1]);
    }
}

impl Needle {
    fn emit(&self, mesh: &mut Mesh) {
        let first = mesh.vertices.len() as u32;
        let along = self.span.normalize_or_zero();
        let across = self.right.normalize_or_zero();
        let up = across.cross(along);
        let length = self.span.length();
        let breadth = self.right.length();
        let cell = self.cell;
        let mut vertex = |s: f32, t: f32| {
            let turn = self.roll * (t - 0.5);
            let crease = 0.38;
            let tilt = s.abs() * crease;
            let slope = s * crease * 2.;
            let tangent = across + up * (turn + slope);
            let axis = along + up * (4. * self.arch * (1. - 2. * t));
            let normal = tangent.cross(axis).normalize_or_zero();
            let mid = self.base + self.span * t + up * (length * 4. * self.arch * t * (1. - t));
            let p = mid + (across * s + up * (turn * s + tilt)) * breadth;
            let (u, v) = (0.5 + s * 0.046875, 0.625 - t * 0.25);
            let uv = [
                ((cell % 4) as f32 + u) * 0.25,
                ((cell / 4) as f32 + v) * 0.25,
            ];
            mesh.vertices.push(Vertex {
                position: p,
                normal,
                uv,
                tangent: tangent_frame(normal, tangent, -1.),
                wind: [0., 0.16 + 0.83 * t],
            });
        };
        // An awl leaf curves back toward the growing tip. A crease
        // divides its two sides, even edge on.
        vertex(-0.38, 0.);
        vertex(0.38, 0.);
        vertex(-0.49, 0.41);
        vertex(0., 0.46);
        vertex(0.49, 0.41);
        vertex(0., 1.);
        for i in [0, 1, 3, 0, 3, 2, 1, 4, 3, 2, 3, 5, 3, 4, 5] {
            mesh.indices.push(first + i);
        }
    }
}
