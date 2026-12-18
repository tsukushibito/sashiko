use super::*;
mod assess;
mod simplify;

struct Assessment {
    report: LodReport,
    automatic: Option<MaterialGraph>,
}

/// Select and assess distant material candidates at cook time.
pub trait PlanLods: Sized {
    /// Use the authored levels or fit an untextured graph.
    fn plan_lods(self) -> Result<LodPlan> {
        self.plan_lods_with(|_, _, _| None)
    }

    /// The sampler receives the full binding index and transformed UV.
    /// Return normalized linear RGBA at the distant mip, or None when missing.
    fn plan_lods_with(
        self,
        sample: impl FnMut(usize, &MapBinding, [f32; 2]) -> Option<[f32; 4]>,
    ) -> Result<LodPlan>;
}

impl PlanLods for MaterialGraph {
    fn plan_lods_with(
        self,
        sample: impl FnMut(usize, &MapBinding, [f32; 2]) -> Option<[f32; 4]>,
    ) -> Result<LodPlan> {
        if !matches!(self.lod, LodPolicy::Auto) {
            return LodPlan::authored(self);
        }
        let full = self.compile()?;
        let mut report = LodReport {
            decision: LodDecision::NoReduction,
            full: LodCost::of(&full),
            candidate: None,
            error: None,
        };
        if self.coverage.mode == AlphaMode::Blend {
            report.decision = LodDecision::Transparent;
        } else if !full.parameters().is_empty() {
            report.decision = LodDecision::Mutable;
        } else {
            let choice = simplify::choose(&self, &full, report, sample)?;
            return Ok(LodPlan::assessed(self, choice.report, choice.automatic));
        }
        Ok(LodPlan::assessed(self, report, None))
    }
}
