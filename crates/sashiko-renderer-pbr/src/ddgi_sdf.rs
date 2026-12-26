//! Offline, bounded distance fields. The renderer never voxelizes at startup.
//! Grid offsets count 16-byte rows, except for the packed scalar index list.
use std::io::{self, ErrorKind::InvalidData};

pub type Triangle = [[f32; 3]; 3];
const MAGIC: u32 = u32::from_le_bytes(*b"SDF1");
const MAX_BYTES: usize = 1 << 30;
pub const MAX_FIELDS: usize = 64;
/// Tag on a cell's word offset. Its list starts with 4x4x4 packed ranges.
/// The 1 GiB field limit leaves the high bit free even at maximum capacity.
pub const SUBDIVIDED: u32 = 1 << 31;
pub const SUBCELLS: usize = 4 * 4 * 4;
fn invalid() -> io::Error {
    io::Error::new(InvalidData, "invalid DDGI distance field")
}
fn word(data: &[u8], index: usize) -> u32 {
    u32::from_le_bytes(data[index * 4..index * 4 + 4].try_into().unwrap())
}
fn append(data: &mut Vec<u8>, row: [u32; 4]) {
    data.extend_from_slice(row.map(u32::to_le_bytes).as_flattened());
}

/// Immutable, validated local geometry. One world-space grid for the static
/// scene and one separate local grid per independently moving rigid body.
pub struct SdfGrid {
    bytes: Vec<u8>,
    references: u32,
    vertices: u32,
    triangles: u32,
}
impl SdfGrid {
    /// Reference capacity for an otherwise empty world with this grid,
    /// including its material rows, pose and footer. The device range and
    /// combined size of multiple grids still apply at preparation.
    pub fn reference_capacity(cells: usize, triangles: usize) -> usize {
        let rows = 3 + (cells / 2 + 1) + 4 + 1;
        (MAX_BYTES / 16)
            .saturating_sub(rows)
            .saturating_sub(triangles.saturating_mul(5))
            * 4
    }

    /// Offline construction. Each offset starts a cell's conservative list of
    /// triangle IDs. The last cell ends at indices.len(). For a SUBDIVIDED
    /// cell each header word contains a relative start (low 16 bits) and
    /// exclusive end (high 16 bits), in x-fastest order, header included.
    pub fn encode(
        origin: [f32; 3],
        width: f32,
        dims: [u32; 3],
        cells: &[(f32, u32)],
        indices: &[u32],
        triangles: &[Triangle],
        closed: bool,
    ) -> io::Result<Self> {
        let mut bytes = Vec::new();
        let count = u32::try_from(triangles.len()).map_err(|_| invalid())?;
        let n = u32::try_from(indices.len()).map_err(|_| invalid())?;
        append(&mut bytes, [MAGIC, n, u32::from(closed), 0]);
        append(
            &mut bytes,
            [
                origin[0].to_bits(),
                origin[1].to_bits(),
                origin[2].to_bits(),
                width.to_bits(),
            ],
        );
        append(&mut bytes, [dims[0], dims[1], dims[2], count]);
        for &(distance, start) in cells {
            bytes.extend(distance.to_le_bytes());
            bytes.extend(start.to_le_bytes());
        }
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(n.to_le_bytes());
        bytes.resize(bytes.len().next_multiple_of(16), 0);
        for id in indices {
            bytes.extend(id.to_le_bytes());
        }
        bytes.resize(bytes.len().next_multiple_of(16), 0);
        for t in triangles {
            for p in t {
                append(
                    &mut bytes,
                    [p[0].to_bits(), p[1].to_bits(), p[2].to_bits(), 0],
                );
            }
        }
        Self::decode(bytes)
    }
    pub fn decode(bytes: Vec<u8>) -> io::Result<Self> {
        if bytes.len() < 64
            || bytes.len() > MAX_BYTES
            || word(&bytes, 0) != MAGIC
            || word(&bytes, 2) > 1
            || word(&bytes, 3) != 0
        {
            return Err(invalid());
        }
        let n = word(&bytes, 1) as usize;
        let width = f32::from_bits(word(&bytes, 7));
        let triangles = word(&bytes, 11);
        if !(1e-5..=1e5).contains(&width)
            || triangles == 0
            || triangles as usize > bytes.len() / 48
            || n > bytes.len() / 4
            || n == 0
        {
            return Err(invalid());
        }
        let mut count = 1usize;
        for axis in 0..3 {
            let length = word(&bytes, 8 + axis);
            if !(1..=4096).contains(&length) || !f32::from_bits(word(&bytes, 4 + axis)).is_finite()
            {
                return Err(invalid());
            }
            count = count
                .checked_mul(length as usize)
                .filter(|&v| v <= bytes.len() / 8)
                .ok_or_else(invalid)?;
        }
        let references = 3 + (count + 1).div_ceil(2);
        let vertices = references + n.div_ceil(4);
        if vertices + 3 * triangles as usize != bytes.len() / 16
            || !bytes.len().is_multiple_of(16)
            || word(&bytes, 13) & !SUBDIVIDED != 0
            || word(&bytes, 13 + count * 2) as usize != n
        {
            return Err(invalid());
        }
        for i in 0..count {
            let at = 12 + i * 2;
            let tagged = word(&bytes, at + 1);
            let start = (tagged & !SUBDIVIDED) as usize;
            let end = (word(&bytes, at + 3) & !SUBDIVIDED) as usize;
            if !f32::from_bits(word(&bytes, at)).is_finite() || start > end || end > n {
                return Err(invalid());
            }
            let base = references * 4 + start;
            let len = end - start;
            let mut first_id = 0;
            if tagged & SUBDIVIDED != 0 {
                if !(SUBCELLS..=u16::MAX as usize).contains(&len) {
                    return Err(invalid());
                }
                let mut cursor = SUBCELLS;
                for j in 0..SUBCELLS {
                    let range = word(&bytes, base + j);
                    let next = (range >> 16) as usize;
                    if (range & 0xffff) as usize != cursor || next < cursor {
                        return Err(invalid());
                    }
                    cursor = next;
                }
                if cursor != len {
                    return Err(invalid());
                }
                first_id = SUBCELLS;
            }
            if (first_id..len).any(|j| word(&bytes, base + j) >= triangles) {
                return Err(invalid());
            }
        }
        if (vertices * 4..bytes.len() / 4).any(|j| !f32::from_bits(word(&bytes, j)).is_finite()) {
            return Err(invalid());
        }
        Ok(Self {
            bytes,
            references: references as u32,
            vertices: vertices as u32,
            triangles,
        })
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn triangles(&self) -> impl ExactSizeIterator<Item = Triangle> + '_ {
        self.bytes[self.vertices as usize * 16..]
            .as_chunks::<48>()
            .0
            .iter()
            .map(|t| {
                std::array::from_fn(|v| std::array::from_fn(|a| f32::from_bits(word(t, v * 4 + a))))
            })
    }
}

/// Columns of an orthonormal local-to-world rotation and a world translation.
#[derive(Clone, Copy, Debug)]
pub struct SdfPose {
    pub axes: [[f32; 3]; 3],
    pub translation: [f32; 3],
}
impl SdfPose {
    pub const IDENTITY: Self = Self {
        axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        translation: [0.; 3],
    };
    /// Three world-to-local rows. Zero rows explicitly remove an instance.
    pub fn encode(pose: Option<Self>) -> io::Result<[u8; 48]> {
        let mut output = [0; 48];
        if let Some(Self { axes, translation }) = pose {
            let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let [a, b, c] = axes;
            if dot(
                a,
                [
                    b[1] * c[2] - b[2] * c[1],
                    b[2] * c[0] - b[0] * c[2],
                    b[0] * c[1] - b[1] * c[0],
                ],
            ) < 0.
            {
                return Err(invalid());
            }
            for (i, &axis) in axes.iter().enumerate() {
                for (j, &other) in axes.iter().enumerate() {
                    let delta = (dot(axis, other) - f32::from(i == j)).abs();
                    if !delta.is_finite() || delta > 1e-5 {
                        return Err(invalid());
                    }
                }
                let w = -dot(axis, translation);
                if !w.is_finite() {
                    return Err(invalid());
                }
                output[i * 16..i * 16 + 16].copy_from_slice(
                    [axis[0], axis[1], axis[2], w]
                        .map(f32::to_le_bytes)
                        .as_flattened(),
                );
            }
        }
        Ok(output)
    }
}

/// Single SSBO. Its prefix matches the hardware path's material records.
/// One 48-byte pose upload suffices to move or remove a rigid instance.
pub struct SdfWorld {
    bytes: Vec<u8>,
    count: usize,
    triangles: usize,
}
impl SdfWorld {
    pub fn new(grids: &[&SdfGrid], materials: &[u8]) -> io::Result<Self> {
        if grids.is_empty() || grids.len() > MAX_FIELDS {
            return Err(invalid());
        }
        let mut size = 16 + grids.len() * 64;
        let mut triangles = 0usize;
        for grid in grids {
            size = size
                .checked_add(grid.bytes.len())
                .filter(|&n| n <= MAX_BYTES)
                .ok_or_else(invalid)?;
            triangles += grid.triangles as usize;
        }
        if materials.len() != triangles * 32 || size + materials.len() > MAX_BYTES {
            return Err(invalid());
        }
        for record in materials.as_chunks::<32>().0 {
            let data = std::array::from_fn::<_, 8, _>(|i| f32::from_bits(word(record, i)));
            let [x, y, z, tag, ..] = data;
            if data.iter().any(|v| !v.is_finite())
                || (x * x + y * y + z * z - 1.).abs() >= 0.001
                || (tag != 0. && !(1.0..=2.0).contains(&tag))
                || data[4..].iter().any(|v| !(0.0..=1.0).contains(v))
            {
                return Err(invalid());
            }
        }
        let mut bytes = Vec::with_capacity(size + materials.len());
        bytes.extend_from_slice(materials);
        let mut table = Vec::with_capacity(grids.len() * 64);
        let mut first = 0;
        for grid in grids {
            let start = (bytes.len() / 16) as u32;
            append(
                &mut table,
                [start, first, start + grid.references, start + grid.vertices],
            );
            table.extend(SdfPose::encode(Some(SdfPose::IDENTITY))?);
            bytes.extend_from_slice(grid.bytes());
            first += grid.triangles;
        }
        bytes.extend(table);
        append(&mut bytes, [grids.len() as u32, first, MAGIC, 0]);
        Ok(Self {
            bytes,
            count: grids.len(),
            triangles,
        })
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn triangle_count(&self) -> usize {
        self.triangles
    }
    pub fn pose_offset(&self, index: usize) -> Option<u64> {
        (index < self.count).then(|| (self.bytes.len() - 64 * (self.count - index)) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_rejects_invalid_offsets_indices_and_distances() {
        let grid = SdfGrid::encode(
            [0.; 3],
            1.,
            [2, 1, 1],
            &[(0., 0), (1., 1)],
            &[0],
            &[[[0.; 3], [1., 0., 0.], [0., 1., 0.]]],
            false,
        )
        .unwrap();
        for (at, value) in [
            (8, u32::MAX),
            (12, f32::NAN.to_bits()),
            (15, 2),
            (17, 0),
            (20, 1),
        ] {
            let mut bad = grid.bytes().to_vec();
            bad[4 * at..4 * at + 4].copy_from_slice(&value.to_le_bytes());
            assert!(SdfGrid::decode(bad).is_err());
        }
        let mut record = [0; 32];
        assert!(SdfWorld::new(&[&grid], &record).is_err());
        record[8..12].copy_from_slice(&1f32.to_le_bytes());
        let scene = SdfWorld::new(&[&grid], &record).unwrap();
        let at = scene.pose_offset(0).unwrap() as usize;
        assert_eq!(
            scene.bytes()[at..at + 48],
            SdfPose::encode(Some(SdfPose::IDENTITY)).unwrap()
        );
        assert!(scene.pose_offset(1).is_none());
    }

    #[test]
    fn refined_cell_ranges_must_partition_only_their_own_faces() {
        let face = [[0.; 3], [1., 0., 0.], [0., 1., 0.]];
        let encode = |words: &[u32]| {
            SdfGrid::encode(
                [0.; 3],
                1.,
                [2, 1, 1],
                &[(0., SUBDIVIDED), (0., 65)],
                words,
                &[face],
                false,
            )
        };
        // Only the last child and the adjoining flat cell see the face.
        let mut words = vec![64 | 64 << 16; SUBCELLS];
        words[63] = 64 | 65 << 16;
        words.extend([0, 0]);
        assert_eq!(encode(&words).unwrap().triangles().next(), Some(face));
        for (at, bad) in [
            (0, 63 | 64 << 16),  // addresses the header
            (1, 65 | 65 << 16),  // gap
            (2, 64 | 63 << 16),  // reversed range
            (63, 64 | 66 << 16), // reaches the neighbor
            (64, 1),             // invalid child face
            (65, 1),             // invalid flat face
        ] {
            let mut corrupt = words.clone();
            corrupt[at] = bad;
            assert!(encode(&corrupt).is_err());
        }
        assert!(encode(&words[..SUBCELLS - 1]).is_err());
    }

    #[test]
    fn rigid_transforms_preserve_ray_length_and_orientation() {
        assert_eq!(SdfPose::encode(None).unwrap(), [0; 48]);
        for x in [-1., 0., 2., f32::NAN] {
            let mut pose = SdfPose::IDENTITY;
            pose.axes[0][0] = x;
            assert!(SdfPose::encode(Some(pose)).is_err());
        }
        let mut pose = SdfPose::IDENTITY;
        pose.translation[1] = f32::INFINITY;
        assert!(SdfPose::encode(Some(pose)).is_err());
    }
}
