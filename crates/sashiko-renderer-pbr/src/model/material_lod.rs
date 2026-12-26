use super::{LodSelection, MaterialHandle, RenderObject, ScreenLod};
use crate::scene::IndirectShadowSource;
use crate::scene::ObjectLighting;
use sashiko_material::MATERIAL_LOD_PIXELS;

/// View override. Authored automatic/manual choices share the same transition.
/// Neither override can create a level that the cook did not approve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MaterialLodMode {
    #[default]
    Auto,
    Full,
    Distant,
}

impl MaterialLodMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Full => "full",
            Self::Distant => "distant",
        }
    }
}
impl std::str::FromStr for MaterialLodMode {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "auto" => Ok(Self::Auto),
            "full" => Ok(Self::Full),
            "distant" => Ok(Self::Distant),
            _ => Err("expected material LOD auto, full or distant"),
        }
    }
}

/// State for one placement and one view. Keep the two handles resident.
/// Always pass the original full-detail object, including any mesh fade.
#[derive(Clone, Copy, Debug, Default)]
pub struct MaterialLod {
    history: ScreenLod,
}

impl MaterialLod {
    /// The optional draw covers exactly the complementary camera pixels.
    /// One draw owns direct shadows and one retains the indirect proxies.
    /// A moving object needs a unique velocity identity. During mesh fades
    /// the coverage channel is also busy. Both use the hysteretic winner.
    pub fn draws(
        &mut self,
        object: RenderObject,
        distant: MaterialHandle,
        projected_pixels: f32,
        mode: MaterialLodMode,
    ) -> (RenderObject, Option<RenderObject>) {
        let far = RenderObject {
            material: distant,
            ..object
        };
        match mode {
            MaterialLodMode::Full => return (object, None),
            MaterialLodMode::Distant => return (far, None),
            MaterialLodMode::Auto => {}
        }
        let choice = LodSelection::select(
            std::array::from_mut(&mut self.history),
            [projected_pixels],
            1.,
            1.,
            MATERIAL_LOD_PIXELS as f32,
        );
        let mut layers = choice.layers(255);
        let first = layers.next().expect("full coverage");
        let Some(second) = layers.next() else {
            return (if first.level == 0 { object } else { far }, None);
        };
        if object.motion.is_some()
            || object.transform.with_lod_coverage(255, false) != object.transform
        {
            return (if first.casts_shadow { object } else { far }, None);
        }
        let faded = |mut draw: RenderObject, layer: super::LodLayer| {
            draw.transform = layer.transform(draw.transform);
            // Coverage occupies an auxiliary lane. Neither geometry nor the
            // baked placement has moved. Do not resurrect an invalid chart.
            if let Some(id) = object.placement() {
                draw = draw.with_lightmap(id);
            }
            draw.casts_shadow &= layer.casts_shadow;
            draw
        };
        // Keep the caster in the original slot even if a view stores the
        // complementary draw at the end of its list. Preserve caster ordering.
        let mut primary = faded(object, first);
        let mut other = faded(far, second);
        if !first.casts_shadow {
            std::mem::swap(&mut primary, &mut other);
        }
        other.surface.indirect_shadow_source = IndirectShadowSource::Disabled;
        (primary, Some(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        material::{Materials, graph},
        mesh::{MeshCapacity, MeshData, Meshes},
        pbr::PbrVertex,
        scene::MotionId,
    };

    #[test]
    fn split_preserves_charts_one_caster_and_motion_identity() {
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 1,
        })
        .unwrap();
        let vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
            .map(|p| PbrVertex::new(p, [0., 0., 1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
        let mesh = meshes
            .create(MeshData::surface(&vertices, &[0, 1, 2]).unwrap())
            .unwrap();
        let mut materials = Materials::default();
        let mut material = || {
            materials
                .create_pbr(graph::Material::dielectric(), &[])
                .unwrap()
        };
        let (full, distant) = (material(), material());
        let object = RenderObject::new(mesh, full).with_lightmap(7);
        let mut lod = MaterialLod::default();
        let auto = MaterialLodMode::Auto;
        let (draw, extra) = lod.draws(object, distant, 24., auto);
        assert_eq!(draw.material, distant);
        assert!(extra.is_none());
        let (a, b) = lod.draws(object, distant, 64., auto);
        let b = b.unwrap();
        assert_eq!((a.material, b.material), (distant, full));
        assert!(a.casts_shadow && !b.casts_shadow);
        assert!(a.shadow_source().is_some() && b.shadow_source().is_none());
        assert_eq!((a.placement(), b.placement()), (Some(7), Some(7)));
        assert_eq!(b.transform.instance_key().1[0], 107_f32.to_bits());
        assert_eq!(a.transform.instance_key().1[0], 363_f32.to_bits());
        let moving = object.with_motion(MotionId {
            instance: 1,
            generation: 0,
        });
        let (draw, extra) = lod.draws(moving, distant, 65., auto);
        assert!(extra.is_none());
        assert_eq!(draw.motion, moving.motion);
        assert_eq!(draw.material, distant);
        let fading = object.with_transform(object.transform.with_lod_coverage(20, true));
        let (draw, extra) = lod.draws(fading, distant, 68., auto);
        assert!(extra.is_none());
        assert_eq!(draw.transform, fading.transform);
        for size in [120., -1., f32::NAN, f32::INFINITY] {
            let (draw, extra) = lod.draws(object, distant, size, auto);
            assert_eq!(draw.material, full);
            assert!(extra.is_none());
        }
        assert_eq!(lod.draws(moving, distant, 64., auto).0.material, full);
        assert_eq!(
            lod.draws(object, distant, 10., MaterialLodMode::Full)
                .0
                .material,
            full
        );
        assert_eq!(
            lod.draws(object, distant, 500., MaterialLodMode::Distant)
                .0
                .material,
            distant
        );
    }
}
