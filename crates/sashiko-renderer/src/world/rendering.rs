//! One bounded indirect draw per material and representation.
use super::{WorldPrograms, layout::*, visibility};
use crate::core::graph::*;
/// Graph-local inputs. The PBR recipe supplies depth only after all opaque
/// draws; the prepared command encoder is borrowed for that recording alone.
#[derive(Clone, Copy)]
pub(crate) struct Draw<'a> {
    pub(super) programs: &'a WorldPrograms,
    pub(super) data: BufferHandle,
    pub(super) view: BufferHandle,
    pub(super) list: BufferHandle,
    pub(super) gpu: Option<visibility::Gpu>,
    pub(super) batch: &'a std::cell::RefCell<IndexedInstanceBatch>,
}
impl Draw<'_> {
    pub(crate) fn record(
        self,
        g: &mut Graph,
        color: ImageHandle,
        depth: ImageHandle,
    ) -> Result<(), GraphError> {
        let Self {
            programs: p,
            data,
            view,
            list,
            ..
        } = self;
        let bindings = [
            buffer(0, view, CAMERA),
            buffer(1, data, DATA),
            buffer(2, list, LIST),
        ];
        if let Some(gpu) = self.gpu {
            gpu.classify(g, p, bindings, list, depth)?;
        }
        g.export_buffer(data)?;
        // The two detailed materials each have a crossed pair of cards. The
        // other two bins use a single camera-facing impostor with matching fade.
        let vertices = [0u32, 4, 1, 2, 6, 3].map(|kind| {
            [[-1f32, 0.], [1., 0.], [-1., 1.], [1., 1.]]
                .map(|[x, y]| [x, y, f32::from_bits(1f32.to_bits() | kind)].map(f32::to_le_bytes))
        });
        let indices = std::array::from_fn::<_, 6, _>(|i| {
            [0, 1, 2, 2, 1, 3].map(|j| (i as u32 * 4 + j).to_le_bytes())
        });
        let vb = upload(g, vertices.as_flattened().as_flattened().as_flattened())?;
        let ib = upload(g, indices.as_flattened().as_flattened())?;
        let mut batch = self
            .batch
            .try_borrow_mut()
            .map_err(|_| GraphError::invalid_input("world batch is already recording"))?;
        batch.clear();
        for (first_index, index_count) in [(0, 12), (12, 6), (18, 12), (30, 6)] {
            batch.push(
                vb,
                ib,
                IndexedIndirectTemplate {
                    first_index,
                    index_count,
                },
                CAPACITY as u32,
            )?;
        }
        let encoded = batch.encode(g, PASS, list)?;
        let set = g.raster_bindings(&p.draw, &bindings)?;
        let attachment = |view| Attachment {
            view,
            load: LoadOp::Load,
            store: StoreOp::Store,
        };
        g.raster(
            PASS,
            RasterAttachments {
                colors: &[attachment(g.image_view(color, 0, 0)?)],
                color_resolves: &[],
                depth: Some(Attachment {
                    view: g.image_view(depth, 0, 0)?,
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                }),
            },
            |pass| {
                for args in encoded.commands() {
                    pass.draw_indirect(&p.draw, args, Some(set), RasterConstants::default())?;
                }
                Ok(())
            },
        )?;
        Ok(())
    }
}
