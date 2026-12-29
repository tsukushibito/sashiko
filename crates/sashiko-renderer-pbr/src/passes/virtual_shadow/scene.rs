mod receivers;

use super::{CasterBatch, PageRequests, VirtualSun};
use crate::core::{
    capacity::Preparation,
    graph::{Graph, GraphCapacityKind, GraphError, ImageView},
};
use crate::{
    material::GraphMaterial,
    mesh::Mesh,
    passes::camera_matrix,
    pbr::{Bounds, ShadowSettings, Sun, Transform, ViewInput},
};

struct Surface {
    mesh: Mesh,
    meshlets: Option<std::sync::Arc<[crate::mesh::ShadowMeshlet]>>,
    pose: Transform,
    material_slot: usize,
    material: GraphMaterial,
    visible: bool,
    caster_source: Option<usize>,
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
    pub(crate) shared_depth: bool,
    programs: super::VirtualShadowPrograms,
    extent: [u32; 2],
    capacity: usize,
    surfaces: Vec<Surface>,
    receivers: Vec<super::ReceiverDraw>,
    instances: receivers::Instances,
    casters: CasterBatch,
    projections: ProjectionSlots,
}
impl SceneShadows {
    pub(crate) fn prepare(
        prep: &mut Preparation,
        config: &crate::techniques::PbrConfig,
        alternatives: &[[u32; 2]],
        limits: crate::pbr::SceneLimits,
        batch_instances: bool,
        programs: super::VirtualShadowPrograms,
    ) -> Result<Self, GraphError> {
        // The dedicated receiver pass also needs the camera-only surfaces.
        // With shared depth only direct casters need slots and culling lists.
        let capacity = limits.max_draws;
        let casting = limits.max_shadow_casters.min(capacity);
        let extent = config.extent;
        let shared_depth = config.depth_prepass
            && config.samples == crate::core::graph::SampleCount::X1
            && !config.shader_assets.two_pass_occlusion;
        if shared_depth {
            // The recipe covers the depth image, draws, transforms and bindings.
            // Reserve a pre-lighting camera and a pass boundary for cover.
            use crate::core::graph::BufferDesc;
            let bytes = crate::pbr::VIEW_BYTES;
            prep.reserve_buffer(BufferDesc { size: bytes as u64 }, 1)?;
            prep.add_graph_requirements(crate::core::capacity::GraphRequirements {
                resources: 1,
                passes: 2,
                attachments: 1,
                accesses: 2,
                upload_bytes: bytes,
                name_bytes: 2 * "receiver camera".len() + "shared receiver depth".len(),
                ..Default::default()
            })?;
        } else {
            let sizes = std::iter::once(extent).chain(alternatives.iter().copied());
            let reservations = sizes
                .map(|size| {
                    let mut p = Preparation::new(prep.frames_in_flight());
                    programs.reserve_camera_depth(&mut p, size, capacity)?;
                    Ok(p)
                })
                .collect::<Result<Vec<_>, GraphError>>()?;
            prep.add_alternatives(&reservations.iter().collect::<Vec<_>>())?;
        }
        let receiver_capacity = if shared_depth { 0 } else { capacity };
        let capacity = if shared_depth { casting } else { capacity };
        let instances = receivers::Instances::prepare(
            prep,
            &programs,
            if batch_instances {
                receiver_capacity
            } else {
                0
            },
        )?;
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
            shared_depth,
            extent,
            capacity,
            casters: CasterBatch::for_scene(casting, &programs)?,
            projections: ProjectionSlots(
                vec![0; if casting > 0 { limits.max_draws } else { 0 }].into_boxed_slice(),
            ),
            programs,
            surfaces: Vec::with_capacity(capacity),
            receivers: Vec::with_capacity(receiver_capacity),
            instances,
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
        (material_slot, material): (usize, GraphMaterial),
        visible: bool,
        caster_source: Option<usize>,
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
            material_slot,
            material,
            visible,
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
        primed: Option<ImageView>,
        extra_depth: Option<ImageView>,
        extend_requests: impl FnOnce(&mut Graph, ImageView, PageRequests) -> Result<(), GraphError>,
    ) -> Result<VirtualSun, GraphError> {
        let depth = if let Some(depth) = primed {
            depth
        } else {
            let camera = camera_matrix(graph, view)?;
            self.instances.append(
                graph,
                &self.programs,
                camera,
                &self.surfaces,
                &mut self.receivers,
            )?;
            self.programs
                .draw_camera_depth(graph, self.extent, &self.receivers)?
        };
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
            let Some(source) = s.caster_source else {
                return Ok(());
            };
            self.casters.add_surface(
                &requests,
                s.mesh,
                s.pose,
                s.material,
                s.meshlets.as_deref().unwrap_or_default(),
                project.as_ref().map(|lookup| lookup(source)),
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
