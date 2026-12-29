mod receivers;
pub(crate) use receivers::ReceiverBatch;

use super::{CasterBatch, PageRequests, VirtualSun};
use crate::core::{
    capacity::Preparation,
    graph::{Graph, GraphCapacityKind, GraphError, ImageView},
};
use crate::{
    material::GraphMaterial,
    mesh::Mesh,
    pbr::{Bounds, ShadowSettings, Sun, Transform, ViewInput},
};

struct Surface {
    mesh: Mesh,
    meshlets: Option<std::sync::Arc<[crate::mesh::ShadowMeshlet]>>,
    pose: Transform,
    material: GraphMaterial,
    caster_source: usize,
}

/// The renderer observes casters in scene order and submits them in the
/// camera or sun order. Receiver-only surfaces have no projection.
pub(crate) struct ProjectedCaster {
    pub source: usize,
    pub axes: [[f64; 2]; 2],
}

/// One sparse index shared by all views recorded on this pipeline.
/// The projection data itself only needs space for shadow casters.
struct ProjectionSlots(Box<[usize]>);
impl ProjectionSlots {
    fn index<'a>(
        &'a mut self,
        current: &'a [ProjectedCaster],
    ) -> impl Fn(usize) -> [[f64; 2]; 2] + 'a {
        // Every caster has an entry for this observation. No full scene
        // clear is needed when many camera-only draws have been reserved.
        for (slot, caster) in current.iter().enumerate() {
            self.0[caster.source] = slot;
        }
        move |source| {
            let caster = &current[self.0[source]];
            debug_assert_eq!(caster.source, source);
            caster.axes
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct CacheTargets<'a> {
    pub atlas: crate::core::graph::ImageHandle,
    pub owners: crate::core::graph::BufferHandle,
    pub reuse: bool,
    pub current: &'a [ProjectedCaster],
    pub changed: &'a [Option<super::CasterFootprint>],
    pub previous: &'a [super::CasterFootprint],
    pub phase: bool,
}
pub(crate) struct SceneShadows {
    programs: super::VirtualShadowPrograms,
    capacity: usize,
    surfaces: Vec<Surface>,
    casters: CasterBatch,
    projections: ProjectionSlots,
}
impl SceneShadows {
    pub(crate) fn prepare(
        prep: &mut Preparation,
        limits: crate::pbr::SceneLimits,
        programs: super::VirtualShadowPrograms,
    ) -> Result<Self, GraphError> {
        let casting = limits.max_shadow_casters.min(limits.max_draws);
        programs.reserve_requests(prep)?;
        programs.reserve_table(prep)?;
        programs.reserve_atlas(prep, casting)?;
        programs.reserve_lighting(prep)?;
        programs.reserve_invalidation(prep)?;
        use crate::core::capacity::{GraphRequirements, ResourceClass, WorkingSet};
        prep.add_requirements(
            GraphRequirements {
                resources: 1,
                initial_ranges: 2,
                name_bytes: 80,
                ..Default::default()
            },
            WorkingSet {
                resources: &[ResourceClass::Buffer {
                    desc: crate::core::graph::BufferDesc {
                        size: super::SLOT_BYTES as u64,
                    },
                    count: 1,
                }],
                ..Default::default()
            },
        )?;
        prep.reserve_copy("remember virtual shadow owners")?;
        Ok(Self {
            capacity: casting,
            casters: CasterBatch::for_scene(casting, &programs)?,
            projections: ProjectionSlots(
                vec![0; if casting > 0 { limits.max_draws } else { 0 }].into_boxed_slice(),
            ),
            programs,
            surfaces: Vec::with_capacity(casting),
        })
    }
    pub(crate) fn programs(&self) -> &super::VirtualShadowPrograms {
        &self.programs
    }

    pub(crate) fn clear(&mut self) {
        self.surfaces.clear();
        self.casters.clear();
    }
    pub(crate) fn surface(
        &mut self,
        mesh: Mesh,
        pose: Transform,
        material: GraphMaterial,
        caster_source: usize,
        meshlets: Option<std::sync::Arc<[crate::mesh::ShadowMeshlet]>>,
    ) -> Result<usize, GraphError> {
        if self.surfaces.len() == self.capacity {
            return Err(GraphError::capacity_error(
                GraphCapacityKind::Draws,
                self.capacity,
                self.capacity.checked_add(1),
            ));
        }
        self.surfaces.push(Surface {
            mesh,
            meshlets,
            pose,
            material,
            caster_source,
        });
        Ok(self.surfaces.len() - 1)
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn append(
        &mut self,
        graph: &mut Graph,
        view: ViewInput,
        sun: Sun,
        bounds: Bounds,
        settings: ShadowSettings,
        cache: Option<CacheTargets<'_>>,
        order: Option<impl Iterator<Item = usize>>,
        depth: ImageView,
        extra_depth: Option<ImageView>,
        extend_requests: impl FnOnce(&mut Graph, ImageView, PageRequests) -> Result<(), GraphError>,
    ) -> Result<VirtualSun, GraphError> {
        let requests = self
            .programs
            .request_pages(graph, depth, view, sun, bounds, settings)?;
        // Other receivers may add demand to the surface mask before physical pages are assigned.
        if let Some(extra) = extra_depth {
            self.programs
                .mark_pages(graph, extra, requests.camera, requests.mask)?;
        }
        extend_requests(graph, depth, requests)?;
        let previous = cache.filter(|c| c.reuse).map(|c| c.owners);
        let pages = self.programs.assign_pages(graph, requests, previous)?;
        let atlas = if let Some(cache) = cache {
            if cache.reuse {
                let changed = cache.changed.iter().flatten().chain(cache.previous);
                self.programs.invalidate_rects(
                    graph,
                    &requests,
                    &pages,
                    changed.map(|b| {
                        let rects = super::caster::projected_rectangles(&requests, Some(b.axes));
                        (rects, b.interleaved.then_some(cache.phase))
                    }),
                )?;
            }
            graph.copy_buffer(
                "remember virtual shadow owners",
                pages.slots,
                0,
                cache.owners,
                0,
                super::SLOT_BYTES as u64,
            )?;
            cache.atlas
        } else {
            graph.image("directional virtual shadow atlas", super::ATLAS_DESC)?
        };
        let project = cache.map(|c| self.projections.index(c.current));
        let mut add = |s: &Surface| {
            self.casters.add_surface(
                &requests,
                s.mesh,
                s.pose,
                s.material,
                s.meshlets.as_deref().unwrap_or_default(),
                project.as_ref().map(|lookup| lookup(s.caster_source)),
            )
        };
        if let Some(order) = order {
            for index in order {
                add(&self.surfaces[index])?;
            }
        } else {
            for s in &self.surfaces {
                add(s)?;
            }
        }
        self.casters.draw(
            &self.programs,
            graph,
            &requests,
            &pages,
            atlas,
            previous.is_some(),
        )?;
        self.programs.lighting(graph, &requests, &pages, atlas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_slots_follow_scene_sources_through_sorting_and_replacement() {
        let mut slots = ProjectionSlots(vec![0; 64].into_boxed_slice());
        let caster = |source, value| ProjectedCaster {
            source,
            axes: [[value, value + 1.]; 2],
        };
        let active = [caster(1, 5.), caster(27, 3.), caster(58, 7.)];
        {
            let get = slots.index(&active);
            for i in [0, 1, 2, 2, 0, 1] {
                assert_eq!(get(active[i].source), active[i].axes);
            }
        }
        let replaced = [caster(27, 12.), caster(63, 14.)];
        let get = slots.index(&replaced);
        assert_eq!(get(63), replaced[1].axes);
        assert_eq!(get(27), replaced[0].axes);
    }
}
