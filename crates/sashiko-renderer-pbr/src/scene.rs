//! Standard scene instances and their shading controls.
mod object;
pub use crate::instance::{InstanceId, MotionId};
pub use object::{
    IndirectShadowSource, ObjectLighting, RenderObject, RigidMotion, ShadowUpdate, StaticPlacement,
    SurfaceInstance,
};
pub type Scene = crate::instance::Scene<SurfaceInstance>;
pub type SceneGeometry<'a> =
    crate::instance::Geometry<'a, SurfaceInstance, crate::material::Materials>;
