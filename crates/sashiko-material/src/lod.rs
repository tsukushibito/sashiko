//! Stored LOD decision, consistency checks and local template lowering.
use crate::*;
use serde::{Deserialize, Serialize};

/// Sizes of the reference sample domain encoded by a cooked LOD report.
pub const LOD_SAMPLE_GRID: usize = 8;
pub const LOD_SAMPLE_DIRECTIONS: usize = 28;

fn valid_count(t: &MaterialTemplate, observations: usize) -> bool {
    let directions = LOD_SAMPLE_DIRECTIONS;
    let points = if t.maps().is_empty() {
        1
    } else {
        LOD_SAMPLE_GRID * LOD_SAMPLE_GRID
    };
    observations.is_multiple_of(directions)
        && (directions..=points * directions).contains(&observations)
        && (t.coverage().mode == AlphaMode::Mask || observations == points * directions)
}

/// Reference longest projected dimension in pixels at the center of the transition.
pub const MATERIAL_LOD_PIXELS: u32 = 64;

/// A single distant representation. The default runs a bounded search at cook.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum LodPolicy {
    #[default]
    Auto,
    Disabled,
    Manual {
        distant: Box<MaterialGraph>,
    },
}

impl LodPolicy {
    pub fn manual(distant: impl Into<MaterialGraph>) -> Self {
        Self::Manual {
            distant: Box::new(distant.into()),
        }
    }
    pub(crate) fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }
}

/// Counts after folding and sample sharing, independent of the target ISA.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LodCost {
    pub samples: usize,
    pub operations: usize,
    pub normals: usize,
}
impl LodCost {
    pub fn of(t: &MaterialTemplate) -> Self {
        let mut result = Self {
            samples: t.maps().len(),
            operations: t.operations().len(),
            normals: 0,
        };
        for op in t.operations() {
            match op {
                Operation::Surface(s) => {
                    result.normals +=
                        usize::from(s.normal.is_some()) + usize::from(s.detail_normal.is_some());
                    result.operations += usize::from(s.detail_color.is_some());
                }
                Operation::Coat {
                    normal: Some(_), ..
                } => result.normals += 1,
                _ => {}
            }
        }
        result
    }
    pub fn improves(self, full: Self) -> bool {
        self != full
            && self.samples <= full.samples
            && self.operations <= full.operations
            && self.normals <= full.normals
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LodDecision {
    Automatic,
    Manual,
    Disabled,
    Transparent,
    Mutable,
    NoReduction,
    MissingSamples,
    NoCoverage,
    ErrorLimit,
}

/// Maximum channel difference after the reference display transform, in 8-bit steps.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LodError {
    pub observations: usize,
    pub p95: f32,
    pub max: f32,
}
impl LodError {
    pub fn within_budget(self) -> bool {
        self.observations > 0
            && (0.0..=2.0).contains(&self.p95)
            && (self.p95..=8.0).contains(&self.max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LodReport {
    pub decision: LodDecision,
    pub full: LodCost,
    pub candidate: Option<LodCost>,
    pub error: Option<LodError>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Assessment {
    report: LodReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    automatic: Option<MaterialGraph>,
}

/// The offline decision owns the graph that was assessed. Structure and cost
/// alone cannot identify the fit: changing only a color, image or roughness
/// may require a different distant graph.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LodPlan(MaterialGraph, Assessment);

/// The runtime keeps only programs, a map remap and the cook diagnostics.
#[derive(Clone, Debug)]
pub struct MaterialLods {
    full: MaterialTemplate,
    distant: Option<MaterialTemplate>,
    maps: Vec<usize>,
    report: LodReport,
}
impl MaterialLods {
    pub fn full(&self) -> &MaterialTemplate {
        &self.full
    }
    pub fn distant(&self) -> Option<&MaterialTemplate> {
        self.distant.as_ref()
    }
    pub fn templates(&self) -> impl Iterator<Item = &MaterialTemplate> {
        std::iter::once(&self.full).chain(self.distant.as_ref())
    }
    /// For each distant binding, its index in the full material map table.
    pub fn distant_maps(&self) -> &[usize] {
        &self.maps
    }
    pub fn report(&self) -> LodReport {
        self.report
    }
    pub fn retained_bytes(&self) -> usize {
        self.templates()
            .map(MaterialTemplate::retained_bytes)
            .sum::<usize>()
            + self.maps.capacity() * size_of::<usize>()
    }
}

pub fn check_lod_pair(full: &MaterialGraph, distant: &MaterialGraph) -> Result<()> {
    if full.coverage.mode == AlphaMode::Blend || full.coverage != distant.coverage {
        return reject("material LOD requires identical opaque or masked coverage");
    }
    // A coat attenuates emission by view angle. Comparing its unlit default
    // or only a finite set of view directions would miss changes.
    let non_emissive = |g: &MaterialGraph| {
        g.nodes.iter().all(|node| match node {
            Node::Surface { material } => material.emission_nits.factor().value() == [0.; 3],
            _ => true,
        })
    };
    if non_emissive(full) && non_emissive(distant) {
        return Ok(());
    }
    if full.output == distant.output
        && full.nodes.len() == distant.nodes.len()
        && full
            .nodes
            .iter()
            .zip(&distant.nodes)
            .all(|(a, b)| match (a, b) {
                (Node::Surface { material: x }, Node::Surface { material: y }) => {
                    x.emission_nits == y.emission_nits
                }
                _ => a == b,
            })
    {
        return Ok(());
    }
    reject("material LOD must preserve emission and its optical path")
}

pub fn distant_map_indices(
    full: &MaterialTemplate,
    distant: &MaterialTemplate,
) -> Result<Vec<usize>> {
    if !full.parameters().is_empty() || !distant.parameters().is_empty() {
        return reject("material LOD cannot freeze mutable parameters");
    }
    distant
        .maps()
        .iter()
        .map(|m| {
            full.maps()
                .iter()
                .position(|f| {
                    m.kind == f.kind
                        && m.texture == f.texture
                        && (!m.needs_normal_z || f.needs_normal_z)
                })
                .ok_or_else(|| {
                    MaterialError("distant material requires a new image binding or channel".into())
                })
        })
        .collect()
}

impl LodPlan {
    /// Assemble a cook result. Like a deserialized plan, it must pass
    /// `compile` before it can supply any runtime templates.
    pub fn assessed(
        graph: MaterialGraph,
        report: LodReport,
        automatic: Option<MaterialGraph>,
    ) -> Self {
        Self(graph, Assessment { report, automatic })
    }

    /// Use only explicitly authored levels for a procedural runtime surface.
    /// Automatic fitting is done when cooking a distribution object.
    pub fn authored(graph: MaterialGraph) -> Result<Self> {
        let full = graph.compile()?;
        let (decision, candidate) = match &graph.lod {
            LodPolicy::Manual { distant } => {
                let t = distant.compile()?;
                distant_map_indices(&full, &t)?;
                (LodDecision::Manual, Some(LodCost::of(&t)))
            }
            LodPolicy::Disabled => (LodDecision::Disabled, None),
            LodPolicy::Auto => (LodDecision::NoReduction, None),
        };
        let report = LodReport {
            decision,
            full: LodCost::of(&full),
            candidate,
            error: None,
        };
        Ok(Self::assessed(graph, report, None))
    }

    pub fn graph(&self) -> &MaterialGraph {
        &self.0
    }
    pub fn report(&self) -> LodReport {
        self.1.report
    }
    /// Validate cooked data and lower both graphs locally. This never replays
    /// the offline fit or needs to read texture pixels.
    pub fn compile(&self) -> Result<MaterialLods> {
        let Self(graph, assessment) = self;
        let full = graph.compile()?;
        let report = assessment.report;
        if report.full != LodCost::of(&full) {
            return reject("material LOD cost disagrees with the full graph");
        }
        use LodDecision::*;
        let source = match (&graph.lod, report.decision, &assessment.automatic) {
            (LodPolicy::Manual { distant }, Manual, None) if report.error.is_none() => {
                Some(distant.as_ref())
            }
            (LodPolicy::Auto, Automatic, Some(g))
                if g.lod.is_auto()
                    && report.error.is_some_and(|e| {
                        e.within_budget() && valid_count(&full, e.observations)
                    }) =>
            {
                Some(g)
            }
            (LodPolicy::Auto, ErrorLimit, None)
                if report.candidate.is_some_and(|c| c.improves(report.full))
                    && report.error.is_some_and(|e| {
                        !e.within_budget()
                            && valid_count(&full, e.observations)
                            && (0.0..=e.max).contains(&e.p95)
                            && e.max.is_finite()
                    }) =>
            {
                None
            }
            (LodPolicy::Disabled, Disabled, None)
            | (
                LodPolicy::Auto,
                Transparent | Mutable | NoReduction | MissingSamples | NoCoverage,
                None,
            ) if report.candidate.is_none() && report.error.is_none() => None,
            _ => return reject("inconsistent material LOD plan"),
        };
        let mut maps = Vec::new();
        let distant = if let Some(source) = source {
            check_lod_pair(graph, source)?;
            let t = source.compile_for_layout(full.requires_uv1_layout())?;
            maps = distant_map_indices(&full, &t)?;
            let cost = LodCost::of(&t);
            if report.candidate != Some(cost)
                || (report.decision == Automatic && !cost.improves(report.full))
            {
                return reject("material LOD cost disagrees with the distant graph");
            }
            Some(t)
        } else {
            None
        };
        Ok(MaterialLods {
            full,
            distant,
            maps,
            report,
        })
    }
}
