//! Validate the publicly supplied view, draw ranges and aliases before recording.
use super::*;
use crate::core::graph::GraphCapacityKind;
use crate::material::AlphaMode;

impl PreparedScene {
    pub(super) fn check_frame<'a>(
        &self,
        graph: &Graph,
        frame: &PbrDrawInput<'a>,
    ) -> Result<usize, GraphError> {
        if !frame.view.matches(self.config.extent, self.config.shadows)
            || (frame.view.shadow_mode == IndirectShadowMode::Half
                && self.config.samples != SampleCount::X1)
            || (frame.view.shadow_view.is_some()
                && frame.view.shadow_limit > self.limits.max_indirect_shadow_capsules)
        {
            return Err(GraphError::invalid_input(
                "PBR view is incompatible with the prepared recipe",
            ));
        }
        match (self.config.camera_storage, frame.camera_target) {
            (CameraStorage::Transient, None) => {}
            (CameraStorage::External | CameraStorage::PreUploaded, Some(camera))
                if graph.buffer_desc(camera)?.size >= VIEW_BYTES as u64 => {}
            _ => {
                return Err(GraphError::invalid_input(
                    "PBR camera target does not match the prepared storage mode",
                ));
            }
        }
        check_limit(
            GraphCapacityKind::Bindings,
            self.limits.max_materials,
            Some(frame.materials.len()),
        )?;
        check_limit(
            GraphCapacityKind::Draws,
            self.limits.max_transforms,
            Some(frame.transforms.len()),
        )?;
        let has_model = self.instances.is_some();
        let (opaque_end, opaque_commands, surface_commands) =
            validate_draws(frame.opaque, has_model, frame, DrawPass::Opaque)?;
        check_limit(
            GraphCapacityKind::Draws,
            self.limits.max_lightmapped_draws,
            Some(surface_commands),
        )?;
        let (transparent_end, transparent_commands, _) =
            validate_draws(frame.transparent, has_model, frame, DrawPass::Transparent)?;
        let characters = frame.character_draws();
        check_limit(
            GraphCapacityKind::Draws,
            self.limits.max_draws,
            opaque_commands
                .checked_add(transparent_commands)
                .and_then(|n| n.checked_add(characters.len())),
        )?;
        let mut transform_end = opaque_end.max(transparent_end);
        if !characters.is_empty() {
            // The private queue was built from this view's checked mesh and
            // material indices. It can also contain non-casting draws.
            transform_end = frame.transforms.len();
        }
        // A single immutable caster slice commonly feeds all cascades and the
        // rectangle atlas. The direct draw mode, materials, transforms and
        // capacity are identical within this call. Always check each target.
        let mut last_casters: Option<&[Draw]> = None;
        let mut check_casters = |casters: &'a [Draw], pass| -> Result<(), GraphError> {
            if last_casters.is_some_and(|previous| std::ptr::eq(previous, casters)) {
                return Ok(());
            }
            let (end, commands, _) = validate_draws(casters, has_model, frame, pass)?;
            check_limit(
                GraphCapacityKind::Draws,
                self.limits.max_shadow_casters,
                Some(commands),
            )?;
            transform_end = transform_end.max(end);
            last_casters = Some(casters);
            Ok(())
        };
        match (self.config.shadows, frame.sun_shadows) {
            (crate::pbr::DirectionalShadows::Virtual { .. }, SunShadows::Virtual(sun)) => {
                graph.image_desc(sun.atlas.image())?;
                graph.image_desc(sun.table.image())?;
                if let Some((map, _)) = sun.distant
                    && graph.image_desc(map.image())?.format
                        != crate::core::ImageFormat::Rgba16Float
                {
                    return Err(GraphError::invalid_input("invalid distant sun height map"));
                }
            }
            (crate::pbr::DirectionalShadows::Cascades(settings), SunShadows::Cascades(sources)) => {
                validate_shadow_sources(graph, sources, shadow_desc(settings))?;
                for (cascade, source) in sources.into_iter().enumerate() {
                    if let ShadowSource::Render { casters, .. } = source {
                        check_casters(casters, DrawPass::Shadow(cascade))?;
                    }
                }
            }
            (crate::pbr::DirectionalShadows::Disabled, SunShadows::Disabled(placeholder)) => {
                graph.image_desc(placeholder.view().image())?;
            }
            _ => {
                return Err(GraphError::invalid_input(
                    "PBR shadow inputs do not match the prepared shadow setting",
                ));
            }
        }
        if frame.lights.shadowed_rect_count() != 0 && !frame.rect_target.is_some_and(|t| t.reused())
        {
            check_casters(frame.casters, DrawPass::RectShadow)?;
        }
        Ok(transform_end)
    }
}

#[derive(Clone, Copy)]
enum DrawPass {
    Opaque,
    Transparent,
    Shadow(usize),
    RectShadow,
}

impl DrawPass {
    fn name(self) -> &'static str {
        match self {
            Self::RectShadow => "rectangle shadow",
            Self::Opaque => "scene_opaque",
            Self::Transparent => "scene_transparent",
            Self::Shadow(cascade) => crate::passes::pbr::SHADOW_PASSES[cascade],
        }
    }
}

fn validate_draws(
    draws: &[Draw],
    has_model: bool,
    frame: &PbrDrawInput<'_>,
    pass: DrawPass,
) -> Result<(usize, usize, usize), GraphError> {
    let mut surface_commands = 0;
    let mut commands = draws.len();
    let wants_blend = matches!(pass, DrawPass::Transparent);
    let mut transform_end = 0;
    for (index, draw) in draws.iter().enumerate() {
        if matches!(
            draw,
            Draw::Lightmapped { .. } | Draw::LightmappedIndirect { .. }
        ) {
            if wants_blend {
                return Err(GraphError::invalid_input(
                    "lightmaps require an opaque or masked receiver",
                ));
            }
            surface_commands += 1;
        }
        let (material, range) = match *draw {
            Draw::WorldSpaceIndexed(draw) => (draw.material, None),
            Draw::Lightmapped { geometry, surface } if has_model || surface.transform.is_none() => {
                (geometry.material, surface.transform.map(|i| (i, 1)))
            }
            Draw::WorldSpaceIndirect { material, .. }
            | Draw::LightmappedIndirect { material, .. }
                if matches!(pass, DrawPass::Opaque) =>
            {
                (material, None)
            }
            Draw::TransformedIndirect {
                material,
                transform,
                ..
            } if has_model && matches!(pass, DrawPass::Opaque) => (material, Some((transform, 1))),
            Draw::Instanced {
                geometry,
                first_transform,
                instance_count,
            } if has_model => (geometry.material, Some((first_transform, instance_count))),
            _ => {
                let kind = match draw {
                    Draw::WorldSpaceIndirect { .. }
                    | Draw::LightmappedIndirect { .. }
                    | Draw::TransformedIndirect { .. } => "indirect",
                    _ => "instanced",
                };
                return Err(GraphError::invalid_input(format!(
                    "PBR draw {index} uses {kind} geometry, which this recipe does not support in {}",
                    pass.name(),
                ))
                .with_pass_name(pass.name()));
            }
        };
        if let Some((first, count)) = range {
            let end = first
                .checked_add(count)
                .and_then(|end| usize::try_from(end).ok())
                .filter(|&end| count != 0 && end <= frame.transforms.len())
                .ok_or_else(|| {
                    GraphError::invalid_input("PBR instance range exceeds the transform table")
                        .with_pass_name(pass.name())
                })?;
            if count > 1 {
                commands = checked(commands.checked_add(draw.command_count() - 1))?;
            }
            transform_end = transform_end.max(end);
        }
        let factors = frame.materials.get(material).ok_or_else(|| {
            GraphError::invalid_input(format!(
                "PBR draw {index} has out-of-bounds material index {material}"
            ))
            .with_pass_name(pass.name())
        })?;
        let alpha_mode = factors.alpha_mode();
        if (alpha_mode == AlphaMode::Blend) != wants_blend {
            return Err(GraphError::invalid_input(format!(
                "{}: PBR draw {index} uses material {material} with incompatible alpha mode {alpha_mode:?}",
                pass.name(),
            ))
            .with_pass_name(pass.name()));
        }
    }
    Ok((transform_end, commands, surface_commands))
}

fn validate_shadow_sources(
    graph: &Graph,
    sources: [ShadowSource<'_>; CASCADE_COUNT],
    desc: ImageDesc,
) -> Result<(), GraphError> {
    let mut previous = [None; CASCADE_COUNT];
    for (cascade, source) in sources.into_iter().enumerate() {
        let (image, writes) = match source {
            ShadowSource::Reuse(image) => (image, false),
            ShadowSource::Render {
                target: Some(image),
                ..
            } => (image, true),
            ShadowSource::Render { target: None, .. } => continue,
        };
        graph.require_image_desc(image, desc)?;
        if previous[..cascade]
            .iter()
            .flatten()
            .any(|&(other, written)| other == image && (written || writes))
        {
            return Err(GraphError::invalid_input(
                "PBR cascades cannot share a writable shadow target",
            ));
        }
        previous[cascade] = Some((image, writes));
    }
    Ok(())
}

fn check_limit(
    kind: GraphCapacityKind,
    limit: usize,
    required: Option<usize>,
) -> Result<(), GraphError> {
    if required.is_some_and(|count| count <= limit) {
        Ok(())
    } else {
        Err(GraphError::capacity_error(kind, limit, required))
    }
}
