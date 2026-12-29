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
}

#[derive(Clone, Copy)]
pub(crate) struct CacheTargets<'a> {
    pub atlas: crate::core::graph::ImageHandle,
    pub owners: crate::core::graph::BufferHandle,
    pub reuse: bool,
    pub changed: &'a [Option<super::CasterFootprint>],
    pub previous: &'a [super::CasterFootprint],
    pub phase: bool,
}
pub(crate) struct SceneShadows {
    programs: super::VirtualShadowPrograms,
    capacity: usize,
    surfaces: Vec<Surface>,
    casters: CasterBatch,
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
        let mut add = |s: &Surface| {
            self.casters.add_surface(
                &requests,
                s.mesh,
                s.pose,
                s.material,
                s.meshlets.as_deref().unwrap_or_default(),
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
