use super::{DefaultViews, LocalLights, MaterialHandle, PreparedView, Transform};
use crate::core::graph::{BufferHandle, GraphError};
use crate::mesh::Mesh;

#[derive(Clone, Copy, Debug)]
pub struct Draw {
    pub character: crate::material::CharacterControls,
    pub lightmap: Option<crate::pbr::DrawLightmap>,
    pub mesh: Mesh,
    pub material: MaterialHandle,
    /// None selects world-space vertex records.
    pub transform: Option<Transform>,
    /// Local-space point for transparent sorting. None uses the current mesh bounds,
    /// including any pose, only when a visible transparent draw needs a depth.
    pub sort_center: Option<[f32; 3]>,
    /// Multiplier for the built-in vertex-color material.
    pub tint: [f32; 4],
    pub camera_visible: bool,
    pub casts_shadow: bool,
}
impl Draw {
    pub(super) fn view_depth(&self, view: &PreparedView) -> Result<f64, GraphError> {
        let m = self.transform.unwrap_or(Transform::IDENTITY).columns();
        let [x, y, z] = self
            .sort_center
            .unwrap_or_else(|| self.mesh.bounds.center());
        let point = [x, y, z, 1.];
        let depth = (0..3)
            .map(|r| {
                view.sort_direction[r]
                    * (0..4)
                        .map(|c| f64::from(m[c][r]) * f64::from(point[c]))
                        .sum::<f64>()
            })
            .sum::<f64>();
        if !depth.is_finite() {
            return Err(GraphError::invalid_input(
                "nonfinite transparent sort center",
            ));
        }
        Ok(depth)
    }
    /// Conservative world-space box. Overflow leaves the draw eligible for all views.
    pub(super) fn world_bounds(
        &self,
        material: &crate::material::MaterialInstance,
    ) -> Option<super::Bounds> {
        // A custom vertex program can move vertices outside the mesh bounds.
        if matches!(material, crate::material::MaterialInstance::Custom(_)) {
            return None;
        }
        let Some(transform) = self.transform else {
            return Some(self.mesh.bounds);
        };
        transform.bounds(self.mesh.bounds)
    }

    pub fn new(mesh: Mesh, material: MaterialHandle) -> Self {
        Self {
            character: Default::default(),
            mesh,
            lightmap: None,
            material,
            transform: None,
            sort_center: None,
            tint: [1.; 4],
            camera_visible: true,
            casts_shadow: true,
        }
    }
}
/// Per-view inputs. Draws may freely mix material families in submission order.
pub struct GeometryDrawInput<'a> {
    pub(super) occlusion: Option<super::occlusion::Targets>,
    pub(super) ordered: bool,
    pub(super) virtual_cache: Option<crate::passes::virtual_shadow::CacheTargets<'a>>,
    pub view: &'a PreparedView,
    pub defaults: DefaultViews,
    pub draws: &'a [Draw],
    pub(super) scene: Option<super::SceneInput<'a>>,
    pub lights: LocalLights<'a>,
    pub camera: Option<BufferHandle>,
    pub(crate) rect_target: Option<crate::pbr::rect_shadows::Targets<'a>>,
    /// Cascade decisions from the history transaction for this view.
    pub shadow_history: Option<&'a crate::pbr::ShadowFrame>,
}
impl<'a> GeometryDrawInput<'a> {
    /// Use a rectangle atlas selected for this view and Graph.
    pub fn use_rect_shadow_history(&mut self, history: &crate::pbr::RectShadowFrame<'a>) {
        self.rect_target = Some(history.targets);
    }

    pub fn new(view: &'a PreparedView, defaults: DefaultViews, draws: &'a [Draw]) -> Self {
        Self {
            occlusion: None,
            ordered: false,
            view,
            virtual_cache: None,
            defaults,
            draws,
            scene: None,
            lights: LocalLights::default(),
            camera: None,
            shadow_history: None,
            rect_target: None,
        }
    }
}
