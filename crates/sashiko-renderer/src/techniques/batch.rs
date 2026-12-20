//! Encode PBR draw inputs into reusable ordered command batches.
mod compiled;
use crate::pbr::indirect_shadow::ShadowStage;
pub(super) use compiled::CompiledPrograms;
use sashiko_renderer_core::graph::{
    Binding, BindingResource, BufferHandle, Graph, GraphCapacityKind, GraphError, ImageView,
    IndexedIndirectArgs, RasterBindings, RasterConstants, RasterDraw, RasterPass,
};
use sashiko_renderer_core::program::{
    MAX_RASTER_BINDINGS, ManagedRasterProgram, SamplerDescriptor,
};

use crate::{
    material::{GraphMaterial, MaterialProjection},
    pbr::{
        Draw, DrawLightmap, IndexedDraw, VIEW_BYTES,
        instances::{InstanceBuffer, PAGE_RECORDS, TRANSFORM_BINDING},
    },
};
use std::collections::HashMap;

enum Command {
    Surface {
        draw: RasterDraw,
        program: ManagedRasterProgram,
    },
    SurfaceIndirect {
        args: IndexedIndirectArgs,
        bindings: RasterBindings,
        program: ManagedRasterProgram,
        params: RasterConstants,
    },
    Indexed(RasterDraw),
    Indirect {
        args: IndexedIndirectArgs,
        bindings: RasterBindings,
        first_transform: Option<u32>,
    },
    Instanced(RasterDraw),
}

impl Command {
    fn indexed(&self) -> Option<&RasterDraw> {
        match self {
            Self::Indexed(draw) | Self::Instanced(draw) => Some(draw),
            Self::Indirect { .. } | Self::Surface { .. } | Self::SurfaceIndirect { .. } => None,
        }
    }
}

type SurfaceBindingKey = (usize, ImageView, Option<ImageView>, bool, Option<u32>);

pub(super) struct Batch {
    compiled: CompiledPrograms,
    selected: Vec<Option<compiled::Selected>>,
    bindings: Vec<Option<RasterBindings>>,
    instanced_bindings: Vec<Option<RasterBindings>>,
    // Page zero is indexed directly for small scenes. Only pairs actually used
    // on subsequent pages occupy this prepared cache.
    paged_bindings: HashMap<(usize, u32), RasterBindings>,
    surface_bindings: HashMap<SurfaceBindingKey, RasterBindings>,
    commands: Vec<Command>,
}

impl Batch {
    pub(super) fn prepare(
        compiled: &CompiledPrograms,
        materials: usize,
        draws: usize,
        pages: usize,
        binding_uses: usize,
        surface_uses: usize,
    ) -> Result<Self, GraphError> {
        let paged_capacity = materials
            .saturating_mul(pages.saturating_sub(1))
            .min(binding_uses);
        let mut paged_bindings = HashMap::new();
        paged_bindings.try_reserve(paged_capacity).map_err(|_| {
            GraphError::capacity_error(GraphCapacityKind::Bindings, paged_capacity, None)
        })?;
        let mut surface_bindings = HashMap::new();
        surface_bindings.try_reserve(surface_uses).map_err(|_| {
            GraphError::capacity_error(GraphCapacityKind::Bindings, surface_uses, None)
        })?;
        let bindings = |count| {
            let mut slots = Vec::new();
            slots.try_reserve_exact(count).map_err(|_| {
                GraphError::capacity_error(GraphCapacityKind::Bindings, count, None)
            })?;
            slots.resize(count, None);
            Ok::<_, GraphError>(slots)
        };
        let mut commands = Vec::new();
        commands
            .try_reserve_exact(draws)
            .map_err(|_| GraphError::capacity_error(GraphCapacityKind::Draws, draws, None))?;
        Ok(Self {
            compiled: compiled.clone(),
            selected: compiled.cache(materials)?,
            bindings: bindings(materials)?,
            instanced_bindings: bindings(if pages > 0 { materials } else { 0 })?,
            paged_bindings,
            surface_bindings,
            commands,
        })
    }

    pub(super) fn reset_bindings(&mut self, material_count: usize) {
        if !self.selected.is_empty() {
            self.selected[..material_count].fill(None);
        }
        self.paged_bindings.clear();
        self.surface_bindings.clear();
        self.bindings[..material_count].fill(None);
        if !self.instanced_bindings.is_empty() {
            self.instanced_bindings[..material_count].fill(None);
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub(super) fn record(
        &mut self,
        graph: &mut Graph,
        program: &ManagedRasterProgram,
        stage: Bindings<'_>,
        materials: &[GraphMaterial],
        draws: impl IntoIterator<Item = Draw>,
        instances: Option<(&ManagedRasterProgram, InstanceBuffer)>,
    ) -> Result<(), GraphError> {
        self.commands.clear();
        let parameters = stage.parameters(None)?;
        for draw in draws {
            // Frame preflight checked material indices and instance ranges.
            if stage.stage() == ShadowStage::Receiver
                && !matches!(
                    draw,
                    Draw::Lightmapped { .. } | Draw::LightmappedIndirect { .. }
                )
            {
                continue;
            }
            let variant = self.compiled.select(
                &mut self.selected,
                stage,
                materials[draw.material()],
                draw,
            )?;
            let program = variant.as_ref().unwrap_or(program);
            let instances =
                instances.map(|(plain, table)| (variant.as_ref().unwrap_or(plain), table));
            let command = match draw {
                Draw::Lightmapped { geometry, surface } => {
                    let model = surface.transform.map(|index| {
                        let (program, table) =
                            instances.expect("preflight validated the model table");
                        (program, (table, index / PAGE_RECORDS), index % PAGE_RECORDS)
                    });
                    if matches!(
                        stage,
                        Bindings::Shadow { .. } | Bindings::CameraDepth { .. }
                    ) {
                        if let Some((program, table, first)) = model {
                            let bindings = self.model_binding(
                                graph,
                                program,
                                stage,
                                materials,
                                geometry.material,
                                table,
                            )?;
                            Command::Instanced(indexed(
                                geometry,
                                bindings,
                                1,
                                stage.parameters(Some(first))?,
                            ))
                        } else {
                            let bindings = Self::material_binding(
                                &mut self.bindings,
                                graph,
                                program,
                                stage,
                                materials,
                                geometry.material,
                            )?;
                            Command::Indexed(indexed(geometry, bindings, 1, parameters))
                        }
                    } else {
                        let variant = match &variant {
                            Some(program) => program,
                            None => stage.surface(model.is_some(), surface)?,
                        };
                        let key = (
                            geometry.material,
                            surface.image,
                            surface.auxiliary,
                            surface.packed,
                            model.map(|m| m.1.1),
                        );
                        let bindings = match self.surface_bindings.entry(key) {
                            std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                            std::collections::hash_map::Entry::Vacant(e) => {
                                *e.insert(stage.bind_surface(
                                    graph,
                                    variant,
                                    materials[geometry.material],
                                    Some(surface),
                                    model.map(|m| m.1),
                                )?)
                            }
                        };
                        let params = if let Some((_, _, first)) = model {
                            RasterConstants::new(&[first, surface.slot])?
                        } else {
                            RasterConstants::new(&[surface.slot])?
                        };
                        let mut draw = indexed(geometry, bindings, 1, params);
                        draw.secondary_vertices = Some(surface.vertices);
                        Command::Surface {
                            draw,
                            program: variant.clone(),
                        }
                    }
                }
                Draw::LightmappedIndirect {
                    args,
                    material,
                    surface,
                } => {
                    if matches!(
                        stage,
                        Bindings::Shadow { .. } | Bindings::CameraDepth { .. }
                    ) {
                        let bindings = Self::material_binding(
                            &mut self.bindings,
                            graph,
                            program,
                            stage,
                            materials,
                            material,
                        )?;
                        Command::Indirect {
                            args,
                            bindings,
                            first_transform: None,
                        }
                    } else {
                        let variant = match &variant {
                            Some(program) => program,
                            None => stage.surface(false, surface)?,
                        };
                        let key = (
                            material,
                            surface.image,
                            surface.auxiliary,
                            surface.packed,
                            None,
                        );
                        let bindings = match self.surface_bindings.entry(key) {
                            std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                            std::collections::hash_map::Entry::Vacant(e) => {
                                *e.insert(stage.bind_surface(
                                    graph,
                                    variant,
                                    materials[material],
                                    Some(surface),
                                    None,
                                )?)
                            }
                        };
                        Command::SurfaceIndirect {
                            args: args.with_secondary_vertices(surface.vertices),
                            bindings,
                            program: variant.clone(),
                            params: RasterConstants::new(&[surface.slot])?,
                        }
                    }
                }
                Draw::WorldSpaceIndexed(draw) => {
                    let bindings = Self::material_binding(
                        &mut self.bindings,
                        graph,
                        program,
                        stage,
                        materials,
                        draw.material,
                    )?;
                    Command::Indexed(indexed(draw, bindings, 1, parameters))
                }
                Draw::WorldSpaceIndirect { args, material } => {
                    let bindings = Self::material_binding(
                        &mut self.bindings,
                        graph,
                        program,
                        stage,
                        materials,
                        material,
                    )?;
                    Command::Indirect {
                        args,
                        bindings,
                        first_transform: None,
                    }
                }
                Draw::TransformedIndirect {
                    args,
                    material,
                    transform,
                } => {
                    let (program, table) =
                        instances.expect("frame preflight guarantees the indirect transform table");
                    let (page, first) = (transform / PAGE_RECORDS, transform % PAGE_RECORDS);
                    let bindings = self.model_binding(
                        graph,
                        program,
                        stage,
                        materials,
                        material,
                        (table, page),
                    )?;
                    Command::Indirect {
                        args,
                        bindings,
                        first_transform: Some(first),
                    }
                }
                Draw::Instanced {
                    geometry,
                    mut first_transform,
                    mut instance_count,
                } => {
                    let (program, table) =
                        instances.expect("frame preflight guarantees the instance transform table");
                    // Instance IDs restart at zero for each page. The native binding
                    // is rebased; shaders always address the same bounded range.
                    loop {
                        let (page, first) = (
                            first_transform / PAGE_RECORDS,
                            first_transform % PAGE_RECORDS,
                        );
                        let count = instance_count.min(PAGE_RECORDS - first);
                        let bindings = self.model_binding(
                            graph,
                            program,
                            stage,
                            materials,
                            geometry.material,
                            (table, page),
                        )?;
                        let command = Command::Instanced(indexed(
                            geometry,
                            bindings,
                            count,
                            stage.parameters(Some(first))?,
                        ));
                        if count == instance_count {
                            break command;
                        }
                        self.commands
                            .push(command.specialize(variant.clone(), stage)?);
                        first_transform += count;
                        instance_count -= count;
                    }
                }
            };
            self.commands.push(command.specialize(variant, stage)?);
        }
        Ok(())
    }

    fn material_binding(
        cache: &mut [Option<RasterBindings>],
        graph: &mut Graph,
        program: &ManagedRasterProgram,
        stage: Bindings<'_>,
        materials: &[GraphMaterial],
        material: usize,
    ) -> Result<RasterBindings, GraphError> {
        let slot = &mut cache[material];
        if let Some(bindings) = *slot {
            return Ok(bindings);
        }
        let bindings = stage.bind(graph, program, materials[material], None)?;
        *slot = Some(bindings);
        Ok(bindings)
    }

    fn model_binding(
        &mut self,
        graph: &mut Graph,
        program: &ManagedRasterProgram,
        stage: Bindings<'_>,
        materials: &[GraphMaterial],
        material: usize,
        (table, page): (InstanceBuffer, u32),
    ) -> Result<RasterBindings, GraphError> {
        if page == 0 {
            let slot = &mut self.instanced_bindings[material];
            if let Some(bindings) = *slot {
                return Ok(bindings);
            }
            let bindings = stage.bind(graph, program, materials[material], Some((table, page)))?;
            *slot = Some(bindings);
            return Ok(bindings);
        }
        match self.paged_bindings.entry((material, page)) {
            std::collections::hash_map::Entry::Occupied(entry) => Ok(*entry.get()),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let bindings =
                    stage.bind(graph, program, materials[material], Some((table, page)))?;
                Ok(*entry.insert(bindings))
            }
        }
    }

    pub(super) fn append_meadow(
        &mut self,
        graph: &mut Graph,
        stage: Bindings<'_>,
        materials: &[GraphMaterial],
        model: Option<&ManagedRasterProgram>,
        meadow: Option<crate::meadow::Resolved<'_>>,
    ) -> Result<(), GraphError> {
        let Some(layer) = meadow else { return Ok(()) };
        let model =
            model.ok_or_else(|| GraphError::invalid_input("meadow requires instance programs"))?;
        let table = InstanceBuffer {
            handle: layer.draw.table,
            page_bytes: 96 * 1024,
        };
        if self.commands.capacity() - self.commands.len() < layer.draw.args.len() {
            return Err(GraphError::invalid_input("meadow command capacity"));
        }
        for (page, id, args) in layer.commands() {
            let mat = materials[id];
            let draw = Draw::TransformedIndirect {
                args,
                material: id,
                transform: 0,
            };
            let variant = self.compiled.select(&mut self.selected, stage, mat, draw)?;
            let program = variant.as_ref().unwrap_or(model);
            let bindings = stage.bind(graph, program, mat, Some((table, page)))?;
            self.commands.push(Command::SurfaceIndirect {
                args,
                bindings,
                program: program.clone(),
                params: stage.parameters(Some(u32::MAX))?,
            });
        }
        Ok(())
    }

    /// Replace the direct instance counts after resolving the exact material
    /// variant, page, inline constants and any lightmap vertex stream.
    pub(super) fn use_indirect(
        &mut self,
        args: &[IndexedIndirectArgs],
        world: &ManagedRasterProgram,
        model: Option<&ManagedRasterProgram>,
    ) {
        debug_assert_eq!(self.commands.len(), args.len());
        for (command, &args) in self.commands.iter_mut().zip(args) {
            let (draw, program) = match command {
                Command::Indexed(draw) => (*draw, world.clone()),
                Command::Instanced(draw) => (*draw, model.expect("model program").clone()),
                Command::Surface { draw, program } => (*draw, program.clone()),
                _ => unreachable!("camera visibility applies to direct inputs"),
            };
            *command = Command::SurfaceIndirect {
                args: draw
                    .secondary_vertices
                    .map_or(args, |v| args.with_secondary_vertices(v)),
                bindings: draw.bindings.expect("PBR camera bindings"),
                program,
                params: draw.parameters,
            };
        }
    }

    pub(super) fn draw(
        &self,
        pass: &mut RasterPass<'_, '_>,
        program: &ManagedRasterProgram,
        instances: Option<&ManagedRasterProgram>,
    ) -> Result<(), GraphError> {
        self.draw_range(pass, program, instances, 0..self.commands.len())
    }

    pub(super) fn draw_range(
        &self,
        pass: &mut RasterPass<'_, '_>,
        program: &ManagedRasterProgram,
        instances: Option<&ManagedRasterProgram>,
        range: std::ops::Range<usize>,
    ) -> Result<(), GraphError> {
        if range.is_empty() {
            return pass.draw(program, std::iter::empty::<RasterDraw>());
        }
        for batch in self.commands[range]
            .chunk_by(|a, b| std::mem::discriminant(a) == std::mem::discriminant(b))
        {
            match batch[0] {
                Command::Surface { .. } | Command::SurfaceIndirect { .. } => {
                    for command in batch {
                        match command {
                            Command::Surface { draw, program } => pass.draw(program, [*draw])?,
                            Command::SurfaceIndirect {
                                args,
                                bindings,
                                program,
                                params,
                            } => pass.draw_indirect(program, *args, Some(*bindings), *params)?,
                            _ => unreachable!(),
                        }
                    }
                }
                Command::Indexed(_) => {
                    pass.draw_generated(program, batch.len(), |i| {
                        batch[i].indexed().expect("ordered indexed run")
                    })?;
                }
                Command::Instanced(_) => {
                    let program = instances.expect("instanced draws have a prepared program");
                    pass.draw_generated(program, batch.len(), |i| {
                        batch[i].indexed().expect("ordered indexed run")
                    })?;
                }
                Command::Indirect { .. } => {
                    for command in batch {
                        let Command::Indirect {
                            args,
                            bindings,
                            first_transform,
                        } = *command
                        else {
                            unreachable!("the ordered run contains only indirect draws");
                        };
                        let (program, parameters) = match first_transform {
                            Some(first) => (
                                instances
                                    .expect("transformed indirect draws have a prepared program"),
                                RasterConstants::new(&[first])?,
                            ),
                            None => (program, RasterConstants::default()),
                        };
                        pass.draw_indirect(program, args, Some(bindings), parameters)?;
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) fn indexed(
    draw: IndexedDraw,
    bindings: RasterBindings,
    instance_count: u32,
    parameters: RasterConstants,
) -> RasterDraw {
    RasterDraw {
        bindings: Some(bindings),
        secondary_vertices: None,
        vertices: draw.vertices,
        indices: draw.indices,
        first_index: draw.first_index,
        index_count: draw.index_count,
        instance_count,
        parameters,
    }
}

#[derive(Clone, Copy)]
pub(super) enum Bindings<'a> {
    Scene {
        programs: &'a super::scene::ScenePrograms,
        fog: Option<(BufferHandle, ImageView)>,
        shadow_view: Option<ImageView>,
        stage: ShadowStage,
        half: Option<ImageView>,
        packed_light_slot: Option<usize>,
        camera: BufferHandle,
        local_lights: bool,
        lighting: &'a [Binding],
    },
    CameraDepth {
        camera: BufferHandle,
    },
    Shadow {
        camera: BufferHandle,
        cascade: usize,
    },
}

impl<'a> Bindings<'a> {
    pub(super) fn character(
        self,
        graph: &mut Graph,
        program: &ManagedRasterProgram,
        material: GraphMaterial,
        table: InstanceBuffer,
        draw: &super::CharacterDraw,
    ) -> Result<RasterDraw, GraphError> {
        let bindings = self.bind(
            graph,
            program,
            material,
            Some((table, draw.transform / PAGE_RECORDS)),
        )?;
        let words = draw.controls.words(draw.transform % PAGE_RECORDS);
        Ok(indexed(
            draw.geometry,
            bindings,
            1,
            RasterConstants::new(&words)?,
        ))
    }

    fn surface(
        self,
        model: bool,
        surface: DrawLightmap,
    ) -> Result<&'a ManagedRasterProgram, GraphError> {
        if let Self::Scene {
            programs, stage, ..
        } = self
            && let Some(program) =
                programs.surface(model, surface.packed, stage, surface.auxiliary.is_some())
        {
            return Ok(program);
        }
        Err(GraphError::invalid_input(if surface.auxiliary.is_some() {
            "reload compact surface lighting for the selected pipeline's sampled-image budget"
        } else {
            "unsupported lightmap program"
        }))
    }

    fn stage(self) -> ShadowStage {
        match self {
            Self::Scene { stage, .. } => stage,
            Self::Shadow { .. } | Self::CameraDepth { .. } => ShadowStage::Off,
        }
    }
    fn shadow_view(self) -> Option<ImageView> {
        match self {
            Self::Scene { shadow_view, .. } => shadow_view,
            Self::Shadow { .. } | Self::CameraDepth { .. } => None,
        }
    }
    fn parameters(self, first_transform: Option<u32>) -> Result<RasterConstants, GraphError> {
        match (self, first_transform) {
            (Self::Scene { .. } | Self::CameraDepth { .. }, None) => Ok(RasterConstants::default()),
            (Self::Scene { .. } | Self::CameraDepth { .. }, Some(first)) => {
                RasterConstants::new(&[first])
            }
            (Self::Shadow { cascade, .. }, None) => RasterConstants::new(&[cascade as u32]),
            (Self::Shadow { cascade, .. }, Some(first)) => {
                RasterConstants::new(&[cascade as u32, first])
            }
        }
    }

    pub(super) fn bind(
        self,
        graph: &mut Graph,
        program: &ManagedRasterProgram,
        material: GraphMaterial,
        transforms: Option<(InstanceBuffer, u32)>,
    ) -> Result<RasterBindings, GraphError> {
        self.bind_surface(graph, program, material, None, transforms)
    }
    fn bind_surface(
        self,
        graph: &mut Graph,
        program: &ManagedRasterProgram,
        material: GraphMaterial,
        surface: Option<DrawLightmap>,
        transforms: Option<(InstanceBuffer, u32)>,
    ) -> Result<RasterBindings, GraphError> {
        let mut bindings = [image_binding_placeholder(); MAX_RASTER_BINDINGS];
        let count = self.surface_bindings(
            graph,
            material,
            surface,
            transforms,
            program.binding_bytes()[1],
            program.blend() == sashiko_renderer_core::program::BlendState::Alpha,
            &mut bindings,
        )?;
        graph.raster_bindings(program, &bindings[..count])
    }

    /// Write the common scene and material descriptors for raster or
    /// reconstructed shading. The caller reserves room for its own geometry.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn surface_bindings(
        self,
        graph: &Graph,
        material: GraphMaterial,
        surface: Option<DrawLightmap>,
        transforms: Option<(InstanceBuffer, u32)>,
        argument_bytes: u64,
        blend: bool,
        bindings: &mut [Binding],
    ) -> Result<usize, GraphError> {
        let camera = match self {
            Self::Scene { camera, .. }
            | Self::Shadow { camera, .. }
            | Self::CameraDepth { camera } => camera,
        };
        let camera = buffer_binding(0, camera, 0, VIEW_BYTES as u64);
        bindings[0] = camera;
        let projection = match self {
            Self::Scene {
                stage: ShadowStage::Receiver,
                ..
            } => MaterialProjection::Receiver,
            Self::Scene { .. } => MaterialProjection::Surface,
            _ => MaterialProjection::Coverage,
        };
        let mut count =
            1 + material.write_bindings(graph, projection, argument_bytes, &mut bindings[1..])?;
        let scene_start = count;
        if let Self::Scene { lighting, .. } = self
            && !(material.compiled().is_some() && self.stage() == ShadowStage::Receiver)
        {
            bindings[count..count + lighting.len()].copy_from_slice(lighting);
            if let Some(surface) = surface {
                bindings[count] = image_binding(2, 0, surface.image);
            }
            count += lighting.len();
        }
        if let Some((table, page)) = transforms {
            bindings[count] = buffer_binding(
                TRANSFORM_BINDING,
                table.handle,
                table.page_offset(page),
                table.page_bytes,
            );
            count += 1;
        }
        if let Some(view) = surface.and(self.shadow_view()) {
            if let Self::Scene {
                packed_light_slot: Some(slot),
                ..
            } = self
            {
                // Local lights follow camera/material slots and the
                // shared scene lighting. The resolve reads both tables at t2.
                bindings[scene_start + slot] = image_binding(0, 2, view);
            } else {
                bindings[count] = image_binding(0, 5, view);
                count += 1;
            }
        }
        if surface.is_some()
            && let Self::Scene {
                half: Some(half), ..
            } = self
        {
            bindings[count] = image_binding(0, 6, half);
            count += 1;
        }
        if self.stage() != ShadowStage::Receiver
            && let Some(image) = surface.and_then(|surface| surface.auxiliary)
        {
            bindings[count] = image_binding(2, 6, image);
            count += 1;
        }
        if let Self::Scene {
            fog: Some((params, integrated)),
            ..
        } = self
            && blend
        {
            bindings[count] = Binding {
                group: 2,
                ..buffer_binding(6, params, 0, crate::passes::froxel::PARAM_BYTES)
            };
            bindings[count + 1] = image_binding(2, 7, integrated);
            count += 2;
        }
        Ok(count)
    }
}

pub(super) fn image_binding_placeholder() -> Binding {
    sampler_binding(0, 0, SamplerDescriptor::LinearRepeatUClampV)
}

pub(super) fn buffer_binding(
    binding: u32,
    buffer: BufferHandle,
    offset: u64,
    size: u64,
) -> Binding {
    Binding {
        group: 0,
        binding,
        resource: BindingResource::Buffer {
            buffer,
            offset,
            size,
        },
    }
}

pub(super) fn image_binding(group: u32, binding: u32, view: ImageView) -> Binding {
    Binding {
        group,
        binding,
        resource: BindingResource::ImageView(view),
    }
}

pub(super) fn sampler_binding(group: u32, binding: u32, sampler: SamplerDescriptor) -> Binding {
    Binding {
        group,
        binding,
        resource: BindingResource::Sampler(sampler),
    }
}
