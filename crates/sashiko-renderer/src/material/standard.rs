//! Exact projection onto the built-in, fixed-layout standard program.
//! This decision belongs at the loading boundary. Draws see only the selected ABI.
use super::{
    GraphError, MaterialFactors, MaterialMode, MaterialTexture, MaterialTextures, PbrMaterial,
    PbrParams, PbrSource, graph_sampler,
};
use sashiko_material::MaterialTemplate;
use sashiko_renderer_core::graph::BufferDesc;

#[derive(Clone, Debug)]
pub struct StandardProjection {
    pub params: PbrParams,
    /// Indices in MaterialTemplate::maps, including repeated image uses.
    pub slots: MaterialTextures<Option<usize>>,
}

impl StandardProjection {
    pub fn new(template: &MaterialTemplate) -> Option<Self> {
        let f = template.standard_surface()?;
        Some(Self {
            params: PbrParams {
                factors: MaterialFactors {
                    base_color: f.base_color,
                    emissive_nits: f.emissive_nits,
                    normal_scale: f.normal_scale,
                    normal_encoding: f.normal_encoding,
                    metallic: f.metallic,
                    roughness: f.roughness,
                    diffuse_model: f.diffuse_model,
                    diffuse_roughness: f.diffuse_roughness,
                    occlusion_strength: f.occlusion_strength,
                    alpha_mode: f.alpha_mode,
                    alpha_cutoff: f.alpha_cutoff,
                    double_sided: f.double_sided,
                    ..Default::default()
                },
                samplers: f.samplers.map(graph_sampler),
                ..Default::default()
            },
            slots: f.slots,
        })
    }
}

impl PbrMaterial {
    /// Exact persistent buffer required when loading through `from_template`.
    /// Parameterized graphs use frame-local argument storage instead.
    pub fn resident_layout(template: &MaterialTemplate) -> Result<Option<BufferDesc>, GraphError> {
        if template.standard_surface().is_some() {
            return Ok(Some(super::MaterialUniform::DESC));
        }
        Ok(Self::graph_resident_size(template)?.map(|size| BufferDesc { size: size as u64 }))
    }

    fn graph_resident_size(template: &MaterialTemplate) -> Result<Option<usize>, GraphError> {
        let layout =
            super::ArgumentLayout::for_template(template, super::MaterialProjection::Surface)?;
        Ok(template.parameters().is_empty().then_some(layout.bytes))
    }

    pub(crate) fn reservation_size(&self) -> Option<usize> {
        match &self.source {
            PbrSource::PendingStandard => Some(super::MATERIAL_BYTES),
            PbrSource::PendingGraph { resident_bytes, .. } => *resident_bytes,
            _ => self.upload_size(),
        }
    }

    /// Reserve the final vertex layout, pass classification and sampler set
    /// before the device exists. Replace this revision before drawing.
    pub fn pending(template: &MaterialTemplate) -> Result<Self, GraphError> {
        let (source, samplers) = if let Some(stock) = template.standard_surface() {
            (
                PbrSource::PendingStandard,
                stock.samplers.map(graph_sampler),
            )
        } else {
            let source = PbrSource::PendingGraph {
                template: template.clone(),
                resident_bytes: Self::graph_resident_size(template)?,
            };
            (source, Default::default())
        };
        Self::from_source(
            source,
            MaterialMode::Standard(template.coverage().mode),
            Default::default(),
            samplers,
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
            stock.params.textures = stock.slots.map(|slot| slot.map(|i| maps[i].clone()));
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
    use sashiko_material::{Channel, Material, MaterialGraph, Scalar, Scope, texture};
    #[test]
    fn pending_standard_reserves_only_the_final_upload() {
        let t = MaterialGraph::from(Material::dielectric())
            .compile()
            .unwrap();
        let pending = PbrMaterial::pending(&t).unwrap();
        let ready = PbrMaterial::from_template(&t, &[]).unwrap();
        assert_eq!(pending.upload_size(), None);
        assert_eq!(
            pending.reservation_size(),
            Some(super::super::MATERIAL_BYTES)
        );
        assert_eq!(pending.reservation_size(), ready.upload_size());
        assert_eq!(pending.samplers, ready.samplers);
        let mut materials = super::super::Materials::default();
        let handle = materials.create_resident_pbr(pending);
        assert!(materials.dirty.is_empty());
        materials.update_resident_pbr(handle, ready).unwrap();
        assert!(materials.dirty.contains(&handle));
    }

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
