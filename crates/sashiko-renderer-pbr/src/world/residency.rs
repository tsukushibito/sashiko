//! Only an accepted frame publishes the resident buffer and the matching page revisions.
use super::{
    Draw, Visibility, WorldPage, WorldPrograms, WorldView, history::History, layout::*,
    reference::Reference, visibility,
};
use crate::{
    PipelineResult,
    core::{
        graph::*,
        runtime::{FrameSubmission, Runtime},
    },
    pbr::{Sun, ViewInput},
};
#[derive(Clone, Copy)]
struct Pending {
    data: BufferHandle,
    versions: [u64; BLOCKS],
    options: WorldView,
    reset: u16,
    gpu_history: Option<BufferHandle>,
}
pub(crate) struct State {
    resident: Option<ImportBuffer>,
    versions: [u64; BLOCKS],
    pending: Option<Pending>,
    recorded: bool,
    batch: std::cell::RefCell<IndexedInstanceBatch>,
    commands: std::cell::Cell<Option<[IndexedIndirectArgs; BINS]>>,
    wind: Option<sashiko_environment::WindField>,
    // Blocks changed since the last display, even if a snapshot uploaded them.
    motion_reset: u16,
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
            commands: std::cell::Cell::new(None),
            wind: None,
            motion_reset: 0,
            history: History::default(),
            reference: Reference::new(),
        }))
    }
    pub(crate) fn begin(&mut self) -> &mut Self {
        self.pending = None;
        self.recorded = false;
        self.commands.set(None);
        self
    }
    pub(crate) fn cut(&mut self) {
        self.history.cut();
        self.wind = None;
        self.motion_reset = 0;
    }
    pub(crate) fn accept(&mut self, s: &FrameSubmission, display: bool) -> PipelineResult<()> {
        if let Some(p) = self.pending.take().filter(|_| self.recorded) {
            let resident = s.export_buffer(p.data)?;
            self.history
                .accept(s, p.options.visibility, p.gpu_history)?;
            self.resident = Some(resident);
            self.versions = p.versions;
            // Residency and LOD follow the submitted buffers. Wind must match
            // the previous display projection even across film measurements.
            if display {
                self.wind = Some(p.options.wind);
                self.motion_reset = 0;
            } else {
                self.motion_reset = p.reset;
            }
        } else if display {
            self.cut();
        }
        Ok(())
    }
    pub(crate) fn close(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        self.history.close(rt)?;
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
        let changes = dirty.clone().fold(0u16, |mask, i| mask | (1 << i));
        let count = changes.count_ones() as usize;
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
            reset: self.history.reset_mask(options.visibility, changes) | self.motion_reset,
            gpu_history: None,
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
        coverage_phase: f32,
    ) -> Result<Option<Draw<'a>>, GraphError> {
        let Some(pending) = self.pending.as_mut() else {
            return Ok(None);
        };
        let Pending {
            data,
            options,
            reset,
            ..
        } = *pending;
        let mut params = visibility::parameters(camera, sun, extent, options, reset);
        params[7][3] = coverage_phase;
        params[8 + WIND_ROWS..].copy_from_slice(&self.wind.unwrap_or(options.wind).uniforms());
        let view = upload(
            g,
            params
                .map(|v| v.map(f32::to_le_bytes))
                .as_flattened()
                .as_flattened(),
        )?;
        let list = g.buffer(PASS, BufferDesc { size: LIST })?;
        let gpu = if options.visibility == Visibility::Cpu {
            let bytes = self.reference.classify(&params, &mut self.history, reset);
            g.upload_buffer(PASS, list, 0, bytes)?;
            None
        } else {
            let history = self.history.import(g)?;
            pending.gpu_history = Some(history);
            Some(visibility::Gpu {
                history,
                occlusion: options.visibility == Visibility::HiZ,
            })
        };
        self.recorded = true;
        Ok(Some(Draw {
            programs,
            data,
            view,
            list,
            gpu,
            batch: &self.batch,
            commands: &self.commands,
        }))
    }
}
