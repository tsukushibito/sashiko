//! Prepared non-PBR and character commands merged into raster and visibility views.
use crate::pbr::{self, SceneLimits};
use sashiko_renderer_core::{
    graph::{GraphError, RasterDraw, RasterPass},
    program::ManagedRasterProgram,
};
use std::ops::Range;

pub(crate) struct ForwardCommand {
    pub(crate) program: ManagedRasterProgram,
    pub(crate) draw: RasterDraw,
}
impl ForwardCommand {
    fn record_runs(commands: &[Self], pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        for run in commands.chunk_by(|a, b| a.program.same(&b.program)) {
            pass.draw_generated(&run[0].program, run.len(), |i| &run[i].draw)?;
        }
        Ok(())
    }
}

/// Prepared graph operands, borrowed only during recipe declaration.
#[derive(Clone, Copy)]
pub(crate) struct CharacterDraw {
    pub(crate) geometry: pbr::IndexedDraw,
    pub(crate) transform: u32,
    pub(crate) controls: crate::material::CharacterControls,
}

pub(crate) struct ForwardDraws {
    pub(crate) has_unlit: bool,
    pub(crate) characters: Vec<CharacterDraw>,
    pub(crate) opaque: Vec<ForwardCommand>,
    pub(crate) blend: Vec<(usize, ForwardCommand)>,
    pub(crate) pbr_blends: usize,
    pub(crate) shadow: [Vec<ForwardCommand>; pbr::CASCADE_COUNT],
    pub(crate) rect_shadow: Vec<Vec<ForwardCommand>>,
}
impl ForwardDraws {
    pub(crate) fn new(limits: SceneLimits, shadow_max: usize, rect_faces: usize) -> Self {
        Self {
            has_unlit: false,
            characters: Vec::with_capacity(limits.max_character_draws),
            opaque: Vec::with_capacity(limits.max_draws),
            blend: Vec::with_capacity(limits.max_draws),
            pbr_blends: 0,
            rect_shadow: (0..rect_faces)
                .map(|_| Vec::with_capacity(limits.max_shadow_casters))
                .collect(),
            shadow: std::array::from_fn(|_| Vec::with_capacity(shadow_max)),
        }
    }

    pub(crate) fn clear(&mut self) {
        for list in &mut self.rect_shadow {
            list.clear();
        }
        self.opaque.clear();
        self.has_unlit = false;
        self.characters.clear();
        self.blend.clear();
        for s in &mut self.shadow {
            s.clear()
        }

        self.pbr_blends = 0;
    }

    pub(super) fn draw_unlit_depth(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        let depth = ManagedRasterProgram::depth_only();
        let shaded = ManagedRasterProgram::mesh_hdr_prepassed();
        // Same index ranges and clip matrices. Custom vertex shaders can
        // displace geometry, so only reuse draws with the built-in program.
        for run in self.opaque.chunk_by(|a, b| a.program.same(&b.program)) {
            if run[0].program.same(&shaded) {
                pass.draw_generated(&depth, run.len(), |i| &run[i].draw)?;
            }
        }
        Ok(())
    }
    pub(super) fn has_blend(&self) -> bool {
        !self.blend.is_empty()
    }
    pub(super) fn has_opaque(&self) -> bool {
        !self.opaque.is_empty() || !self.characters.is_empty()
    }
    pub(super) fn draw_opaque(&self, pass: &mut RasterPass<'_, '_>) -> Result<(), GraphError> {
        ForwardCommand::record_runs(&self.opaque, pass)
    }
    pub(super) fn draw_rect_shadow(
        &self,
        pass: &mut RasterPass<'_, '_>,
        face: usize,
    ) -> Result<(), GraphError> {
        ForwardCommand::record_runs(&self.rect_shadow[face], pass)
    }
    pub(super) fn draw_shadow(
        &self,
        pass: &mut RasterPass<'_, '_>,
        cascade: usize,
    ) -> Result<(), GraphError> {
        ForwardCommand::record_runs(&self.shadow[cascade], pass)
    }
    pub(super) fn draw_color(
        &self,
        pass: &mut RasterPass<'_, '_>,
        mut pbr: impl FnMut(&mut RasterPass<'_, '_>, Range<usize>) -> Result<(), GraphError>,
    ) -> Result<(), GraphError> {
        let mut start = 0;
        for run in self
            .blend
            .chunk_by(|a, b| a.0 == b.0 && a.1.program.same(&b.1.program))
        {
            let (before, cmd) = &run[0];
            if start < *before {
                pbr(pass, start..*before)?;
            }
            pass.draw_generated(&cmd.program, run.len(), |i| &run[i].1.draw)?;
            start = *before;
        }
        if start < self.pbr_blends {
            pbr(pass, start..self.pbr_blends)?
        }
        Ok(())
    }
}
