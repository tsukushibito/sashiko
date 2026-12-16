use sashiko_renderer_core::graph::{
    Attachment, Graph, GraphError, ImageDesc, ImageHandle, ImageView, LoadOp, RasterAttachments,
    RasterPass, SampleCount, StoreOp,
};

pub(crate) const SHADOW_IMAGES: [&str; 4] = ["cascade_0", "cascade_1", "cascade_2", "cascade_3"];
const SHADOW_PASSES: [&str; 4] = ["shadow_0", "shadow_1", "shadow_2", "shadow_3"];

/// Add a depth-only clear and the draws for a single shadow cascade.
///
/// Use the target's full D32 view and bind the appropriate cascade index in
/// the draw's inline parameters. The resulting depth is stored for sampling.
pub fn add_shadow_pass(
    graph: &mut Graph,
    cascade: usize,
    depth: ImageView,
    draws: impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>,
) -> Result<(), GraphError> {
    let name = SHADOW_PASSES
        .get(cascade)
        .ok_or_else(|| GraphError::invalid_input("PBR shadow cascade index must be below four"))?;
    add_depth_pass(graph, name, depth, draws)
}

fn add_depth_pass(
    graph: &mut Graph,
    name: &'static str,
    depth: ImageView,
    draws: impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>,
) -> Result<(), GraphError> {
    graph.raster(
        name,
        RasterAttachments {
            color_resolves: &[],
            colors: &[],
            depth: Some(Attachment {
                view: depth,
                load: LoadOp::Clear(1.0),
                store: StoreOp::Store,
            }),
        },
        draws,
    )?;
    Ok(())
}

/// Add Forward attachment operations and caller-provided Raster draws.
///
/// Return single-sample HDR and, at 1×, single-sample depth. Under 4× MSAA
/// the final scope resolves color and discards depth. Transparent draws must
/// already be ordered by the caller.
pub fn add_scene_passes(
    graph: &mut Graph,
    [width, height]: [u32; 2],
    clear_color: [f32; 4],
    samples: SampleCount,
    has_transparency: bool,
    opaque_draws: impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>,
    transparent_draws: impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>,
) -> Result<(ImageHandle, Option<ImageHandle>), GraphError> {
    add_forward_passes(
        graph,
        [width, height],
        clear_color,
        samples,
        has_transparency,
        None::<fn(&mut RasterPass<'_, '_>) -> Result<(), GraphError>>,
        opaque_draws,
        transparent_draws,
        0,
        None,
        None::<fn(&mut RasterPass<'_, '_>) -> Result<(), GraphError>>,
        None,
        None,
        #[cfg(feature = "vfx")]
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn add_forward_passes(
    graph: &mut Graph,
    [width, height]: [u32; 2],
    clear_color: [f32; 4],
    samples: SampleCount,
    has_transparency: bool,
    prepass: Option<impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>>,
    opaque_draws: impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>,
    transparent_draws: impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>,
    surfaces: usize,
    post: Option<crate::passes::post::PostProcessFrame<'_>>,
    extra: Option<impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>>,
    world: Option<crate::world::Draw<'_>>,
    fog: Option<crate::passes::froxel::Lighting<'_>>,
    #[cfg(feature = "vfx")] decals: Option<crate::vfx::DrawList<'_>>,
) -> Result<(ImageHandle, Option<ImageHandle>), GraphError> {
    let color_desc = ImageDesc::rgba16_float(width, height);
    let hdr = graph.image("hdr", color_desc)?;
    let depth = graph.image(
        "depth",
        ImageDesc::depth32(width, height).with_sample_count(samples),
    )?;
    let depth_view = graph.image_view(depth, 0, 0)?;
    let hdr_view = graph.image_view(hdr, 0, 0)?;
    let (color_view, resolve) = if samples == SampleCount::X4 {
        let msaa = graph.image("hdr_msaa", color_desc.with_sample_count(samples))?;
        (graph.image_view(msaa, 0, 0)?, Some(hdr_view))
    } else {
        (hdr_view, None)
    };
    let clear_color = Attachment {
        view: color_view,
        load: LoadOp::Clear(clear_color),
        store: StoreOp::Store,
    };
    let opaque_depth = Attachment {
        view: depth_view,
        load: if let Some(draw) = prepass {
            add_depth_pass(graph, "scene_depth", depth_view, draw)?;
            LoadOp::Load
        } else {
            LoadOp::Clear(1.)
        },
        store: StoreOp::Store,
    };
    let mut load_color = Attachment {
        load: LoadOp::Load,
        ..clear_color
    };
    let load_depth = Attachment {
        load: LoadOp::Load,
        ..opaque_depth
    };

    let opaque_resolve = resolve.filter(|_| !has_transparency).map(Some);
    let store = if opaque_resolve.is_some() {
        StoreOp::Discard
    } else {
        StoreOp::Store
    };
    let planes = crate::passes::post::Surface::new(
        graph,
        Attachment {
            store,
            ..clear_color
        },
        surfaces,
    )?;
    graph.raster(
        if opaque_resolve.is_some() {
            "scene_opaque_resolve"
        } else {
            "scene_opaque"
        },
        RasterAttachments {
            color_resolves: opaque_resolve.as_slice(),
            colors: planes.colors(),
            depth: Some(Attachment {
                store,
                ..opaque_depth
            }),
        },
        opaque_draws,
    )?;
    // With MSAA the attachment is the multisampled source, while callers
    // consume the single-sample resolve. Auxiliary planes only exist at X1.
    let hdr = if surfaces > 0 {
        planes.finish(graph, depth, post)?
    } else {
        hdr
    };
    if surfaces > 0 {
        load_color.view = graph.image_view(hdr, 0, 0)?;
        if let Some(draw) = extra {
            graph.raster(
                "scene_forward_extra",
                RasterAttachments {
                    colors: &[load_color],
                    depth: Some(load_depth),
                    color_resolves: &[],
                },
                draw,
            )?;
        }
    }
    #[cfg(feature = "vfx")]
    if let Some(draws) = decals {
        draws.project(graph, hdr, depth)?;
    }
    if let Some(layer) = world {
        layer.record(graph, hdr, depth)?;
    }
    let hdr = if let Some(fog) = fog {
        let hdr = fog.apply(graph, hdr, depth)?;
        load_color.view = graph.image_view(hdr, 0, 0)?;
        hdr
    } else {
        hdr
    };
    if has_transparency {
        let store = if resolve.is_some() {
            StoreOp::Discard
        } else {
            StoreOp::Store
        };
        let resolves = resolve.map(Some);
        graph.raster(
            if resolve.is_some() {
                "scene_transparent_resolve"
            } else {
                "scene_transparent"
            },
            RasterAttachments {
                color_resolves: resolves.as_slice(),
                colors: &[Attachment {
                    store,
                    ..load_color
                }],
                depth: Some(Attachment {
                    store,
                    ..load_depth
                }),
            },
            transparent_draws,
        )?;
    }
    Ok((hdr, (samples == SampleCount::X1).then_some(depth)))
}
