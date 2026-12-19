//! Renderer-independent evidence and fixed-tick visual checks for development hosts.
#![forbid(unsafe_code)]

mod archive;
mod scenario;
pub use archive::{digest, read_json, run_spec, write_json};
mod analysis;
mod frame;
mod virtual_shadow;
pub use virtual_shadow::VirtualShadow;
mod images;
mod objects;
mod record;
mod session;
pub use analysis::*;
pub use frame::*;
pub use images::*;
pub use objects::{Groups, members};
pub use record::*;
pub use scenario::*;
pub use session::*;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;
