//! Reproject filling and draining ponds at the same world XZ. Neither a
//! dropped frame nor a second view of the same simulation step advances this
//! view's history. Stable mesh handles imply stable basin numbering.
use super::record::{bindings, buffer, upload};
use super::*;

struct Page {
    source: Option<MeshHandle>,
    len: usize,
    words: Box<[[u8; 4]]>,
}
impl Page {
    fn empty() -> Self {
        Self {
            source: None,
            len: 0,
            words: vec![[0; 4]; STAGE_BYTES as usize / 4].into_boxed_slice(),
        }
    }
}
pub(crate) struct StageHistory {
    prior: Page,
    pending: Page,
}
impl StageHistory {
    pub(crate) fn new() -> Self {
        Self {
            prior: Page::empty(),
            pending: Page::empty(),
        }
    }
    pub(crate) fn begin(&mut self) {
        self.pending.source = None;
    }
    pub(crate) fn accept(&mut self) {
        std::mem::swap(&mut self.prior, &mut self.pending);
    }

    pub(crate) fn record(
        &mut self,
        g: &mut Graph,
        w: WaterFrame<'_>,
        surface: WaterSurface<'_>,
        previous: Option<ViewInput>,
        depth: ImageHandle,
        velocity: ImageHandle,
    ) -> Result<(), GraphError> {
        let desc = g.image_desc(velocity)?;
        let h = &mut self.prior;
        let count = if previous.is_some() && h.source == Some(surface.mesh) {
            h.len
        } else {
            0
        };
        let view = previous.map(|v| v.clip_from_world()).unwrap_or_default();
        for (dst, x) in h.words[..16].iter_mut().zip(view.into_iter().flatten()) {
            *dst = x.to_le_bytes();
        }
        h.words[16..20].copy_from_slice(
            &[desc.width as f32, desc.height as f32, count as f32, 0.].map(f32::to_le_bytes),
        );
        let previous = upload(g, STAGES, h.words.as_flattened())?;
        let current = &mut self.pending;
        current.source = Some(surface.mesh);
        current.len = surface.levels.len;
        for (dst, row) in current.words[20..]
            .iter_mut()
            .zip(&surface.levels.bytes[..current.len])
        {
            // An explicitly empty basin may carry its last valid height.
            // It cannot supply a previous depth for newly flooded terrain.
            if f32::from_le_bytes(row[12..].try_into().unwrap()) < 0. {
                *dst = (-f32::MAX).to_le_bytes();
            } else {
                dst.copy_from_slice(&row[..4]);
            }
        }
        let program = &w.programs.velocity;
        let args = bindings([
            buffer(w.params, PARAMS),
            buffer(w.levels, LEVEL_BYTES),
            buffer(previous, STAGE_BYTES),
        ]);
        let draw = RasterDraw {
            vertices: w.mesh.vertices,
            indices: w.mesh.indices,
            first_index: w.mesh.first_index,
            index_count: w.mesh.index_count,
            instance_count: 1,
            secondary_vertices: None,
            bindings: Some(g.raster_bindings(program, &args)?),
            parameters: RasterConstants::default(),
        };
        g.raster(
            MOTION,
            RasterAttachments {
                colors: &[Attachment {
                    view: g.image_view(velocity, 0, 0)?,
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                }],
                depth: Some(Attachment {
                    view: g.image_view(depth, 0, 0)?,
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                }),
                color_resolves: &[],
            },
            |pass| pass.draw(program, [draw]),
        )?;
        Ok(())
    }
}
