use crate::{Result, reject};
use serde::{Deserialize, Serialize};

pub type Rgb = [f32; 3];

/// Frequency of a named, mutable value. Static values and pixel expressions
/// have distinct types so that folding cannot erase a mutable default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Material,
    Instance,
    Frame,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Factor<T> {
    Value(T),
    Fixed {
        fixed: T,
    },
    Parameter {
        parameter: String,
        scope: Scope,
        default: T,
    },
}
impl<T: Copy> Factor<T> {
    pub fn value(&self) -> T {
        match *self {
            Self::Value(v) | Self::Fixed { fixed: v } | Self::Parameter { default: v, .. } => v,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Address {
    #[default]
    Repeat,
    Mirror,
    Clamp,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    Nearest,
    #[default]
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sampler {
    pub u: Address,
    pub v: Address,
    pub mag: Filter,
    pub min: Filter,
    /// None restricts sampling to the base level.
    pub mip: Option<Filter>,
}
impl Default for Sampler {
    fn default() -> Self {
        Self {
            u: Address::Repeat,
            v: Address::Repeat,
            mag: Filter::Linear,
            min: Filter::Linear,
            mip: Some(Filter::Linear),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Uv {
    /// Material coordinates. The baked lightmap has its own coordinate stream.
    pub set: u8,
    pub offset: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
}
impl Default for Uv {
    fn default() -> Self {
        Self {
            set: 0,
            offset: [0.; 2],
            scale: [1.; 2],
            rotation: 0.,
        }
    }
}

impl Uv {
    /// Rows of the affine glTF UV transform, including negative tiling.
    pub fn rows(self) -> [[f32; 3]; 2] {
        let (s, c) = self.rotation.sin_cos();
        [
            [c * self.scale[0], -s * self.scale[1], self.offset[0]],
            [s * self.scale[0], c * self.scale[1], self.offset[1]],
        ]
    }
    pub fn apply(self, uv: [f32; 2]) -> [f32; 2] {
        Self::apply_rows(self.rows(), uv)
    }
    pub(crate) fn apply_rows(rows: [[f32; 3]; 2], [u, v]: [f32; 2]) -> [f32; 2] {
        rows.map(|[x, y, b]| x * u + y * v + b)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texture {
    pub image: String,
    #[serde(default)]
    pub uv: Uv,
    #[serde(default)]
    pub sampler: Sampler,
}
pub fn texture(image: impl Into<String>) -> Texture {
    Texture {
        image: image.into(),
        uv: Uv::default(),
        sampler: Sampler::default(),
    }
}
impl Texture {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.image.trim().is_empty()
            || self.uv.set > 1
            || !self.uv.rows().into_iter().flatten().all(f32::is_finite)
        {
            return reject(format!("invalid image/UV for {:?}", self.image));
        }
        Ok(())
    }

    /// RGB modulated by a value stored in the instance arguments.
    pub fn color(self, factor: Rgb) -> Color {
        Input::Map {
            texture: self,
            channel: Channel::R,
            factor: Factor::Value(factor),
        }
    }

    /// A sampled channel modulated by a value in the instance arguments.
    pub fn scaled(self, channel: Channel, factor: f32) -> Scalar {
        Input::Map {
            texture: self,
            channel,
            factor: Factor::Value(factor),
        }
    }

    pub fn channel(self, channel: Channel) -> Scalar {
        Scalar::Map {
            texture: self,
            channel,
            factor: Factor::Fixed { fixed: 1. },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    #[default]
    R,
    G,
    B,
    A,
}

/// A typed input is a scalar or RGB factor, optionally modulated by a map.
/// For RGB, the sampled value is always RGB. Alpha has a separate scalar port.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Input<T> {
    Factor(Factor<T>),
    Map {
        texture: Texture,
        #[serde(default)]
        channel: Channel,
        factor: Factor<T>,
    },
}

pub type Scalar = Input<f32>;
pub type Color = Input<Rgb>;

impl<T> From<T> for Input<T> {
    fn from(v: T) -> Self {
        Self::Factor(Factor::Value(v))
    }
}
impl From<Texture> for Color {
    fn from(texture: Texture) -> Self {
        Self::Map {
            texture,
            channel: Channel::R,
            factor: Factor::Fixed { fixed: [1.; 3] },
        }
    }
}
impl<T: Default + PartialEq> Input<T> {
    /// True only when the factor is fixed to zero for all instances.
    pub fn is_fixed_zero(&self) -> bool {
        matches!(self.factor(), Factor::Fixed { fixed } if *fixed == T::default())
    }
}

impl<T> Input<T> {
    pub fn fixed(fixed: T) -> Self {
        Self::Factor(Factor::Fixed { fixed })
    }
    pub fn parameter(name: impl Into<String>, scope: Scope, default: T) -> Self {
        Self::Factor(Factor::Parameter {
            parameter: name.into(),
            scope,
            default,
        })
    }

    pub fn factor(&self) -> &Factor<T> {
        match self {
            Self::Factor(factor) | Self::Map { factor, .. } => factor,
        }
    }
    pub fn map(&self) -> Option<&Texture> {
        match self {
            Self::Factor(_) => None,
            Self::Map { texture, .. } => Some(texture),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u32)]
pub enum NormalEncoding {
    #[default]
    Xyz,
    Xy,
    XyDirectX,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NormalMap {
    pub texture: Texture,
    #[serde(default)]
    pub encoding: NormalEncoding,
    #[serde(default = "unit")]
    pub scale: Factor<f32>,
}
fn unit() -> Factor<f32> {
    Factor::Fixed { fixed: 1. }
}
impl From<Texture> for NormalMap {
    fn from(texture: Texture) -> Self {
        Self {
            texture,
            encoding: NormalEncoding::Xyz,
            scale: unit(),
        }
    }
}
