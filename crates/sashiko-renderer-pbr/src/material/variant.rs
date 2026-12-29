//! The material portion of a shader variant. Both the offline compiler and
//! pipeline preparation select it before looking up a reviewed module name.
use super::{ArgumentLayout, GraphError, MaterialProjection};
use sashiko_material::{MaterialTemplate, ShaderKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MaterialPass {
    Surface,
    Receiver,
    /// Camera depth, visibility IDs and untransformed shadows.
    Coverage,
    /// Camera depth with inline morph controls. The vertex consumes UV0
    /// even for a flat material and always passes the camera LOD mask.
    CameraPlacement,
    /// Transformed shadow or virtual shadow with optional winding parity.
    Caster,
    Motion,
}

impl MaterialPass {
    pub const fn projection(self) -> MaterialProjection {
        match self {
            Self::Surface => MaterialProjection::Surface,
            Self::Receiver => MaterialProjection::Receiver,
            Self::Coverage | Self::CameraPlacement | Self::Caster | Self::Motion => {
                MaterialProjection::Coverage
            }
        }
    }

    pub fn variant(self, template: &MaterialTemplate) -> Result<MaterialVariant, GraphError> {
        let layout = ArgumentLayout::for_template(template, self.projection())?;
        Ok(MaterialVariant {
            pass: self,
            layout,
            omit_parity: self == Self::Caster && template.coverage().double_sided,
            key: if self == Self::Surface {
                template.shader_key()
            } else {
                template.coverage_key()
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialVariant {
    pub pass: MaterialPass,
    pub layout: ArgumentLayout,
    pub omit_parity: bool,
    pub key: ShaderKey,
}

impl MaterialVariant {
    pub fn module(self, name: &str) -> String {
        format!("materials/{}/{name}", self.key)
    }

    /// Vertex programs are shared by all surfaces with this projection.
    /// Only transformed shadow casters can omit parity. Camera depth needs
    /// the complementary geometry LOD mask in the same varying.
    pub fn vertex_module(self, name: &str) -> Option<String> {
        let Self {
            layout,
            omit_parity,
            ..
        } = self;
        // A projected motion stage always has a separate material block.
        if self.pass == MaterialPass::Motion {
            return Some(format!(
                "materials/motion-{}{}/{name}",
                u8::from(layout.uv0),
                u8::from(layout.uv1)
            ));
        }
        if layout.uv0 && !layout.uv1 && !omit_parity && !layout.omit_tangent {
            return None;
        }
        let flags = u8::from(layout.uv0)
            | u8::from(layout.uv1) << 1
            | u8::from(omit_parity) << 2
            | u8::from(layout.omit_tangent) << 3
            | u8::from(layout.projection == MaterialProjection::Receiver) << 4;
        Some(format!("materials/vertex-{flags}/{name}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_material::{Material, MaterialGraph};

    #[test]
    fn coverage_passes_share_inputs_but_keep_their_own_vertex_contract() {
        let mut graph = MaterialGraph::from(Material::metal());
        graph.coverage.double_sided = true;
        let t = graph.compile().unwrap();
        let depth = MaterialPass::Coverage.variant(&t).unwrap();
        let caster = MaterialPass::Caster.variant(&t).unwrap();
        let placement = MaterialPass::CameraPlacement.variant(&t).unwrap();
        let motion = MaterialPass::Motion.variant(&t).unwrap();
        let receiver = MaterialPass::Receiver.variant(&t).unwrap();
        for variant in [depth, placement, caster, motion, receiver] {
            assert_eq!(variant.key, t.coverage_key());
            assert_eq!(variant.layout.bytes, depth.layout.bytes);
            assert_eq!(variant.layout.maps, 0);
        }
        assert!(caster.omit_parity);
        assert_eq!(placement.vertex_module("v"), depth.vertex_module("v"));
        assert!(!depth.omit_parity && !motion.omit_parity && !receiver.omit_parity);
        assert_ne!(caster.vertex_module("v"), depth.vertex_module("v"));
        assert_ne!(motion.vertex_module("v"), depth.vertex_module("v"));
        assert!(receiver.layout.omit_tangent);
        assert_eq!(
            MaterialPass::Surface.variant(&t).unwrap().key,
            t.shader_key()
        );
    }
}
