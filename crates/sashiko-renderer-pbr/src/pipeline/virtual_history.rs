use super::{
    Bounds, SceneInput,
    classification::Visibility,
    history::{CasterChanges, Footprint},
};
use crate::core::{
    graph::{BufferDesc, BufferHandle, Graph, GraphError, ImportBuffer},
    runtime::{FrameSubmission, Runtime},
};
use crate::{
    geometry::ShadowTransformKey,
    passes::virtual_shadow::{
        ATLAS_DESC, CacheTargets, CasterFootprint, ProjectedCaster, SLOT_BYTES, project_caster,
    },
    pbr::{MapFrame, MapHistory, MapUpdates, ShadowHistoryError, ShadowKey, ShadowSettings},
};

impl Footprint for CasterFootprint {
    fn animation_key(self, transform: ShadowTransformKey) -> Option<ShadowTransformKey> {
        if self.interleaved {
            transform.foliage_base()
        } else {
            None
        }
    }
    fn immediate(mut self) -> Self {
        self.interleaved = false;
        self
    }
}

pub(super) struct History {
    pub maps: MapHistory<1>,
    owners: Option<ImportBuffer>,
    casters: CasterChanges<CasterFootprint>,
    // Dense list in scene order, independent of both camera and sun sorting.
    current: Vec<ProjectedCaster>,
    // Old and new bounds of the last accepted animation step. Reproject
    // them against this view's snapped origins even if the wind has stopped.
    previous: Vec<CasterFootprint>,
    phase: bool,
    cut: bool,
}
pub(super) struct Frame<'a> {
    map: MapFrame<1>,
    pub targets: CacheTargets<'a>,
}
pub(super) struct Updates {
    pub map: MapUpdates<1>,
    pub reuse: bool,
    owners: BufferHandle,
}
impl Frame<'_> {
    pub fn export(self, graph: &mut Graph) -> Result<Updates, GraphError> {
        graph.export_buffer(self.targets.owners)?;
        Ok(Updates {
            map: self.map.export(graph)?,
            reuse: self.targets.reuse,
            owners: self.targets.owners,
        })
    }
}
impl History {
    pub fn new(max: usize) -> Self {
        Self {
            maps: MapHistory::default(),
            owners: None,
            casters: CasterChanges::new(max),
            current: Vec::with_capacity(max),
            previous: Vec::with_capacity(max * 2),
            phase: false,
            cut: true,
        }
    }
    pub fn camera_cut(&mut self) -> Result<(), GraphError> {
        self.maps.require_idle()?;
        self.cut = true;
        Ok(())
    }
    pub fn begin(
        &mut self,
        graph: &mut Graph,
        input: SceneInput<'_>,
        results: &[Visibility],
        draws: &[super::Draw],
        bounds: Bounds,
        settings: ShadowSettings,
    ) -> Result<Frame<'_>, GraphError> {
        self.maps.require_idle()?;
        let [x, y, _] = input.sun.light_basis()?;
        self.current.clear();
        self.casters
            .observe(graph, input, results, |source, object, material, bounds| {
                // The local box stays available for drawing even when world bounds
                // overflow and the history must conservatively disable tile reuse.
                let axes = project_caster([x, y], object.transform, draws[source].mesh.bounds);
                self.current.push(ProjectedCaster { source, axes });
                bounds.map(|_| CasterFootprint {
                    axes,
                    interleaved: !self.cut
                        && object.surface.shadow_update
                            == crate::scene::ShadowUpdate::InterleaveFoliage
                        && !object.camera_visible
                        && object.pose.is_none()
                        && material.is_leaf_cluster(),
                })
            })?;
        let mut projection = [[0.; 4]; 4];
        // These exact inputs determine the light axes and D32 normalisation.
        // Camera movement only changes virtual addresses within each world grid.
        projection[0][..3].copy_from_slice(&input.sun.direction());
        projection[0][3] = settings.depth_padding;
        projection[1][..3].copy_from_slice(&bounds.min());
        projection[2][..3].copy_from_slice(&bounds.max());
        let mut map = self.maps.begin_maps(
            graph,
            ATLAS_DESC,
            ["directional virtual shadow atlas"],
            [ShadowKey::new(projection, 0)],
        )?;
        let reuse = map.is_reused(0)
            && self.owners.is_some()
            && !self.casters.changed().iter().any(Option::is_none);
        let owners = match &self.owners {
            Some(old) => graph.import_buffer("persistent virtual shadow owners", old)?,
            None => graph.buffer(
                "persistent virtual shadow owners",
                BufferDesc {
                    size: SLOT_BYTES as u64,
                },
            )?,
        };
        let targets = CacheTargets {
            atlas: map.target(0),
            owners,
            reuse,
            current: &self.current,
            changed: self.casters.changed(),
            previous: &self.previous,
            phase: self.phase,
        };
        map.mark_written(0);
        Ok(Frame { map, targets })
    }
    pub fn accept(
        &mut self,
        receipt: &FrameSubmission,
        updates: &mut Updates,
    ) -> Result<(), ShadowHistoryError> {
        self.maps.check_updates(receipt.graph_id(), &updates.map)?;
        let owners = receipt
            .export_buffer(updates.owners)
            .map_err(ShadowHistoryError::Execution)?;
        self.maps.accept(receipt, &mut updates.map)?;
        self.owners = Some(owners);
        self.casters.accept();
        self.previous.clear();
        self.previous.extend(
            self.casters
                .changed()
                .iter()
                .flatten()
                .filter(|b| b.interleaved)
                .copied(),
        );
        self.phase = !self.phase;
        self.cut = false;
        Ok(())
    }
    pub fn clear(&mut self, runtime: &mut Runtime) -> Result<(), ShadowHistoryError> {
        self.maps.clear(runtime)?;
        if let Some(owners) = &self.owners {
            runtime
                .delete(owners.key())
                .map_err(ShadowHistoryError::Execution)?;
            self.owners = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        PipelineResult,
        core::graph::GraphPool,
        material::{Materials, graph},
        mesh::{Mesh, MeshCapacity, MeshData, Meshes},
        pbr::{PbrVertex, Transform},
        pipeline::Draw,
        scene::RenderObject,
    };

    #[test]
    fn sparse_casters_are_bounded_and_abandoned_projections_do_not_become_history()
    -> PipelineResult<()> {
        let mut history = History::new(1);
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 0,
        })?;
        let vertex = PbrVertex::new([0.; 3], [0., 1., 0.], [1., 0., 0., 1.], [0.; 2])?;
        let handle = meshes.create(MeshData::surface(&[vertex; 3], &[0, 1, 2])?)?;
        let mut materials = Materials::default();
        let mat = materials.create_pbr(graph::Material::dielectric(), &[])?;
        let mut objects = [RenderObject::new(handle, mat); 5];
        let mut pool = GraphPool::new(Default::default(), 1)?;
        let mut graph = pool.begin()?;
        let size = BufferDesc { size: 144 };
        let bounds = Bounds::new([-1.; 3], [1.; 3])?;
        let mesh = Mesh {
            vertices: graph.buffer("vertices", size)?,
            indices: graph.buffer("indices", size)?,
            bounds,
            vertex_stride: PbrVertex::STRIDE,
            first_index: 0,
            index_count: 3,
        };
        let mut draws = [Draw::new(mesh, mat); 5];
        let mut visible = [Visibility::default(); 5];
        let settings = ShadowSettings::default();
        for (index, world) in [(4, Some(bounds)), (1, None)] {
            let transform = Transform::IDENTITY.with_translation([index as f32, 0., 0.])?;
            objects[index].transform = transform;
            draws[index].transform = Some(transform);
            visible.fill(Visibility::default());
            visible[index].caster = true;
            visible[index].bounds = world;
            let scene = SceneInput::new(&meshes, &materials, &objects);
            let [x, y, _] = scene.sun.light_basis()?;
            let frame = history.begin(&mut graph, scene, &visible, &draws, bounds, settings)?;
            assert_eq!(frame.targets.current.len(), 1);
            let projected = &frame.targets.current[0];
            assert_eq!(projected.source, index);
            assert_eq!(projected.axes, project_caster([x, y], transform, bounds));
            assert!(!frame.targets.reuse);
            assert_eq!(frame.targets.changed.len(), 1);
            assert_eq!(frame.targets.changed[0].is_some(), world.is_some());
            drop(frame);
            history.camera_cut()?;
        }
        assert!(!history.phase && history.previous.is_empty());
        visible[0].caster = true;
        let scene = SceneInput::new(&meshes, &materials, &objects);
        assert!(
            history
                .begin(&mut graph, scene, &visible, &draws, bounds, settings)
                .is_err()
        );
        Ok(())
    }
}
