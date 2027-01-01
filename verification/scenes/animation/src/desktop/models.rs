use super::Result;
use crate::{
    RATE, Resources,
    lab::{Bank, MODELS},
};
use sashiko::{
    animation::{AnimationLibrary, DrawableModel, ModelLoad, ModelPose, PoseClip, PoseWorkspace},
    asset::{AssetId, Digest, Generation, ObjectStore},
    math::Vec3,
};
use sashiko_renderer_pbr::mesh::MeshCapacity;
use std::{fs, path::Path, sync::Arc};

pub(super) const COOK: &str = "Run python verification/scenes/animation/cook.py target/animation-lab --run to prepare the Lab. For an external model, run python verification/scenes/animation/cook.py FOLDER --materials and review the shader hashes.";

pub(super) struct Preview {
    pub center: Vec3,
    pub radius: f32,
    pub duration: u64,
    pub tick: u64,
    pub clip: Option<Arc<PoseClip>>,
}

impl Preview {
    pub fn update(
        &self,
        model: &mut ModelPose,
        meshes: &mut sashiko_renderer_pbr::mesh::Meshes,
        workspace: Option<&mut PoseWorkspace>,
    ) -> Result<()> {
        if let Some(workspace) = workspace {
            if let Some(clip) = &self.clip {
                clip.sample_at(self.tick, RATE).evaluate(workspace)?;
            }
            model.update(meshes, workspace)?;
        }
        Ok(())
    }
}

pub(super) struct Models {
    pub shaders: std::path::PathBuf,
    pub batch: ModelLoad,
    pub poses: Vec<ModelPose>,
    pub preview: Option<Preview>,
    pub workspace: Option<PoseWorkspace>,
}

impl Models {
    pub fn load(
        bank: &Bank,
        assets: &Resources,
        folder: &Path,
        external: Option<AssetId>,
        clip: Option<usize>,
    ) -> Result<Self> {
        let catalog = Generation::open(folder)?;
        let store = ObjectStore::new(folder);
        let mut sources = Vec::new();
        if let Some(id) = external {
            sources.push(catalog.equipment(&id)?);
        } else {
            let source = assets.characters();
            let inputs = if assets.0.is_none() {
                let data = fs::read(folder.join("lab-inputs.json"))?;
                let hashes: std::collections::BTreeMap<String, Digest> =
                    serde_json::from_slice(&data)?;
                if hashes.get("current") != Some(catalog.id()) {
                    return Err("stale Lab catalog".into());
                }
                Some(hashes)
            } else {
                None
            };
            for name in MODELS {
                let file = format!("{name}.glb");
                let sidecar = format!("{file}.meta.json");
                let bytes = fs::read(source.join(&sidecar))?;
                if let Some(inputs) = &inputs
                    && (inputs.get(&file) != Some(&Digest::of(&fs::read(source.join(&file))?))
                        || inputs.get(&sidecar) != Some(&Digest::of(&bytes)))
                {
                    return Err(format!("stale cook for {name}").into());
                }
                let meta: serde_json::Value = serde_json::from_slice(&bytes)?;
                let id = serde_json::from_value(meta["asset_id"].clone())?;
                sources.push(catalog.equipment(&id)?);
            }
        }
        let mut batch = ModelLoad::new(
            store.clone(),
            MeshCapacity {
                meshes: 3 + sources.iter().map(|s| s.primitives.len()).sum::<usize>(),
                retired_mesh_versions: 0,
            },
        )?;
        let mut poses = Vec::new();
        let mut preview = None;
        let mut workspace = None;
        for (i, source) in sources.into_iter().enumerate() {
            let imported;
            let rig = if external.is_some() {
                let mut min = [f32::INFINITY; 3];
                let mut max = [f32::NEG_INFINITY; 3];
                for part in &source.primitives {
                    for vertex in &store.load(&part.mesh)?.mesh()?.vertices {
                        for j in 0..3 {
                            min[j] = min[j].min(vertex.position[j]);
                            max[j] = max[j].max(vertex.position[j]);
                        }
                    }
                }
                let (lo, hi) = (Vec3::from_array(min), Vec3::from_array(max));
                let selected = match (clip, source.clips.is_empty()) {
                    (None, true) => None,
                    (index, _) => Some(
                        source
                            .clips
                            .keys()
                            .nth(
                                index
                                    .unwrap_or(1)
                                    .checked_sub(1)
                                    .ok_or("clip numbers start at 1")?,
                            )
                            .ok_or("clip outside catalog")?
                            .as_str(),
                    ),
                };
                imported = source
                    .rig
                    .map(|_| {
                        AnimationLibrary::new(8_000_000).prepare_stored(
                            source,
                            selected.as_slice(),
                            &store,
                        )
                    })
                    .transpose()?;
                let clip = if let (Some(set), Some(name)) = (&imported, selected) {
                    println!(
                        "Playing {name} ({:?})",
                        source.clips.keys().collect::<Vec<_>>()
                    );
                    Some(set.clip(name)?.clone())
                } else {
                    None
                };
                let duration = clip.as_ref().map_or(1, |c| {
                    let t = c.timeline();
                    (t.frames() as u64 * u64::from(RATE.get()))
                        .div_ceil(u64::from(t.sample_rate().get()))
                });
                preview = Some(Preview {
                    center: (lo + hi) * 0.5,
                    radius: ((hi - lo).length() * 0.5).max(0.001),
                    duration,
                    tick: 0,
                    clip,
                });
                workspace = imported
                    .as_ref()
                    .map(|set| PoseWorkspace::from_bind(set.rig().bind_pose()));
                imported.as_ref().map(|set| set.rig())
            } else {
                Some(bank.sets[i].rig())
            };
            let model = DrawableModel::load(&mut batch, source, rig, |_| None)?;
            poses.push(model.instantiate(&mut batch.meshes)?);
        }
        Ok(Self {
            shaders: folder.join("shaders"),
            batch,
            poses,
            preview,
            workspace,
        })
    }
}
