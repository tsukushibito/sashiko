//! Independently typed camera drivers may share a single host graph and pose upload.
use sashiko_renderer::{
    PipelineResult,
    core::graph::GraphPool,
    geometry::{SurfaceVertex, Transform},
    instance::{Geometry, MaterialTable},
    mesh::{FramePoses, JointWeights, MeshCapacity, MeshData, Meshes},
    pipeline::{GeometryScene, ViewRenderer},
};
use sashiko_renderer_pbr::{
    material::Materials,
    pipeline::{PbrScene, SceneInput},
};
use std::cell::RefCell;

#[test]
fn host_reuses_skin_stream_across_scene_types_and_invalidates_it_at_graph_boundary()
-> PipelineResult<()> {
    let vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]].map(|position| {
        SurfaceVertex::new(position, [0., 0., 1.], [1., 0., 0., 1.], [0.; 2]).unwrap()
    });
    let joint = JointWeights {
        joints: [0; 4],
        weights: [1., 0., 0., 0.],
    };
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 1,
    })?;
    let mesh = meshes.create(MeshData::skinned_surface(
        &vertices,
        &[0, 1, 2],
        1,
        &[joint; 3],
    )?)?;
    let pose = meshes.create_pose(mesh)?;
    let mut shared = RefCell::new(FramePoses::default());
    shared.get_mut().reserve(meshes.pose_count());
    let mut standard = ViewRenderer::<PbrScene>::new();
    let mut other = ViewRenderer::<GeometryScene<MaterialTable<()>>>::new();
    let mut pool = GraphPool::new(Default::default(), 1)?;
    let graph = pool.begin()?;
    shared.get_mut().begin(graph.graph_id());
    let mut frame = standard.begin_host_frame(graph)?;
    let first = frame.with_geometry(
        SceneInput::new(&meshes, &Materials::default(), &[]).with_poses(&shared),
        |g, scene| scene.streams.pose_stream(g, pose, mesh),
    )?;
    let (graph, standard_history) = frame.finish_recording()?;

    let palette = MaterialTable::default();
    let mut next = other.begin_host_frame(graph)?;
    let second = next.with_geometry(
        Geometry::new(&meshes, &palette, &[]).with_poses(&shared),
        |g, scene| scene.streams.pose_stream(g, pose, mesh),
    )?;
    assert_eq!(first.vertices(), second.vertices());
    assert_eq!(first.revision(), second.revision());

    meshes.set_joint_transforms(pose, &[Transform::IDENTITY])?;
    let changed = next.with_geometry(
        Geometry::new(&meshes, &palette, &[]).with_poses(&shared),
        |g, scene| scene.streams.pose_stream(g, pose, mesh),
    )?;
    assert_ne!(changed.revision(), first.revision());
    assert_ne!(changed.vertices(), first.vertices());
    drop((standard_history, next));
    let mut new_graph = pool.begin()?;
    let streams = meshes.streams().with_poses(&shared);
    assert!(streams.pose_stream(&mut new_graph, pose, mesh).is_err());
    shared.borrow_mut().begin(new_graph.graph_id());
    assert!(streams.pose_stream(&mut new_graph, pose, mesh).is_ok());
    let _busy = shared.borrow();
    assert!(streams.pose_stream(&mut new_graph, pose, mesh).is_err());
    Ok(())
}
