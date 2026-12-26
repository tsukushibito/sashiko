//! One scene and CPU reference shared by desktop and browser acceptance.
use sashiko_material::{MaterialGraph, Scope};
use sashiko_renderer_pbr::{
    PipelineResult,
    mesh::{MeshCapacity, MeshData, MeshHandle, Meshes},
    pbr,
    view::{CameraView, IDENTITY, ViewId},
};

pub(super) const W: usize = 64;
pub(super) const H: usize = 32;
pub(super) fn graph() -> MaterialGraph {
    MaterialGraph::from_json(include_bytes!("paint.material.json")).unwrap()
}
pub(super) fn plain() -> MaterialGraph {
    MaterialGraph::from_json(include_bytes!("plain.material.json")).unwrap()
}

pub(super) fn pixels(name: &str) -> [u8; 32] {
    let mut p = [0; 32];
    for (i, rgba) in p.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        rgba.copy_from_slice(&match name {
            "albedo" => [238, 52, 12, if i % 4 == 0 { 0 } else { 255 }],
            "normal" | "wet_normal" => [128, 128, 255, 255],
            "details" => [230, 230, 230, 255],
            "wear" => [if i % 4 >= 2 { 255 } else { 0 }, 0, 0, 255],
            "a" => [180, 0, 0, 255],
            _ => panic!("unknown texture"),
        });
    }
    p
}

// The two rows in each fixture texture are identical. Evaluate repeat-filtered
// samples at the raster pixel center, including the reversed second UV set.
pub(super) fn reference(
    t: &sashiko_material::MaterialTemplate,
    x: usize,
    wet: f32,
    panel: Option<pbr::RectLight>,
) -> PipelineResult<[f32; 3]> {
    let u = (x as f32 + 0.5) / W as f32;
    let mut surface = t.instantiate();
    surface.set(Scope::Instance, "wet", &[wet])?;
    use sashiko_material_cook::ReferenceShading;
    let mut evaluator = t.reference();
    let mut response = |light| -> PipelineResult<[f32; 3]> {
        let evaluation = evaluator
            .evaluate(
                &surface,
                [[u, 0.5], [1. - u, 0.5]],
                sashiko_material_cook::Directions {
                    light,
                    ..Default::default()
                },
                |binding, uv| {
                    let texels = pixels(&binding.texture.image);
                    let p = uv[0] * 4. - 0.5;
                    let a = p.floor() as i32;
                    let w = p - a as f32;
                    std::array::from_fn(|c| {
                        let at =
                            |i: i32| f32::from(texels[i.rem_euclid(4) as usize * 4 + c]) / 255.;
                        at(a) * (1. - w) + at(a + 1) * w
                    })
                },
            )?
            .ok_or("unexpected CPU coverage rejection")?;
        Ok(evaluation.direct)
    };
    let Some(panel) = panel else {
        return Ok(response([0., 0., 1.])?.map(|v| v * 3.));
    };
    // Integrate the pointwise CPU BRDF over the emitting face, independently
    // of the GPU's fitted LTC. The emitting face is axis aligned in this fixture.
    let [cx, cy, cz] = panel.center();
    let [[du, _, _], [_, dv, _]] = panel.half_edges();
    let dx = cx - (2. * u - 1.);
    let dy = cy + 1. / H as f32;
    let dz = 0.35 - cz;
    let nearest = (dx.abs() - du).max(0.).powi(2) + (dy.abs() - dv).max(0.).powi(2) + dz * dz;
    let window = (1. - (nearest / panel.range().powi(2)).powi(2))
        .max(0.)
        .powi(2);
    const GRID: usize = 32;
    let coord = |i| (2. * i as f32 + 1.) / GRID as f32 - 1.;
    let mut sum = [0.; 3];
    for j in 0..GRID {
        for i in 0..GRID {
            let dx = dx + du * coord(i);
            let dy = dy + dv * coord(j);
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            let value = response([dx, dy, dz].map(|v| v / distance))?;
            let solid_angle = dz / distance.powi(3) * panel.area() / (GRID * GRID) as f32;
            for c in 0..3 {
                sum[c] += panel.rgb_nits()[c] * window * solid_angle * value[c];
            }
        }
    }
    Ok(sum)
}

pub(super) fn scene_geometry() -> PipelineResult<(CameraView, Meshes, MeshHandle, MeshHandle)> {
    let view = CameraView {
        id: ViewId(0),
        extent: [W as _, H as _],
        camera: pbr::ViewInput::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            pbr::Projection::Orthographic,
        )?,
    };
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 2,
        retired_mesh_versions: 0,
    })?;
    let xy = [[-1., -1.], [-1., 1.], [1., 1.], [1., -1.]];
    let vertices = xy.map(|[x, y]| {
        pbr::PbrVertex::new(
            [x, y, 0.],
            [0., 0., -1.],
            [1., 0., 0., -1.],
            [(1. + x) * 0.5, (1. + y) * 0.5],
        )
        .unwrap()
    });
    let uv1 = xy.map(|[x, y]| [(1. - x) * 0.5, (1. + y) * 0.5]);
    let mesh = meshes.create(MeshData::surface_uv1(&vertices, &uv1, &[0, 1, 2, 0, 2, 3])?)?;
    let background = meshes.create(MeshData::surface(&vertices, &[0, 1, 2, 0, 2, 3])?)?;
    Ok((view, meshes, mesh, background))
}
