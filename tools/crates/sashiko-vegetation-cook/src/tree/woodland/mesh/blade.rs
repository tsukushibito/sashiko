//! A single leaf or needle has its own position, axis, fold, turn and colour.
//! The middle mesh keeps a subset of the same nodes, with the two sides of
//! the blade sharing its vein. All vertex weights use that leaf's own arc.
use super::*;
use crate::tree::woodland::flush::Blade;

impl Blade {
    pub(super) fn emit(&self, mesh: &mut Mesh, h: f32, cedar: bool, lod: usize) {
        let normal = self.right.cross(self.span).normalize_or_zero();
        let id = self.cell;
        let length = self.span.length();
        let across = self.right.normalize_or_zero();
        let direction = self.span.normalize_or_zero();
        let first = mesh.vertices.len() as u32;
        let scale = if lod == 0 { 1. } else { 1.119 };
        let mut vertex = |s: f32, t: f32| {
            let lean = (t - 0.5) * self.roll;
            let axis = direction + normal * (self.arch * 4. * (1. - 2. * t));
            let side = across + normal * lean;
            // The basal row has no midrib vertex. A fold there would
            // lift both corners (including their midpoint) off the twig.
            let offset = if cedar || t == 0. { 0. } else { 0.17 * s.abs() };
            let center = self.span * t + normal * (length * 4. * self.arch * t * (1. - t));
            let span = self.right.length() * if lod == 0 { 1. } else { 1.232 };
            let p = self.base + center * scale + (side * s + normal * offset) * span;
            let tangent = side + normal * (0.17 * s.signum());
            let n = facing(tangent.cross(axis), normal);
            let (u, v) = if cedar {
                (0.5 + s * 0.046875, 0.625 - t * 0.25)
            } else {
                (0.5 + s, ATTACH + 0.01 - 0.94 * t)
            };
            let extent = (p.y() / h).clamp(0., 1.);
            mesh.vertices.push(Vertex {
                position: p,
                normal: n,
                uv: [((id % 4) as f32 + u) * 0.25, ((id / 4) as f32 + v) * 0.25],
                tangent: tangent_frame(n, tangent, -1.),
                wind: [extent * extent, 0.16 + 0.83 * t],
            });
        };
        if cedar {
            vertex(-0.5, 0.);
            vertex(0.5, 0.);
            vertex(0., 1.);
            mesh.indices.extend([first, first + 1, first + 2]);
        } else if lod != 0 {
            // The blade is often widest well above its midpoint. Circumscribe
            // the lamina instead of clipping the margins to a diamond.
            vertex(-0.225, 0.);
            vertex(0.223, 0.);
            vertex(-0.405, 1.);
            vertex(0.425, 1.);
            mesh.indices
                .extend([first, first + 1, first + 2, first + 1, first + 3, first + 2]);
        } else {
            // Six triangles, rolled about a curved midrib. The lamina
            // narrows towards the basal petiole and the terminal point.
            for (x, t) in [
                (-0.15, 0.),
                (0.15, 0.),
                (0.45, 0.52),
                (0.27, 1.),
                (-0.27, 1.),
                (-0.45, 0.52),
                (0., 0.52),
            ] {
                vertex(x, t);
            }
            for i in 0..6 {
                mesh.indices
                    .extend([first + i, first + (i + 1) % 6, first + 6]);
            }
        }
    }
}

/// A blade on the skyline still has a real tip, a handed frame and
/// the bud that bore it. Preserve that bud at the centre of the base.
impl Blade {
    pub(super) fn small(&self, mesh: &mut Mesh, shoot: &flush::Shoot, height: f32, size: f32) {
        let first = mesh.vertices.len() as u32;
        let start = shoot.pose.point(self.base);
        let delta = |v| shoot.pose.point(self.base + v) - start;
        let tip = delta(self.span) * size;
        let right = delta(self.right) * (size * 1.046);
        let tangent = facing(right, shoot.side);
        let axis = facing(tip, Vec3::Y);
        let mut n = facing(tangent.cross(axis), shoot.outward);
        let sign = if n.dot(shoot.outward) < 0. {
            n = -n;
            1.
        } else {
            -1.
        };
        let outer = shoot.outward * 0.85;
        // The narrow end is the petiole. Leave room for the outline of
        // the actual tip and the broad shoulders of the selected blade.
        for (s, t) in [(0., 0.), (0.5_f32, 1.), (-0.5, 1.)] {
            let v = ATTACH + 0.01 - 0.94 * t;
            let position =
                start + right * s + tip * t + n * (self.roll * s * 0.41 * right.length());
            let normal = facing(
                n * 0.85 + outer + tangent * s * 0.65 + axis * (t * 0.31 - 0.11),
                n,
            );
            let uv = [
                ((self.cell % 4) as f32 + 0.5 + s * 0.96) * 0.25,
                ((self.cell / 4) as f32 + v) * 0.25,
            ];
            let h = (position.y() / height).clamp(0., 1.);
            mesh.vertices.push(Vertex {
                position,
                normal,
                uv,
                tangent: tangent_frame(normal, tangent, sign),
                wind: [h * h, 0.16 + 0.83 * t],
            });
        }
        mesh.indices.extend([first, first + 1, first + 2]);
    }
}
