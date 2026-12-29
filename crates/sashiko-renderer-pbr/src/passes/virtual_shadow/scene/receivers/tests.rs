use super::*;
use crate::{
    core::graph::GraphPool,
    material::{MaterialInstance, Materials},
    mesh::Mesh,
    pbr::{Bounds, Defaults, Transform},
};

#[test]
fn repeated_receivers_respect_material_pose_and_page_boundaries() -> Result<(), GraphError> {
    let programs = VirtualShadowPrograms::metadata();
    let mut prep = Preparation::new(std::num::NonZeroUsize::MIN);
    let mut instances = Instances::prepare(&mut prep, &programs, MODELS + 3)?;
    let mut pool = GraphPool::new(Default::default(), 1)?;
    let mut graph = pool.begin()?;
    let defaults = Defaults::Materials.upload(&mut graph)?;
    let mut materials = Materials::default();
    let handle = materials.create_skin(Default::default())?;
    let MaterialInstance::Pbr(surface) = materials.get(handle)? else {
        unreachable!()
    };
    let material = surface.resolve(&mut graph, "receiver", Some(&defaults))?;
    let camera = graph.buffer("camera", BufferDesc { size: 64 })?;
    let mesh = Mesh {
        vertices: graph.buffer("vertices", BufferDesc { size: 144 })?,
        indices: graph.buffer("indices", BufferDesc { size: 24 })?,
        bounds: Bounds::new([-1.; 3], [1.; 3])?,
        vertex_stride: PbrVertex::STRIDE,
        first_index: 0,
        index_count: 3,
    };
    let mut surfaces: Vec<_> = (0..MODELS + 3)
        .map(|i| Surface {
            pose: Transform::new([[1., 0., 0., i as f32], [0., 1., 0., 0.], [0., 0., 1., 0.]])
                .unwrap(),
            material_slot: usize::from((3..7).contains(&i)),
            mesh,
        })
        .collect();
    for s in &mut surfaces[..3] {
        s.pose = s.pose.with_lod_coverage(81, false).with_terrain_morph(255);
    }
    // A single inline mask and morph must be valid for the whole run.
    let mut other = Surface {
        pose: surfaces[0].pose.with_lod_coverage(81, true),
        mesh,
        material_slot: 0,
    };
    assert!(!compatible(&surfaces[0], &other, &[material]));
    other.pose = surfaces[0].pose.with_terrain_morph(64);
    assert!(!compatible(&surfaces[0], &other, &[material]));
    surfaces[7].mesh.first_index = 3;
    surfaces[8].pose = Transform::new([[-1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]])?;
    let mut draws = Vec::new();
    instances.append(
        &mut graph,
        &programs,
        camera,
        &surfaces,
        &[material; 2],
        &mut draws,
    )?;
    assert_eq!(
        draws
            .iter()
            .map(|d| d.draw.instance_count)
            .collect::<Vec<_>>(),
        [3, 4, 1, 1, MODELS as u32 - 9, 3]
    );
    let offsets = draws
        .iter()
        .filter(|d| d.draw.instance_count > 1)
        .map(|d| d.draw.parameters.words())
        .collect::<Vec<_>>();
    assert_eq!(
        offsets,
        [[0, 162, 2f32.to_bits()], [3, 0, 0], [7, 0, 0], [0, 0, 0]]
    );
    assert_eq!(draws[2].draw.first_index, 3);
    assert_eq!(draws[3].draw.parameters.words()[12], 1);
    // The final partial page is restarted at zero and its padding is initialized.
    assert_eq!(instances.0[0][3], (MODELS as f32).to_le_bytes());
    assert!(
        instances.0[3..]
            .iter()
            .flatten()
            .all(|word| *word == [0; 4])
    );
    draws.clear();
    let mut unbatched = Instances::prepare(&mut prep, &programs, 0)?;
    unbatched.append(
        &mut graph,
        &programs,
        camera,
        &surfaces[..10],
        &[material; 2],
        &mut draws,
    )?;
    assert_eq!(draws.len(), 10);
    assert_eq!(
        &draws[0].draw.parameters.words()[12..],
        &[162, 2f32.to_bits()]
    );
    assert!(draws.iter().all(|d| d.draw.instance_count == 1));
    Ok(())
}
