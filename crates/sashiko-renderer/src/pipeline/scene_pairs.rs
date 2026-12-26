//! Track compatible mesh/material revisions at asset-change boundaries.
use super::contract::{Input, MaterialBindings, ViewPipeline, ViewScene};
use crate::{
    instance::{Geometry, Instance, MaterialSlot},
    mesh::MeshHandle,
};
use sashiko_renderer_core::graph::GraphError;
use std::collections::HashMap;

/// Identifies one prepared pipeline registration in the view renderer.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct PipelineId(pub(super) u64);

/// Immutable scene inputs checked for one pipeline in the current frame.
///
/// Bind the object slice once, then pass this value to every camera that uses
/// this pipeline and scene. The slice and both asset registries stay borrowed
/// through the last use, preserving the checked handles and revisions.
pub struct FrameScene<'a, S: ViewScene> {
    input: Input<'a, S>,
    graph: u64,
    pipeline: PipelineId,
}

impl<S: ViewScene> Copy for FrameScene<'_, S> {}
impl<S: ViewScene> Clone for FrameScene<'_, S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<'a, S: ViewScene> FrameScene<'a, S> {
    pub(super) fn resolve(
        self,
        graph: u64,
        pipeline: PipelineId,
    ) -> Result<Input<'a, S>, GraphError> {
        if self.graph != graph || self.pipeline != pipeline {
            return Err(GraphError::invalid_input(
                "bound scene belongs to another frame or pipeline",
            ));
        }
        Ok(self.input)
    }
}

type Pair = (MeshHandle, MaterialSlot);
type Revisions = (u64, u64);

fn revisions<E, M: MaterialBindings>(
    scene: Geometry<'_, E, M>,
    object: &Instance<E>,
) -> Result<Revisions, GraphError> {
    Ok((
        scene.streams.meshes().revision(object.mesh)?,
        scene.materials.revision(object.material)?,
    ))
}

#[derive(Default)]
pub(super) struct ScenePairs {
    registered: HashMap<Pair, Revisions>,
    staged: HashMap<Pair, Revisions>,
}

impl ScenePairs {
    /// Preserve prior registrations until all checks and pose reservations succeed.
    pub(super) fn stage<P: ViewPipeline + ?Sized>(
        &mut self,
        pipeline: &P,
        changed: Input<'_, P::Scene>,
    ) -> Result<(), GraphError> {
        self.staged.clear();
        let mut additions = 0;
        let geometry = P::Scene::geometry(changed);
        for obj in geometry.objects {
            let pair = (obj.mesh, obj.material);
            if self.staged.contains_key(&pair) {
                continue;
            }
            let current = revisions(geometry, obj)?;
            let previous = self.registered.get(&pair);
            if previous != Some(&current) {
                additions += usize::from(previous.is_none());
                pipeline.check_object(changed, obj)?;
                self.staged.insert(pair, current);
            }
        }
        self.registered
            .try_reserve(additions)
            .map_err(|_| GraphError::invalid_input("unable to reserve scene pair registrations"))?;
        Ok(())
    }

    pub(super) fn publish(&mut self) {
        // Ordinary mip promotions can replace every pair at once. Extending
        // from the full iterator would reserve space for a second scene.
        for (pair, revision) in self.staged.drain() {
            if let Some(old) = self.registered.get_mut(&pair) {
                *old = revision;
            } else {
                self.registered.insert(pair, revision);
            }
        }
    }

    pub(super) fn remove(&mut self, mesh: MeshHandle, material: MaterialSlot) -> bool {
        self.registered.remove(&(mesh, material)).is_some()
    }

    pub(super) fn bind<'a, S: ViewScene>(
        &self,
        scene: Input<'a, S>,
        graph: u64,
        pipeline: PipelineId,
    ) -> Result<FrameScene<'a, S>, GraphError> {
        // Both registries are immutably borrowed for the binding. Repeated
        // instances of a pair therefore have the same revisions in this call.
        let geometry = S::geometry(scene);
        for run in geometry
            .objects
            .chunk_by(|a, b| (a.mesh, a.material) == (b.mesh, b.material))
        {
            let obj = &run[0];
            let current = revisions(geometry, obj)?;
            if self.registered.get(&(obj.mesh, obj.material)) != Some(&current) {
                return Err(GraphError::invalid_input(
                    "register changed mesh/material pairs before binding the scene",
                ));
            }
        }
        Ok(FrameScene {
            input: scene,
            graph,
            pipeline,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        PipelineResult,
        instance::MaterialTable,
        mesh::{MeshCapacity, MeshData, Meshes, unlit::Vertex},
        pipeline::{GeometryScene, PreparedScene},
        view::{CameraView, ViewImages},
    };
    use sashiko_renderer_core::{capacity::Preparation, graph::Graph};
    use std::{error::Error, num::NonZeroUsize};
    type Materials = MaterialTable<[f32; 4]>;
    type RenderObject = Instance<()>;
    type SceneInput<'a> = Geometry<'a, (), Materials>;
    type TestScene = GeometryScene<Materials>;
    struct TestPipeline;
    impl ViewPipeline for TestPipeline {
        type Scene = TestScene;
        type State = ();
        type Update = ();
        fn reserve(
            &self,
            _: &mut Preparation,
            _: [u32; 2],
            _: NonZeroUsize,
        ) -> Result<(), GraphError> {
            Ok(())
        }
        fn check_object(
            &self,
            scene: SceneInput<'_>,
            object: &RenderObject,
        ) -> Result<(), GraphError> {
            scene.materials.get(object.material).map(|_| ())
        }
        fn create_view(&self, _: &CameraView<crate::camera::Camera>) -> PipelineResult<()> {
            Ok(())
        }
        fn record(
            &mut self,
            _: &mut Graph,
            _: &mut (),
            _: &CameraView<crate::camera::Camera>,
            _: PreparedScene<'_, Self>,
        ) -> Result<(ViewImages, ()), GraphError> {
            unreachable!()
        }
    }

    fn triangle() -> Result<MeshData, GraphError> {
        let vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]].map(|position| Vertex {
            position,
            color: [1.; 4],
        });
        MeshData::unlit(&vertices, &[0, 1, 2])
    }

    #[test]
    fn one_graph_can_pose_two_independently_prepared_registries() -> PipelineResult<()> {
        use crate::{mesh::skinned_triangle, pipeline::ViewRenderer};
        use sashiko_renderer_core::graph::{GraphCapacityKind, GraphPool};
        let skin = || -> PipelineResult<_> {
            let (mut meshes, mesh, _) = skinned_triangle()?;
            let poses = [
                meshes.create_pose(mesh)?,
                meshes.create_pose(mesh)?,
                meshes.create_pose(mesh)?,
            ];
            Ok((meshes, mesh, poses))
        };
        let sources = [skin()?, skin()?];
        let mut driver = ViewRenderer::<TestScene>::new();
        let mut prep = Preparation::new(NonZeroUsize::MIN);
        let pipeline =
            driver.prepare_pipeline(TestPipeline, [16, 16], NonZeroUsize::MIN, None, &mut prep)?;
        let mut materials = Materials::default();
        let slot = materials.insert([1.; 4]);
        for (i, (meshes, mesh, poses)) in sources.iter().enumerate() {
            meshes.reserve_poses(&mut prep, poses.iter().map(|&id| (*mesh, id)))?;
            let objects = [RenderObject::new(*mesh, slot)];
            let scene = SceneInput::new(meshes, &materials, &objects);
            if i == 0 {
                driver.prepare_scene(pipeline, scene)?;
            } else {
                driver.prepare_all(scene)?;
            }
        }
        // A host recording auxiliary geometry without preparing any views
        // can also give the driver an explicit graph-wide limit.
        let mut auxiliary = ViewRenderer::<TestScene>::new();
        let error = auxiliary.reserve_frame_poses(usize::MAX).unwrap_err();
        assert_eq!(error.capacity().unwrap().kind, GraphCapacityKind::Resources);
        auxiliary.reserve_frame_poses(6)?;
        let mut pool = GraphPool::new(Default::default(), 1)?;
        for renderer in [&mut driver, &mut auxiliary] {
            let mut frame = renderer.begin_frame(&mut pool)?;
            for (meshes, mesh, poses) in &sources {
                frame.with_geometry(SceneInput::new(meshes, &materials, &[]), |g, scene| {
                    for &pose in poses {
                        let vertices = scene.streams.pose_stream(g, pose, *mesh)?.vertices();
                        assert_eq!(
                            vertices,
                            scene.streams.pose_stream(g, pose, *mesh)?.vertices()
                        );
                    }
                    Ok(())
                })?;
            }
        }
        Ok(())
    }

    #[test]
    fn incremental_registration_and_frame_scene_lifetime() -> Result<(), Box<dyn Error>> {
        let pipeline = TestPipeline;
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 2,
            retired_mesh_versions: 2,
        })?;
        let mut materials = Materials::default();
        let a = RenderObject::new(meshes.create(triangle()?)?, materials.insert([1.; 4]));
        let b = RenderObject::new(meshes.create(triangle()?)?, materials.insert([1.; 4]));
        let missing = materials.insert([0.; 4]);
        materials.remove(missing).unwrap();
        let mut pairs = ScenePairs::default();
        let group = PipelineId(1);
        let frame = 7;
        let usable = |pairs: &ScenePairs, meshes: &Meshes, materials: &Materials, object| {
            pairs
                .bind::<TestScene>(SceneInput::new(meshes, materials, &[object]), frame, group)
                .is_ok()
        };
        pairs.stage(&pipeline, SceneInput::new(&meshes, &materials, &[a]))?;
        pairs.publish();
        let invalid = RenderObject::new(b.mesh, missing);
        assert!(
            pairs
                .stage(
                    &pipeline,
                    SceneInput::new(&meshes, &materials, &[b, invalid])
                )
                .is_err()
        );
        assert!(usable(&pairs, &meshes, &materials, a));
        assert!(!usable(&pairs, &meshes, &materials, b));

        pairs.stage(&pipeline, SceneInput::new(&meshes, &materials, &[b]))?;
        pairs.publish();
        let selected = [
            b,
            a,
            RenderObject {
                tint: [0.25; 4],
                ..b
            },
        ];
        let bound = pairs.bind::<TestScene>(
            SceneInput::new(&meshes, &materials, &selected),
            frame,
            group,
        )?;
        assert_eq!(bound.resolve(frame, group)?.objects[2].tint, [0.25; 4]);
        assert_eq!(bound.resolve(frame, group)?.objects[0].material, b.material);
        assert!(bound.resolve(frame + 1, group).is_err());
        assert!(bound.resolve(frame, PipelineId(2)).is_err());

        let mut alternate = Materials::default();
        alternate.bind(a.material, [1.; 4]);
        assert!(!usable(&pairs, &meshes, &alternate, a));
        materials.bind(a.material, [0.5; 4]);
        assert!(!usable(&pairs, &meshes, &materials, a));
        pairs.stage(&pipeline, SceneInput::new(&meshes, &materials, &[a]))?;
        pairs.publish();
        meshes.update(b.mesh, triangle()?)?;
        assert!(!usable(&pairs, &meshes, &materials, b));
        assert!(usable(&pairs, &meshes, &materials, a));
        assert!(pairs.remove(a.mesh, a.material));
        assert!(!usable(&pairs, &meshes, &materials, a));
        Ok(())
    }
}
