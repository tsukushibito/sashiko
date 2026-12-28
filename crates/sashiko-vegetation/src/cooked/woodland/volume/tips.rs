//! Preserve every leaf-bearing shoot in the middle distance. A short
//! triangular spray follows the original blades' centroid, axis and roll.
use super::*;

pub(super) fn build(mesh: &Mesh, height: f32, oak: bool) -> Mesh {
    use super::super::{OAK_BLADES, SHRUB_BLADES, TIP_COLUMN};
    let count = if oak { OAK_BLADES } else { SHRUB_BLADES };
    let stride = count * 3;
    let mut out = Mesh::default();
    for shoot in mesh.vertices.chunks_exact(stride) {
        let mut center = Vec3::ZERO;
        let mut normal = Vec3::ZERO;
        let mut forward = Vec3::ZERO;
        let mut length = 0.;
        for [base, a, b] in shoot.as_chunks::<3>().0 {
            let stem = (a.position + b.position) * 0.5 - base.position;
            center += base.position + stem * 0.42;
            forward += stem;
            normal += a.normal + b.normal;
            length += stem.length();
        }
        let center = center / count as f32;
        let mean_length = length / count as f32;
        let aim = unit(forward, Vec3::Y);
        let normal = unit(normal, shoot[0].normal);
        let side = unit(normal.cross(aim), crate::grass::blade::radial(aim, 0.));
        let [u, v] = shoot[0].uv;
        let tile = 8 + TIP_COLUMN + ((v * 4.) as usize) * 4 + (u * 4.) as usize % 2;
        let span = mean_length * if oak { 4.42 } else { 3.98 };
        let vertices = [(0., -1.), (1., 1.), (-1., 1.)].map(|(x, y)| {
            let local = side * (x * 0.59) + aim * ((y - 0.215) * 0.5);
            let position = center + local * span;
            let n = unit(normal + local * 0.8, normal);
            let uv = [
                ((tile % 4) as f32 + 0.5 + x * 0.495) * 0.25,
                ((tile / 4) as f32 + 0.5 - y * 0.495) * 0.25,
            ];
            let sign = if n.cross(side).dot(aim) < 0. { 1. } else { -1. };
            let h = (position.y() / height).clamp(0., 1.);
            Vertex {
                position,
                normal: n,
                uv,
                tangent: tangent_frame(n, side, sign),
                wind: [h * h, 0.],
            }
        });
        push_leaf(&mut out, vertices);
    }
    out
}
