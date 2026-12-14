//! Only an accepted frame publishes the resident buffer and the matching page revisions.
use super::{
    Draw, Visibility, WorldPage, WorldPrograms, WorldView, history::History, layout::*,
    reference::Reference, visibility,
};
use crate::{
    core::{
        graph::*,
        runtime::{FrameSubmission, Runtime},
    },
    pbr::{Sun, ViewInput},
    pipeline::PipelineResult,
};
#[derive(Clone, Copy)]
struct Pending {
    data: BufferHandle,
    versions: [u64; BLOCKS],
    options: WorldView,
}
pub(crate) struct State {
    resident: Option<ImportBuffer>,
    versions: [u64; BLOCKS],
    pending: Option<Pending>,
    recorded: bool,
    batch: std::cell::RefCell<IndexedInstanceBatch>,
    history: History,
    reference: Reference,
}
impl State {
    pub(crate) fn new() -> Result<Box<Self>, GraphError> {
        Ok(Box::new(Self {
            resident: None,
            versions: [0; BLOCKS],
            pending: None,
            recorded: false,
            batch: IndexedInstanceBatch::new(BINS)?.into(),
            history: History::default(),
            reference: Reference::new(),
        }))
    }
    pub(crate) fn begin(&mut self) -> &mut Self {
        self.pending = None;
        self.recorded = false;
        self
    }
    pub(crate) fn cut(&mut self) {
        self.history.cut();
    }
    pub(crate) fn accept(&mut self, s: &FrameSubmission) -> PipelineResult<()> {
        if let Some(p) = self.pending.take().filter(|_| self.recorded) {
            self.resident = Some(s.export_buffer(p.data)?);
            self.versions = p.versions;
            self.history.accept(p.options.visibility);
        } else {
            self.cut();
        }
        Ok(())
    }
    pub(crate) fn close(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        if let Some(b) = &self.resident {
            rt.delete(b.key())?;
            self.resident = None;
        }
        Ok(())
    }
    pub(crate) fn update(
        &mut self,
        g: &mut Graph,
        programs: &WorldPrograms,
        page: &WorldPage,
        options: WorldView,
    ) -> Result<usize, GraphError> {
        if self.pending.is_some()
            || !(0.01..=65536.).contains(&options.detail_pixels)
            || !(0.0..=1.).contains(&options.density)
            || !options.wind_phase.is_finite()
        {
            return Err(GraphError::invalid_input(
                "duplicate world layer or invalid settings",
            ));
        }
        let data = if let Some(b) = &self.resident {
            g.import_buffer(PASS, b)?
        } else {
            g.buffer(PASS, BufferDesc { size: DATA })?
        };
        let dirty = (0..BLOCKS).filter(|&i| self.versions[i] != page.versions()[i]);
        let count = dirty.clone().count();
        let size = if self.resident.is_none() || count > PATCH_LIMIT {
            let source = upload(g, page.slots().as_flattened())?;
            g.dispatch(
                PASS,
                &programs.init,
                &[buffer(1, source, DATA), buffer(2, data, DATA)],
            )?;
            DATA as usize
        } else {
            for i in dirty {
                let part = upload(
                    g,
                    page.slots()[i * BLOCK_SIZE..(i + 1) * BLOCK_SIZE].as_flattened(),
                )?;
                let index = upload(g, &(i as u128).to_le_bytes())?;
                g.dispatch(
                    PASS,
                    &programs.patch,
                    &[
                        buffer(1, part, BLOCK),
                        buffer(2, data, DATA),
                        buffer(3, index, 16),
                    ],
                )?;
            }
            count * BLOCK as usize
        };
        if options.visibility == Visibility::Cpu {
            self.reference.stage(page);
        }
        self.pending = Some(Pending {
            data,
            versions: *page.versions(),
            options,
        });
        Ok(size)
    }
    pub(crate) fn prepare_draw<'a>(
        &'a mut self,
        g: &mut Graph,
        programs: &'a WorldPrograms,
        camera: ViewInput,
        sun: Sun,
        extent: [u32; 2],
    ) -> Result<Option<Draw<'a>>, GraphError> {
        let Some(pending) = self.pending else {
            return Ok(None);
        };
        let Pending { data, options, .. } = pending;
        let params = visibility::parameters(camera, sun, extent, options, self.history.reset_gpu());
        let view = upload(
            g,
            params
                .map(|v| v.map(f32::to_le_bytes))
                .as_flattened()
                .as_flattened(),
        )?;
        let list = g.buffer(PASS, BufferDesc { size: LIST })?;
        if options.visibility == Visibility::Cpu {
            let bytes = self.reference.classify(
                &params,
                &mut self.history,
                self.versions,
                pending.versions,
            );
            g.upload_buffer(PASS, list, 0, bytes)?;
        }
        self.recorded = true;
        Ok(Some(Draw {
            programs,
            data,
            view,
            list,
            visibility: options.visibility,
            batch: &self.batch,
        }))
    }
}
