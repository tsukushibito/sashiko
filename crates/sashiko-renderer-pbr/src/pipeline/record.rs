//! Resolve scene bindings and record classified geometry in submission order.
mod receivers;

use super::*;
use crate::core::graph::{RasterBindings, RasterDraw, RasterParameters};
use crate::{
    techniques::{CharacterDraw, ForwardCommand, PbrDrawInput, SunShadows},
    view::multiply,
};

#[derive(Clone, Copy)]
pub(super) struct Resolved {
    pbr: Option<usize>,
    color: Option<RasterBindings>,
    shadow: Option<RasterBindings>,
}

pub(super) struct DrawOrder {
    pub(super) opaque: Vec<batching::OpaqueKey>,
    pub(super) transparent: Vec<(f64, usize)>,
    pub(super) sort_time: Option<std::time::Duration>,
}

impl DrawOrder {
    pub(super) fn new(capacity: usize, front_to_back: bool) -> Self {
        Self {
            opaque: Vec::with_capacity(if front_to_back { capacity } else { 0 }),
            transparent: Vec::with_capacity(capacity),
            sort_time: None,
        }
    }

    pub(super) fn prepare(
        &mut self,
        view: &PreparedView,
        draws: &[Draw],
        objects: Option<&[RenderObject]>,
        results: &[classification::Visibility],
        include: impl Fn(&classification::Visibility) -> bool,
    ) {
        #[cfg(feature = "tracy")]
        let _order = tracy_client::Client::running().map(|client| {
            client.span(tracy_client::span_location!("renderer.scene.draw_order"), 0)
        });
        self.opaque.clear();
        self.transparent.clear();
        for (i, (draw, result)) in draws.iter().zip(results).enumerate() {
            if !include(result) {
                continue;
            }
            if let Some(depth) = result.sort_depth {
                self.transparent.push((depth, i));
            } else {
                self.opaque.push(batching::OpaqueKey::new(
                    view,
                    result.bounds,
                    draw,
                    objects.map(|list| list[i].mesh),
                    i,
                ));
            }
        }
        #[cfg(feature = "tracy")]
        let _span = tracy_client::Client::running().map(|client| {
            client.span(
                tracy_client::span_location!("renderer.scene.opaque_sort"),
                0,
            )
        });
        let start = self.sort_time.map(|_| std::time::Instant::now());
        self.opaque.sort_unstable();
        self.sort_time = start.map(|s| s.elapsed());
    }
}

impl StandardPipeline {
    pub(super) fn declare_classified(
        &mut self,
        graph: &mut Graph,
        materials: &Materials,
        frame: GeometryDrawInput<'_>,
        append: impl FnOnce(
            &mut GeometryPipeline,
            &mut Graph,
            PbrDrawInput<'_>,
        ) -> Result<SceneImages, GraphError>,
    ) -> Result<SceneImages, GraphError> {
        let GeometryDrawInput {
            occlusion,
            ordered,
            virtual_cache,
            view,
            defaults,
            draws,
            lights,
            camera,
            shadow_history,
            scene,
            rect_target,
        } = frame;
        let render_shadow: [bool; pbr::CASCADE_COUNT] = std::array::from_fn(|i| {
            self.config.shadows.cascades().is_some()
                && shadow_history.is_none_or(|history| !history.is_reused(i))
        });
        let rect_lights = if rect_target.is_some_and(|t| t.reused()) {
            LocalLights::default()
        } else {
            lights
        };
        self.limits.check_lights(lights)?;
        if let Some(t) = rect_target {
            t.check(lights.as_slice())?;
        }
        self.rect_casters.clear();
        if let Some(state) = &mut self.virtual_shadows {
            state.pages.clear();
            if let CameraReceivers::Dedicated(batch) = &mut state.receivers {
                batch.clear();
            }
        }
        self.cache.clear();
        self.materials.clear();
        self.opaque.clear();
        if let Some(work) = &mut self.occlusion {
            work.clear_bounds();
        }
        self.transparent.clear();
        for casters in &mut self.casters {
            casters.clear();
        }
        self.transforms.clear();
        self.shadow_draws.clear();
        self.shadow_order.clear();
        self.transform_indices.clear();
        self.forward.clear();
        // A pose replaces only the vertex stream. Keep transforms and
        // lightmap bindings in the already connected draw.
        let resolve_mesh = |graph: &mut Graph, index: usize| -> Result<Mesh, GraphError> {
            let mut mesh = draws[index].mesh;
            if let Some(input) = scene
                && let Some(id) = input.objects[index].pose
            {
                mesh.vertices = input
                    .geometry()
                    .streams
                    .pose_stream(graph, id, input.objects[index].mesh)?
                    .vertices();
            }
            Ok(mesh)
        };
        // Visibility remains per object and per cascade. Sorting does not
        // change object indices, motion records, selection or shadow history.
        let record =
            |this: &mut Self, graph: &mut Graph, i: usize, cascades: [bool; pbr::CASCADE_COUNT]| {
                let result = this.classification.results[i];
                let draw = &draws[i];
                let mesh = resolve_mesh(graph, i)?;
                this.record(
                    graph,
                    view,
                    defaults,
                    draw,
                    mesh,
                    materials.get(draw.material)?,
                    (i, scene.map(|s| s.objects[i].mesh)),
                    if this.meshlet_shadows && result.caster {
                        scene.and_then(|s| {
                            let object = &s.objects[i];
                            if object.pose.is_none() && object.index_range.is_none() {
                                s.meshes.shadow_meshlets(object.mesh)
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    },
                    result.camera,
                    result.bounds,
                    cascades,
                    if result.rectangle {
                        rect_lights
                    } else {
                        LocalLights::default()
                    },
                    rect_target,
                )
            };
        let cascades = |r: classification::Visibility| {
            std::array::from_fn(|i| r.cascades[i] && render_shadow[i])
        };
        let virtual_shadows = self.virtual_shadows.is_some();
        let include = |r: &classification::Visibility| {
            r.camera
                || cascades(*r).contains(&true)
                || (r.rectangle && rect_lights.shadowed_rect_count() != 0)
                || (virtual_shadows && r.caster)
        };
        if self.front_to_back {
            if !ordered {
                self.order.sort_time = self.timings.map(|_| std::time::Duration::ZERO);
                self.order.prepare(
                    view,
                    draws,
                    scene.map(|s| s.objects),
                    &self.classification.results,
                    include,
                );
            }
            if let Some(timings) = &mut self.timings {
                timings.opaque_sort = self.order.sort_time.unwrap_or_default();
            }
            for pos in 0..self.order.opaque.len() {
                let i = self.order.opaque[pos].index;
                let result = self.classification.results[i];
                let active = cascades(result);
                if !ordered || result.camera || active.contains(&true) {
                    record(self, graph, i, active)?;
                }
            }
        } else {
            self.order.transparent.clear();
            for i in 0..draws.len() {
                let result = self.classification.results[i];
                if include(&result) {
                    if let Some(depth) = result.sort_depth {
                        self.order.transparent.push((depth, i));
                    } else {
                        record(self, graph, i, cascades(result))?;
                    }
                }
            }
        }
        {
            #[cfg(feature = "tracy")]
            let _span = tracy_client::Client::running().map(|client| {
                client.span(
                    tracy_client::span_location!("renderer.scene.transparent_sort"),
                    0,
                )
            });
            let start = self.timings.map(|_| std::time::Instant::now());
            self.order
                .transparent
                .sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            if let (Some(timings), Some(start)) = (&mut self.timings, start) {
                timings.transparent_sort = start.elapsed();
            }
        }
        for index in 0..self.order.transparent.len() {
            let (_, source) = self.order.transparent[index];
            record(
                self,
                graph,
                source,
                cascades(self.classification.results[source]),
            )?;
        }
        // Classify and observe history in scene order, record camera and
        // receiver draws in camera order, then batch only the sun casters.
        if self.sort_shadows {
            self.shadow_order.sort_unstable();
            if self.virtual_shadows.is_none() {
                for i in 0..self.shadow_order.len() {
                    let slot = self.shadow_order[i].slot;
                    let (command, cascades) = self.shadow_draws[slot];
                    self.push_cascades(command, cascades)?;
                }
            }
        }
        if self.batch_instances {
            let limit = self.limits.max_transforms;
            batching::merge(&mut self.opaque, &mut self.transforms, limit);
            for casters in &mut self.casters {
                batching::merge(casters, &mut self.transforms, limit);
            }
        }
        let meadow = if let Some(draw) = scene.and_then(|s| s.meadow) {
            let mut ids = [0; 16];
            let mut fills = [None; 16];
            let used = crate::meadow::material_count(draw.args.len());
            for (index, ((slot, fill), handle)) in ids
                .iter_mut()
                .zip(&mut fills)
                .zip(draw.materials)
                .take(used)
                .enumerate()
            {
                let instance = materials.get(handle)?;
                // The optional masked strip passes cannot reproduce arbitrary
                // material graph projections. Check each used slot once here,
                // before the renderer expands it into up to 480 page bindings.
                let assets = &self.config.shader_assets;
                if (assets.dedicated_meadow_receivers
                    || (assets.meadow_motion && crate::meadow::bending_slot(index)))
                    && !instance.is_leaf_cluster()
                {
                    return Err(GraphError::invalid_input(
                        "meadow receiver depth and motion require a typed leaf atlas",
                    ));
                }
                *slot = self
                    .resolve(graph, defaults, handle, instance)?
                    .pbr
                    .ok_or_else(|| GraphError::invalid_input("meadow requires PBR"))?;
                *fill = self.materials[*slot].meadow_fill();
            }
            Some(crate::meadow::Resolved {
                draw,
                materials: ids,
                shared_fill: crate::meadow::shared_fill(&fills, draw.args.len()),
            })
        } else {
            None
        };
        self.forward.pbr_blends = self.transparent.len();
        let camera_input = crate::techniques::ReceiverInput {
            view,
            materials: &self.materials,
            opaque: &self.opaque,
            meadow,
            lights,
            forward_draws: Some(&self.forward),
            transforms: &self.transforms,
        };
        let fog = scene.and_then(|s| s.fog);
        let water = scene.and_then(|s| s.water);
        let (sun_shadows, receivers) = if let Some(state) = &mut self.virtual_shadows {
            let (input, sun, bounds, settings) = view
                .virtual_input
                .ok_or_else(|| GraphError::invalid_input("missing virtual shadow view inputs"))?;
            let (depth, receivers) = state.receivers.record(
                graph,
                &mut self.recipe,
                &camera_input,
                input,
                self.config.extent,
                state.pages.programs(),
            )?;
            let mut sun = state.pages.append(
                graph,
                input,
                sun,
                bounds,
                settings,
                virtual_cache,
                self.sort_shadows
                    .then(|| self.shadow_order.iter().map(|k| k.slot)),
                depth,
                water.map(|water| water.depth),
                |graph, depth, requests| {
                    if let Some(fog) = fog {
                        fog.request_pages(graph, depth, requests)?;
                    }
                    Ok(())
                },
            )?;
            sun.distant = scene.and_then(|s| s.distant_sun);
            (SunShadows::Virtual(sun), receivers)
        } else if self.config.shadows.cascades().is_some() {
            let shadows = std::array::from_fn(|i| {
                let casters = self.casters[i].as_slice();
                shadow_history.map_or(
                    pbr::ShadowSource::Render {
                        target: None,
                        casters,
                    },
                    |h| h.source(i, casters),
                )
            });
            (SunShadows::Cascades(shadows), None)
        } else {
            (SunShadows::Disabled(defaults.unshadowed()?), None)
        };
        let mut frame = camera_input.finish(
            &self.transparent,
            &self.rect_casters,
            sun_shadows,
            receivers,
        );
        frame.world = scene.and_then(|s| s.world);
        frame.post = scene.and_then(|s| s.post);
        frame.fog = fog;
        frame.water = water;
        #[cfg(feature = "vfx")]
        {
            frame.decals = scene.and_then(|s| s.decals);
        }
        frame.rect_target = rect_target;
        frame.occlusion = self
            .occlusion
            .as_deref_mut()
            .zip(occlusion)
            .map(|(work, targets)| occlusion::Frame { work, targets });
        frame.camera_target = camera;
        append(&mut self.recipe, graph, frame)
    }
    fn transform_index(&mut self, transform: Transform) -> Result<u32, GraphError> {
        // The camera token distinguishes coincident draws. Never include it
        // in a persistent motion key or in shadow invalidation.
        #[cfg(feature = "quality-capture")]
        if transform.has_capture_token() {
            let index = self.transforms.len();
            if index >= self.limits.max_transforms {
                return Err(GraphError::capacity_error(
                    crate::core::graph::GraphCapacityKind::Draws,
                    self.limits.max_transforms,
                    Some(index + 1),
                ));
            }
            self.transforms.push(transform);
            return Ok(index as u32);
        }
        let key = transform.instance_key();
        if let Some(&index) = self.transform_indices.get(&key) {
            return Ok(index);
        }
        if self.transforms.len() >= self.limits.max_transforms {
            return Err(GraphError::capacity_error(
                crate::core::graph::GraphCapacityKind::Draws,
                self.limits.max_transforms,
                Some(self.transforms.len() + 1),
            ));
        }
        let index = self.transforms.len() as u32;
        self.transform_indices.insert(key, index);
        self.transforms.push(transform);
        Ok(index)
    }

    fn push_character(&mut self, draw: CharacterDraw) -> Result<(), GraphError> {
        let queue = &mut self.forward.characters;
        let limit = self.limits.max_character_draws;
        if queue.len() >= limit {
            return Err(GraphError::capacity_error(
                crate::core::graph::GraphCapacityKind::InputRecords("character surfaces"),
                limit,
                Some(queue.len() + 1),
            ));
        }
        queue.push(draw);
        Ok(())
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "record one classified draw and its view visibility"
    )]
    fn record(
        &mut self,
        graph: &mut Graph,
        view: &PreparedView,
        defaults: DefaultViews,
        draw: &Draw,
        mesh: Mesh,
        instance: &MaterialInstance,
        source: (usize, Option<crate::mesh::MeshHandle>),
        meshlets: Option<std::sync::Arc<[crate::mesh::ShadowMeshlet]>>,
        visible: bool,
        bounds: Option<Bounds>,
        cascades: [bool; pbr::CASCADE_COUNT],
        rect_lights: LocalLights<'_>,
        rect_target: Option<pbr::rect_shadows::Targets<'_>>,
    ) -> Result<(), GraphError> {
        let expected = match instance {
            MaterialInstance::Pbr(p) if p.requires_uv1_layout() => pbr::PbrVertex::UV1_STRIDE,
            MaterialInstance::Pbr(_) => pbr::PbrVertex::STRIDE,
            MaterialInstance::Unlit(_) => self.unlit.vertex_stride(),
            MaterialInstance::Custom(m) => m.definition().forward().vertex_stride(),
        };
        if mesh.vertex_stride != expected {
            return Err(GraphError::invalid_input(
                "mesh vertex stride does not match material program",
            ));
        }
        let resolved = self.resolve(graph, defaults, draw.material, instance)?;
        let blend = instance.alpha_mode() == AlphaMode::Blend;
        if let Some(material) = resolved.pbr {
            let geometry = pbr::IndexedDraw {
                vertices: mesh.vertices,
                indices: mesh.indices,
                first_index: mesh.first_index,
                index_count: mesh.index_count,
                material,
            };
            let character =
                matches!(instance, MaterialInstance::Pbr(surface) if surface.is_character());
            if character && draw.lightmap.is_some() {
                return Err(GraphError::invalid_input(
                    "character surfaces do not use baked lightmaps",
                ));
            }
            // VSM carries its pose directly on the surface. In particular,
            // a shadow-only proxy needs no second model-table entry.
            let vsm_only = !visible
                && self.virtual_shadows.is_some()
                && rect_lights.shadowed_rect_count() == 0;
            let transform = draw
                .transform
                .or_else(|| character.then_some(Transform::IDENTITY))
                .filter(|_| !vsm_only)
                .map(|t| {
                    self.transform_index(if character {
                        t.without_terrain_morph()
                    } else {
                        t
                    })
                })
                .transpose()?;
            // Skin and eyes retain the ordinary model command for shadow maps.
            // Only the camera-facing command needs per-instance optical inputs.
            let command = if let Some(mut surface) = draw.lightmap {
                if transform.is_some() {
                    surface.transform = transform;
                }
                pbr::Draw::Lightmapped { geometry, surface }
            } else if let Some(index) = transform {
                if visible && character {
                    self.push_character(CharacterDraw {
                        geometry,
                        transform: index,
                        controls: draw.character,
                    })?;
                    if let Some(work) = &mut self.occlusion {
                        work.character_bounds.push(bounds);
                    }
                }
                pbr::Draw::model(geometry, index)
            } else {
                pbr::Draw::WorldSpaceIndexed(geometry)
            };
            if blend {
                if visible {
                    self.transparent.push(command);
                }
            } else {
                if visible && !character {
                    if let Some(work) = &mut self.occlusion {
                        work.bounds.push(bounds);
                    }
                    self.opaque.push(command);
                }
                if rect_lights.shadowed_rect_count() != 0 {
                    if self.rect_casters.len() == self.limits.max_shadow_casters {
                        return Err(GraphError::invalid_input(
                            "rectangle caster capacity exceeded",
                        ));
                    }
                    self.rect_casters.push(command);
                }
                let slot = if let Some(state) = &mut self.virtual_shadows {
                    let pose = draw.transform.unwrap_or(Transform::IDENTITY);
                    if let CameraReceivers::Dedicated(batch) = &mut state.receivers
                        && visible
                        && receivers::in_range(view, bounds)
                    {
                        batch.push(mesh, pose, material)?;
                    }
                    if !draw.casts_shadow {
                        return Ok(());
                    }
                    Some(state.pages.surface(
                        mesh,
                        pose,
                        self.materials[material],
                        source.0,
                        meshlets,
                    )?)
                } else if self.sort_shadows && cascades.contains(&true) {
                    let slot = self.shadow_draws.len();
                    self.shadow_draws.push((command, cascades));
                    Some(slot)
                } else {
                    self.push_cascades(command, cascades)?;
                    None
                };
                if self.sort_shadows
                    && let Some(slot) = slot
                {
                    self.shadow_order.push(batching::ShadowKey::new(
                        view,
                        bounds,
                        draw,
                        instance.alpha_mode() == AlphaMode::Mask,
                        source,
                        slot,
                    ));
                }
            }
            return Ok(());
        }
        let model = draw.transform.unwrap_or(Transform::IDENTITY).columns();
        let clip = multiply(*view.matrix(), model);
        let command = |program: &ManagedRasterProgram, bindings, parameters| ForwardCommand {
            program: program.clone(),
            draw: RasterDraw {
                secondary_vertices: None,
                vertices: mesh.vertices,
                indices: mesh.indices,
                first_index: mesh.first_index,
                index_count: mesh.index_count,
                instance_count: 1,
                bindings,
                parameters,
            },
        };
        let unlit_shadow = ManagedRasterProgram::depth_only();
        let unlit = self.unlit.clone();
        let (program, shadow) = match instance {
            MaterialInstance::Unlit(_) => (&unlit, Some(&unlit_shadow)),
            MaterialInstance::Custom(p) => (p.definition().forward(), p.definition().shadow()),
            MaterialInstance::Pbr(_) => unreachable!(),
        };
        let constants = |matrix, gain| match instance {
            MaterialInstance::Unlit(p) => RasterParameters::new(
                matrix,
                std::array::from_fn(|k| p.color[k] * draw.tint[k] * if k < 3 { gain } else { 1.0 }),
            )
            .map(Into::into),
            MaterialInstance::Custom(p) => p.constants(matrix),
            MaterialInstance::Pbr(_) => unreachable!(),
        };
        if draw.casts_shadow
            && let (Some(program), Some(matrices)) = (shadow, view.shadow_matrices())
        {
            for (i, matrix) in matrices.iter().enumerate() {
                if !cascades[i] {
                    continue;
                }
                self.check_caster_capacity(i)?;
                self.forward.shadow[i].push(command(
                    program,
                    resolved.shadow,
                    constants(multiply(*matrix, model), 1.)?,
                ))
            }
        }
        if let Some(program) = shadow {
            for (slot, light) in rect_lights.shadow_emitters().enumerate() {
                if bounds.is_some_and(|b| !pbr::rect_shadows::affects(light, b)) {
                    continue;
                }
                for face in 0..pbr::rect_shadows::FACES {
                    if rect_target.is_some_and(|t| !t.dirty(slot, face)) {
                        continue;
                    }
                    let list =
                        &mut self.forward.rect_shadow[slot * pbr::rect_shadows::FACES + face];
                    if list.len() == self.limits.max_shadow_casters {
                        return Err(GraphError::invalid_input(
                            "rectangle caster capacity exceeded",
                        ));
                    }
                    let matrix = multiply(pbr::rect_shadows::matrix(light, face), model);
                    list.push(command(program, resolved.shadow, constants(matrix, 1.)?));
                }
            }
        }
        if !visible {
            return Ok(());
        }
        let cmd = command(program, resolved.color, constants(clip, view.pre_exposure)?);
        if blend {
            self.forward.blend.push((self.transparent.len(), cmd))
        } else {
            self.forward.has_unlit |= matches!(instance, MaterialInstance::Unlit(_));
            self.forward.opaque.push(cmd)
        }

        Ok(())
    }
    fn push_cascades(
        &mut self,
        command: pbr::Draw,
        cascades: [bool; pbr::CASCADE_COUNT],
    ) -> Result<(), GraphError> {
        for (i, enabled) in cascades.into_iter().enumerate() {
            if enabled {
                self.check_caster_capacity(i)?;
                self.casters[i].push(command);
            }
        }
        Ok(())
    }

    fn check_caster_capacity(&self, cascade: usize) -> Result<(), GraphError> {
        let required = self.casters[cascade].len() + self.forward.shadow[cascade].len() + 1;
        if required > self.limits.max_shadow_casters {
            return Err(GraphError::capacity_error(
                crate::core::graph::GraphCapacityKind::Draws,
                self.limits.max_shadow_casters,
                Some(required),
            ));
        }
        Ok(())
    }

    pub(crate) fn resolved_material(&self, handle: MaterialHandle) -> Option<GraphMaterial> {
        self.cache
            .get(&handle)?
            .pbr
            .map(|index| self.materials[index])
    }

    fn resolve(
        &mut self,
        graph: &mut Graph,
        defaults: DefaultViews,
        handle: MaterialHandle,
        instance: &MaterialInstance,
    ) -> Result<Resolved, GraphError> {
        if self.cache.len() == self.limits.max_materials && !self.cache.contains_key(&handle) {
            return Err(GraphError::capacity_error(
                crate::core::graph::GraphCapacityKind::Bindings,
                self.limits.max_materials,
                Some(self.cache.len() + 1),
            ));
        }
        let resolved = match self.cache.entry(handle) {
            std::collections::hash_map::Entry::Occupied(slot) => slot.into_mut(),
            std::collections::hash_map::Entry::Vacant(slot) => {
                let mut result = Resolved {
                    pbr: None,
                    color: None,
                    shadow: None,
                };
                match instance {
                    MaterialInstance::Pbr(p) => {
                        result.pbr = Some(self.materials.len());
                        self.materials
                            .push(self.config.shader_assets.resolve_material(
                                graph,
                                "material factors",
                                p,
                                Some(&defaults),
                            )?);
                    }
                    MaterialInstance::Custom(p) => {
                        let def = p.definition();
                        if !self.definitions.contains(def) {
                            return Err(GraphError::invalid_input(
                                "material definition was not prepared for this scene",
                            ));
                        }
                        result.color = p.bindings(graph, def.forward())?;
                        if (self.config.shadows.cascades().is_some()
                            || self.limits.max_shadowed_rect_lights > 0)
                            && let Some(s) = def.shadow()
                        {
                            result.shadow = p.bindings(graph, s)?
                        }
                    }
                    MaterialInstance::Unlit(_) => {}
                }
                slot.insert(result)
            }
        };
        Ok(*resolved)
    }
}
