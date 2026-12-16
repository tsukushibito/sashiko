//! Cooked asset formats shared by authoring tools and game loaders.
mod blob;
mod catalog;
pub mod forest;
#[cfg(feature = "image-cook")]
pub mod mip;
pub mod motion;
mod package;
pub use package::AssetPackage;
#[cfg(feature = "renderer")]
mod renderer;
pub mod scene;
pub mod skin;
mod store;
pub mod vt;
pub mod world;
#[cfg(feature = "renderer")]
pub use renderer::{MaterialBlob, Sampler};

pub use blob::{ImageBlob, ImageBlobFormat, MeshBlob, MeshVertex};
pub use catalog::{
    AssetId, BlobRef, Catalog, Digest, Equipment, Generation, MaterialSlot, Primitive,
};
#[cfg(feature = "metrics")]
pub use store::StoreStats;
pub use store::{ObjectBytes, ObjectStore};

use std::io;

fn invalid(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
