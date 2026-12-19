use super::{CasterBatch, PageRequests, VirtualSun};
use crate::{
    material::GraphMaterial,
    mesh::Mesh,
    passes::camera_matrix,
    pbr::{Bounds, ShadowSettings, Sun, Transform, ViewInput},
};
use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{Graph, GraphCapacityKind, GraphError, ImageView},
};

struct Surface {
    mesh: Mesh,
    meshlets: Option<std::sync::Arc<[crate::mesh::ShadowMeshlet]>>,
    pose: Transform,
    material: GraphMaterial,
    visible: bool,
    casts: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct CacheTargets<'a> {
    pub atlas: sashiko_renderer_core::graph::ImageHandle,
    pub owners: sashiko_renderer_core::graph::BufferHandle,
    pub reuse: bool,
    pub changed: &'a [Option<Bounds>],
}
pub(crate) struct SceneShadows {
    programs: super::VirtualShadowPrograms,
    extent: [u32; 2],
    capacity: usize,
    surfaces: Vec<Surface>,
    receivers: Vec<super::ReceiverDraw>,
    casters: CasterBatch,
}
impl SceneShadows {
    pub(crate) fn prepare(
        prep: &mut Preparation,
        extent: [u32; 2],
        alternatives: &[[u32; 2]],
        capacity: usize,
        programs: super::VirtualShadowPrograms,
    ) -> Result<Self, GraphError> {
        let sizes = std::iter::once(extent).chain(alternatives.iter().copied());
        let reservations = sizes
            .map(|size| {
                let mut p = Preparation::new(prep.frames_in_flight());
                programs.reserve_camera_depth(&mut p, size, capacity)?;
                Ok(p)
            })
            .collect::<Result<Vec<_>, GraphError>>()?;
        prep.add_alternatives(&reservations.iter().collect::<Vec<_>>())?;
        programs.reserve_requests(prep)?;
        programs.reserve_table(prep)?;
        programs.reserve_atlas(prep, capacity)?;
        programs.reserve_lighting(prep)?;
        programs.reserve_invalidation(prep)?;
        use sashiko_renderer_core::capacity::{GraphRequirements, ResourceClass, WorkingSet};
        prep.add_requirements(
            GraphRequirements {
                resources: 1,
                initial_ranges: 2,
                name_bytes: 80,
                ..Default::default()
            },
            WorkingSet {
                resources: &[ResourceClass::Buffer {
                    desc: sashiko_renderer_core::graph::BufferDesc {
                        size: super::SLOT_BYTES as u64,
                    },
                    count: 1,
                }],
                ..Default::default()
            },
        )?;
        prep.reserve_copy("remember virtual shadow owners")?;
        Ok(Self {
            extent,
            capacity,
            casters: CasterBatch::for_scene(capacity, &programs)?,
            programs,
            surfaces: Vec::with_capacity(capacity),
            receivers: Vec::with_capacity(capacity),
        })
    }
    pub(crate) fn select_extent(&mut self, extent: [u32; 2]) {
        self.extent = extent;
    }

    pub(crate) fn clear(&mut self) {
        self.surfaces.clear();
        self.receivers.clear();
        self.casters.clear();
    }
    pub(crate) fn surface(
        &mut self,
        mesh: Mesh,
        pose: Transform,
        material: GraphMaterial,
        visible: bool,
        casts: bool,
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
            visible,
            casts,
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
        extra_depth: Option<ImageView>,
        extend_requests: impl FnOnce(&mut Graph, ImageView, PageRequests) -> Result<(), GraphError>,
    ) -> Result<VirtualSun, GraphError> {
        let camera = camera_matrix(graph, view)?;
        for s in &self.surfaces {
            if s.visible
                && let Some(draw) = self
                    .programs
                    .bind_receiver(graph, camera, s.mesh, s.pose, s.material)?
            {
                self.receivers.push(draw);
            }
        }
        let depth = self
            .programs
            .draw_camera_depth(graph, self.extent, &self.receivers)?;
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
                self.programs
                    .invalidate_casters(graph, &requests, &pages, cache.changed)?;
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
            for s in self.surfaces.iter().filter(|s| s.casts) {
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
