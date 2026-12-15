//! A library is a preparation-time cache shared by all appearances of a rig.
//! Mesh selection, inverse binds and materials never enter the animation cache key.
use super::{CatalogResult, ClipTimeline, Digest, LocalPose, PoseClip, Skeleton, TimelineAsset};
use glam::{Mat4, Quat, Vec3};
use sashiko_asset::{
    motion::{LocalTracks, RestSkeleton},
    skin::SkinBinding,
};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path, sync::Arc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    rig: Digest,
    clips: BTreeMap<String, Digest>,
    #[serde(default)]
    chains: BTreeMap<String, Vec<usize>>,
    mesh: Option<Digest>,
}

/// Parse once when preparing several clip selections from the same asset.
/// A selection keeps only its own clip handles and the shared chain table.
pub struct MotionManifest {
    rig: Digest,
    clips: BTreeMap<String, Digest>,
    chains: Arc<BTreeMap<String, Vec<usize>>>,
    mesh: Option<Digest>,
}

impl MotionManifest {
    pub fn parse(data: &[u8]) -> CatalogResult<Self> {
        let file: Manifest = serde_json::from_slice(data)?;
        if file.version != 1 || file.clips.is_empty() || file.clips.contains_key("") {
            return Err("invalid motion manifest".into());
        }
        Ok(Self {
            rig: file.rig,
            clips: file.clips,
            chains: Arc::new(file.chains),
            mesh: file.mesh,
        })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.clips.keys().map(String::as_str)
    }

    /// Load just the clock, root trajectory and event tracks. This checks
    /// the file digest, skeleton identity and timeline contract. Only
    /// [AnimationLibrary::prepare] also decodes and validates joint samples.
    pub fn timeline<B: AsRef<[u8]>>(
        &self,
        name: &str,
        mut read: impl FnMut(&str) -> std::io::Result<B>,
    ) -> CatalogResult<ClipTimeline> {
        let id = *self.clips.get(name).ok_or("unknown motion selection")?;
        let bytes = checked_read(id, "sclip", &mut read)?;
        let (_, timeline) = decode_timeline(self.rig, bytes.as_ref())?;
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
    skeleton: Arc<Skeleton>,
    rest: RestSkeleton,
    bind: Vec<Mat4>,
}

impl MotionRig {
    fn decode(id: Digest, bytes: &[u8]) -> CatalogResult<Self> {
        let rest = RestSkeleton::decode(bytes)?;
        let skeleton = Skeleton::new(rest.joints.iter().map(|j| j.parent).collect())?;
        let mut bind: Vec<Mat4> = Vec::with_capacity(rest.joints.len());
        for joint in &rest.joints {
            let local = joint.local;
            let scale = Vec3::from_array(local.scale);
            let rotation = Quat::from_array(local.rotation);
            if !rotation.is_normalized() || !scale.is_finite() || scale.min_element() <= 0. {
                return Err("invalid joint rest transform".into());
            }
            let m = Mat4::from_scale_rotation_translation(
                scale,
                rotation.normalize(),
                local.translation.into(),
            );
            let m = joint.parent.map_or(m, |p| bind[p] * m);
            if !m.is_finite() || !m.inverse().is_finite() {
                return Err("invalid rest hierarchy".into());
            }
            bind.push(m);
        }
        Ok(Self {
            id,
            skeleton,
            rest,
            bind,
        })
    }

    pub fn skeleton(&self) -> &Arc<Skeleton> {
        &self.skeleton
    }
    pub fn joint(&self, name: &str) -> Option<usize> {
        self.rest.joints.iter().position(|j| j.name == name)
    }
    pub fn name(&self, index: usize) -> Option<&str> {
        self.rest.joints.get(index).map(|j| j.name.as_str())
    }
    pub fn bind_matrix(&self, index: usize) -> Option<[[f32; 4]; 4]> {
        self.bind.get(index).map(Mat4::to_cols_array_2d)
    }
    pub fn id(&self) -> Digest {
        self.id
    }

    fn decode_clip(&self, bytes: &[u8], budget: usize) -> CatalogResult<PoseClip> {
        let (tracks, timeline) = decode_timeline(self.id, bytes)?;
        let count = self
            .skeleton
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
            self.skeleton.clone(),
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
    mesh: Option<Digest>,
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
        self.prepare(&manifest, selection, |key| fs::read(dir.join(key)))
    }

    /// Load from a pack or memory. A failed request cannot publish a partial set
    /// or consume a caller's budget.
    pub fn prepare<B: AsRef<[u8]>>(
        &mut self,
        file: &MotionManifest,
        selection: &[&str],
        mut read: impl FnMut(&str) -> std::io::Result<B>,
    ) -> CatalogResult<MotionSet> {
        if selection.iter().any(|name| !file.clips.contains_key(*name)) {
            return Err("unknown motion selection".into());
        }
        let rig = if let Some(rig) = self.rigs.get(&file.rig) {
            rig.clone()
        } else {
            let bytes = checked_read(file.rig, "srig", &mut read)?;
            Arc::new(MotionRig::decode(file.rig, bytes.as_ref())?)
        };
        let parents = rig.skeleton.parents();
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
                let bytes = checked_read(id, "sclip", &mut read)?;
                let clip = Arc::new(rig.decode_clip(bytes.as_ref(), remaining)?);
                remaining -= clip.timeline().frames() * rig.skeleton.joint_count();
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
            mesh: file.mesh,
        })
    }
}

fn checked_read<B: AsRef<[u8]>>(
    id: Digest,
    ext: &str,
    read: &mut impl FnMut(&str) -> std::io::Result<B>,
) -> CatalogResult<B> {
    let key = format!("{id}.{ext}");
    let data = read(&key)?;
    if Digest::of(data.as_ref()) != id {
        return Err(format!("motion content digest mismatch: {key}").into());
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
    pub fn load_mesh<B: AsRef<[u8]>>(
        &self,
        mut read: impl FnMut(&str) -> std::io::Result<B>,
    ) -> CatalogResult<MeshBinding> {
        let data = checked_read(
            self.mesh.ok_or("no mesh in motion set")?,
            "smesh",
            &mut read,
        )?;
        let mesh = SkinBinding::decode(data.as_ref())?;
        if mesh.skeleton != self.rig.id {
            return Err("mesh refers to a different rest skeleton".into());
        }
        let mut inverse = Vec::with_capacity(mesh.joints.len());
        for (&j, rows) in mesh.joints.iter().zip(&mesh.inverse_bind) {
            let [x, y, z] = *rows;
            let m = Mat4::from_cols_array_2d(&[x, y, z, [0., 0., 0., 1.]]).transpose();
            if j as usize >= self.rig.skeleton.joint_count()
                || !m.is_finite()
                || !m.inverse().is_finite()
            {
                return Err("invalid mesh-to-rig binding".into());
            }
            inverse.push(m);
        }
        Ok(MeshBinding {
            rig: self.rig.clone(),
            mesh,
            inverse,
        })
    }
}

/// Skinning input prepared for a specific rest skeleton. A mesh can bind
/// only a subset of the rig and can use a different palette order.
pub struct MeshBinding {
    rig: Arc<MotionRig>,
    mesh: SkinBinding,
    inverse: Vec<Mat4>,
}
impl MeshBinding {
    pub fn skin(&self) -> &SkinBinding {
        &self.mesh
    }
    pub fn rig(&self) -> &MotionRig {
        &self.rig
    }
    pub fn palette_len(&self) -> usize {
        self.inverse.len()
    }

    #[cfg(feature = "rendering")]
    pub fn mesh_data(&self) -> super::PipelineResult<super::MeshData> {
        let (vertices, weights) = super::render_vertices(&self.mesh.vertices)?;
        Ok(super::MeshData::skinned_pbr(
            &vertices,
            &self.mesh.indices,
            self.palette_len(),
            &weights,
        )?)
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
        for ((dest, &joint), inv) in out.iter_mut().zip(&self.mesh.joints).zip(&self.inverse) {
            let model = Mat4::from_cols_array_2d(
                &pose
                    .joint(joint as usize)
                    .ok_or("pose does not cover mesh")?,
            );
            let cols = (model * *inv).to_cols_array_2d();
            *dest = super::Transform::new(std::array::from_fn(|row| cols.map(|c| c[row])))?;
        }
        Ok(())
    }
}
