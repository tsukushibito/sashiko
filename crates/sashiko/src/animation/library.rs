//! A library is a preparation-time cache shared by all appearances of a rig.
//! Mesh selection, inverse binds and materials never enter the animation cache key.
#[cfg(test)]
mod tests;

use super::{
    BindPose, CatalogResult, ClipTimeline, Digest, LocalPose, PoseClip, Skeleton, TimelineAsset,
};
use glam::Mat4;
use sashiko_asset::{
    Equipment, MeshBlob, ObjectStore, SkinBlob,
    motion::{LocalTracks, RestSkeleton},
};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, ops::Deref, path::Path, sync::Arc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    rig: Digest,
    clips: BTreeMap<String, Digest>,
    #[serde(default)]
    chains: BTreeMap<String, Vec<usize>>,
}

/// Parse once when preparing several clip selections from the same asset.
/// A selection keeps only its own clip handles and the shared chain table.
pub struct MotionManifest {
    rig: Digest,
    clips: BTreeMap<String, Digest>,
    chains: Arc<BTreeMap<String, Vec<usize>>>,
}

impl MotionManifest {
    pub fn parse(data: &[u8]) -> CatalogResult<Self> {
        let file: Manifest = serde_json::from_slice(data)?;
        if file.version != 2 || file.clips.is_empty() || file.clips.contains_key("") {
            return Err("invalid motion manifest".into());
        }
        Ok(Self {
            rig: file.rig,
            clips: file.clips,
            chains: Arc::new(file.chains),
        })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.clips.keys().map(String::as_str)
    }

    /// Load just the clock, root trajectory and event tracks. This checks
    /// the file digest, skeleton identity and timeline contract. Only
    /// [AnimationLibrary::prepare] also decodes and validates joint samples.
    pub fn timeline<B: Deref<Target: AsRef<[u8]>>>(
        &self,
        name: &str,
        mut read: impl FnMut(Digest) -> std::io::Result<B>,
    ) -> CatalogResult<ClipTimeline> {
        let id = *self.clips.get(name).ok_or("unknown motion selection")?;
        let bytes = checked_read(id, &mut read)?;
        let (_, timeline) = decode_timeline(self.rig, bytes.deref().as_ref())?;
        Ok(timeline)
    }
}

fn decode_timeline(rig: Digest, bytes: &[u8]) -> CatalogResult<(LocalTracks<'_>, ClipTimeline)> {
    let tracks = LocalTracks::decode(bytes)?;
    if tracks.skeleton != rig {
        return Err("clip refers to a different rest skeleton".into());
    }
    let timeline = serde_json::from_slice::<TimelineAsset>(tracks.timeline)?.prepare()?;
    Ok((tracks, timeline))
}

/// Names are authoring identities, independent of a mesh's palette ordering.
pub struct MotionRig {
    id: Digest,
    rest: RestSkeleton,
    bind: BindPose,
}

impl MotionRig {
    fn decode(id: Digest, bytes: &[u8]) -> CatalogResult<Self> {
        let rest = RestSkeleton::decode(bytes)?;
        let skeleton = Skeleton::new(rest.joints.iter().map(|j| j.parent).collect())?;
        let bind = BindPose::new(skeleton, |j| {
            let local = rest.joints[j].local;
            LocalPose::new(local.translation, local.rotation, local.scale)
        })?;
        Ok(Self { id, rest, bind })
    }

    pub fn skeleton(&self) -> &Arc<Skeleton> {
        self.bind.skeleton()
    }
    pub fn joint(&self, name: &str) -> Option<usize> {
        self.rest.joints.iter().position(|j| j.name == name)
    }
    pub fn name(&self, index: usize) -> Option<&str> {
        self.rest.joints.get(index).map(|j| j.name.as_str())
    }
    pub fn bind_pose(&self) -> &BindPose {
        &self.bind
    }
    pub fn id(&self) -> Digest {
        self.id
    }

    fn decode_clip(&self, bytes: &[u8], budget: usize) -> CatalogResult<PoseClip> {
        let (tracks, timeline) = decode_timeline(self.id, bytes)?;
        let count = self
            .skeleton()
            .joint_count()
            .checked_mul(timeline.frames())
            .filter(|&n| n <= budget)
            .ok_or("motion sample budget exceeded")?;
        let mut local = Vec::new();
        local.try_reserve_exact(count)?;
        local.resize(count, LocalPose::IDENTITY);
        tracks.expand(&self.rest.joints, &mut local, |v| {
            LocalPose::new(v.translation, v.rotation, v.scale)
        })?;
        Ok(PoseClip::from_timeline(
            self.skeleton().clone(),
            local,
            timeline,
        )?)
    }
}

/// Explicit lifetime and budget for decoded clips. Drop this cache at a change
/// boundary after taking the sets that will stay resident. No global registry.
pub struct AnimationLibrary {
    rigs: BTreeMap<Digest, Arc<MotionRig>>,
    clips: BTreeMap<Digest, Arc<PoseClip>>,
    remaining: usize,
}

/// A prepared selection of shared, immutable motion data.
pub struct MotionSet {
    rig: Arc<MotionRig>,
    chains: Arc<BTreeMap<String, Vec<usize>>>,
    clips: BTreeMap<String, Arc<PoseClip>>,
}

impl AnimationLibrary {
    /// The limit counts frame × joint samples across all unique clips.
    pub fn new(max_samples: usize) -> Self {
        Self {
            rigs: BTreeMap::new(),
            clips: BTreeMap::new(),
            remaining: max_samples,
        }
    }
    pub fn remaining_samples(&self) -> usize {
        self.remaining
    }

    /// Read a manifest and its sibling content-addressed files. An empty
    /// selection means all named clips. No geometry or textures are loaded.
    pub fn open(&mut self, path: &Path, selection: &[&str]) -> CatalogResult<MotionSet> {
        let dir = path.parent().ok_or("missing motion library directory")?;
        let manifest = MotionManifest::parse(&fs::read(path)?)?;
        self.prepare(&manifest, selection, |id| {
            let extension = if id == manifest.rig { "srig" } else { "sclip" };
            fs::read(dir.join(format!("{id}.{extension}")))
        })
    }

    /// Load the selected catalog objects directly from a store, borrowing
    /// their payloads for decoding. No separate motion manifest is needed.
    pub fn prepare_stored(
        &mut self,
        model: &Equipment,
        selection: &[&str],
        store: &ObjectStore,
    ) -> CatalogResult<MotionSet> {
        let objects: BTreeMap<_, _> = model
            .rig
            .iter()
            .chain(model.clips.values())
            .map(|r| (r.hash, r))
            .collect();
        self.prepare_equipment(model, selection, |id| store.load(objects[&id]))
    }

    /// Prepare imported motion using the same cache and sample budget as a
    /// manifest. A rig with no authored clips can still supply its bind pose.
    pub fn prepare_equipment<B: Deref<Target: AsRef<[u8]>>>(
        &mut self,
        model: &Equipment,
        selection: &[&str],
        read: impl FnMut(Digest) -> std::io::Result<B>,
    ) -> CatalogResult<MotionSet> {
        if model.clips.contains_key("") {
            return Err("empty motion name".into());
        }
        let file = MotionManifest {
            rig: model.rig.ok_or("model has no skeleton")?.hash,
            clips: model
                .clips
                .iter()
                .map(|(name, blob)| (name.clone(), blob.hash))
                .collect(),
            chains: Arc::default(),
        };
        self.prepare(&file, selection, read)
    }

    /// Load from a pack or memory. A failed request cannot publish a partial set
    /// or consume a caller's budget.
    pub fn prepare<B: Deref<Target: AsRef<[u8]>>>(
        &mut self,
        file: &MotionManifest,
        selection: &[&str],
        mut read: impl FnMut(Digest) -> std::io::Result<B>,
    ) -> CatalogResult<MotionSet> {
        if selection.iter().any(|name| !file.clips.contains_key(*name)) {
            return Err("unknown motion selection".into());
        }
        let rig = if let Some(rig) = self.rigs.get(&file.rig) {
            rig.clone()
        } else {
            let bytes = checked_read(file.rig, &mut read)?;
            Arc::new(MotionRig::decode(file.rig, bytes.deref().as_ref())?)
        };
        let parents = rig.skeleton().parents();
        for (role, chain) in file.chains.iter() {
            if role.is_empty()
                || chain.is_empty()
                || chain[0] >= parents.len()
                || chain
                    .windows(2)
                    .any(|p| parents.get(p[1]) != Some(&Some(p[0])))
            {
                return Err("invalid motion chain".into());
            }
        }
        let mut pending: BTreeMap<Digest, Arc<PoseClip>> = BTreeMap::new();
        let mut clips = BTreeMap::new();
        let mut remaining = self.remaining;
        let mut load = |name: &str, id| -> CatalogResult<()> {
            let clip = if let Some(c) = self.clips.get(&id).or_else(|| pending.get(&id)) {
                if !Arc::ptr_eq(c.skeleton(), rig.skeleton()) {
                    return Err("incompatible cached clip".into());
                }
                c.clone()
            } else {
                let bytes = checked_read(id, &mut read)?;
                let clip = Arc::new(rig.decode_clip(bytes.deref().as_ref(), remaining)?);
                remaining -= clip.timeline().frames() * rig.skeleton().joint_count();
                pending.insert(id, clip.clone());
                clip
            };
            clips.insert(name.to_owned(), clip);
            Ok(())
        };
        if selection.is_empty() {
            for (name, &id) in &file.clips {
                load(name, id)?;
            }
        } else {
            for &name in selection {
                load(name, file.clips[name])?;
            }
        }
        self.remaining = remaining;
        self.rigs.entry(file.rig).or_insert_with(|| rig.clone());
        self.clips.append(&mut pending);
        Ok(MotionSet {
            rig,
            chains: file.chains.clone(),
            clips,
        })
    }
}

fn checked_read<B: Deref<Target: AsRef<[u8]>>>(
    id: Digest,
    read: &mut impl FnMut(Digest) -> std::io::Result<B>,
) -> CatalogResult<B> {
    let data = read(id)?;
    if Digest::of(data.deref().as_ref()) != id {
        return Err(format!("motion content digest mismatch: {id}").into());
    }
    Ok(data)
}

impl MotionSet {
    /// Semantic paths are resolved by the cooker. Joint names and counts may differ by rig.
    pub fn chain(&self, role: &str) -> CatalogResult<&[usize]> {
        self.chains
            .get(role)
            .map(Vec::as_slice)
            .ok_or_else(|| format!("unknown chain {role}").into())
    }

    /// Last joint of a path, including single-joint sockets such as a prop mount.
    pub fn endpoint(&self, role: &str) -> CatalogResult<usize> {
        Ok(*self.chain(role)?.last().expect("prepared nonempty path"))
    }

    pub fn chains(&self) -> impl Iterator<Item = (&str, &[usize])> {
        self.chains.iter().map(|(k, v)| (k.as_str(), v.as_slice()))
    }

    pub fn rig(&self) -> &Arc<MotionRig> {
        &self.rig
    }
    pub fn clip(&self, name: &str) -> CatalogResult<&Arc<PoseClip>> {
        self.clips
            .get(name)
            .ok_or_else(|| format!("unprepared motion: {name}").into())
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.clips.keys().map(String::as_str)
    }
}

/// Mesh-local palette order and inverse binds. The renderer owns vertex
/// streams, so the binding retains no geometry or per-vertex influences.
pub struct MeshBinding {
    rig: Arc<MotionRig>,
    joints: Vec<(usize, Mat4)>,
}

impl MeshBinding {
    pub fn new(rig: &Arc<MotionRig>, mesh: &MeshBlob, skin: &SkinBlob) -> CatalogResult<Self> {
        if skin.skeleton != rig.id {
            return Err("mesh refers to a different rest skeleton".into());
        }
        let n = skin.joints.len();
        if n == 0
            || n > 65536
            || skin.inverse_bind.len() != n
            || mesh.vertices.is_empty()
            || skin.influences.len() != mesh.vertices.len()
            || skin
                .influences
                .iter()
                .any(|v| v.joints.iter().any(|&j| usize::from(j) >= n))
        {
            return Err("invalid mesh skin dimensions or palette index".into());
        }
        let mut joints = Vec::with_capacity(n);
        for (&joint, &[x, y, z]) in skin.joints.iter().zip(&skin.inverse_bind) {
            let m = Mat4::from_cols_array_2d(&[x, y, z, [0., 0., 0., 1.]]).transpose();
            if joint as usize >= rig.skeleton().joint_count()
                || !m.is_finite()
                || m.determinant() == 0.
                || !m.inverse().is_finite()
            {
                return Err("invalid mesh-to-rig binding".into());
            }
            joints.push((joint as usize, m));
        }
        Ok(Self {
            rig: rig.clone(),
            joints,
        })
    }

    pub fn rig(&self) -> &MotionRig {
        &self.rig
    }
    pub fn palette_len(&self) -> usize {
        self.joints.len()
    }

    #[cfg(feature = "rendering")]
    pub fn write_palette(
        &self,
        pose: &super::PoseWorkspace,
        out: &mut [super::Transform],
    ) -> super::PipelineResult<()> {
        if !Arc::ptr_eq(pose.skeleton(), self.rig.skeleton()) || out.len() != self.palette_len() {
            return Err("incorrect skeleton or output length".into());
        }
        for (dest, &(joint, inv)) in out.iter_mut().zip(&self.joints) {
            let model =
                Mat4::from_cols_array_2d(&pose.joint(joint).ok_or("pose does not cover mesh")?);
            let cols = (model * inv).to_cols_array_2d();
            *dest = super::Transform::new(std::array::from_fn(|row| cols.map(|c| c[row])))?;
        }
        Ok(())
    }
}
