//! Reusable timber profiles in a single project-owned mesh. UV0 follows a
//! piece of wood. UV1 is the integer address (profile, swatch) of that
//! piece in the kit, shared by all three corners of a triangle.
use crate::{MeshBlob, MeshVertex, invalid};
use sashiko_terrain::TerrainBlock;
use std::io;

pub const FILE: &str = "timber.mesh";
const MAX_ELEMENTS: usize = 512_000;

fn valid_frame(v: &MeshVertex) -> bool {
    let [x, y, z, sign] = v.tangent;
    let t = [x, y, z];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    sign.abs() == 1.
        && (dot(v.normal, v.normal) - 1.).abs() < 0.001
        && (dot(t, t) - 1.).abs() < 0.001
        && dot(v.normal, t).abs() < 0.001
}

pub struct Kit {
    profiles: Vec<Profile>,
    assembled: [usize; 2],
}

#[derive(Default)]
pub struct Profile {
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
}

impl Profile {
    pub fn vertices(&self) -> &[MeshVertex] {
        &self.vertices
    }

    pub fn indices(&self) -> &[u32] {
        &self.indices
    }
}

impl Kit {
    /// Vertex and index capacity needed to fit the supplied layout once.
    pub fn assembly_size(&self) -> [usize; 2] {
        self.assembled
    }

    /// Positions use a unit envelope, centred on its bottom face. Split
    /// vertices at changes of swatch. Sort vertex records by profile so
    /// local indices do not require a table for each instance.
    pub fn read(bytes: &[u8], blocks: &[TerrainBlock]) -> io::Result<Self> {
        if bytes.len() > 8 << 20 {
            return Err(invalid("timber kit exceeds 8 MiB"));
        }
        let mesh = MeshBlob::decode(bytes)?;
        let mut profiles = Vec::<Profile>::new();
        let mut offsets = Vec::new();
        for (i, v) in mesh.vertices.iter().enumerate() {
            let [part, patch] = v.uv1.ok_or_else(|| invalid("missing timber address"))?;
            let [x, y, z] = v.position;
            if part != f32::from(part as u8)
                || patch.fract() != 0.
                || !(0.0..=3.).contains(&patch)
                || v.uv.iter().any(|x| !(0.0..=1.).contains(x))
                || !(-2.0..=2.).contains(&x)
                || !(-2.0..=2.).contains(&z)
                || !(-0.5..=1.5).contains(&y)
                || !valid_frame(v)
            {
                return Err(invalid("invalid timber vertex"));
            }
            let id = part as usize;
            if id == profiles.len() {
                offsets.push(i as u32);
                profiles.push(Profile::default());
            }
            if id + 1 != profiles.len() {
                return Err(invalid("unordered timber profiles"));
            }
            profiles[id].vertices.push(*v);
        }
        for tri in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|k| mesh.vertices[k as usize].uv1.unwrap());
            if a != b || a != c {
                return Err(invalid("triangle crosses timber profiles or swatches"));
            }
            let id = a[0] as usize;
            profiles[id].indices.extend(tri.map(|i| i - offsets[id]));
        }
        if profiles.iter().any(|p| p.indices.is_empty()) {
            return Err(invalid("empty timber profile"));
        }
        let mut vertices = 0;
        let mut indices = 0;
        for id in blocks.iter().filter_map(|b| b.finish.timber_profile()) {
            let p = profiles
                .get(usize::from(id))
                .ok_or_else(|| invalid("unknown timber profile"))?;
            vertices += p.vertices.len();
            indices += p.indices.len();
        }
        if vertices > MAX_ELEMENTS || indices > 3 * MAX_ELEMENTS {
            return Err(invalid("assembled timber exceeds the landscape budget"));
        }
        Ok(Self {
            profiles,
            assembled: [vertices, indices],
        })
    }

    pub fn profile(&self, id: u8) -> Option<&Profile> {
        self.profiles.get(usize::from(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_terrain::BlockFinish;

    fn vertex(id: f32) -> MeshVertex {
        MeshVertex {
            normal: [0., 1., 0.],
            tangent: [1., 0., 0., 1.],
            uv1: Some([id, 0.]),
            ..Default::default()
        }
    }

    #[test]
    fn imported_addresses_coordinates_and_tangent_frames_are_checked() {
        let v = vertex(0.);
        for invalid in [
            MeshVertex { uv1: None, ..v },
            MeshVertex {
                uv: [1.01, 0.],
                ..v
            },
            MeshVertex {
                position: [0., 1.6, 0.],
                ..v
            },
            MeshVertex {
                normal: [0.; 3],
                ..v
            },
            MeshVertex {
                tangent: [0., 1., 0., -1.],
                ..v
            },
            MeshVertex {
                tangent: [1., 0., 0., 0.],
                ..v
            },
            vertex(1.),
        ] {
            let m = MeshBlob {
                vertices: vec![invalid; 3],
                indices: vec![0, 1, 2],
            };
            assert!(Kit::read(&m.encode().unwrap(), &[]).is_err());
        }
    }

    #[test]
    fn the_budget_counts_repeated_uses_of_a_single_profile() {
        let block = TerrainBlock {
            finish: BlockFinish::ForkedPost(0),
            base: [0.; 3],
            size: [0.2, 1., 0.2],
            top: [0.2; 2],
            yaw: 0.,
            tint: [0; 3],
        };
        let blocks = [block; TerrainBlock::LIMIT];
        let mut m = MeshBlob {
            vertices: vec![vertex(0.); 1000],
            indices: vec![0, 1, 2],
        };
        let kit = Kit::read(&m.encode().unwrap(), &blocks).unwrap();
        assert_eq!(kit.assembly_size(), [MAX_ELEMENTS, 3 * blocks.len()]);
        m.vertices.push(vertex(0.));
        assert!(Kit::read(&m.encode().unwrap(), &blocks).is_err());
        m.vertices.pop();
        m.indices = [0, 1, 2].repeat(1001);
        assert!(Kit::read(&m.encode().unwrap(), &blocks).is_err());
    }

    #[test]
    fn indices_are_local_and_the_atlas_address_cannot_change_within_a_face() {
        let mut m = MeshBlob {
            vertices: vec![vertex(0.); 3],
            indices: vec![3, 5, 4, 0, 1, 2],
        };
        m.vertices.extend([vertex(1.); 3]);
        let kit = Kit::read(&m.encode().unwrap(), &[]).unwrap();
        assert_eq!(kit.profile(1).unwrap().indices(), &[0, 2, 1]);
        assert!(kit.profile(2).is_none());
        let missing = TerrainBlock {
            finish: BlockFinish::Log(2),
            base: [0.; 3],
            size: [1.; 3],
            top: [1.; 2],
            yaw: 0.,
            tint: [0; 3],
        };
        assert!(Kit::read(&m.encode().unwrap(), &[missing]).is_err());
        m.indices[0] = 2;
        assert!(Kit::read(&m.encode().unwrap(), &[]).is_err());
        m.indices[0] = 3;
        for address in [[1., 1.], [1., 3.5], [1., -1.], [2., 0.], [0.75, 0.]] {
            m.vertices[5].uv1 = Some(address);
            assert!(Kit::read(&m.encode().unwrap(), &[]).is_err());
        }
    }
}
