//! One bounded indirect draw per material and representation.
use super::{WorldPrograms, layout::*, visibility};
use crate::{
    core::{graph::*, program::ManagedRasterProgram},
    pbr::ViewInput,
};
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
    pub(super) commands: &'a std::cell::Cell<Option<[IndexedIndirectArgs; BINS]>>,
    pub(super) previous_wind: f32,
}
impl Draw<'_> {
    pub(crate) fn record(
        self,
        g: &mut Graph,
        color: ImageHandle,
        depth: ImageHandle,
    ) -> Result<(), GraphError> {
        self.record_with(
            g,
            color,
            depth,
            &self.programs.draw,
            RasterConstants::default(),
        )
    }

    pub(crate) fn visibility_bindings(self) -> [Binding; 2] {
        [buffer(0, self.view, CAMERA), buffer(1, self.data, DATA)]
    }

    pub(crate) fn record_with(
        self,
        g: &mut Graph,
        color: ImageHandle,
        depth: ImageHandle,
        program: &ManagedRasterProgram,
        parameters: RasterConstants,
    ) -> Result<(), GraphError> {
        let Self {
            programs: p,
            data,
            list,
            ..
        } = self;
        let bindings = self.bindings();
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
        let mut args = encoded.commands();
        let commands = std::array::from_fn(|_| args.next().expect("one command per world bin"));
        self.draw(g, program, commands, [color, depth], parameters)?;
        if p.motion.is_some() {
            self.commands.set(Some(commands));
        }
        Ok(())
    }

    pub(crate) fn motion(
        self,
        g: &mut Graph,
        previous: ViewInput,
        depth: ImageHandle,
        velocity: ImageHandle,
    ) -> Result<(), GraphError> {
        let (Some(program), Some(commands)) = (&self.programs.motion, self.commands.get()) else {
            return Ok(());
        };
        let [x, y, z] = previous.eye();
        let mut params = [[0; 4]; 5];
        params[..4].copy_from_slice(&previous.clip_from_world().map(|v| v.map(f32::to_bits)));
        params[4] = [x, y, z, self.previous_wind].map(f32::to_bits);
        self.draw(
            g,
            program,
            commands,
            [velocity, depth],
            RasterConstants::new(params.as_flattened())?,
        )
    }

    fn bindings(self) -> [Binding; 3] {
        [
            buffer(0, self.view, CAMERA),
            buffer(1, self.data, DATA),
            buffer(2, self.list, LIST),
        ]
    }

    fn draw(
        self,
        g: &mut Graph,
        program: &ManagedRasterProgram,
        commands: [IndexedIndirectArgs; BINS],
        [color, depth]: [ImageHandle; 2],
        params: RasterConstants,
    ) -> Result<(), GraphError> {
        let set = g.raster_bindings(program, &self.bindings())?;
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
                for args in commands {
                    pass.draw_indirect(program, args, Some(set), params)?;
                }
                Ok(())
            },
        )?;
        Ok(())
    }
}
