//! Render-ready scene state, light transport representations and camera projections.
use crate::invalid;
use sashiko_asset::scene::*;
use std::io;
mod display;
pub use display::{DisplayScene, MaterialLodStats, RenderCamera, SceneLoad, SceneShaders};
mod optics;
pub use optics::{FilmProjection, FilmRay, FilmRayBasis, SkyRadiance};
mod spatial;
pub use spatial::{PlacementVisibility, RenderSettings, SceneSpatialIndex};

pub trait RenderDdgi {
    fn load_sdf(
        &self,
        store: &crate::ObjectStore,
    ) -> io::Result<sashiko_renderer_pbr::ddgi_sdf::SdfGrid>;
}
impl RenderDdgi for SceneDdgi {
    fn load_sdf(
        &self,
        store: &crate::ObjectStore,
    ) -> io::Result<sashiko_renderer_pbr::ddgi_sdf::SdfGrid> {
        let grid =
            sashiko_renderer_pbr::ddgi_sdf::SdfGrid::decode(store.load(&self.sdf)?.to_vec())?;
        if grid.triangles().len() as u64 != self.triangles.size / 36 {
            return Err(invalid("DDGI field geometry count"));
        }
        Ok(grid)
    }
}
