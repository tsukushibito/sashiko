use super::{classification::Visibility, *};
use crate::core::graph::GraphCapacityKind;
use crate::geometry::ShadowTransformKey;
use crate::mesh::{MeshHandle, MeshIndexRange};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Caster {
    mesh: MeshHandle,
    geometry_revision: u64,
    pose: Option<(crate::mesh::SkinPoseId, u64)>,
    index_range: Option<MeshIndexRange>,
    material: MaterialHandle,
    material_revision: (u64, u64),
    transform: ShadowTransformKey,
    tint: [u32; 4],
    coverage: Option<(crate::core::graph::ResourceKey, u64)>,
    external: bool,
}
pub(super) struct History {
    pub(super) maps: pbr::MapHistory<{ pbr::CASCADE_COUNT }>,
    casters: [Vec<Caster>; pbr::CASCADE_COUNT],
    pub(super) revisions: [u64; pbr::CASCADE_COUNT],
    capacity: usize,
}

impl History {
    pub(super) fn new(max_shadow_casters: usize) -> Self {
        Self {
            maps: pbr::MapHistory::default(),
            casters: std::array::from_fn(|_| Vec::with_capacity(max_shadow_casters)),
            revisions: [0; pbr::CASCADE_COUNT],
            capacity: max_shadow_casters,
        }
    }

    pub(super) fn observe(
        &mut self,
        graph: &mut Graph,
        input: SceneInput<'_>,
        results: &[Visibility],
    ) -> Result<(), GraphError> {
        #[cfg(feature = "tracy")]
        let _span = tracy_client::Client::running().map(|client| {
            client.span(
                tracy_client::span_location!("renderer.scene.cascade_history"),
                0,
            )
        });
        // Compare complete ordered caster lists. Hash collisions cannot authorize reuse.
        // Advance the revision before changing any cached records, including on failure.
        let mut counts = [0; pbr::CASCADE_COUNT];
        let mut changed = [false; pbr::CASCADE_COUNT];
        for (object, result) in input.objects.iter().zip(results) {
            if !result.caster {
                continue;
            }
            let state = observe_caster(graph, input, object)?;
            for (i, overlaps) in result.cascades.iter().enumerate() {
                if !overlaps {
                    continue;
                }
                let index = counts[i];
                if index >= self.capacity {
                    return Err(GraphError::capacity_error(
                        GraphCapacityKind::Draws,
                        self.capacity,
                        Some(index + 1),
                    ));
                }
                let list = &mut self.casters[i];
                if state.external || list.get(index) != Some(&state) {
                    if !changed[i] {
                        self.revisions[i] = self.revisions[i]
                            .checked_add(1)
                            .expect("shadow revisions exhausted");
                        changed[i] = true;
                    }
                    if index == list.len() {
                        list.push(state);
                    } else {
                        list[index] = state;
                    }
                }
                counts[i] += 1;
            }
        }
        for (i, len) in counts.into_iter().enumerate() {
            if len != self.casters[i].len() {
                if !changed[i] {
                    self.revisions[i] = self.revisions[i]
                        .checked_add(1)
                        .expect("shadow revisions exhausted");
                }
                self.casters[i].truncate(len);
            }
        }
        Ok(())
    }
}

fn observe_caster(
    graph: &mut Graph,
    input: SceneInput<'_>,
    object: &RenderObject,
) -> Result<Caster, GraphError> {
    let material = input.materials.get(object.material)?;
    observe_with_material(graph, input, object, material)
}

fn observe_with_material(
    graph: &mut Graph,
    input: SceneInput<'_>,
    object: &RenderObject,
    material: &MaterialInstance,
) -> Result<Caster, GraphError> {
    let mut coverage = None;
    let revision = input.materials.revision_info(object.material)?;
    let external = match material {
        MaterialInstance::Pbr(p) => {
            if let Some(image) = p.coverage_image() {
                // Even an offscreen caster in a cached tile depends on this snapshot.
                graph.import_image("caster coverage", &image)?;
                coverage = Some((image.key(), image.revision()));
                graph.image_has_pending_write(&image)
            } else {
                false
            }
        }
        MaterialInstance::Unlit(_) => false,
        MaterialInstance::Custom(m) => m
            .definition()
            .shadow()
            .is_some_and(|p| !p.bindings().is_empty()),
    };
    Ok(Caster {
        coverage,
        external,
        mesh: object.mesh,
        geometry_revision: input.meshes.revision(object.mesh)?,
        pose: object
            .pose
            .map(|id| {
                input
                    .meshes
                    .pose_metadata(id, object.mesh)
                    .map(|(_, revision)| (id, revision))
            })
            .transpose()?,
        index_range: object.index_range,
        material: revision.lod_caster.unwrap_or(object.material),
        material_revision: (
            // A new shared identity is issued for every pair publication.
            // The two registry slots may have different revision histories.
            if revision.lod_caster.is_some() {
                0
            } else {
                revision.id
            },
            match material {
                MaterialInstance::Pbr(p) => p.coverage_revision(),
                _ => 0,
            },
        ),
        // The PBR shadow programs never sample camera LOD coverage. A
        // change of that threshold alone cannot dirty a depth page. Keep
        // tile, morph, VSM coverage and the full custom material key.
        transform: if matches!(material, MaterialInstance::Pbr(_)) {
            object.transform.with_lod_coverage(255, false)
        } else {
            object.transform
        }
        .shadow_key(),
        tint: object.tint.map(f32::to_bits),
    })
}

pub(super) struct RectangleHistory {
    pub(super) maps: pbr::RectShadowHistory,
    casters: CasterChanges,
}

impl RectangleHistory {
    pub(super) fn new(lights: usize, casters: usize) -> Self {
        Self {
            maps: pbr::RectShadowHistory::new(lights),
            casters: CasterChanges::new(casters),
        }
    }
    pub(super) fn begin<'a>(
        &'a mut self,
        graph: &mut Graph,
        input: SceneInput<'a>,
        results: &[Visibility],
    ) -> Result<Option<pbr::RectShadowFrame<'a>>, GraphError> {
        #[cfg(feature = "tracy")]
        let _span = tracy_client::Client::running().map(|client| {
            client.span(
                tracy_client::span_location!("renderer.scene.rectangle_history"),
                0,
            )
        });
        self.maps.require_idle()?;
        self.casters
            .observe(graph, input, results, |_, _, _, b| b)?;
        self.maps.begin(graph, input.lights, |face, previous| {
            let previous = previous.unwrap_or(0);
            if self
                .casters
                .changed
                .iter()
                .any(|b| b.is_none_or(|b| face.overlaps(b)))
            {
                previous
                    .checked_add(1)
                    .expect("rectangle caster revisions exhausted")
            } else {
                previous
            }
        })
    }
    pub(super) fn accept(
        &mut self,
        receipt: &crate::core::runtime::FrameSubmission,
        updates: &mut pbr::RectShadowUpdates,
    ) -> Result<(), pbr::ShadowHistoryError> {
        self.maps.accept(receipt, updates)?;
        self.casters.accept();
        Ok(())
    }
}

/// Rectangle shadows always invalidate both complete world bounds. The
/// virtual atlas can additionally pair small, explicit foliage animations.
pub(super) trait Footprint: Copy {
    fn animation_key(self, _transform: ShadowTransformKey) -> Option<ShadowTransformKey> {
        None
    }
    fn immediate(self) -> Self {
        self
    }
}
impl Footprint for Bounds {}

// Only the footprint owner can allow partial updates. A material, mesh,
// pose or texture revision must still invalidate the complete footprint.
fn match_key<B: Footprint>((mut state, bounds): (Caster, Option<B>)) -> (Caster, bool) {
    if !state.external
        && state.pose.is_none()
        && let Some(base) = bounds.and_then(|b| b.animation_key(state.transform))
    {
        state.transform = base;
        return (state, true);
    }
    (state, false)
}

pub(super) struct CasterChanges<B = Bounds> {
    accepted: Vec<(Caster, Option<B>)>,
    pending: Vec<(Caster, Option<B>)>,
    changed: Vec<Option<B>>,
    // Count and original slot. No extra index for animated casters.
    unmatched: HashMap<(Caster, bool), (usize, usize)>,
}
impl<B: Footprint> CasterChanges<B> {
    pub(super) fn new(casters: usize) -> Self {
        Self {
            accepted: Vec::with_capacity(casters),
            pending: Vec::with_capacity(casters),
            changed: Vec::with_capacity(casters * 2),
            unmatched: HashMap::with_capacity(casters),
        }
    }
    pub(super) fn observe(
        &mut self,
        graph: &mut Graph,
        input: SceneInput<'_>,
        results: &[Visibility],
        mut bound: impl FnMut(usize, &RenderObject, &MaterialInstance, Option<Bounds>) -> Option<B>,
    ) -> Result<(), GraphError> {
        self.pending.clear();
        for (i, (object, result)) in input.objects.iter().zip(results).enumerate() {
            if !result.caster {
                continue;
            }
            if self.pending.len() == self.pending.capacity() {
                return Err(GraphError::capacity_error(
                    GraphCapacityKind::Draws,
                    self.pending.capacity(),
                    Some(self.pending.len() + 1),
                ));
            }
            let material = input.materials.get(object.material)?;
            self.pending.push((
                observe_with_material(graph, input, object, material)?,
                bound(i, object, material, result.bounds),
            ));
        }
        self.find_changes();
        Ok(())
    }

    // Inserting one visible object must not dirty every following caster.
    // Match exactly, including duplicates. A caster's geometry revision and
    // instance determine its bound. Never use a hash alone to authorize reuse.
    fn find_changes(&mut self) {
        self.changed.clear();
        self.unmatched.clear();
        let same = |a: &Caster, b: &Caster| !a.external && a == b;
        for (i, &(old, bounds)) in self.accepted.iter().enumerate() {
            if old.external {
                self.changed.push(bounds.map(B::immediate));
            } else if !self.pending.get(i).is_some_and(|(new, _)| same(&old, new)) {
                let key = match_key((old, bounds));
                let (count, first) = self.unmatched.entry(key).or_insert((0, i));
                if key.1 && *count > 0 {
                    // Ambiguous wind pairs cannot share an old bound. Flush
                    // every duplicate now and leave the key unmatchable.
                    if *count == 1 {
                        self.changed.push(self.accepted[*first].1.map(B::immediate));
                    }
                    self.changed.push(bounds.map(B::immediate));
                }
                *count += 1;
            }
        }
        for (i, &(new, bounds)) in self.pending.iter().enumerate() {
            if self.accepted.get(i).is_some_and(|(old, _)| same(old, &new)) {
                continue;
            }
            let key = match_key((new, bounds));
            if let Some((count, index)) = self.unmatched.get_mut(&key)
                && *count > 0
                && (!key.1 || *count == 1)
            {
                *count -= 1;
                let (old, prior) = self.accepted[*index];
                if old != new {
                    // Both light-space extents follow the same tile phase.
                    self.changed.extend([prior, bounds]);
                }
            } else {
                self.changed.push(bounds.map(B::immediate));
            }
        }
        for (&(_, animated), &(count, index)) in &self.unmatched {
            if count != 0 && (!animated || count == 1) {
                let old = self.accepted[index].1.map(B::immediate);
                self.changed.extend(std::iter::repeat_n(old, count));
            }
        }
    }
    pub(super) fn changed(&self) -> &[Option<B>] {
        &self.changed
    }
    pub(super) fn accept(&mut self) {
        std::mem::swap(&mut self.accepted, &mut self.pending);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::graph::GraphPool;
    use crate::{
        material::graph,
        mesh::{MeshCapacity, MeshData, Meshes},
        pbr::PbrVertex,
    };

    #[test]
    fn checked_lods_share_one_caster_until_a_real_revision() -> PipelineResult<()> {
        use crate::material::graph::{Coat, LodPolicy, Material};
        use crate::model::{MaterialLod, MaterialLodMode};

        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 1,
        })?;
        let vertex = PbrVertex::new([0.; 3], [0., 1., 0.], [1., 0., 0., 1.], [0.; 2])?;
        let mesh = meshes.create(MeshData::surface(&[vertex; 3], &[0, 1, 2])?)?;
        let simple = Material::dielectric().roughness(0.6);
        let graph = simple
            .clone()
            .coat(Coat::new())
            .with_lod(LodPolicy::manual(simple));
        let levels = sashiko_material::LodPlan::authored(graph)?.compile()?;
        let mut materials = Materials::default();
        let (full, distant) = materials.create_lods(&levels, &[])?;
        let distant = distant.unwrap();
        let mut pool = GraphPool::new(Default::default(), 1)?;
        let mut graph = pool.begin()?;
        let mut observe = |materials: &Materials, o: &RenderObject| {
            observe_caster(&mut graph, SceneInput::new(&meshes, materials, &[]), o)
        };

        let object = RenderObject::new(mesh, full);
        let original = observe(&materials, &object)?;
        let mut lod = MaterialLod::default();
        for px in [130., 64., 40., 62., 95.] {
            let (primary, other) = lod.draws(object, distant, px, MaterialLodMode::Auto);
            assert!(primary.casts_shadow && other.is_none_or(|o| !o.casts_shadow));
            assert!(original == observe(&materials, &primary)?);
        }
        // An invalid pair is rejected before replacing either revision.
        assert!(
            materials
                .update_lods(full, Some(full), &levels, &[])
                .is_err()
        );
        assert!(original == observe(&materials, &object)?);
        let far = RenderObject::new(mesh, distant);
        materials.update_pbr(distant, graph::Material::dielectric(), &[])?;
        assert!(original != observe(&materials, &far)?);
        assert!(original == observe(&materials, &object)?);
        materials.update_lods(full, Some(distant), &levels, &[])?;
        let republished = observe(&materials, &object)?;
        assert!(republished != original);
        assert!(republished == observe(&materials, &far)?);
        Ok(())
    }

    #[test]
    fn only_matching_animated_footprints_can_wait_a_frame() -> PipelineResult<()> {
        use crate::passes::virtual_shadow::CasterFootprint;
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 0,
        })?;
        let vertex = PbrVertex::new([0.; 3], [0., 1., 0.], [1., 0., 0., 1.], [0.; 2])?;
        let mesh = meshes.create(MeshData::surface(&[vertex; 3], &[0, 1, 2])?)?;
        let mut materials = Materials::default();
        let mat = materials.create_pbr(graph::Material::dielectric(), &[])?;
        let mut pool = GraphPool::new(Default::default(), 1)?;
        let mut graph = pool.begin()?;
        let object = RenderObject::new(mesh, mat);
        let input = SceneInput::new(&meshes, &materials, &[]);
        let caster = observe_caster(&mut graph, input, &object)?;
        let moving = object
            .transform
            .shear_xz(0., [0.01, -0.01])?
            .with_virtual_shadow_coverage(185, false);
        let bent = observe_caster(&mut graph, input, &object.with_transform(moving))?;
        let shifted = observe_caster(
            &mut graph,
            input,
            &object.with_transform(moving.with_translation([0., 0., 0.5])?),
        )?;
        let footprint = CasterFootprint {
            axes: [[0., 1.]; 2],
            interleaved: true,
        };
        let old = (caster, Some(footprint));
        let wind = (bent, Some(footprint));
        let mut changes = CasterChanges::new(4);
        changes.pending.push(old);
        changes.find_changes();
        assert!(!changes.changed()[0].unwrap().interleaved);
        changes.accept();
        changes.pending.clear();
        changes.pending.push(wind);
        changes.find_changes();
        assert_eq!(changes.changed().len(), 2);
        assert!(changes.changed().iter().all(|b| b.unwrap().interleaved));
        // Abandon that observation. A new placement, a different revision,
        // contact and disappearance each require an immediate update.
        for update in [
            Some((shifted, Some(footprint))),
            Some((
                Caster {
                    geometry_revision: 2,
                    ..bent
                },
                Some(footprint),
            )),
            Some((
                Caster {
                    external: true,
                    ..bent
                },
                Some(footprint),
            )),
            Some((
                Caster {
                    material_revision: (7, 9),
                    ..bent
                },
                Some(footprint),
            )),
            Some((bent, Some(footprint.immediate()))),
            None,
        ] {
            changes.pending.clear();
            changes.pending.extend(update);
            changes.find_changes();
            assert_eq!(changes.changed().len(), 1 + usize::from(update.is_some()));
            assert!(changes.changed().iter().all(|b| !b.unwrap().interleaved));
        }
        // Replacing the registered material must bypass animation matching,
        // even when the old transform and leaf footprint are still valid.
        materials.update_pbr(mat, graph::Material::dielectric().roughness(0.2), &[])?;
        let changed = observe_caster(
            &mut graph,
            SceneInput::new(&meshes, &materials, &[]),
            &object.with_transform(moving),
        )?;
        changes.pending.clear();
        changes.pending.push((changed, Some(footprint)));
        changes.find_changes();
        assert_eq!(changes.changed().len(), 2);
        assert!(changes.changed().iter().all(|b| !b.unwrap().interleaved));
        changes.accepted.push(wind);
        changes.pending.clear();
        changes.find_changes();
        assert_eq!(changes.changed().len(), 2);
        assert!(changes.changed().iter().all(|b| !b.unwrap().interleaved));
        Ok(())
    }

    #[test]
    fn partial_shadow_history_matches_duplicates_and_only_commits_accepted_changes()
    -> PipelineResult<()> {
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 1,
        })?;
        let vertex = PbrVertex::new([0.; 3], [0., 1., 0.], [1., 0., 0., 1.], [0.; 2])?;
        let mesh = meshes.create(MeshData::surface(&[vertex; 3], &[0, 1, 2])?)?;
        let mut materials = Materials::default();
        let mat = materials.create_pbr(graph::Material::dielectric(), &[])?;
        let mut pool = GraphPool::new(Default::default(), 1)?;
        let mut graph = pool.begin()?;
        let object = RenderObject::new(mesh, mat);
        let input = SceneInput::new(&meshes, &materials, &[]);
        let a = observe_caster(&mut graph, input, &object)?;
        for coarse in [false, true] {
            let transition = object.with_transform(object.transform.with_lod_coverage(88, coarse));
            assert!(a == observe_caster(&mut graph, input, &transition)?);
        }
        let tile = crate::pbr::AtlasTile::new(16, 3, 6)?;
        for transform in [
            object.transform.with_terrain_morph(8),
            object.transform.with_atlas_tile(tile),
        ] {
            assert!(a != observe_caster(&mut graph, input, &object.with_transform(transform))?);
        }
        // No wind, pose or mesh change. Moving only the observer changes
        // the per-caster threshold and must invalidate the covered tiles.
        let mut faded = object;
        faded.transform = object.transform.with_virtual_shadow_coverage(191, true);
        let f = observe_caster(&mut graph, input, &faded)?;
        assert!(a != f);
        faded.transform = object.transform.with_virtual_shadow_coverage(190, true);
        assert!(f != observe_caster(&mut graph, input, &faded)?);
        let b = Caster {
            geometry_revision: 2,
            ..a
        };
        let c = Caster {
            material_revision: (7, 0),
            ..a
        };
        let external = Caster {
            external: true,
            ..a
        };
        let x = Some(Bounds::new([-1.; 3], [1.; 3])?);
        let y = Some(Bounds::new([2.; 3], [4.; 3])?);
        let mut history = CasterChanges::new(5);
        history.pending.extend([(a, x), (b, y), (a, x)]);
        history.find_changes();
        assert_eq!(history.changed().len(), 3);
        history.accept();
        history.pending.extend([(b, y), (a, x), (a, x)]);
        history.find_changes();
        assert!(history.changed().is_empty());
        history.pending.remove(1);
        history.find_changes();
        assert!(matches!(history.changed(), [Some(bounds)] if bounds.min() == [-1.; 3]));
        // This observation is abandoned. Both original copies of a remain live.
        history.pending.clear();
        history
            .pending
            .extend([(a, x), (a, x), (c, None), (external, y)]);
        history.find_changes();
        assert_eq!(history.changed().len(), 3);
        assert!(history.changed().iter().any(Option::is_none));
        assert_eq!(
            history
                .changed()
                .iter()
                .flatten()
                .filter(|b| b.min() == [2.; 3])
                .count(),
            2
        );
        history.accept();
        history.pending.clone_from(&history.accepted);
        history.find_changes();
        assert_eq!(history.changed().len(), 2);
        assert!(
            history
                .changed()
                .iter()
                .all(|b| b.is_some_and(|b| b.min() == [2.; 3]))
        );
        Ok(())
    }
}
