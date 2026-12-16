//! Versioned, independently readable forest pages. The directory describes a
//! sparse postorder quadtree. Only its root must be readable at startup.
//! All geometry and materials are immutable, shared prototype data.
use crate::{BlobRef, Digest, invalid};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Cursor, Read, Seek, SeekFrom},
    path::Path,
};

mod cook;
pub use cook::{Cook, Domain};

const MAGIC: &[u8; 4] = b"SFR1";
const MAX_DEPTH: u32 = 20;
const MAX_INDEX: u64 = 64 << 20;
pub const STRIDE: usize = 48;

/// Dimensions include the transparent gutter of the baked views. The digest
/// identifies the actual baked prototype, not its position in an array.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prototype {
    pub center: [f32; 3],
    pub size: [f32; 2],
    pub digest: Digest,
}

impl Prototype {
    fn validate(self) -> io::Result<()> {
        if self
            .center
            .iter()
            .any(|x| !x.is_finite() || x.abs() > 100_000.)
            || self.size.iter().any(|s| !(1e-6..=100_000.).contains(s))
        {
            return Err(invalid("invalid forest prototype"));
        }
        Ok(())
    }
}

/// A leaf represents exactly one stable identity. A proxy covers a disjoint
/// group of leaves. Its representative is never a valid picking target.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Instance {
    pub id: u64,
    pub authored: bool,
    pub prototype: u32,
    pub root: [f32; 3],
    pub scale: [f32; 3],
    pub yaw: f32,
    pub members: u32,
}

impl Instance {
    fn validate(self, len: usize) -> io::Result<()> {
        if self.prototype as usize >= len
            || self.members == 0
            || self.root.iter().any(|x| !x.is_finite() || x.abs() > 1e8)
            || self.scale.iter().any(|x| !(1e-6..=1e7).contains(x))
            || !self.yaw.is_finite()
        {
            return Err(invalid("invalid forest instance"));
        }
        Ok(())
    }

    fn encode(self, bytes: &mut Vec<u8>) {
        bytes.extend(self.id.to_le_bytes());
        bytes.extend(u32::from(self.authored).to_le_bytes());
        bytes.extend(self.prototype.to_le_bytes());
        for f in self.root.into_iter().chain(self.scale).chain([self.yaw]) {
            bytes.extend(f.to_le_bytes());
        }
        bytes.extend(self.members.to_le_bytes());
    }

    fn decode(bytes: &[u8; STRIDE], len: usize) -> io::Result<Self> {
        let word = |i: usize| u32::from_le_bytes(bytes.as_chunks::<4>().0[i]);
        let float = |i| f32::from_bits(word(i));
        if word(2) > 1 {
            return Err(invalid("forest identity namespace"));
        }
        let tree = Self {
            id: u64::from_le_bytes(bytes[..8].try_into().unwrap()),
            authored: word(2) != 0,
            prototype: word(3),
            root: std::array::from_fn(|i| float(4 + i)),
            scale: std::array::from_fn(|i| float(7 + i)),
            yaw: float(10),
            members: word(11),
        };
        tree.validate(len)?;
        Ok(tree)
    }

    /// World-space centre and size of a view-aligned crown.
    pub fn crown(self, p: Prototype) -> ([f32; 3], [f32; 2]) {
        let [x, y, z] = std::array::from_fn(|i| p.center[i] * self.scale[i]);
        let (s, c) = self.yaw.sin_cos();
        let [a, b, d] = self.root;
        (
            [a + c * x - s * z, b + y, d + s * x + c * z],
            [
                p.size[0] * self.scale[0].max(self.scale[2]),
                p.size[1] * self.scale[1],
            ],
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub children: [Option<u32>; 4],
    pub center: [f32; 3],
    pub radius: f32,
    /// World-space silhouette error at which children become useful.
    pub error: f32,
    pub population: u32,
    source: Digest,
    page: BlobRef,
    #[serde(skip)]
    offset: u64,
}

impl Node {
    pub fn count(&self) -> usize {
        self.page.size as usize / STRIDE
    }
    pub fn is_leaf(&self) -> bool {
        self.children.iter().all(Option::is_none)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Directory {
    revision: Digest,
    prototypes: Vec<Prototype>,
    required: Vec<bool>,
    nodes: Vec<Node>,
}

impl Directory {
    fn validate(&mut self, mut offset: u64, length: u64) -> io::Result<()> {
        if self.required.len() != self.prototypes.len() {
            return Err(invalid("forest prototype usage"));
        }
        for p in &self.prototypes {
            p.validate()?;
        }
        let n = self.nodes.len();
        if n == 0 {
            return Err(invalid("missing forest root"));
        }
        let mut used = vec![false; n];
        let mut depth = vec![0u32; n];
        for i in 0..n {
            let (earlier, tail) = self.nodes.split_at_mut(i);
            let node = &mut tail[0];
            let mut population = 0u64;
            for &k in node.children.iter().flatten() {
                let k = k as usize;
                if k >= i || std::mem::replace(&mut used[k], true) {
                    return Err(invalid("cyclic or repeated forest child"));
                }
                population += u64::from(earlier[k].population);
                depth[i] = depth[i].max(depth[k] + 1);
            }
            if depth[i] > MAX_DEPTH
                || node.center.iter().any(|x| !x.is_finite())
                || !node.radius.is_finite()
                || node.radius < 0.
                || !node.error.is_finite()
                || node.error < 0.
                || !node.page.size.is_multiple_of(STRIDE as u64)
                || node.page.size > 16 << 20
                || (node.count() == 0 && (n != 1 || node.population != 0))
                || node.count() > node.population as usize
                || (node.is_leaf() && node.count() != node.population as usize)
                || (!node.is_leaf() && population != u64::from(node.population))
            {
                return Err(invalid("invalid forest directory"));
            }
            node.offset = offset;
            offset = offset
                .checked_add(node.page.size)
                .ok_or_else(|| invalid("forest offset"))?;
        }
        if used[..n - 1].contains(&false) || offset != length {
            return Err(invalid("incomplete forest archive"));
        }
        Ok(())
    }
}

trait Source: Read + Seek + Send {}
impl<T: Read + Seek + Send> Source for T {}

/// Move the reader to an I/O worker after preparing the root. Readers keep
/// the same open handle even if a different revision is published.
pub struct Archive {
    directory: Directory,
    input: Box<dyn Source>,
}

impl Archive {
    pub fn open(path: &Path, revision: Digest) -> io::Result<Self> {
        Self::read(File::open(path)?, revision)
    }
    pub fn from_bytes(bytes: Vec<u8>, revision: Digest) -> io::Result<Self> {
        Self::read(Cursor::new(bytes), revision)
    }
    /// Open an immutable, seekable stream, for example a bounded view of
    /// an entry in a package. The forest worker owns the stream thereafter.
    pub fn read(
        mut input: impl Read + Seek + Send + 'static,
        revision: Digest,
    ) -> io::Result<Self> {
        let length = input.seek(SeekFrom::End(0))?;
        input.rewind()?;
        let mut header = [0u8; 40];
        input.read_exact(&mut header)?;
        let len = u32::from_le_bytes(header[4..8].try_into().unwrap()) as u64;
        if &header[..4] != MAGIC || len > MAX_INDEX || len + 40 > length {
            return Err(invalid("unsupported forest archive; re-cook the world"));
        }
        let mut bytes = vec![0; len as usize];
        input.read_exact(&mut bytes)?;
        if Digest::of(&bytes).to_bytes() != header[8..] {
            return Err(invalid("forest directory hash"));
        }
        let mut directory: Directory = serde_json::from_slice(&bytes)?;
        if directory.revision != revision {
            return Err(invalid("stale forest revision"));
        }
        directory.validate(40 + len, length)?;
        Ok(Self {
            directory,
            input: Box::new(input),
        })
    }
    pub fn nodes(&self) -> &[Node] {
        &self.directory.nodes
    }
    pub fn prototypes(&self) -> &[Prototype] {
        &self.directory.prototypes
    }
    /// A true entry needs a registered model, including for pages not yet read.
    pub fn required(&self) -> &[bool] {
        &self.directory.required
    }
    pub fn root(&self) -> usize {
        self.nodes().len() - 1
    }
    pub fn max_count(&self) -> usize {
        self.nodes().iter().map(Node::count).max().unwrap()
    }
    pub fn revision(&self) -> Digest {
        self.directory.revision
    }

    fn bytes(&mut self, index: usize, buffer: &mut Vec<u8>) -> io::Result<()> {
        let node = self
            .directory
            .nodes
            .get(index)
            .ok_or_else(|| invalid("unknown forest page"))?;
        self.input.seek(SeekFrom::Start(node.offset))?;
        buffer.resize(node.page.size as usize, 0);
        self.input.read_exact(buffer)?;
        if Digest::of(buffer) != node.page.hash {
            return Err(invalid("forest page hash"));
        }
        Ok(())
    }

    /// Decode into caller-owned staging. Only publish on success.
    pub fn load(
        &mut self,
        index: usize,
        buffer: &mut Vec<u8>,
        out: &mut Vec<Instance>,
    ) -> io::Result<()> {
        self.bytes(index, buffer)?;
        out.clear();
        let mut count = 0u64;
        for record in buffer.as_chunks::<STRIDE>().0 {
            let tree = Instance::decode(record, self.prototypes().len())?;
            if !self.directory.required[tree.prototype as usize] {
                return Err(invalid("undeclared forest prototype"));
            }
            count += u64::from(tree.members);
            out.push(tree);
        }
        if count != u64::from(self.nodes()[index].population) {
            return Err(invalid("forest page population"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
