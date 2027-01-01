//! Cooked model-space skinning streams. Matrices are affine, three rows by four columns.
//! Each palette includes a parent hierarchy and model-space bind transforms.
use crate::{MeshVertex, invalid};
use std::io;

/// One vertex with four mesh-local joint indices and skinning weights.
pub struct SkinVertex {
    pub surface: MeshVertex,
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

/// Retained parent and model-space bind transform. Roots have no parent.
pub struct BindJoint {
    pub parent: Option<usize>,
    pub transform: [[f32; 4]; 3],
}

/// A decoded mesh and borrowed frame-major palette stream. Each frame contains
/// `joint_count` transforms in mesh joint order. Pose and bind inversion are
/// checked when preparing a rig for a particular animation/rendering consumer.
pub struct Skin<'a> {
    pub vertices: Vec<SkinVertex>,
    pub indices: Vec<u32>,
    pub joint_count: usize,
    pub frame_count: usize,
    pub bind_joints: Vec<BindJoint>,
    poses: &'a [[u8; 48]],
}

fn records<'a, const STRIDE: usize>(
    input: &mut &'a [u8],
    count: usize,
) -> io::Result<&'a [[u8; STRIDE]]> {
    let size = count
        .checked_mul(STRIDE)
        .ok_or_else(|| invalid("skin size overflow"))?;
    let bytes = input
        .split_off(..size)
        .ok_or_else(|| invalid("short skin stream"))?;
    Ok(bytes.as_chunks::<STRIDE>().0)
}

fn floats<const N: usize>(record: &[u8], offset: usize) -> [f32; N] {
    std::array::from_fn(|i| {
        let start = offset + 4 * i;
        f32::from_le_bytes(record[start..start + 4].try_into().unwrap())
    })
}

fn rows(bytes: &[u8]) -> [[f32; 4]; 3] {
    std::array::from_fn(|i| floats(bytes, i * 16))
}

impl<'a> Skin<'a> {
    pub fn decode(input: &'a [u8]) -> io::Result<Self> {
        let (version, mut data) = input
            .split_at_checked(8)
            .ok_or_else(|| invalid("short skin header"))?;
        if version != b"SURSKIN2" {
            return Err(invalid("unknown skin format"));
        }
        let counts = records::<4>(&mut data, 4)?;
        let [points, elements, joints, frames] =
            std::array::from_fn(|i| u32::from_le_bytes(counts[i]) as usize);
        if joints == 0 || frames == 0 {
            return Err(invalid("empty skin palette"));
        }
        let vertex_records = records::<72>(&mut data, points)?;
        let index_records = records::<4>(&mut data, elements)?;
        let matrices = frames
            .checked_mul(joints)
            .ok_or_else(|| invalid("skin palette overflow"))?;
        let poses = records::<48>(&mut data, matrices)?;
        let bind_records = records::<52>(&mut data, joints)?;
        if !data.is_empty() {
            return Err(invalid("trailing skin data"));
        }
        let (vertices, indices) = geometry(vertex_records, index_records, joints)?;
        let bind_joints = bind_records
            .iter()
            .map(|record| {
                let parent = u32::from_le_bytes(record[..4].try_into().unwrap());
                let parent = (parent != u32::MAX).then_some(parent as usize);
                if parent.is_some_and(|id| id >= joints) {
                    return Err(invalid("invalid bind parent"));
                }
                Ok(BindJoint {
                    parent,
                    transform: rows(&record[4..]),
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Self {
            vertices,
            indices,
            joint_count: joints,
            frame_count: frames,
            bind_joints,
            poses,
        })
    }

    pub fn poses(&self) -> impl ExactSizeIterator<Item = [[f32; 4]; 3]> + '_ {
        self.poses.iter().map(|record| rows(record))
    }
}

fn geometry(
    vertex_records: &[[u8; 72]],
    index_records: &[[u8; 4]],
    joints: usize,
) -> io::Result<(Vec<SkinVertex>, Vec<u32>)> {
    let points = vertex_records.len();
    let mut vertices = Vec::with_capacity(points);
    for record in vertex_records {
        let vertex = SkinVertex {
            surface: MeshVertex {
                position: floats(record, 0),
                normal: floats(record, 12),
                tangent: floats(record, 24),
                uv: floats(record, 40),
                uv1: None,
            },
            joints: std::array::from_fn(|i| {
                u16::from_le_bytes([record[48 + 2 * i], record[49 + 2 * i]])
            }),
            weights: floats(record, 56),
        };
        if vertex.joints.iter().any(|&j| usize::from(j) >= joints)
            || vertex.weights.iter().any(|&w| !w.is_finite() || w < 0.)
            || vertex.weights.iter().all(|&w| w == 0.)
        {
            return Err(invalid("invalid cooked joint indices or weights"));
        }
        vertices.push(vertex);
    }
    let indices: Vec<_> = index_records
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .collect();
    if indices.is_empty()
        || !indices.len().is_multiple_of(3)
        || indices.iter().any(|&i| i as usize >= points)
    {
        return Err(invalid("invalid cooked triangle indices"));
    }

    Ok((vertices, indices))
}

/// Four joint indices into a mesh palette and their normalized weights.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Influence {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

/// Attaches one cooked mesh to a rest skeleton. Influences share the mesh's
/// vertex order. The palette lists only the joints this mesh uses, and the
/// digest binds those joint numbers to a specific rest hierarchy.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinBlob {
    pub skeleton: crate::Digest,
    pub influences: Vec<Influence>,
    pub joints: Vec<u32>,
    pub inverse_bind: Vec<[[f32; 4]; 3]>,
}

pub(super) const SKIN: &[u8] = b"RSKIN001";

impl SkinBlob {
    fn check(&self) -> io::Result<()> {
        let palette = self.joints.len();
        if palette == 0 || palette > usize::from(u16::MAX) + 1 || palette != self.inverse_bind.len()
        {
            return Err(invalid("invalid mesh palette size"));
        }
        if self.influences.is_empty()
            || self.influences.iter().any(|v| {
                v.weights.iter().any(|w| !w.is_finite() || *w < 0.)
                    || (v.weights.iter().sum::<f32>() - 1.).abs() > 1e-3
                    || v.joints.iter().any(|&j| usize::from(j) >= palette)
            })
        {
            return Err(invalid("invalid cooked joint indices or weights"));
        }
        if !self
            .inverse_bind
            .iter()
            .flatten()
            .flatten()
            .all(|v| v.is_finite())
        {
            return Err(invalid("nonfinite inverse bind"));
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.check()?;
        let mut out = SKIN.to_vec();
        out.extend(self.skeleton.to_bytes());
        for n in [self.influences.len(), self.joints.len()] {
            out.extend(u32::try_from(n).map_err(invalid)?.to_le_bytes());
        }
        for v in &self.influences {
            out.extend(v.joints.iter().flat_map(|j| j.to_le_bytes()));
            out.extend(v.weights.iter().flat_map(|w| w.to_le_bytes()));
        }
        for (joint, bind) in self.joints.iter().zip(&self.inverse_bind) {
            out.extend(joint.to_le_bytes());
            out.extend(bind.iter().flatten().flat_map(|v| v.to_le_bytes()));
        }
        Ok(out)
    }

    pub fn decode(mut input: &[u8]) -> io::Result<Self> {
        if records::<8>(&mut input, 1)?[0] != *SKIN {
            return Err(invalid("unsupported mesh skin"));
        }
        let skeleton = crate::Digest::from_sha256(records::<32>(&mut input, 1)?[0]);
        let sizes = records::<4>(&mut input, 2)?;
        let [points, palette] = std::array::from_fn(|i| u32::from_le_bytes(sizes[i]) as usize);
        let vertices = records::<24>(&mut input, points)?;
        let joints = records::<52>(&mut input, palette)?;
        if !input.is_empty() {
            return Err(invalid("trailing skin data"));
        }
        let skin = Self {
            skeleton,
            influences: vertices
                .iter()
                .map(|v| Influence {
                    joints: std::array::from_fn(|i| u16::from_le_bytes([v[2 * i], v[2 * i + 1]])),
                    weights: floats(v, 8),
                })
                .collect(),
            joints: joints
                .iter()
                .map(|r| u32::from_le_bytes(r[..4].try_into().unwrap()))
                .collect(),
            inverse_bind: joints.iter().map(|r| rows(&r[4..])).collect(),
        };
        skin.check()?;
        Ok(skin)
    }

    #[cfg(feature = "metrics")]
    pub(super) fn retained_bytes(&self) -> usize {
        self.influences.capacity() * size_of::<Influence>()
            + self.joints.capacity() * size_of::<u32>()
            + self.inverse_bind.capacity() * size_of::<[[f32; 4]; 3]>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V2: &[u8] = include_bytes!("../tests/fixtures/skin/v2.skin");

    #[test]
    fn reads_cooked_skin_and_bind_hierarchy() -> io::Result<()> {
        let skin = Skin::decode(V2)?;
        assert_eq!((skin.joint_count, skin.frame_count), (2, 3));
        assert_eq!(skin.indices, [2, 0, 1]);
        let vertex = &skin.vertices[2];
        assert_eq!(vertex.surface.position, [0., 1., 0.]);
        assert_eq!(vertex.surface.normal, [0., 0., 1.]);
        assert_eq!(vertex.surface.tangent, [1., 0., 0., -1.]);
        assert_eq!(vertex.surface.uv, [0., 1.]);
        assert_eq!(vertex.joints, [1, 0, 0, 0]);
        assert_eq!(vertex.weights, [0.75, 0.25, 0., 0.]);
        assert_eq!(
            skin.poses().map(|m| m[0][3]).collect::<Vec<_>>(),
            [0., 1., 2., 3., 4., 5.]
        );
        let bind = skin.bind_joints;
        assert_eq!(bind[0].parent, None);
        assert_eq!(bind[1].parent, Some(0));
        assert_eq!(bind[1].transform[0][3], 1.);
        Ok(())
    }

    #[test]
    fn refuses_truncated_extra_or_out_of_bounds_data() {
        let mut unsupported = V2.to_vec();
        unsupported[7] = 0;
        let mut extra = V2.to_vec();
        extra.push(0);
        let mut bad_joint = V2.to_vec();
        bad_joint[24 + 48..24 + 50].copy_from_slice(&2u16.to_le_bytes());
        let mut bad_index = V2.to_vec();
        let first_index = 24 + 72 * 3;
        bad_index[first_index..first_index + 4].copy_from_slice(&3u32.to_le_bytes());
        let mut huge = V2.to_vec();
        huge[16..24].fill(255);
        for bytes in [
            &V2[..V2.len() - 1],
            &unsupported,
            &extra,
            &bad_joint,
            &bad_index,
            &huge,
        ] {
            assert!(Skin::decode(bytes).is_err());
        }
    }

    #[test]
    fn mesh_skins_round_trip_and_reject_foreign_palette_slots() -> io::Result<()> {
        let skin = SkinBlob {
            skeleton: crate::Digest::of(b"rig"),
            influences: vec![
                Influence {
                    joints: [1, 0, 0, 0],
                    weights: [0.75, 0.25, 0., 0.],
                },
                Influence {
                    joints: [0; 4],
                    weights: [1., 0., 0., 0.],
                },
            ],
            joints: vec![4, 9],
            inverse_bind: vec![[[1., 0., 0., 2.], [0., 1., 0., 3.], [0., 0., 1., 4.]]; 2],
        };
        let bytes = skin.encode()?;
        assert_eq!(SkinBlob::decode(&bytes)?, skin);
        assert!(SkinBlob::decode(&bytes[..bytes.len() - 1]).is_err());
        let mut foreign = skin.clone();
        foreign.influences[0].joints[0] = 2;
        assert!(foreign.encode().is_err());
        let mut light = skin;
        light.influences[1].weights[0] = 0.5;
        assert!(light.encode().is_err());
        Ok(())
    }
}
