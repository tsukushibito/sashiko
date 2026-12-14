//! Placement uploads never carry LOD decisions. Publish both histories only
//! after submit; dropping a recording leaves the previous decisions intact.
use super::{Visibility, layout::*};
use crate::{
    core::{
        graph::*,
        runtime::{FrameSubmission, Runtime},
    },
    pipeline::PipelineResult,
};

pub(super) struct History {
    cpu: [Box<[i8]>; 2],
    gpu: Option<ImportBuffer>,
    last: Option<Visibility>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            cpu: std::array::from_fn(|_| vec![0; CAPACITY].into_boxed_slice()),
            gpu: None,
            last: None,
        }
    }
}

impl History {
    pub(super) fn banks(&mut self) -> (&[i8], &mut [i8]) {
        let [prior, next] = &mut self.cpu;
        (prior, next)
    }

    pub(super) fn reset_mask(&self, mode: Visibility, changed: u16) -> u16 {
        // Hi-Z and frustum culling use the same resident GPU decisions.
        match self.last {
            Some(last) if (last == Visibility::Cpu) == (mode == Visibility::Cpu) => changed,
            _ => u16::MAX,
        }
    }

    pub(super) fn cut(&mut self) {
        self.last = None;
    }

    pub(super) fn import(&self, g: &mut Graph) -> Result<BufferHandle, GraphError> {
        match &self.gpu {
            Some(b) => g.import_buffer(PASS, b),
            // Establish a fully initialized range before the first read/write dispatch.
            None => upload(g, &[0; HISTORY as usize]),
        }
    }

    pub(super) fn accept(
        &mut self,
        s: &FrameSubmission,
        mode: Visibility,
        buffer: Option<BufferHandle>,
    ) -> PipelineResult<()> {
        if let Some(b) = buffer {
            self.gpu = Some(s.export_buffer(b)?);
        } else {
            self.cpu.swap(0, 1);
        }
        self.last = Some(mode);
        Ok(())
    }

    pub(super) fn close(&mut self, rt: &mut Runtime) -> PipelineResult<()> {
        if let Some(b) = &self.gpu {
            rt.delete(b.key())?;
            self.gpu = None;
        }
        Ok(())
    }
}
