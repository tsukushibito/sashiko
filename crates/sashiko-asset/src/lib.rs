//! Cooked asset formats shared by authoring tools and game loaders.
mod blob;
mod catalog;
pub mod forest;
pub mod motion;
mod package;
pub use package::AssetPackage;
#[cfg(feature = "material")]
mod material;
pub mod scene;
pub mod skin;
mod store;
#[cfg(feature = "terrain")]
pub mod terrain;
pub mod vt;
pub mod world;
#[cfg(feature = "material")]
pub use material::MaterialBlob;

pub use blob::{ImageBlob, ImageBlobFormat, MeshBlob, MeshVertex};
pub use catalog::{
    AssetId, BlobRef, Catalog, Digest, Equipment, Generation, MaterialSlot, Primitive,
};
pub use skin::SkinBlob;
#[cfg(feature = "metrics")]
pub use store::StoreStats;
pub use store::{ObjectBytes, ObjectStore};

use std::io;

fn invalid(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
