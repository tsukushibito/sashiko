//! Canonical, topologically sorted program. All references are produced here,
//! including those used by the native compiler. Never deserialize executable IR.
mod builder;
mod plan;
use crate::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::Arc;

use builder::Builder;
pub(crate) use builder::validate_inputs;

/// Bitwise identity of the code and uniform ABI, independent of material data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShaderKey(pub [u8; 32]);
impl std::fmt::Display for ShaderKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum SampleKind {
    Linear,
    Srgb,
    Normal,
}
#[derive(Clone, Debug, PartialEq)]
pub struct MapBinding {
    pub texture: Texture,
    pub kind: SampleKind,
    /// At least one use of this shared normal binding reads the blue channel.
    pub needs_normal_z: bool,
    /// First of two affine rows, each three consecutive floats.
    pub transform: Option<usize>,
}

impl MapBinding {
    /// Two rows of the inverse UV orientation, packed immediately after the
    /// affine rows only for transformed normal maps. The orientation is shared
    /// even when multiple ports use different scales or normal encodings.
    pub fn normal_frame(&self) -> Option<usize> {
        self.transform
            .filter(|_| self.kind == SampleKind::Normal)
            .map(|start| start + 6)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub scope: Scope,
    pub offset: usize,
    pub width: usize,
    bounds: [f32; 2],
}
impl Parameter {
    fn accepts(&self, values: &[f32]) -> bool {
        values.len() == self.width
            && values
                .iter()
                .all(|v| v.is_finite() && (self.bounds[0]..=self.bounds[1]).contains(v))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum ValueRef {
    Literal(Rgb),
    /// Float offset in the packed uniform, independent of native alignment.
    Uniform(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Value {
    pub factor: ValueRef,
    pub sample: Option<(usize, Channel)>,
}
impl Value {
    pub const ONE: Self = Self {
        factor: ValueRef::Literal([1.; 3]),
        sample: None,
    };
    pub const ZERO: Self = Self {
        factor: ValueRef::Literal([0.; 3]),
        sample: None,
    };
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Normal {
    pub map: usize,
    pub scale: ValueRef,
    pub encoding: NormalEncoding,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Substrate {
    pub base_color: Value,
    pub metallic: Value,
    pub roughness: Value,
    pub normal: Option<Normal>,
    pub detail_color: Option<Value>,
    pub detail_normal: Option<Normal>,
    pub detail_weight: Value,
    pub ior: Value,
    pub specular: Value,
    pub specular_color: Value,
    pub ao: Value,
    pub ao_strength: Value,
    pub emission_nits: Value,
    pub diffuse_model: DiffuseModel,
    pub diffuse_roughness: Option<Value>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Operation {
    Decals {
        base: usize,
        atlas: usize,
        receiver: ValueRef,
        sequence: ValueRef,
    },
    MicroVisibility {
        base: usize,
        map: usize,
    },
    Mineral {
        base: usize,
        color: usize,
        relief: usize,
        weather: usize,
        inverse_period: f32,
        film: Value,
    },
    GroundPages {
        base: usize,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        compact_site: bool,
        pages: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        near: Option<[usize; 2]>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        linear_bed_normals: bool,
        weights: usize,
        extra: usize,
        water: usize,
    },
    GroundCover {
        base: usize,
        color: usize,
        relief: usize,
        weights: usize,
        extra: usize,
        water: usize,
    },
    Surface(Box<Substrate>),
    Mix {
        a: usize,
        b: usize,
        weight: Value,
    },
    Blend {
        a: usize,
        b: usize,
        weight: Value,
    },
    Coat {
        base: usize,
        weight: Value,
        roughness: Value,
        normal: Option<Normal>,
    },
    Sheen {
        base: usize,
        color: Value,
        roughness: Value,
    },
}

/// Output coverage is evaluated before any shading-only sample. Its image and
/// value ranges are prefixes and can be bound alone by depth/velocity/shadow.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CoverageProgram {
    pub mode: AlphaMode,
    pub double_sided: bool,
    pub opacity: Value,
    pub cutoff: Value,
    pub maps: usize,
    pub floats: usize,
}

#[derive(Debug)]
struct Program {
    key: ShaderKey,
    vertex_uv1: bool,
    normal_uv: Option<u8>,
    coverage_key: ShaderKey,
    coverage: CoverageProgram,
    ops: Vec<Operation>,
    maps: Vec<MapBinding>,
    parameters: Vec<Parameter>,
    defaults: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct MaterialTemplate(Arc<Program>);
impl MaterialTemplate {
    pub(crate) fn lower(graph: &MaterialGraph, keep_uv1: bool) -> Result<Self> {
        let mut b = Builder::default();
        let coverage = b.coverage(&graph.coverage)?;
        let plan = plan::Plan::new(graph);
        let mut ops = Vec::with_capacity(plan.order.len());
        let mut indices = vec![0; graph.nodes.len()];
        for index in plan.order {
            let node = &graph.nodes[index];
            let input = |id: SurfaceId| indices[plan.alias[id.0]];
            let slots = (b.values.len(), b.maps.len());
            let op = b.op(node, input)?;
            // An operation referring to a newly assigned uniform offset or
            // map cannot equal an older one. Only shared inputs need a search.
            if slots == (b.values.len(), b.maps.len())
                && let Some(i) = ops.iter().position(|o| *o == op)
            {
                indices[index] = i;
                continue;
            }
            indices[index] = ops.len();
            ops.push(op);
        }
        // The output can only equal an earlier common expression when that
        // expression is itself the only remaining root.
        debug_assert_eq!(indices[plan.alias[graph.output.0]] + 1, ops.len());
        let maps: Vec<_> = b
            .maps
            .iter()
            .map(|m| (m.kind, m.texture.uv.set, m.transform))
            .collect();
        let bytes = serde_json::to_vec(&(1u32, coverage, &ops, &maps, b.values.len()))?;
        let visibility = serde_json::to_vec(&(1u32, coverage, &maps[..coverage.maps]))?;
        Ok(Self(Arc::new(Program {
            key: ShaderKey(Sha256::digest(bytes).into()),
            vertex_uv1: keep_uv1 || b.maps.iter().any(|m| m.texture.uv.set == 1),
            normal_uv: b.normal_uv,
            coverage_key: ShaderKey(Sha256::digest(visibility).into()),
            ops,
            coverage,
            maps: b.maps,
            parameters: b.parameters,
            defaults: b.values,
        })))
    }

    /// Shared payload and owned capacities. Count once per distinct program.
    /// This excludes the allocator's metadata and Arc reference counters.
    pub fn retained_bytes(&self) -> usize {
        let p = &self.0;
        size_of::<Program>()
            + p.ops.capacity() * size_of::<Operation>()
            + p.ops
                .iter()
                .filter(|op| matches!(op, Operation::Surface(_)))
                .count()
                * size_of::<Substrate>()
            + p.maps.capacity() * size_of::<MapBinding>()
            + p.maps
                .iter()
                .map(|m| m.texture.image.capacity())
                .sum::<usize>()
            + p.parameters.capacity() * size_of::<Parameter>()
            + p.parameters
                .iter()
                .map(|p| p.name.capacity())
                .sum::<usize>()
            + p.defaults.capacity() * size_of::<f32>()
    }
    pub fn shader_key(&self) -> ShaderKey {
        self.0.key
    }
    /// Independent of shading-only operations, arguments, and map bindings.
    pub fn coverage_key(&self) -> ShaderKey {
        self.0.coverage_key
    }
    /// True for handles sharing one compiled template, including its defaults.
    pub fn same_program(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub fn coverage(&self) -> CoverageProgram {
        self.0.coverage
    }
    pub fn operations(&self) -> &[Operation] {
        &self.0.ops
    }
    pub fn maps(&self) -> &[MapBinding] {
        &self.0.maps
    }
    /// The affine rows are immutable. Read the same precomputed coefficients
    /// as the GPU, including on every CPU visibility and transport ray.
    /// Transform UVs for the indexed binding in `maps()`.
    pub fn texture_coords(&self, index: usize, uv: [[f32; 2]; 2]) -> [f32; 2] {
        let binding = &self.maps()[index];
        let uv = uv[usize::from(binding.texture.uv.set)];
        let Some(offset) = binding.transform else {
            return uv;
        };
        let rows = self.defaults()[offset..].as_chunks::<3>().0;
        Uv::apply_rows([rows[0], rows[1]], uv)
    }
    pub fn parameters(&self) -> &[Parameter] {
        &self.0.parameters
    }
    pub fn defaults(&self) -> &[f32] {
        &self.0.defaults
    }
    /// The vertex stream must retain UV1 when any level needs it. Vertex
    /// stride affects raster pipelines but is independent of shader identity.
    pub fn requires_uv1_layout(&self) -> bool {
        self.0.vertex_uv1
    }
    /// UV set for generating the mesh's single tangent frame, if needed.
    pub fn normal_uv_set(&self) -> Option<u8> {
        self.0.normal_uv
    }
    /// Whether this shader reads the second set of texture coordinates.
    pub fn uses_uv1(&self) -> bool {
        self.maps().iter().any(|m| m.texture.uv.set == 1)
    }
    pub fn instantiate(&self) -> MaterialInstance {
        MaterialInstance {
            template: self.clone(),
            values: self.0.defaults.clone(),
        }
    }
}

/// Prepared parameter values. Successful writes never resize or recompile.
#[derive(Clone, Debug)]
pub struct MaterialInstance {
    template: MaterialTemplate,
    values: Vec<f32>,
}
impl MaterialInstance {
    pub fn template(&self) -> &MaterialTemplate {
        &self.template
    }
    pub fn values(&self) -> &[f32] {
        &self.values
    }
    /// Returns the affected float lanes. Identical writes return an empty range.
    pub fn set(
        &mut self,
        scope: Scope,
        name: &str,
        values: &[f32],
    ) -> Result<std::ops::Range<usize>> {
        let Some(p) = self
            .template
            .parameters()
            .iter()
            .find(|p| p.scope == scope && p.name == name)
        else {
            return reject(format!("no {scope:?} parameter {name}"));
        };
        if !p.accepts(values) {
            return reject(format!("invalid value for {name}"));
        }
        let range = p.offset..p.offset + p.width;
        if &self.values[range.clone()] == values {
            return Ok(0..0);
        }
        self.values[range.clone()].copy_from_slice(values);
        Ok(range)
    }
}
