//! Pixel contracts on a real adapter. No reference PNGs or third-party assets.
#[cfg(not(target_arch = "wasm32"))]
mod captures;
pub(crate) mod views;

use super::*;
use crate::still::{Extras, Paint, TARGET};
use sashiko_renderer::{
    geometry::SurfaceVertex,
    instance::{Instance, MaterialSlot},
    mesh::{MeshCapacity, MeshData, Meshes},
};
use sashiko_renderer_watercolor::WatercolorView;

fn layers() -> PipelineResult<Still> {
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 2,
        retired_mesh_versions: 0,
    })?;
    let mut objects = Vec::new();
    let mut paints = Vec::new();
    // Facing down -Z. The full-height foreground quad ends at the image
    // midpoint. A single UV0 mask splits it into dry and wet test regions.
    for (name, right, z, color) in [
        ("linen", 6., -1., [0.72, 0.82, 0.95]),
        ("vermilion", 0., 1., [0.94, 0.015, 0.012]),
    ] {
        let vertex = |x, y, u, v| {
            SurfaceVertex::new([x, TARGET.y + y, z], [0., 0., 1.], [1., 0., 0., 1.], [u, v])
                .unwrap()
        };
        let vertices = [
            vertex(-6., -2.8, 0., 1.),
            vertex(right, -2.8, 1., 1.),
            vertex(right, 2.8, 1., 0.),
            vertex(-6., 2.8, 0., 0.),
        ];
        let mesh = meshes.create(MeshData::surface(&vertices, &[0, 1, 2, 0, 2, 3])?)?;
        let slot = MaterialSlot::fresh();
        objects.push(Instance::<Extras>::new(mesh, slot));
        paints.push(Paint { name, slot, color });
    }
    Ok(Still {
        meshes,
        objects,
        paints,
    })
}
