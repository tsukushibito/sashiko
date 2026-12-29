use crate::core::graph::{
    Attachment, Graph, GraphError, ImageDesc, ImageHandle, LoadOp, RasterAttachments, RasterPass,
    SampleCount, StoreOp,
};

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
        None,
        true,
        None,
        None::<fn(&mut RasterPass<'_, '_>) -> Result<(), GraphError>>,
        opaque_draws,
        transparent_draws,
        0,
        #[cfg(feature = "quality-capture")]
        None,
        None,
        None::<fn(&mut RasterPass<'_, '_>) -> Result<(), GraphError>>,
        None,
        None,
        None,
        #[cfg(feature = "vfx")]
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_forward_passes(
    graph: &mut Graph,
    [width, height]: [u32; 2],
    clear_color: [f32; 4],
    samples: SampleCount,
    has_transparency: bool,
    visibility: Option<super::visibility::Frame<'_>>,
    has_overlays: bool,
    primed_depth: Option<ImageHandle>,
    prepass: Option<impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>>,
    opaque_draws: impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>,
    transparent_draws: impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>,
    surfaces: usize,
    #[cfg(feature = "quality-capture")] quality: Option<[ImageHandle; 2]>,
    post: Option<crate::passes::post::PostProcessFrame<'_>>,
    extra: Option<impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>>,
    mut world: Option<crate::world::Draw<'_>>,
    fog: Option<crate::passes::froxel::Lighting<'_>>,
    water: Option<crate::passes::water::WaterFrame<'_>>,
    #[cfg(feature = "vfx")] decals: Option<crate::vfx::DrawList<'_>>,
) -> Result<(ImageHandle, Option<ImageHandle>), GraphError> {
    let color_desc = ImageDesc::rgba16_float(width, height);
    let hdr = graph.image("hdr", color_desc)?;
    let depth = match primed_depth {
        Some(depth) => depth,
        None => graph.image(
            "depth",
            ImageDesc::depth32(width, height).with_sample_count(samples),
        )?,
    };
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
            crate::passes::pbr::add_depth_pass(
                graph,
                "scene_depth",
                depth_view,
                if primed_depth.is_some() {
                    LoadOp::Load
                } else {
                    LoadOp::Clear(1.)
                },
                draw,
            )?;
            LoadOp::Load
        } else if primed_depth.is_some() {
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
    let mut load_depth = Attachment {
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
    let colors = planes.colors();
    #[cfg(feature = "quality-capture")]
    let opaque_quality = if quality.is_some() && water.is_some() {
        Some([
            graph.image("water bed token", ImageDesc::rgba8(width, height))?,
            graph.image("water bed sun", color_desc)?,
        ])
    } else {
        quality
    };
    #[cfg(feature = "quality-capture")]
    let targets;
    #[cfg(feature = "quality-capture")]
    let colors = if let Some([token, sun]) = opaque_quality {
        let [hdr, normal, diffuse] = colors else {
            return Err(GraphError::invalid_input(
                "capture requires two auxiliary surfaces",
            ));
        };
        targets = [
            *hdr,
            *normal,
            *diffuse,
            Attachment {
                view: graph.image_view(token, 0, 0)?,
                load: LoadOp::Clear([0.; 4]),
                store: StoreOp::Store,
            },
            Attachment {
                view: graph.image_view(sun, 0, 0)?,
                load: LoadOp::Clear([1., 0., 0., 0.]),
                store: StoreOp::Store,
            },
        ];
        &targets[..]
    } else {
        colors
    };
    if let Some(visible) = visibility
        && (visible.has_draws() || world.is_some())
    {
        visible.record(graph, colors, depth_view, world.take())?;
        if has_overlays {
            let mut loaded = [load_color; 5];
            for (out, &color) in loaded.iter_mut().zip(colors) {
                *out = Attachment {
                    load: LoadOp::Load,
                    ..color
                };
            }
            graph.raster(
                "visibility forward overlays",
                RasterAttachments {
                    color_resolves: &[],
                    colors: &loaded[..colors.len()],
                    depth: Some(load_depth),
                },
                opaque_draws,
            )?;
        }
    } else {
        graph.raster(
            if opaque_resolve.is_some() {
                "scene_opaque_resolve"
            } else {
                "scene_opaque"
            },
            RasterAttachments {
                color_resolves: opaque_resolve.as_slice(),
                colors,
                depth: Some(Attachment {
                    store,
                    ..opaque_depth
                }),
            },
            opaque_draws,
        )?;
    }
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
    let (hdr, depth) = if let Some(water) = water {
        let lighting =
            fog.ok_or_else(|| GraphError::invalid_input("water requires sky lighting"))?;
        #[cfg(feature = "quality-capture")]
        let capture = opaque_quality.zip(quality);
        #[cfg(not(feature = "quality-capture"))]
        let capture = None;
        let (color, z) = water.apply(graph, lighting, hdr, depth, capture)?;
        load_color.view = graph.image_view(color, 0, 0)?;
        load_depth.view = graph.image_view(z, 0, 0)?;
        (color, z)
    } else {
        (hdr, depth)
    };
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
