//! Deterministic bottom-up compiler. Leaf fingerprints include prototype
//! content; inner fingerprints include all four child identities. A matching
//! page is read and hash-checked without fitting its crowns again.
use super::*;
use sha2::{Digest as _, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug)]
pub struct Domain {
    pub origin: [f32; 2],
    pub side: f32,
}

pub struct Cook {
    pub bytes: Vec<u8>,
    pub rebuilt: usize,
    pub reused: usize,
}

struct Compiler<'a> {
    directory: Directory,
    payload: Vec<u8>,
    previous: Option<&'a mut Archive>,
    cache: BTreeMap<Digest, usize>,
    reused: usize,
}

impl Domain {
    /// All transforms are in metres, with yaw measured from +X towards +Z.
    /// The slice order has no effect on page membership or output bytes.
    pub fn cook(
        self,
        revision: Digest,
        prototypes: &[Prototype],
        trees: &[Instance],
        previous: Option<&mut Archive>,
    ) -> io::Result<Cook> {
        if !(0.001..=1e7).contains(&self.side)
            || self.origin.iter().any(|x| !x.is_finite())
            || trees.len() > u32::MAX as usize
        {
            return Err(invalid("invalid forest domain"));
        }
        for pr in prototypes {
            pr.validate()?;
        }
        let mut ids = BTreeSet::new();
        let mut required = vec![false; prototypes.len()];
        for &tree in trees {
            tree.validate(prototypes.len())?;
            required[tree.prototype as usize] = true;
            if tree.members != 1
                || !ids.insert((tree.authored, tree.id))
                || [tree.root[0], tree.root[2]]
                    .into_iter()
                    .zip(self.origin)
                    .any(|(v, o)| v < o || v > o + self.side)
            {
                return Err(invalid(
                    "duplicate, aggregated or out-of-bounds forest placement",
                ));
            }
        }
        let mut sorted = trees.to_vec();
        sorted.sort_unstable_by_key(|t| (t.authored, t.id));
        let cache = previous
            .as_ref()
            .map(|a| {
                a.nodes()
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (n.source, i))
                    .collect()
            })
            .unwrap_or_default();
        let mut c = Compiler {
            directory: Directory {
                revision,
                prototypes: prototypes.to_vec(),
                required,
                nodes: Vec::new(),
            },
            payload: Vec::new(),
            previous,
            cache,
            reused: 0,
        };
        c.node(self, &mut sorted, 0)?;
        let size = c.payload.len();
        c.directory.validate(0, size as u64)?;
        let index = serde_json::to_vec(&c.directory)?;
        if index.len() as u64 > MAX_INDEX {
            return Err(invalid("forest directory too large"));
        }
        let mut bytes = Vec::with_capacity(40 + index.len() + size);
        bytes.extend(MAGIC);
        bytes.extend((index.len() as u32).to_le_bytes());
        bytes.extend(Digest::of(&index).to_bytes());
        bytes.extend(index);
        bytes.extend(c.payload);
        Ok(Cook {
            bytes,
            rebuilt: c.directory.nodes.len() - c.reused,
            reused: c.reused,
        })
    }
}

// A fitted group uses the highest crown's prototype, preserves the skyline
// and the lowest root, and spans the union of the contributing crowns. Empty
// bins stay empty. Sparse bins retain individual trunks and identities.
struct Group {
    exemplar: Instance,
    sparse: [Instance; 3],
    top: f32,
    min: [f32; 3],
    max: [f32; 3],
    count: u32,
}

impl Group {
    fn new(t: Instance) -> Self {
        Self {
            exemplar: t,
            sparse: [t; 3],
            top: f32::NEG_INFINITY,
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
            count: 0,
        }
    }
    fn include(&mut self, t: Instance, p: Prototype) {
        if let Some(slot) = self.sparse.get_mut(self.count as usize) {
            *slot = t;
        }
        let (c, [w, h]) = t.crown(p);
        let radius = [w * 0.5, h * 0.5, w * 0.5];
        for i in 0..3 {
            self.min[i] = self.min[i].min(c[i] - radius[i]);
            self.max[i] = self.max[i].max(c[i] + radius[i]);
        }
        if c[1] + h * 0.5 > self.top {
            self.exemplar = t;
            self.top = c[1] + h * 0.5;
        }
        self.count += t.members;
    }

    fn fit(self, prototypes: &[Prototype]) -> Instance {
        let mut t = self.exemplar;
        let p = prototypes[t.prototype as usize];
        let [x, y, z] = std::array::from_fn(|i| self.max[i] - self.min[i]);
        let width = x.max(z);
        t.scale = [width / p.size[0], y / p.size[1], width / p.size[0]];
        t.root = [0.; 3];
        let (offset, _) = t.crown(p);
        t.root = std::array::from_fn(|i| (self.max[i] + self.min[i]) * 0.5 - offset[i]);
        t.members = self.count;
        t
    }
}

impl Compiler<'_> {
    fn node(&mut self, domain: Domain, trees: &mut [Instance], depth: u32) -> io::Result<usize> {
        let mut children = [None; 4];
        let mut fingerprint = Sha256::new();
        fingerprint.update(MAGIC);
        // Invalidate old fit recipes independently from the wire format.
        fingerprint.update(b"groups-4x4-v3");
        for n in domain.origin.into_iter().chain([domain.side]) {
            fingerprint.update(n.to_le_bytes());
        }
        let leaf = (domain.side <= 32. && trees.len() <= 128) || trees.len() <= 8;
        let mut page = Vec::new();
        if leaf {
            fingerprint.update([0]);
            for &t in trees.iter() {
                t.encode(&mut page);
                let p = self.directory.prototypes[t.prototype as usize];
                fingerprint.update(p.digest.to_bytes());
                for n in p.center.into_iter().chain(p.size) {
                    fingerprint.update(n.to_le_bytes());
                }
            }
            fingerprint.update(&page);
        } else {
            if depth >= MAX_DEPTH {
                return Err(invalid("forest too dense to subdivide"));
            }
            let half = domain.side * 0.5;
            let [x, z] = domain.origin;
            let quadrant = |t: &Instance| {
                usize::from(t.root[0] >= x + half) + 2 * usize::from(t.root[2] >= z + half)
            };
            trees.sort_by_key(quadrant);
            let mut start = 0;
            fingerprint.update([1]);
            for (q, child) in children.iter_mut().enumerate() {
                let end = start + trees[start..].partition_point(|t| quadrant(t) == q);
                if end > start {
                    let sub = Domain {
                        origin: [x + (q % 2) as f32 * half, z + (q / 2) as f32 * half],
                        side: half,
                    };
                    let index = self.node(sub, &mut trees[start..end], depth + 1)?;
                    *child = Some(index as u32);
                    fingerprint.update([q as u8]);
                    fingerprint.update(self.directory.nodes[index].source.to_bytes());
                }
                start = end;
            }
        }
        let source = Digest::from_sha256(fingerprint.finalize().into());
        let index = self.directory.nodes.len();
        if let (Some(&id), Some(archive)) = (self.cache.get(&source), &mut self.previous)
            && archive.bytes(id, &mut page).is_ok()
        {
            self.reused += 1;
            let mut reused = archive.nodes()[id].clone();
            reused.children = children;
            self.payload.extend(page);
            self.directory.nodes.push(reused);
            return Ok(index);
        }
        // Failed cache reads must not contaminate a rebuilt leaf.
        page.clear();
        let mut bounds = trees.first().copied().map(Group::new);
        let bin = domain.side / 4.;
        let mut groups = BTreeMap::new();
        for &t in trees.iter() {
            let p = self.directory.prototypes[t.prototype as usize];
            bounds.as_mut().unwrap().include(t, p);
            if leaf {
                t.encode(&mut page);
            } else {
                let x = ((t.root[0] - domain.origin[0]) / bin).min(3.) as u8;
                let z = ((t.root[2] - domain.origin[1]) / bin).min(3.) as u8;
                // Separate strata on cliffs so elevated and valley-floor
                // crowns don't turn into a single vertical wall.
                let key = (x, z, (t.root[1] / bin.max(5.)).floor() as i32);
                groups
                    .entry(key)
                    .or_insert_with(|| Group::new(t))
                    .include(t, p);
            }
        }
        let mut error = 0.;
        for (_, group) in groups {
            // The smallest stand has four silhouettes. Combining a distant
            // pair would plant extra trees across a bare stretch of ridge.
            if group.count as usize <= group.sparse.len() {
                for t in &group.sparse[..group.count as usize] {
                    t.encode(&mut page);
                }
                continue;
            }
            let t = group.fit(&self.directory.prototypes);
            t.validate(self.directory.prototypes.len())?;
            error = bin * 0.055;
            t.encode(&mut page);
        }
        let (center, radius) = bounds.map_or(([0.; 3], 0.), |b| {
            let center = std::array::from_fn(|i| (b.min[i] + b.max[i]) * 0.5);
            let radius = (0..3)
                .map(|i| (b.max[i] - center[i]).powi(2))
                .sum::<f32>()
                .sqrt();
            (center, radius)
        });
        // Even unmerged internal pages show billboards, not the detailed tree.
        if !leaf {
            error = f32::max(
                error,
                trees
                    .iter()
                    .map(|t| {
                        self.directory.prototypes[t.prototype as usize].size[1] * t.scale[1] * 0.012
                    })
                    .fold(0., f32::max),
            );
        }
        self.directory.nodes.push(Node {
            children,
            center,
            radius,
            error,
            population: trees.len() as u32,
            source,
            page: BlobRef::of(&page),
            offset: 0,
        });
        self.payload.extend(page);
        Ok(index)
    }
}
