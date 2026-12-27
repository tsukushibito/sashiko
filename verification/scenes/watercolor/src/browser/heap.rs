//! Include work outside Rust entry points (e.g. wgpu completion callbacks)
//! in the total. Snapshot before allocating the report itself.
use super::WatercolorLab;
use sashiko_renderer::core::measurement::{CountingAllocator, Snapshot};
use wasm_bindgen::prelude::*;

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

#[derive(Default)]
pub(super) struct Counters {
    start: Snapshot,
    pub graph: Snapshot,
    pub submit: Snapshot,
    pub acquire: Snapshot,
    pub retire: Snapshot,
}

#[wasm_bindgen]
impl WatercolorLab {
    pub fn begin_heap(&mut self) -> Result<(), JsError> {
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| JsError::new("not configured"))?;
        session.heap = Counters {
            start: Snapshot::now(),
            ..Default::default()
        };
        Ok(())
    }

    pub fn end_heap(&self) -> Result<String, JsError> {
        let heap = &self
            .session
            .as_ref()
            .ok_or_else(|| JsError::new("not configured"))?
            .heap;
        let total = Snapshot::now().since(heap.start);
        let row = |s: Snapshot| s.rust.map(|e| e.calls);
        if [total, heap.graph, heap.submit, heap.acquire, heap.retire]
            .iter()
            .any(|s| s.overflowed)
        {
            return Err(JsError::new("allocation counter overflow"));
        }
        Ok(serde_json::json!({
            "total": row(total),
            "bytes": total.rust.map(|e| e.bytes),
            "graph": row(heap.graph),
            "submit": row(heap.submit),
            "acquire": row(heap.acquire),
            "retire": row(heap.retire),
        })
        .to_string())
    }
}
