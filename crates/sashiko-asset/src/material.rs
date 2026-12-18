use crate::invalid;
use sashiko_material::{LodPlan, MaterialGraph, MaterialLods, MaterialTemplate};
use std::io;

const MATERIAL: &[u8] = b"RMATL003";

/// Versioned authoring graph. The loader always derives operations, layouts and
/// shader keys locally. A distribution object cannot supply executable code.
#[derive(Clone, Debug)]
pub struct MaterialBlob {
    plan: LodPlan,
    lods: MaterialLods,
}
impl MaterialBlob {
    pub fn new(graph: MaterialGraph) -> io::Result<Self> {
        let plan = graph.plan_lods().map_err(invalid)?;
        Self::from_plan(plan)
    }
    pub fn from_plan(plan: LodPlan) -> io::Result<Self> {
        let lods = plan.compile().map_err(invalid)?;
        for t in lods.templates() {
            sashiko_material::argument_bytes(t.maps().len(), t.defaults().len())
                .map_err(invalid)?;
        }
        Ok(Self { plan, lods })
    }
    pub fn graph(&self) -> &MaterialGraph {
        self.plan.graph()
    }
    /// Drop the editable sources after lowering a runtime asset.
    pub fn into_lods(self) -> MaterialLods {
        self.lods
    }
    pub fn lods(&self) -> &MaterialLods {
        &self.lods
    }
    pub fn template(&self) -> &MaterialTemplate {
        self.lods.full()
    }
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut out = MATERIAL.to_vec();
        serde_json::to_writer(&mut out, &self.plan).map_err(invalid)?;
        Ok(out)
    }
    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        let data = bytes
            .strip_prefix(MATERIAL)
            .ok_or_else(|| invalid("unknown material format, recook the asset"))?;
        Self::from_plan(serde_json::from_slice(data).map_err(invalid)?)
    }
}
