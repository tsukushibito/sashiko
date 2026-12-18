//! Portable material authoring, optimization and reference evaluation.
//! The graph describes surface response in linear Rec.709. Texture decoding is
//! provided by the caller, so neither asset storage nor a GPU is required.
#![forbid(unsafe_code)]

mod graph;
mod input;
mod lod;
mod lower;
mod reference;

pub use graph::*;
pub use input::*;
pub use lod::*;
pub use lower::*;
pub use reference::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialError(pub String);

impl std::fmt::Display for MaterialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for MaterialError {}
impl From<serde_json::Error> for MaterialError {
    fn from(e: serde_json::Error) -> Self {
        Self(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, MaterialError>;
fn reject<T>(reason: impl Into<String>) -> Result<T> {
    Err(MaterialError(reason.into()))
}

/// Number of texture and sampler pairs supported by a surface.
pub const MAX_MATERIAL_MAPS: usize = 12;

/// Each material reserves one 16-byte tag vector. The remaining lanes are
/// packed in float4 groups, within the same 64 KiB range on every backend.
pub fn argument_bytes(maps: usize, floats: usize) -> Result<usize> {
    if maps > MAX_MATERIAL_MAPS {
        return reject(format!(
            "surface needs {maps} unique samples, material layout supports {MAX_MATERIAL_MAPS}"
        ));
    }
    let groups = floats.div_ceil(4);
    if groups >= 4096 {
        return reject("material arguments exceed the 64 KiB constant buffer range");
    }
    Ok(16 * (1 + groups))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argument_range_includes_the_tag_vector() {
        assert_eq!(argument_bytes(0, 0), Ok(16));
        assert_eq!(argument_bytes(MAX_MATERIAL_MAPS, 4095 * 4), Ok(65536));
        assert!(argument_bytes(MAX_MATERIAL_MAPS + 1, 0).is_err());
        assert!(argument_bytes(0, 4095 * 4 + 1).is_err());
        assert!(argument_bytes(0, usize::MAX).is_err());
    }
}
