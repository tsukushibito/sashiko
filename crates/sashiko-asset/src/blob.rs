use crate::invalid;
use std::io;

pub(super) const MESH: &[u8] = b"RMESH001";
pub(super) const MESH_UV1: &[u8] = b"RMESH002";
pub(super) const IMAGE: &[u8] = b"RIMAG001";

fn word(bytes: &mut &[u8]) -> io::Result<u32> {
    let value = bytes
        .split_off(..4)
        .ok_or_else(|| invalid("truncated asset header"))?;
    Ok(u32::from_le_bytes(value.try_into().unwrap()))
}

/// Model-local attributes. UV1 is independent of the lightmap stream.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
    pub uv1: Option<[f32; 2]>,
}

impl MeshVertex {
    fn components(self) -> impl Iterator<Item = f32> {
        self.position
            .into_iter()
            .chain(self.normal)
            .chain(self.tangent)
            .chain(self.uv)
            .chain(self.uv1.into_iter().flatten())
    }

    fn decode(record: &[u8]) -> Self {
        let mut values = record
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&v| f32::from_le_bytes(v));
        let mut next = |_| values.next().expect("checked vertex record");
        Self {
            position: std::array::from_fn(&mut next),
            normal: std::array::from_fn(&mut next),
            tangent: std::array::from_fn(&mut next),
            uv: std::array::from_fn(&mut next),
            uv1: (record.len() == 56).then(|| std::array::from_fn(next)),
        }
    }
}

/// All vertices of a mesh have the same material coordinate sets.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshBlob {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

impl MeshBlob {
    fn check(&self) -> io::Result<()> {
        if self.vertices.is_empty()
            || self.indices.is_empty()
            || !self.indices.len().is_multiple_of(3)
            || self
                .indices
                .iter()
                .any(|&i| i as usize >= self.vertices.len())
        {
            return Err(invalid("invalid triangle mesh indices"));
        }
        if self
            .vertices
            .iter()
            .any(|v| v.uv1.is_some() != self.vertices[0].uv1.is_some())
        {
            return Err(invalid("inconsistent UV1 attributes"));
        }
        if !self
            .vertices
            .iter()
            .copied()
            .flat_map(MeshVertex::components)
            .all(f32::is_finite)
        {
            return Err(invalid("nonfinite mesh attribute"));
        }
        Ok(())
    }
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.check()?;
        let mut out = if self.vertices[0].uv1.is_some() {
            MESH_UV1
        } else {
            MESH
        }
        .to_vec();
        out.extend(
            u32::try_from(self.vertices.len())
                .map_err(invalid)?
                .to_le_bytes(),
        );
        out.extend(
            u32::try_from(self.indices.len())
                .map_err(invalid)?
                .to_le_bytes(),
        );
        out.extend(
            self.vertices
                .iter()
                .copied()
                .flat_map(MeshVertex::components)
                .flat_map(f32::to_le_bytes),
        );
        out.extend(self.indices.iter().flat_map(|v| v.to_le_bytes()));
        Ok(out)
    }
    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        let (mut payload, stride) = if let Some(data) = bytes.strip_prefix(MESH_UV1) {
            (data, 56u64)
        } else {
            (
                bytes
                    .strip_prefix(MESH)
                    .ok_or_else(|| invalid("unknown mesh format"))?,
                48,
            )
        };
        let nv = u64::from(word(&mut payload)?);
        let ni = u64::from(word(&mut payload)?);
        if payload.len() as u64 != nv * stride + ni * 4 {
            return Err(invalid("mesh size mismatch"));
        }
        let (vertices, indices) = payload.split_at((nv * stride) as usize);
        let mesh = Self {
            vertices: vertices
                .chunks_exact(stride as usize)
                .map(MeshVertex::decode)
                .collect(),
            indices: indices
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&v| u32::from_le_bytes(v))
                .collect(),
        };
        mesh.check()?;
        Ok(mesh)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u32)]
pub enum ImageBlobFormat {
    Rgba8 = 0,
    Rgba8Srgb = 1,
    Bc5 = 2,
    Bc1 = 3,
    Bc1Srgb = 4,
    Bc3 = 5,
    Bc3Srgb = 6,
}

impl ImageBlobFormat {
    pub fn is_srgb(self) -> bool {
        matches!(self, Self::Rgba8Srgb | Self::Bc1Srgb | Self::Bc3Srgb)
    }

    pub fn level_bytes(self, width: u32, height: u32) -> Option<u64> {
        let (w, h, bytes) = match self {
            Self::Bc1 | Self::Bc1Srgb => (width.div_ceil(4), height.div_ceil(4), 8),
            Self::Bc3 | Self::Bc3Srgb | Self::Bc5 => (width.div_ceil(4), height.div_ceil(4), 16),
            Self::Rgba8 | Self::Rgba8Srgb => (width, height, 4),
        };
        (u64::from(w) * u64::from(h)).checked_mul(bytes)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageBlob {
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    pub format: ImageBlobFormat,
    /// Tightly packed levels in the stored format, largest first.
    pub pixels: Vec<u8>,
}

fn check_image(
    width: u32,
    height: u32,
    levels: u32,
    format: ImageBlobFormat,
    size: usize,
) -> io::Result<()> {
    if width == 0 || height == 0 || levels == 0 || levels > width.max(height).ilog2() + 1 {
        return Err(invalid("invalid image extent or mip count"));
    }
    let mut expected = 0_u64;
    for mip in 0..levels {
        expected = format
            .level_bytes((width >> mip).max(1), (height >> mip).max(1))
            .and_then(|n| expected.checked_add(n))
            .ok_or_else(|| invalid("image size overflow"))?;
    }
    if expected != size as u64 {
        return Err(invalid("incorrect image payload size"));
    }
    Ok(())
}

impl ImageBlob {
    /// Check mip count, extent, format and exact length for a raw mip chain.
    pub fn validate(&self) -> io::Result<()> {
        check_image(
            self.width,
            self.height,
            self.mip_levels,
            self.format,
            self.pixels.len(),
        )
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let mut out = IMAGE.to_vec();
        for v in [self.width, self.height, self.mip_levels, self.format as u32] {
            out.extend(v.to_le_bytes());
        }
        out.extend_from_slice(&self.pixels);
        Ok(out)
    }
    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        let mut data = bytes
            .strip_prefix(IMAGE)
            .ok_or_else(|| invalid("unknown image format"))?;
        let width = word(&mut data)?;
        let height = word(&mut data)?;
        let mip_levels = word(&mut data)?;
        let format = match word(&mut data)? {
            0 => ImageBlobFormat::Rgba8,
            1 => ImageBlobFormat::Rgba8Srgb,
            2 => ImageBlobFormat::Bc5,
            3 => ImageBlobFormat::Bc1,
            4 => ImageBlobFormat::Bc1Srgb,
            5 => ImageBlobFormat::Bc3,
            6 => ImageBlobFormat::Bc3Srgb,
            _ => return Err(invalid("unsupported image format")),
        };
        check_image(width, height, mip_levels, format, data.len())?;
        Ok(Self {
            width,
            height,
            mip_levels,
            format,
            pixels: data.to_vec(),
        })
    }
}
