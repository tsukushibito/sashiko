//! Checked byte layouts shared by geometry, palettes and animation.
use super::Result;
use gltf::{
    Accessor,
    accessor::{DataType, Dimensions},
    buffer::View,
};
use sha2::{Digest, Sha256};

struct Rows<'a> {
    bytes: &'a [u8],
    stride: usize,
    size: usize,
}
impl<'a> Rows<'a> {
    fn new(
        buffers: &'a [Vec<u8>],
        view: View<'_>,
        offset: usize,
        count: usize,
        size: usize,
        packed: usize,
    ) -> Result<Self> {
        let stride = view.stride().unwrap_or(packed);
        let end = count
            .checked_sub(1)
            .and_then(|n| n.checked_mul(stride))
            .and_then(|n| n.checked_add(size))
            .and_then(|n| offset.checked_add(n))
            .ok_or("invalid accessor range")?;
        if stride < packed || end > view.length() {
            return Err("accessor exceeds its bufferView or has invalid stride".into());
        }
        let bytes = &super::view_bytes(&view, buffers)?[offset..end];
        Ok(Self {
            bytes,
            stride,
            size,
        })
    }
    fn get(&self, i: usize) -> &[u8] {
        let start = i * self.stride;
        &self.bytes[start..start + self.size]
    }
}
fn unsigned(b: &[u8]) -> u32 {
    match b {
        [a] => u32::from(*a),
        [a, b] => u16::from_le_bytes([*a, *b]).into(),
        _ => u32::from_le_bytes(b.try_into().unwrap()),
    }
}
fn component(b: &[u8], ty: DataType, normalized: bool) -> f64 {
    use DataType::*;
    let (n, max) = match ty {
        F32 => return f32::from_le_bytes(b.try_into().unwrap()).into(),
        I8 => (b[0] as i8 as f64, 127.),
        I16 => (i16::from_le_bytes(b.try_into().unwrap()) as f64, 32767.),
        U8 => (unsigned(b) as f64, 255.),
        U16 => (unsigned(b) as f64, 65535.),
        U32 => (unsigned(b) as f64, u32::MAX as f64),
    };
    if normalized { (n / max).max(-1.) } else { n }
}

pub(super) struct Reader<'a> {
    base: Option<Rows<'a>>,
    sparse: Option<(Rows<'a>, Rows<'a>, usize)>,
    count: usize,
    ty: DataType,
    dims: Dimensions,
    normalized: bool,
    rows: usize,
    column: usize,
}

impl<'a> Reader<'a> {
    pub fn new(a: Accessor<'_>, buffers: &'a [Vec<u8>]) -> Result<Self> {
        let count = a.count();
        let ty = a.data_type();
        let dims = a.dimensions();
        let columns = match dims {
            Dimensions::Mat2 => 2,
            Dimensions::Mat3 => 3,
            Dimensions::Mat4 => 4,
            _ => 1,
        };
        let rows = dims.multiplicity() / columns;
        let width = ty.size() * rows;
        // Matrix columns start on four-byte boundaries. Final padding may be absent.
        let column = if columns == 1 {
            width
        } else {
            width.next_multiple_of(4)
        };
        let size = column * (columns - 1) + width;
        let packed = column * columns;
        if count == 0 || count > u32::MAX as usize || (a.view().is_none() && a.offset() != 0) {
            return Err("invalid accessor count or offset".into());
        }
        let base = a
            .view()
            .map(|v| Rows::new(buffers, v, a.offset(), count, size, packed))
            .transpose()?;
        let sparse = if let Some(s) = a.sparse() {
            let i = s.indices();
            let v = s.values();
            let n = s.count();
            if n > count {
                return Err("invalid sparse accessor count".into());
            }
            let len = i.index_type().size();
            let indices = Rows::new(buffers, i.view(), i.offset(), n, len, len)?;
            let values = Rows::new(buffers, v.view(), v.offset(), n, size, packed)?;
            let mut last = None;
            for j in 0..n {
                let index = unsigned(indices.get(j)) as usize;
                if index >= count || last.is_some_and(|l| index <= l) {
                    return Err(
                        "sparse indices must increase strictly within accessor range".into(),
                    );
                }
                last = Some(index);
            }
            Some((indices, values, n))
        } else {
            None
        };
        Ok(Self {
            base,
            sparse,
            count,
            ty,
            dims,
            normalized: a.normalized(),
            rows,
            column,
        })
    }

    pub fn hash(&self, hash: &mut Sha256) {
        hash.update(self.ty.as_gl_enum().to_le_bytes());
        hash.update([
            self.normalized.into(),
            self.dims as u8,
            self.base.is_some().into(),
        ]);
        hash.update((self.count as u64).to_le_bytes());
        if let Some(base) = &self.base {
            for i in 0..self.count {
                hash.update(base.get(i));
            }
        }
        if let Some((indices, values, n)) = &self.sparse {
            hash.update((*n as u64).to_le_bytes());
            for i in 0..*n {
                hash.update(unsigned(indices.get(i)).to_le_bytes());
                hash.update(values.get(i));
            }
        } else {
            hash.update(0u64.to_le_bytes());
        }
    }

    pub fn read<const N: usize>(&self, dims: Dimensions) -> Result<Vec<[f64; N]>> {
        if self.dims != dims || dims.multiplicity() != N {
            return Err(format!("expected {dims:?}, got {:?}", self.dims).into());
        }
        let mut out = Vec::new();
        out.try_reserve_exact(self.count)?;
        let mut next = 0;
        for i in 0..self.count {
            let mut bytes = self.base.as_ref().map(|base| base.get(i));
            if let Some((indices, values, n)) = &self.sparse
                && next < *n
                && unsigned(indices.get(next)) as usize == i
            {
                bytes = Some(values.get(next));
                next += 1;
            }
            let value = bytes.map_or([0.; N], |b| {
                std::array::from_fn(|k| {
                    let width = self.ty.size();
                    let start = k / self.rows * self.column + k % self.rows * width;
                    component(&b[start..start + width], self.ty, self.normalized)
                })
            });
            if !value.iter().all(|v| v.is_finite()) {
                return Err("non-finite accessor value".into());
            }
            out.push(value);
        }
        Ok(out)
    }
}

pub(super) fn read<const N: usize>(
    a: Accessor<'_>,
    buffers: &[Vec<u8>],
    dims: Dimensions,
) -> Result<Vec<[f64; N]>> {
    Reader::new(a, buffers)?.read(dims)
}
