use super::*;
use crate::mesh::MeshCapacity;

#[test]
fn camera_reservation_does_not_multiply_shadow_slots() -> PipelineResult<()> {
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 1,
    })?;
    let mut materials = Materials::default();
    let mut scene = SceneAssets::new(&mut meshes, &mut materials, &[]);
    scene.reserve_pbr_instances_by_pass(100, 77, 26);
    assert_eq!(scene.instance_count(7)?, 107);
    assert_eq!(scene.reborrow().caster_count(3)?, 29);
    assert_eq!(scene.reborrow().transform_count(5, true)?, 82);
    assert_eq!(scene.transform_count(5, false)?, 105);
    assert!(!scene.repeated);
    scene.reserve_repeated_pbr_instances(80);
    assert_eq!(scene.transform_count(5, true)?, 85);
    assert!(scene.repeated);
    assert_eq!(scene.caster_count(3)?, 83);
    scene.reserve_pbr_instances_by_pass(25, 25, 0);
    assert_eq!(scene.caster_count(3)?, 3);
    scene.reserve_pbr_instances(20);
    assert_eq!(scene.caster_count(3)?, 23);
    scene.reserve_pbr_instances_by_pass(usize::MAX, 50, 0);
    assert!(scene.caster_count(1).is_err());
    Ok(())
}
