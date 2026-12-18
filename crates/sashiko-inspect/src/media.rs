use serde_json::Value;

/// Object-safe view so a World can keep device events in its native action type.
pub trait Source {
    fn read(&self, id: u64) -> Result<Value, &'static str>;
    fn history(&self) -> Value;
    fn clip(&self, start: u64, end: u64, trace: bool) -> Result<Value, &'static str>;
    fn clear(&mut self);
}
