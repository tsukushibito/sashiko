//! Exact projection onto the built-in, fixed-layout standard program.
//! This decision belongs at the loading boundary. Draws see only the selected ABI.
use super::{
    AlphaMode, GraphError, MaterialFactors, MaterialMode, MaterialTexture, MaterialTextures,
    PbrMaterial, PbrParams, PbrSource, graph_sampler,
};
use sashiko_material::{Channel, MaterialTemplate, Operation, Uv, Value, ValueRef};

#[derive(Clone, Debug)]
pub struct StandardProjection {
    pub params: PbrParams,
    /// Indices in MaterialTemplate::maps, including repeated image uses.
    pub slots: MaterialTextures<Option<usize>>,
}

impl StandardProjection {
    pub fn new(template: &MaterialTemplate) -> Option<Self> {
        let [Operation::Surface(s)] = template.operations() else {
            return None;
        };
        // Built-in programs use the 48-byte vertex layout. A distant
        // graph may no longer read UV1 but must keep its source mesh.
        if template.requires_uv1_layout()
            || !template.parameters().is_empty()
            || template
                .maps()
                .iter()
                .any(|m| m.texture.uv != Uv::default())
            || s.detail_color.is_some()
            || s.detail_normal.is_some()
        {
            return None;
        }
        let lane = |v: ValueRef, i: usize| match v {
            ValueRef::Uniform(base) => template.defaults()[base + i],
            ValueRef::Literal(x) => x[i],
        };
        let scalar = |v: Value| lane(v.factor, 0);
        let rgb = |v: Value| std::array::from_fn(|i| lane(v.factor, i));
        let constant = |v: Value, x| v.sample.is_none() && scalar(v) == x;
        let coverage = template.coverage();
        let base = s.base_color.sample.map(|(i, _)| i);
        let orm = s.roughness.sample.map(|(i, _)| i);
        if (!constant(s.metallic, 1.)
            && (!constant(s.ior, 1.5)
                || !constant(s.specular, 1.)
                || s.specular_color.sample.is_some()
                || rgb(s.specular_color) != [1.; 3]))
            || s.roughness.sample != orm.map(|i| (i, Channel::G))
            || s.metallic.sample != orm.map(|i| (i, Channel::B))
            || (s.ao.sample.is_some() && s.ao.sample != orm.map(|i| (i, Channel::R)))
            || scalar(s.ao) != 1.
            || s.ao_strength.sample.is_some()
            || s.diffuse_roughness.is_some_and(|v| v.sample.is_some())
            || (coverage.mode != AlphaMode::Opaque
                && coverage.opacity.sample != base.map(|i| (i, Channel::A)))
        {
            return None;
        }
        let slots = MaterialTextures {
            base_color: base,
            orm,
            normal: s.normal.map(|n| n.map),
            emissive: s.emission_nits.sample.map(|(i, _)| i),
        };
        let sampler = |slot: Option<usize>| {
            slot.map(|i| graph_sampler(template.maps()[i].texture.sampler))
                .unwrap_or_default()
        };
        let [r, g, b] = rgb(s.base_color);
        let params = PbrParams {
            factors: MaterialFactors {
                base_color: [r, g, b, scalar(coverage.opacity)],
                emissive_nits: rgb(s.emission_nits),
                normal_scale: s.normal.map_or(1., |n| lane(n.scale, 0)),
                normal_encoding: s.normal.map(|n| n.encoding).unwrap_or_default(),
                metallic: scalar(s.metallic),
                roughness: scalar(s.roughness),
                diffuse_model: s.diffuse_model,
                diffuse_roughness: s.diffuse_roughness.map(scalar),
                // glTF leaves R unspecified if only metallicRoughness is bound.
                occlusion_strength: if orm.is_some() && s.ao.sample.is_none() {
                    0.
                } else {
                    scalar(s.ao_strength)
                },
                alpha_mode: coverage.mode,
                alpha_cutoff: if coverage.mode == AlphaMode::Mask {
                    scalar(coverage.cutoff)
                } else {
                    0.5
                },
                double_sided: coverage.double_sided,
                ..Default::default()
            },
            samplers: MaterialTextures {
                base_color: sampler(base),
                normal: sampler(slots.normal),
                orm: sampler(orm),
                emissive: sampler(slots.emissive),
            },
            ..Default::default()
        };
        Some(Self { params, slots })
    }
}

impl PbrMaterial {
    /// Reserve the final vertex layout, pass classification and sampler set
    /// before the device exists. Replace this revision before drawing.
    pub fn pending(template: &MaterialTemplate) -> Result<Self, GraphError> {
        if let Some(stock) = StandardProjection::new(template) {
            return Self::new(stock.params);
        }
        super::ArgumentLayout::for_template(template, super::MaterialProjection::Surface)?;
        Self::from_source(
            PbrSource::Pending(template.clone()),
            MaterialMode::Standard(template.coverage().mode),
            Default::default(),
            Default::default(),
        )
    }

    /// Select the built-in program for representable templates and the
    /// generated program for everything else, preserving ordered map identity.
    pub fn from_template(
        template: &MaterialTemplate,
        maps: &[MaterialTexture],
    ) -> Result<Self, GraphError> {
        if template.maps().len() != maps.len() {
            return Err(GraphError::invalid_input(
                "material map count differs from template",
            ));
        }
        if let Some(mut stock) = StandardProjection::new(template) {
            for (map, binding) in maps.iter().zip(template.maps()) {
                map.check_binding(binding)?;
            }
            let bind = |slot: Option<usize>| slot.map(|i| maps[i].clone());
            stock.params.textures = MaterialTextures {
                base_color: bind(stock.slots.base_color),
                normal: bind(stock.slots.normal),
                orm: bind(stock.slots.orm),
                emissive: bind(stock.slots.emissive),
            };
            Self::new(stock.params)
        } else {
            let mut iter = maps.iter().cloned();
            Self::from_graph(template.instantiate(), |_| Ok(iter.next().unwrap()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_material::{Material, MaterialGraph, Scalar, Scope, texture};
    #[test]
    fn missing_maps_keep_the_original_factor_and_virtual_texture_fields() {
        let mut params = PbrParams::color([0.3, 0.1, 0.7, 0.5]);
        params.factors.diffuse_model = sashiko_material::DiffuseModel::Eon;
        params.factors.diffuse_roughness = Some(0.38);
        params.factors.normal_encoding = sashiko_material::NormalEncoding::XyDirectX;
        let mut expected = params.factors.encode().unwrap();
        // This nibble is added at binding time, never by user uniform encoding.
        assert_eq!(expected[60] & 0xf0, 0);
        expected[60] |= 0xf0;
        let PbrSource::Inline(actual) = PbrMaterial::new(params).unwrap().source else {
            panic!()
        };
        assert_eq!(actual, expected);
    }
    #[test]
    fn projection_preserves_packed_channels_and_rejects_loss() {
        let map = texture("orm");
        let mut m = Material::dielectric()
            .metallic(map.clone().channel(Channel::B))
            .roughness(map.clone().channel(Channel::G));
        let project =
            |m: Material| StandardProjection::new(&MaterialGraph::from(m).compile().unwrap());
        let stock = project(m.clone()).unwrap();
        assert_eq!(stock.slots.orm, Some(0));
        assert_eq!(stock.params.factors.occlusion_strength, 0.);
        m.ao = map.channel(Channel::R);
        m.ao_strength = 0.4.into();
        assert_eq!(
            project(m.clone())
                .unwrap()
                .params
                .factors
                .occlusion_strength,
            0.4
        );
        m.ao = texture("ao").channel(Channel::R);
        assert!(project(m).is_none());
        assert!(project(Material::dielectric().ior(1.33)).is_none());
        assert!(
            project(Material::dielectric().ior(Scalar::parameter("glass", Scope::Instance, 1.5)))
                .is_none()
        );
    }
}
