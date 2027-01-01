use super::{ImageRole, Result};
use crate::texture::{ImageRecipe, TexturePolicy};
use sashiko_asset::{BlobRef, MaterialBlob, MaterialSlot, ObjectStore};
use sashiko_material::{self as ir, Channel, Factor, Input, Layer, Texture};
use serde::Deserialize;
mod ports;
use ports::{Info, Ports};

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Inputs {
    pbr_metallic_roughness: Pbr,
    normal_texture: Option<Info>,
    occlusion_texture: Option<Info>,
    emissive_texture: Option<Info>,
    extensions: Extensions,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pbr {
    base_color_texture: Option<Info>,
    metallic_roughness_texture: Option<Info>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Extensions {
    #[serde(rename = "KHR_materials_ior")]
    ior: Ior,
    #[serde(rename = "KHR_materials_specular")]
    specular: Specular,
    #[serde(rename = "KHR_materials_sheen")]
    sheen: Option<Sheen>,
    #[serde(rename = "KHR_materials_clearcoat")]
    clearcoat: Option<Clearcoat>,
}
#[derive(Default, Deserialize)]
struct Ior {
    ior: Option<f32>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Specular {
    specular_factor: Option<f32>,
    specular_color_factor: Option<[f32; 3]>,
    specular_texture: Option<Info>,
    specular_color_texture: Option<Info>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Sheen {
    sheen_color_factor: [f32; 3],
    sheen_roughness_factor: f32,
    sheen_color_texture: Option<Info>,
    sheen_roughness_texture: Option<Info>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Clearcoat {
    clearcoat_factor: f32,
    clearcoat_roughness_factor: f32,
    clearcoat_texture: Option<Info>,
    clearcoat_roughness_texture: Option<Info>,
    clearcoat_normal_texture: Option<Info>,
}

fn port<T>(value: T, map: Option<Texture>, channel: Channel) -> Input<T> {
    if let Some(texture) = map {
        Input::Map {
            texture,
            channel,
            factor: Factor::Value(value),
        }
    } else {
        value.into()
    }
}

pub(super) struct SourceMaterial {
    pub(super) blob: MaterialBlob,
    pub(super) images: Vec<(usize, ImageRecipe)>,
    pub(super) uv1: bool,
    pub(super) sets: [u32; 2],
    pub(super) tangent_uv1: bool,
}

impl SourceMaterial {
    pub(super) fn authored(
        path: &std::path::Path,
        policy: &TexturePolicy,
        first: usize,
        extra: &mut Vec<Option<Vec<u8>>>,
        loaded: &mut std::collections::HashMap<std::path::PathBuf, usize>,
    ) -> Result<Self> {
        let path = path.canonicalize()?;
        let root = path.parent().ok_or("missing material directory")?;
        let data = std::fs::read(&path)?;
        let blob = crate::material::plan(ir::MaterialGraph::from_json(
            data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data),
        )?)?;
        let t = blob.template();
        let mut images = Vec::with_capacity(t.maps().len());
        for binding in t.maps() {
            let name = &binding.texture.image;
            let file = root
                .join(super::decode_uri(name)?)
                .canonicalize()
                .map_err(|e| format!("image {name}: {e}"))?;
            if !file.starts_with(root) {
                return Err("material image escapes material directory".into());
            }
            let image = match loaded.entry(file) {
                std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let id = first + extra.len();
                    extra.push(Some(std::fs::read(e.key())?));
                    *e.insert(id)
                }
            };
            images.push((
                image,
                policy.authored(name, binding.kind, binding.needs_normal_z)?,
            ));
        }
        Ok(Self::new(blob, images))
    }

    fn new(blob: MaterialBlob, images: Vec<(usize, ImageRecipe)>) -> Self {
        let t = blob.template();
        let uv1 = t.uses_uv1();
        let tangent_uv1 = t.normal_uv_set() == Some(1);
        Self {
            blob,
            images,
            uv1,
            sets: [0, 1],
            tangent_uv1,
        }
    }
    pub(super) fn read(
        document: &gltf::Document,
        source: gltf::Material<'_>,
        policy: &TexturePolicy,
        model: &std::path::Path,
        notes: &mut Vec<String>,
    ) -> Result<Self> {
        let raw: Inputs = if let Some(i) = source.index() {
            serde_json::from_value(serde_json::to_value(&document.as_json().materials[i])?)?
        } else {
            Inputs::default()
        };
        let mut ports = Ports {
            document,
            policy,
            model,
            images: Vec::new(),
            sets: [None; 2],
            omitted: Default::default(),
        };
        let pbr = source.pbr_metallic_roughness();
        let [r, g, b, a] = pbr.base_color_factor();
        let base = ports.map(
            raw.pbr_metallic_roughness.base_color_texture,
            MaterialSlot::BaseColor,
        )?;
        let mr = ports.map(
            raw.pbr_metallic_roughness.metallic_roughness_texture,
            MaterialSlot::Orm,
        )?;
        let emission = source.emissive_factor();
        let strength = source.emissive_strength().unwrap_or(1.);
        if emission.iter().any(|v| !(0.0..=1.0).contains(v))
            || !strength.is_finite()
            || strength < 0.
        {
            return Err("invalid emissive factor or strength".into());
        }
        let mut m = ir::Material {
            base_color: port([r, g, b], base.clone(), Channel::R),
            metallic: port(pbr.metallic_factor(), mr.clone(), Channel::B),
            roughness: port(pbr.roughness_factor(), mr, Channel::G),
            normal: ports.normal(raw.normal_texture)?,
            emission_nits: port(
                emission.map(|c| c * strength),
                ports.map(raw.emissive_texture, MaterialSlot::Emissive)?,
                Channel::R,
            ),
            ..Default::default()
        };
        policy.diffuse.apply(model, source.index(), &mut m);
        if let Some(map) = ports.map(raw.occlusion_texture, MaterialSlot::Orm)? {
            m.ao = map.channel(Channel::R);
            m.ao_strength = source
                .occlusion_texture()
                .ok_or("missing occlusion source")?
                .strength()
                .into();
        }
        if let Some(ior) = raw.extensions.ior.ior {
            m.ior = ior.into()
        }
        let spec = raw.extensions.specular;
        if spec.specular_factor.is_some() || spec.specular_texture.is_some() {
            m.specular = port(
                spec.specular_factor.unwrap_or(1.),
                ports.map(spec.specular_texture, MaterialSlot::Orm)?,
                Channel::A,
            );
        }
        if spec.specular_color_factor.is_some() || spec.specular_color_texture.is_some() {
            m.specular_color = port(
                spec.specular_color_factor.unwrap_or([1.; 3]),
                ports.map(spec.specular_color_texture, MaterialSlot::BaseColor)?,
                Channel::R,
            );
        }
        let mut graph = ir::MaterialGraph::from(m);
        graph.coverage = ir::Coverage {
            opacity: port(a, base, Channel::A),
            mode: match source.alpha_mode() {
                gltf::material::AlphaMode::Opaque => ir::AlphaMode::Opaque,
                gltf::material::AlphaMode::Mask => ir::AlphaMode::Mask,
                gltf::material::AlphaMode::Blend => ir::AlphaMode::Blend,
            },
            cutoff: source.alpha_cutoff().unwrap_or(0.5),
            double_sided: source.double_sided(),
        };
        if let Some(s) = raw.extensions.sheen {
            let color = ports.map(s.sheen_color_texture, MaterialSlot::BaseColor)?;
            let rough = ports.map(s.sheen_roughness_texture, MaterialSlot::Orm)?;
            if s.sheen_color_factor != [0.; 3] {
                graph = graph.layer(Layer::Sheen(ir::Sheen {
                    color: port(s.sheen_color_factor, color, Channel::R),
                    roughness: port(s.sheen_roughness_factor, rough, Channel::A),
                }));
            } else if !(0.0..=1.0).contains(&s.sheen_roughness_factor) {
                return Err("invalid sheen roughness".into());
            }
        }
        if let Some(c) = raw.extensions.clearcoat {
            let weight = ports.map(c.clearcoat_texture, MaterialSlot::Orm)?;
            let rough = ports.map(c.clearcoat_roughness_texture, MaterialSlot::Orm)?;
            let normal = ports.normal(c.clearcoat_normal_texture)?;
            if c.clearcoat_factor != 0. {
                graph = graph.layer(Layer::Coat(ir::Coat {
                    weight: port(c.clearcoat_factor, weight, Channel::R),
                    roughness: port(c.clearcoat_roughness_factor, rough, Channel::G),
                    normal,
                }));
            } else if !(0.0..=1.0).contains(&c.clearcoat_roughness_factor) {
                return Err("invalid clearcoat roughness".into());
            }
        }
        let blob = crate::material::plan(graph)?;
        let t = blob.template();
        let images = t
            .maps()
            .iter()
            .map(|m| {
                let index = m.texture.image.parse::<usize>()?;
                Ok(ports.images[index])
            })
            .collect::<Result<Vec<_>>>()?;
        let mut material = Self::new(blob, images);
        for (i, set) in ports.sets.into_iter().enumerate() {
            if let Some(source) = set {
                material.sets[i] = source;
            }
        }
        for set in ports.omitted {
            let name = source
                .name()
                .map(str::to_owned)
                .unwrap_or_else(|| source.index().unwrap_or_default().to_string());
            notes.push(format!(
                "Used zero UVs for TEXCOORD_{set} beyond two sets on material {name}."
            ));
        }
        Ok(material)
    }

    // Imported glTF shares the base texture between RGB and coverage. The
    // tree capture bakes these coordinates into its single-UV vertex format.
    pub(super) fn base_uv(&self) -> ir::Uv {
        self.blob
            .graph()
            .coverage
            .opacity
            .map()
            .map(|texture| texture.uv)
            .unwrap_or_default()
    }

    pub(super) fn missing_uvs(
        &self,
        primitive: &gltf::Primitive<'_>,
    ) -> std::collections::BTreeSet<u32> {
        self.blob
            .template()
            .maps()
            .iter()
            .map(|m| self.sets[usize::from(m.texture.uv.set)])
            .filter(|&set| primitive.get(&gltf::Semantic::TexCoords(set)).is_none())
            .collect()
    }

    pub(super) fn geometry_key(&self) -> [u8; 2] {
        [self.uv1.into(), self.tangent_uv1.into()]
    }
    pub(super) fn needs_pixels(&self) -> bool {
        self.blob.lods().report().decision == ir::LodDecision::MissingSamples
    }

    pub(super) fn inputs(&self, images: &[BlobRef]) -> Result<Vec<u8>> {
        let mut data = self.blob.encode()?;
        if self.needs_pixels() {
            // Only a sampled LOD decision depends on the final texture bytes.
            serde_json::to_writer(&mut data, images)?;
        }
        Ok(data)
    }

    pub(super) fn cook(&self, directory: &std::path::Path, images: &[BlobRef]) -> Result<Vec<u8>> {
        if !self.needs_pixels() {
            return Ok(self.blob.encode()?);
        }
        let full = self.blob.template();
        if full.maps().len() != images.len() {
            return Err("material LOD binding count mismatch".into());
        }
        let store = ObjectStore::new(directory);
        let mut maps = Vec::with_capacity(images.len());
        for (binding, image) in full.maps().iter().zip(images) {
            let bytes = store.load(image)?;
            maps.push(crate::material::sampled_mip(bytes.image()?, binding)?);
        }
        Ok(crate::material::assess(self.blob.graph(), &maps)?.encode()?)
    }
}

// Reassess after all edits, using the full graph embedded in the published material.
pub(crate) fn refresh(
    id: sashiko_asset::AssetId,
    part: &mut sashiko_asset::Primitive,
    cache: &mut crate::cache::Cache<'_>,
) -> Result<()> {
    let root = cache.output();
    let bytes = ObjectStore::new(root).load(&part.material)?;
    let graph = MaterialBlob::decode(&bytes)?.graph().clone();
    let material = SourceMaterial::new(crate::material::plan(graph)?, Vec::new());
    part.material = cache.convert(id, "material", "", &material.inputs(&part.images)?, || {
        material.cook(root, &part.images)
    })?;
    Ok(())
}
