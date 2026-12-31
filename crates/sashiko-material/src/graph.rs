use crate::{Color, Factor, LodPolicy, MaterialTemplate, NormalMap, Result, Rgb, Scalar, reject};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u32)]
pub enum DiffuseModel {
    #[default]
    Lambert,
    Burley2012,
    Chan2018,
    Eon,
}

/// Coverage is shared by the entire surface, including the shadow and velocity passes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Coverage {
    pub mode: AlphaMode,
    pub opacity: Scalar,
    pub cutoff: f32,
    pub double_sided: bool,
}
impl Default for Coverage {
    fn default() -> Self {
        Self {
            mode: AlphaMode::Opaque,
            opacity: Scalar::fixed(1.),
            cutoff: 0.5,
            double_sided: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Material {
    pub base_color: Color,
    pub metallic: Scalar,
    pub roughness: Scalar,
    pub normal: Option<NormalMap>,
    pub detail_color: Option<Color>,
    pub detail_normal: Option<NormalMap>,
    pub detail_weight: Scalar,
    pub ior: Scalar,
    pub specular: Scalar,
    pub specular_color: Color,
    pub ao: Scalar,
    pub ao_strength: Scalar,
    pub emission_nits: Color,
    pub diffuse_model: DiffuseModel,
    pub diffuse_roughness: Option<Scalar>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            base_color: [1.; 3].into(),
            metallic: 0.0.into(),
            roughness: 1.0.into(),
            normal: None,
            detail_color: None,
            detail_normal: None,
            detail_weight: Scalar::fixed(1.),
            ior: Scalar::fixed(1.5),
            specular: Scalar::fixed(1.),
            specular_color: Color::fixed([1.; 3]),
            ao: Scalar::fixed(1.),
            ao_strength: Scalar::fixed(1.),
            emission_nits: Color::fixed([0.; 3]),
            diffuse_model: DiffuseModel::Lambert,
            diffuse_roughness: None,
        }
    }
}

impl Material {
    pub fn dielectric() -> Self {
        Self::default()
    }
    pub fn metal() -> Self {
        Self {
            metallic: 1.0.into(),
            ..Self::default()
        }
    }
    pub fn base_color(mut self, v: impl Into<Color>) -> Self {
        self.base_color = v.into();
        self
    }
    pub fn roughness(mut self, v: impl Into<Scalar>) -> Self {
        self.roughness = v.into();
        self
    }
    pub fn metallic(mut self, v: impl Into<Scalar>) -> Self {
        self.metallic = v.into();
        self
    }
    pub fn ior(mut self, v: impl Into<Scalar>) -> Self {
        self.ior = v.into();
        self
    }
    pub fn normal(mut self, v: impl Into<NormalMap>) -> Self {
        self.normal = Some(v.into());
        self
    }
    pub fn emission_nits(mut self, value: impl Into<Color>) -> Self {
        self.emission_nits = value.into();
        self
    }
    pub fn with_coverage(self, coverage: Coverage) -> MaterialGraph {
        MaterialGraph {
            coverage,
            ..self.into()
        }
    }
    pub fn coat(self, coat: Coat) -> MaterialGraph {
        MaterialGraph::from(self).layer(Layer::Coat(coat))
    }
    pub fn sheen(self, sheen: Sheen) -> MaterialGraph {
        MaterialGraph::from(self).layer(Layer::Sheen(sheen))
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Coat {
    pub weight: Scalar,
    pub roughness: Scalar,
    pub normal: Option<NormalMap>,
}
impl Default for Coat {
    fn default() -> Self {
        Self {
            weight: 1.0.into(),
            roughness: 0.0.into(),
            normal: None,
        }
    }
}
impl Coat {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn roughness(mut self, v: impl Into<Scalar>) -> Self {
        self.roughness = v.into();
        self
    }
    pub fn weight(mut self, v: impl Into<Scalar>) -> Self {
        self.weight = v.into();
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sheen {
    pub color: Color,
    pub roughness: Scalar,
}
impl Default for Sheen {
    fn default() -> Self {
        Self {
            color: [1.; 3].into(),
            roughness: 0.5.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum Layer {
    Coat(Coat),
    Sheen(Sheen),
    /// World-space projections onto this material. The atlas contains both
    /// the spatial index and PBR maps, see [`crate::decal`].
    Decals {
        atlas: String,
        /// Bit mask of receiver categories (1..=255).
        receiver: Factor<f32>,
        /// Inclusive range of numbered stamps and their opacity.
        /// Unnumbered projections are independent of the sequence.
        sequence: Factor<Rgb>,
    },
    /// Local visibility cone. RG is the tangent-space opening axis (XY),
    /// A is the cosine-weighted fraction of the open hemisphere.
    MicroVisibility {
        texture: crate::Texture,
    },
    /// Metre-scale dielectric triplanar projection over a sediment surface.
    /// UV0.x is weathering in 0..=1 and burial in 1..=2 (2 restores the
    /// entire base closure). UV0.y is local moisture, independent of rain.
    Mineral {
        color: String,
        relief: String,
        weather: String,
        period_m: f32,
        film: Scalar,
    },
    /// Five ground communities in a 3x2 atlas. UV0 is the site, UV1 the detail chart.
    GroundCover {
        color: String,
        relief: String,
        weights: String,
        extra: String,
        water: String,
        /// Existing substrate map with the same extent as one weight plane.
        /// Shared with the hybrid and compact variants.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hybrid_grid: Option<String>,
        /// With hybrid_grid, enables compact sites. Grid R holds biased
        /// bank wetness or a dry brightness correction. G holds total
        /// ground coverage. Tint alpha holds the brightness base.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        compact_tint: Option<String>,
        /// Opt in to linear substrate normal blending for the fully paged variant.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        linear_bed_normals: bool,
    },
    /// Static cover resolved from a shared, four-plane linear RGBA8 atlas.
    /// Surface water stays live. Compact sites omit the meadow footprint.
    GroundPages {
        pages: String,
        /// The substrate grid and tint replace the live site maps.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        compact_site: bool,
        /// Weight mask or substrate grid for hybrid and compact sites.
        weights: String,
        /// Color and relief inputs for direct shading. In this mode `extra`
        /// packs site detail, weights and optional meadow in adjacent planes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        near: Option<[String; 2]>,
        /// Interpolate substrate normals in tangent space before one world transform.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        linear_bed_normals: bool,
        extra: String,
        water: String,
    },
}

/// Edges always reference earlier nodes. Shared substrates need only one evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SurfaceId(pub usize);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Node {
    Surface {
        material: Box<Material>,
    },
    /// Linear combination of two complete optical responses.
    Mix {
        a: SurfaceId,
        b: SurfaceId,
        weight: Scalar,
    },
    /// Lerp substrate parameters before evaluating a single BSDF.
    Blend {
        a: SurfaceId,
        b: SurfaceId,
        weight: Scalar,
    },
    Layer {
        base: SurfaceId,
        layer: Layer,
    },
}
impl From<Material> for Node {
    fn from(m: Material) -> Self {
        Self::Surface {
            material: Box::new(m),
        }
    }
}

/// The same source representation is used by importers and authored .material.json assets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialGraph {
    pub version: u32,
    #[serde(default)]
    pub coverage: Coverage,
    #[serde(default, skip_serializing_if = "LodPolicy::is_auto")]
    pub lod: LodPolicy,
    pub nodes: Vec<Node>,
    pub output: SurfaceId,
}
impl From<Material> for MaterialGraph {
    fn from(m: Material) -> Self {
        Self {
            version: 1,
            coverage: Coverage::default(),
            lod: LodPolicy::Auto,
            nodes: vec![m.into()],
            output: SurfaceId(0),
        }
    }
}

enum GroundVariant {
    Paged,
    Hybrid,
    Compact,
}

impl MaterialGraph {
    /// Derive the streamed variant of a ground surface without duplicating
    /// the substrate graph. The atlas name uses the weights name with a `_pages` suffix.
    pub fn paged_ground(&self) -> Option<Self> {
        self.streamed_ground(GroundVariant::Paged)
    }

    /// Use prepacked static coverage, brightness and bank wetness.
    /// This variant has no live meadow or per-pixel source tile lookup.
    pub fn compact_ground(&self) -> Option<Self> {
        self.streamed_ground(GroundVariant::Compact)
    }

    /// Keep full-resolution material samples where a pixel covers very little ground.
    pub fn hybrid_ground(&self) -> Option<Self> {
        self.streamed_ground(GroundVariant::Hybrid)
    }

    fn streamed_ground(&self, variant: GroundVariant) -> Option<Self> {
        let hybrid = matches!(variant, GroundVariant::Hybrid);
        let compact_site = matches!(variant, GroundVariant::Compact);
        let Node::Layer {
            layer:
                Layer::GroundCover {
                    weights,
                    extra,
                    water,
                    color,
                    relief,
                    hybrid_grid,
                    compact_tint,
                    linear_bed_normals,
                },
            ..
        } = self.nodes.get(self.output.0)?
        else {
            return None;
        };
        let mut result = self.clone();
        if let Node::Layer { layer, .. } = &mut result.nodes[self.output.0] {
            *layer = Layer::GroundPages {
                pages: format!("{weights}_pages"),
                compact_site,
                weights: if hybrid || compact_site {
                    hybrid_grid.clone()?
                } else {
                    weights.clone()
                },
                near: hybrid.then(|| [color.clone(), relief.clone()]),
                linear_bed_normals: !hybrid && *linear_bed_normals,
                extra: if compact_site {
                    compact_tint.clone()?
                } else if hybrid {
                    format!("{extra}_packed")
                } else {
                    extra.clone()
                },
                water: water.clone(),
            };
        }
        Some(result)
    }

    pub fn with_lod(mut self, lod: LodPolicy) -> Self {
        self.lod = lod;
        self
    }
    pub fn push(&mut self, node: impl Into<Node>) -> SurfaceId {
        let id = SurfaceId(self.nodes.len());
        self.nodes.push(node.into());
        id
    }
    pub fn layer(mut self, layer: Layer) -> Self {
        self.output = self.push(Node::Layer {
            base: self.output,
            layer,
        });
        self
    }
    pub fn mix(mut self, other: Material, weight: impl Into<Scalar>) -> Self {
        let b = self.push(other);
        self.output = self.push(Node::Mix {
            a: self.output,
            b,
            weight: weight.into(),
        });
        self
    }
    /// Read the named procedural structures in an authoring document. A
    /// project can keep its target settings beside this shared material table.
    pub fn named_from_json(bytes: &[u8]) -> Result<std::collections::BTreeMap<String, Self>> {
        #[derive(Deserialize)]
        struct Library {
            materials: std::collections::BTreeMap<String, MaterialGraph>,
        }
        let library: Library =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))?;
        for (name, graph) in &library.materials {
            graph
                .validate()
                .map_err(|e| crate::MaterialError(format!("{name}: {e}")))?;
        }
        Ok(library.materials)
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        let graph: Self = serde_json::from_slice(bytes)?;
        graph.validate()?;
        Ok(graph)
    }
    pub fn to_json(&self) -> Result<Vec<u8>> {
        self.validate()?;
        Ok(serde_json::to_vec_pretty(self)?)
    }
    pub fn compile(&self) -> Result<MaterialTemplate> {
        self.compile_for_layout(false)
    }

    pub(crate) fn compile_for_layout(&self, keep_uv1: bool) -> Result<MaterialTemplate> {
        self.validate()?;
        MaterialTemplate::lower(self, keep_uv1)
    }

    fn validate(&self) -> Result<()> {
        if self.version != 1 {
            return reject(format!("unknown material graph version {}", self.version));
        }
        if self.output.0 >= self.nodes.len() {
            return reject("missing material graph output");
        }
        if !self.coverage.cutoff.is_finite() || self.coverage.cutoff < 0. {
            return reject("invalid alpha cutoff");
        }
        let mut substrate: Vec<Option<DiffuseModel>> = Vec::with_capacity(self.nodes.len());
        for (i, node) in self.nodes.iter().enumerate() {
            let check = |id: SurfaceId| {
                if id.0 < i {
                    Ok(())
                } else {
                    reject(format!(
                        "node {i} must reference earlier nodes, found {}",
                        id.0
                    ))
                }
            };
            let kind = match node {
                Node::Surface { material } => Some(material.diffuse_model),
                Node::Layer { base, layer } => {
                    check(*base)?;
                    let needs_paged_output = matches!(
                        layer,
                        Layer::GroundCover {
                            linear_bed_normals: true,
                            ..
                        } | Layer::GroundPages {
                            linear_bed_normals: true,
                            ..
                        } | Layer::GroundPages {
                            compact_site: true,
                            ..
                        }
                    );
                    let projected_output = matches!(&self.nodes[self.output.0],
                        Node::Layer { layer: Layer::Decals { .. }, base } if base.0 == i);
                    if needs_paged_output
                        && ((!projected_output && self.output.0 != i)
                            || substrate[base.0].is_none()
                            || matches!(layer, Layer::GroundPages { near: Some(_), .. }))
                    {
                        return reject(
                            "linear bed normals and compact sites require a fully paged output over surfaces and blends",
                        );
                    }
                    // A coat, sheen, visibility cone or BSDF mix has a separate direct
                    // response. Never flatten that response outside a projector.
                    if matches!(layer, Layer::Decals { .. })
                        && substrate[base.0].is_none()
                        && !matches!(
                            self.nodes[base.0],
                            Node::Layer {
                                layer: Layer::Mineral { .. }
                                    | Layer::GroundCover { .. }
                                    | Layer::GroundPages { .. },
                                ..
                            }
                        )
                    {
                        return reject("apply decals to the substrate before BSDF layers or mixes");
                    }
                    None
                }
                Node::Mix { a, b, .. } | Node::Blend { a, b, .. } => {
                    check(*a)?;
                    check(*b)?;
                    if matches!(node, Node::Blend { .. }) {
                        if substrate[a.0].is_none() || substrate[a.0] != substrate[b.0] {
                            return reject(format!(
                                "node {i}: Blend requires substrates with the same diffuse model"
                            ));
                        }
                        substrate[a.0]
                    } else {
                        None
                    }
                }
            };
            substrate.push(kind);
        }
        crate::lower::validate_inputs(self)?;
        if let LodPolicy::Manual { distant } = &self.lod {
            if matches!(distant.lod, LodPolicy::Manual { .. }) {
                return reject("a distant material cannot specify another manual LOD");
            }
            distant.validate()?;
            crate::lod::check_lod_pair(self, distant)?;
        }
        Ok(())
    }
}
