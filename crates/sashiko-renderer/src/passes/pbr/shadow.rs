use sashiko_renderer_core::graph::{
    Attachment, Graph, GraphError, ImageView, LoadOp, RasterAttachments, RasterPass, StoreOp,
};
pub(crate) const SHADOW_PASSES: [&str; crate::pbr::CASCADE_COUNT] =
    ["shadow_0", "shadow_1", "shadow_2", "shadow_3"];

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
    add_depth_pass(graph, name, depth, LoadOp::Clear(1.), draws)
}

pub(crate) fn add_depth_pass(
    graph: &mut Graph,
    name: &'static str,
    depth: ImageView,
    load: LoadOp<f32>,
    draws: impl FnOnce(&mut RasterPass<'_, '_>) -> Result<(), GraphError>,
) -> Result<(), GraphError> {
    graph.raster(
        name,
        RasterAttachments {
            color_resolves: &[],
            colors: &[],
            depth: Some(Attachment {
                view: depth,
                load,
                store: StoreOp::Store,
            }),
        },
        draws,
    )?;
    Ok(())
}
