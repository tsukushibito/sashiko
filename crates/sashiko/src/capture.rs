//! Offscreen game captures for tools and acceptance tests.
use sashiko_renderer_pbr::{Frame, PipelineResult, Renderer};
use std::time::Duration;

/// Top-row-first, tightly packed RGBA8 pixels from a completed frame.
pub struct CaptureImage {
    extent: [u32; 2],
    rgba: Vec<u8>,
}
impl CaptureImage {
    pub fn render(
        renderer: &mut Renderer,
        timeout: Duration,
        draw: impl FnOnce(&mut Frame<'_>) -> PipelineResult<()>,
    ) -> PipelineResult<Self> {
        let mut frame = renderer.begin_frame()?;
        draw(&mut frame)?;
        let ticket = frame.capture()?;
        let extent = ticket.extent();
        let size = (extent[0] as usize)
            .checked_mul(extent[1] as usize)
            .and_then(|p| p.checked_mul(4))
            .ok_or("capture dimensions overflow")?;
        let mut rgba = vec![0; size];
        if !renderer.read_capture(&ticket, &mut rgba, timeout)? {
            return Err("offscreen frame timed out".into());
        }
        Ok(Self { extent, rgba })
    }

    pub fn extent(&self) -> [u32; 2] {
        self.extent
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}
