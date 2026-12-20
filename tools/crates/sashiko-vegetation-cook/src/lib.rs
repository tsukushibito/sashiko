//! Seeded, offline growth of trees and ground cover. Positions are in metres, Y up.
//!
//! The generator owns no GPU resources. A skeleton is immutable after growth and
//! can be meshed repeatedly without replaying the simulation.
//!
//! ```
//! use sashiko_vegetation_cook::tree::{Design, Habitat, build_asset, grow};
//!
//! let mut d = Design::preset("keyaki")?;
//! d.growth.seed = 103;
//! d.environment.habitat = Habitat::Edge;
//! let tree = grow(&d)?;
//! let model = build_asset(&tree)?;
//! assert_eq!(tree.axes().len(), tree.segments().len());
//! assert!(!model.lods[0].wood.indices.is_empty());
//! # Ok::<(), sashiko_vegetation_cook::Error>(())
//! ```
//!
//! ```
//! use sashiko_vegetation_cook::Recipe;
//! use sashiko_vegetation_cook::herb::{HerbKind, build_asset, grow};
//!
//! let mut d = HerbKind::Fern.design()?;
//! d.patch = true;
//! let patch = build_asset(&grow(&d)?)?;
//! assert!(patch.shadow.is_some());
//! # Ok::<(), sashiko_vegetation_cook::Error>(())
//! ```
pub mod cook;
mod geometry;
pub mod grass;
pub mod herb;
pub mod tree;
pub use sashiko_vegetation::{Error, Mesh, Vec3, Vertex, cooked};

/// A catalog identity can reproduce its editable source in production tools.
pub trait Recipe: Sized {
    type Design;
    fn design(self) -> Result<Self::Design, Error>;
}

use sashiko_vegetation::grass::blade::{mix, unit};
