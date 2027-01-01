//! Isolate the process-wide heap counters from parallel tests.
#![cfg(all(feature = "animation", feature = "rendering"))]
#[path = "support/rigged.rs"]
mod rigged;
use sashiko::animation::{DrawableModel, MeshBinding, ModelLoad};
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_renderer_pbr::{
    PipelineResult,
    material::{AlphaMode, MaterialInstance},
    mesh::MeshCapacity,
    pbr::Transform,
};

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

#[test]
fn imported_palettes_and_instances() -> PipelineResult<()> {
    let rigged::Fixture {
        store,
        rigged,
        reference,
        motion,
        pose,
        view,
    } = rigged::fixture()?;
    let rig = motion.rig();
    let part = &rigged.primitives[0];
    let geometry = store.load(&part.mesh)?;
    let mesh = geometry.mesh()?;
    let owner = store.load(&part.skin.unwrap())?;
    let skin = owner.skin()?;
    let binding = MeshBinding::new(rig, mesh, skin)?;
    assert_eq!(rig.skeleton().joint_count(), 2);
    assert_eq!(binding.palette_len(), 1);
    let mut out = [Transform::IDENTITY];
    let before = HeapSnapshot::now();
    binding.write_palette(&pose, &mut out)?;
    assert_eq!(HeapSnapshot::now().since(before), HeapSnapshot::default());
    assert_eq!(out[0].columns()[3][0], -2.);
    assert!(binding.write_palette(&pose, &mut []).is_err());

    let mut batch = ModelLoad::new(
        store,
        MeshCapacity {
            meshes: 3,
            retired_mesh_versions: 0,
        },
    )?;
    let model = DrawableModel::load(&mut batch, &rigged, Some(rig), |_| None)?;
    let mut a = model.instantiate(&mut batch.meshes)?;
    let b = model.instantiate(&mut batch.meshes)?;
    assert_eq!(a.poses().len(), 1);
    assert_ne!(a.poses(), b.poses());
    let first = a.instance.draws(&view).next().unwrap();
    assert!(first.casts_shadow);
    assert!(
        a.instance
            .draws(&view)
            .all(|o| o.pose == first.pose && o.mesh == first.mesh)
    );
    let MaterialInstance::Pbr(p) = batch.materials.get(first.material)? else {
        panic!()
    };
    let template = p.template().unwrap();
    assert!(template.coverage().double_sided && template.coverage().mode == AlphaMode::Mask);
    assert!(template.requires_uv1_layout());
    assert_eq!(template.maps().len(), 3);
    let static_model = DrawableModel::load(&mut batch, &reference, None, |_| None)?;
    let still = static_model.instantiate(&mut batch.meshes)?;
    assert!(still.poses().is_empty());
    assert_eq!(
        still.instance.draws(&view).next().unwrap().material,
        first.material
    );
    let eye = batch.materials.create_eye(Default::default())?;
    let variant = DrawableModel::load(&mut batch, &rigged, Some(rig), |i| (i == 1).then_some(eye))?;
    let changed = variant.instantiate(&mut batch.meshes)?;
    let parts = changed.instance.draws(&view).collect::<Vec<_>>();
    assert_eq!(parts[0].material, first.material);
    assert_eq!(parts[1].material, eye);
    assert_eq!(batch.meshes.position_stride(parts[1].mesh)?, 48);
    assert_eq!(batch.meshes.position_stride(first.mesh)?, 56);
    #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
    for (part, stride) in parts.iter().zip([56, 48]) {
        let layout = batch.meshes.ray_layout(part.mesh, true)?;
        assert_eq!(
            (layout.stride, layout.vertices, layout.triangles),
            (stride, 4, 2)
        );
    }
    let before = HeapSnapshot::now();
    for _ in 0..3 {
        a.update(&mut batch.meshes, &pose)?;
        for object in a.instance.draws(&view) {
            std::hint::black_box(object);
        }
    }
    assert_eq!(HeapSnapshot::now().since(before), HeapSnapshot::default());
    assert_eq!(batch.meshes.pose_buffer(a.poses()[0])?.size, 4 * 56);
    let read = |id| batch.meshes.cpu_pose_bytes(id).unwrap();
    assert_ne!(read(a.poses()[0]), read(b.poses()[0]));
    for (v, record) in mesh
        .vertices
        .iter()
        .zip(read(a.poses()[0]).as_chunks::<56>().0)
    {
        assert_eq!(
            f32::from_le_bytes(record[..4].try_into()?),
            v.position[0] - 2.
        );
        assert_eq!(
            &record[48..],
            v.uv1.unwrap().map(f32::to_le_bytes).as_flattened()
        );
    }
    for instance in [a, b, still, changed] {
        instance.release(&mut batch.meshes);
    }
    assert_eq!(batch.meshes.pose_count(), 0);
    Ok(())
}
