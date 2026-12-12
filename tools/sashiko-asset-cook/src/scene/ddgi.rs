//! Optional PC distribution payload. The two representations share exactly
//! one material record and one winding convention per opaque triangle.
use super::{Error, ScenePackage, object};
use glam::Vec3;
use sashiko_asset::{ObjectStore, scene::SceneDdgi};
use sashiko_renderer::material::AlphaMode;
use std::path::Path;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    #[serde(default = "default_width")]
    voxel_metres: f32,
    #[serde(default)]
    closed: bool,
}
fn default_width() -> f32 {
    0.125
}
pub(super) fn cook(
    dir: &Path,
    scene: &ScenePackage,
    settings: Settings,
) -> Result<SceneDdgi, Error> {
    let store = ObjectStore::new(dir);
    let mut shapes = Vec::new();
    let mut vertices = Vec::new();
    let mut materials = Vec::new();
    for instance in &scene.placements {
        let primitive = scene
            .primitives
            .get(instance.primitive)
            .ok_or("missing DDGI primitive")?;
        let f = store.load(&primitive.material)?.material()?.factors;
        if f.alpha_mode != AlphaMode::Opaque {
            continue;
        }
        let transform = crate::lighting::transform(instance.transform)?;
        let bytes = store.load(&primitive.mesh)?;
        let mesh = bytes.mesh()?;
        let order = if transform.mirrored() {
            [0, 2, 1]
        } else {
            [0, 1, 2]
        };
        for tri in mesh.indices.as_chunks::<3>().0 {
            let t =
                order.map(|i| transform.transform_point(mesh.vertices[tri[i] as usize].position));
            let [a, b, c] = t.map(Vec3::from);
            let Some(n) = (b - a).cross(c - a).try_normalize() else {
                continue;
            };
            shapes.push(t);
            vertices.extend(t.into_iter().flatten().flat_map(f32::to_le_bytes));
            let [r, g, b, _] = f.base_color;
            materials.extend(
                [n.x, n.y, n.z, 1. + f.roughness, r, g, b, f.metallic]
                    .into_iter()
                    .flat_map(f32::to_le_bytes),
            );
        }
    }
    let grid =
        sashiko_lighting_bake::sdf::cook_ddgi_sdf(&shapes, settings.voxel_metres, settings.closed)?;
    Ok(SceneDdgi {
        triangles: object(dir, &vertices)?,
        materials: object(dir, &materials)?,
        sdf: object(dir, grid.bytes())?,
    })
}
