//! Visibility-buffer rendering for indexed PBR geometry. Batch order is
//! immutable through rasterization; a separate map coalesces compatible
//! material, geometry and lighting ranges for GPU classification.
mod prepare;

use super::{
    PbrConfig,
    batch::{Bindings, buffer_binding, image_binding, image_binding_placeholder, indexed},
};
use crate::material::RasterMaterialKey;
use crate::{
    material::GraphMaterial,
    passes::pbr::{
        self,
        visibility::{self as abi, Classification, Planes, Variant},
    },
    pbr::{
        Draw, DrawLightmap, IndexedDraw, SceneLimits,
        indirect_shadow::ShadowStage,
        instances::{InstanceBuffer, InstanceTier, PAGE_RECORDS},
    },
};
use sashiko_material::ShaderKey;
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation, WorkingSet},
    graph::{
        Attachment, BufferDesc, BufferHandle, Graph, GraphError, ImageDesc, ImageView, LoadOp,
        RasterAttachments, RasterBindings, RasterConstants, RasterDraw, SampleCount, StoreOp,
    },
    program::{ManagedProgram, ManagedRasterProgram, RasterPipelineRequest},
};
use std::collections::HashMap;

type Chart = (BufferHandle, ImageView, Option<ImageView>, u32, bool);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GroupKey {
    material: usize,
    vertices: BufferHandle,
    indices: BufferHandle,
    first_index: u32,
    page: Option<u32>,
    chart: Option<Chart>,
}
struct Group {
    key: GroupKey,
    surface: Option<DrawLightmap>,
    program: ManagedRasterProgram,
    coverage: RasterBindings,
}

pub(super) struct Prepared {
    ids: HashMap<(Option<RasterMaterialKey>, bool), ManagedRasterProgram>,
    shading: HashMap<(Option<ShaderKey>, Variant), ManagedProgram>,
    classify: Classification,
    cover: Option<abi::Cover>,
    id_desc: ImageDesc,
    pixel_desc: BufferDesc,
    capacity: u32,
    max_groups: usize,
    table: Vec<u8>,
    lookup: HashMap<GroupKey, usize>,
    groups: Vec<Group>,
    commands: Vec<(usize, RasterDraw)>,
}

pub(super) struct Frame<'a> {
    pub(super) state: &'a mut Prepared,
    pub(super) bindings: Bindings<'a>,
    pub(super) transforms: Option<InstanceBuffer>,
    pub(super) materials: &'a [GraphMaterial],
    pub(super) draws: &'a [Draw],
}

pub(super) fn reconstructible(draw: &Draw) -> bool {
    // IndexedIndirectArgs deliberately hides its GPU-written index ranges.
    // Preserve its exact command and depth contract in the Forward overlay.
    matches!(
        draw,
        Draw::WorldSpaceIndexed(_) | Draw::Instanced { .. } | Draw::Lightmapped { .. }
    )
}

impl Frame<'_> {
    pub(super) fn has_draws(&self) -> bool {
        self.draws.iter().any(reconstructible)
    }

    fn add(
        &mut self,
        graph: &mut Graph,
        geometry: IndexedDraw,
        surface: Option<DrawLightmap>,
        transform: Option<u32>,
        count: u32,
    ) -> Result<(), GraphError> {
        let state = &mut self.state;
        let page = transform.map(|i| i / PAGE_RECORDS);
        let key = GroupKey {
            material: geometry.material,
            vertices: geometry.vertices,
            indices: geometry.indices,
            first_index: geometry.first_index,
            page,
            chart: surface.map(|s| (s.vertices, s.image, s.auxiliary, s.slot, s.packed)),
        };
        let group = match state.lookup.entry(key) {
            std::collections::hash_map::Entry::Occupied(e) => *e.get(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let index = state.groups.len();
                if index >= state.max_groups {
                    return Err(GraphError::capacity_error(
                        sashiko_renderer_core::graph::GraphCapacityKind::InputRecords(
                            "visibility groups",
                        ),
                        state.max_groups,
                        Some(index + 1),
                    ));
                }
                let material = self.materials[geometry.material];
                let compiled = material.compiled();
                let program = state
                    .ids
                    .get(&(compiled.map(|c| c.key), page.is_some()))
                    .ok_or_else(|| {
                        GraphError::invalid_input("missing visibility coverage projection")
                    })?;
                let Bindings::Scene { camera, .. } = self.bindings else {
                    unreachable!()
                };
                let coverage = Bindings::CameraDepth { camera }.bind(
                    graph,
                    program,
                    material,
                    self.transforms.zip(page),
                )?;
                let start = index * abi::GROUP_BYTES as usize;
                let fields = [
                    0u32,
                    0,
                    0,
                    geometry.first_index,
                    surface.map_or(0, |s| s.slot),
                    surface.map_or(0, |s| if s.packed { 12 } else { 8 }),
                    program.vertex_stride(),
                    u32::from(page.is_some()),
                ];
                for (dst, word) in state.table[start..start + abi::DRAW_BYTES as usize]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(fields)
                {
                    *dst = word.to_le_bytes();
                }
                state.groups.push(Group {
                    key,
                    surface,
                    program: program.clone(),
                    coverage,
                });
                *e.insert(index)
            }
        };
        let draw_id = ((group as u32) + 1) << 10;
        let parameters = if let Some(first) = transform {
            RasterConstants::new(&[first % PAGE_RECORDS, draw_id])?
        } else {
            RasterConstants::new(&[draw_id])?
        };
        state.commands.push((
            group,
            indexed(geometry, state.groups[group].coverage, count, parameters),
        ));
        Ok(())
    }

    fn group_draws(&mut self, graph: &mut Graph) -> Result<(), GraphError> {
        self.state.commands.clear();
        self.state.groups.clear();
        self.state.lookup.clear();
        for &draw in self.draws {
            match draw {
                Draw::WorldSpaceIndexed(g) => self.add(graph, g, None, None, 1)?,
                Draw::Lightmapped { geometry, surface } => {
                    self.add(graph, geometry, Some(surface), surface.transform, 1)?
                }
                Draw::Instanced {
                    geometry,
                    mut first_transform,
                    mut instance_count,
                } => loop {
                    let n = instance_count.min(PAGE_RECORDS - first_transform % PAGE_RECORDS);
                    self.add(graph, geometry, None, Some(first_transform), n)?;
                    if n == instance_count {
                        break;
                    }
                    first_transform += n;
                    instance_count -= n;
                },
                _ => {}
            }
        }
        Ok(())
    }

    pub(super) fn record(
        mut self,
        graph: &mut Graph,
        colors: &[Attachment<[f32; 4]>],
        depth: ImageView,
        world: Option<crate::world::Draw<'_>>,
    ) -> Result<(), GraphError> {
        self.group_draws(graph)?;
        let state = self.state;
        let image = graph.image("visibility IDs", state.id_desc)?;
        let ids = graph.image_view(image, 0, 0)?;
        let clear_ids = [Attachment {
            view: ids,
            load: LoadOp::Clear([0.; 4]),
            store: StoreOp::Store,
        }];
        let attachments = RasterAttachments {
            colors: &clear_ids,
            color_resolves: &[],
            depth: Some(Attachment {
                view: depth,
                load: LoadOp::Clear(1.),
                store: StoreOp::Store,
            }),
        };
        if state.commands.is_empty() {
            graph.attachment_pass("visibility coverage", attachments)?;
        } else {
            graph.raster("visibility coverage", attachments, |pass| {
                for &(i, draw) in &state.commands {
                    pass.draw(&state.groups[i].program, [draw])?;
                }
                Ok(())
            })?;
        }
        // HiZ consumes the opaque IDs' depth before the wind-deformed cover
        // writes its own IDs. Motion retains these exact indirect arguments.
        let cover = if let Some(layer) = world {
            let cover = state
                .cover
                .as_ref()
                .ok_or_else(|| GraphError::invalid_input("unprepared vegetation visibility"))?;
            let i = state.groups.len();
            layer.record_with(
                graph,
                image,
                depth.image(),
                &cover.coverage,
                RasterConstants::new(&[((i as u32) + 1) << 10])?,
            )?;
            let start = i * abi::GROUP_BYTES as usize;
            state.table[start..start + abi::DRAW_BYTES as usize].fill(0);
            Some((layer, cover))
        } else {
            None
        };
        let table = graph.buffer(
            "visibility groups",
            BufferDesc {
                size: state.table.len() as u64,
            },
        )?;
        let active = (state.groups.len() + usize::from(cover.is_some())) as u32;
        let size = u64::from(active) * abi::GROUP_BYTES;
        graph.upload_buffer(
            "visibility groups upload",
            table,
            0,
            &state.table[..size as usize],
        )?;
        let list = graph.buffer("visibility pixels", state.pixel_desc)?;
        let inputs = [
            image_binding(0, 0, ids),
            buffer_binding(1, table, 0, size),
            buffer_binding(2, list, 0, state.pixel_desc.size),
        ];
        graph.dispatch(abi::COUNT, &state.classify.count, &inputs)?;
        let args = graph.encode_dispatch_indirect(
            abi::SCAN,
            &state.classify.prefix,
            &[buffer_binding(0, table, 0, size)],
            state.capacity,
            active,
        )?;
        graph.dispatch(abi::SCATTER, &state.classify.scatter, &inputs)?;

        let Bindings::Scene {
            local_lights,
            stage,
            ..
        } = self.bindings
        else {
            unreachable!()
        };
        for (i, group) in state.groups.iter().enumerate() {
            let key = group.key;
            let material = self.materials[key.material];
            let variant = Variant {
                tiled: local_lights,
                compact: group.surface.is_some_and(|s| s.auxiliary.is_some()),
                stage: if group.surface.is_some() {
                    stage
                } else {
                    ShadowStage::Off
                },
            };
            let program = state
                .shading
                .get(&(material.compiled().map(|c| c.key.shader), variant))
                .ok_or_else(|| {
                    GraphError::invalid_input("missing visibility shading projection")
                })?;
            let mut slots = [image_binding_placeholder(); 64];
            let n = self.bindings.surface_bindings(
                graph,
                material,
                group.surface,
                None,
                program.dispatch_contract().bytes[1],
                false,
                &mut slots,
            )?;
            let vb = graph.buffer_desc(key.vertices)?.size;
            let ib = graph.buffer_desc(key.indices)?.size;
            // World draws and meshes without charts bind their own vertex
            // stream in the inactive slots. No dummy resource allocation.
            let model = match self.transforms.zip(key.page) {
                Some((t, page)) => buffer_binding(8, t.handle, t.page_offset(page), t.page_bytes),
                None => buffer_binding(8, key.vertices, 0, vb),
            };
            let chart = group.surface.map_or(key.vertices, |s| s.vertices);
            slots[n..n + 7].copy_from_slice(&[
                model,
                buffer_binding(9, key.vertices, 0, vb),
                buffer_binding(10, key.indices, 0, ib),
                buffer_binding(11, chart, 0, graph.buffer_desc(chart)?.size),
                buffer_binding(12, list, 0, state.pixel_desc.size),
                buffer_binding(13, table, i as u64 * abi::GROUP_BYTES, abi::DRAW_BYTES),
                image_binding(0, 14, ids),
            ]);
            graph.dispatch_indirect(abi::SHADE, program, &slots[..n + 7], args, i as u32)?;
        }

        if let Some((layer, cover)) = cover {
            let i = state.groups.len();
            let [view, data] = layer.visibility_bindings();
            graph.dispatch_indirect(
                abi::SHADE,
                &cover.shading,
                &[
                    view,
                    data,
                    buffer_binding(12, list, 0, state.pixel_desc.size),
                    buffer_binding(13, table, i as u64 * abi::GROUP_BYTES, abi::DRAW_BYTES),
                    image_binding(0, 14, ids),
                ],
                args,
                i as u32,
            )?;
        }
        let clear = graph.buffer("visibility clear", BufferDesc { size: 16 })?;
        let LoadOp::Clear(value) = colors[0].load else {
            unreachable!()
        };
        graph.upload_buffer(
            "visibility background",
            clear,
            0,
            value.map(f32::to_le_bytes).as_flattened(),
        )?;
        let mut outputs = [buffer_binding(0, list, 0, state.pixel_desc.size); 7];
        outputs[1] = buffer_binding(1, clear, 0, 16);
        for (i, attachment) in colors.iter().enumerate() {
            outputs[i + 2] = image_binding(1, i as u32, attachment.view);
        }
        graph.dispatch(
            abi::RESOLVE,
            &state.classify.resolve,
            &outputs[..2 + colors.len()],
        )?;
        Ok(())
    }
}
