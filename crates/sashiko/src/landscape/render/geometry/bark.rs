//! Contact charts for the bark material. Primary UVs always follow the grain.
use super::*;
use crate::vegetation::Mesh;
pub(super) use crate::vegetation::cooked::woodland::volume::Hull;
use sashiko_renderer_pbr::core::graph::ImageDesc;

// Water darkens absorbent bark before it fills its grooves.
pub(super) const FILM: f32 = 0.70;

// Linear sampling between the two texel centres recovers the interpolated
// opening in alpha. One ramp serves all bark instances in an upload group.
pub(super) const RAMP: [u8; 8] = [128, 128, 0, 0, 128, 128, 0, 255];

pub(super) fn ramp() -> ImageDesc {
    ImageDesc::rgba8(2, 1)
}

pub(super) fn uv(opening: f32) -> [f32; 2] {
    [0.25 + 0.5 * opening, 0.5]
}

pub(super) fn under_canopy(mesh: &Mesh, hull: &Hull<'_>) -> Vec<[f32; 2]> {
    mesh.vertices
        .iter()
        .map(|v| uv(hull.opening(v.position, v.normal)))
        .collect()
}

pub(super) fn surface(mesh: &Mesh, chart: &[[f32; 2]]) -> Result<MeshData> {
    let vertices = mesh
        .vertices
        .iter()
        .map(|v| PbrVertex::new(v.position.into(), v.normal.into(), v.tangent, v.uv))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(MeshData::surface_uv1(&vertices, chart, &mesh.indices)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vegetation::{Vec3, Vertex, model::Canopy};

    #[test]
    fn a_grain_seam_does_not_split_the_opening_chart() {
        let canopy = Canopy {
            center: Vec3::ZERO,
            size: [4., 4.],
            color: vec![255; Canopy::map_bytes()],
            normal_depth: vec![192; Canopy::map_bytes()],
            relief: Mesh::default(),
        };
        let mut mesh = Mesh::default();
        for u in [0., 1.] {
            mesh.vertices.push(Vertex {
                position: Vec3::ZERO,
                normal: Vec3::Y,
                uv: [u, 0.2],
                tangent: [1., 0., 0., 1.],
                wind: [0.; 2],
            });
        }
        let hull = Hull::new(&canopy).unwrap();
        assert_eq!(under_canopy(&mesh, &hull), [[0.25, 0.5]; 2]);
        assert_eq!(uv(1.), [0.75, 0.5]);
        assert_eq!((RAMP[3], RAMP[7]), (0, 255));
    }
}
