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
    clip: Option<Arc<PoseClip>>,
    pub workspace: Option<PoseWorkspace>,
    pub focus: Option<usize>,
    pub distance: Option<f32>,
    pub fov: f32,
    pub light: Option<super::Light>,
}

impl Preview {
    // The camera and skin palettes must use the same sample, including on seek.
    pub fn sample(&mut self) -> Result<()> {
        if let (Some(workspace), Some(clip)) = (&mut self.workspace, &self.clip) {
            clip.sample_at(self.tick, RATE).evaluate(workspace)?;
        }
        Ok(())
    }
    pub fn target(&self) -> Vec3 {
        if let Some(joint) = self.focus {
            let [x, y, z, _] = self.workspace.as_ref().unwrap().joint(joint).unwrap()[3];
            Vec3::new(x, y, z)
        } else {
            self.center
        }
    }
    // Fit the bounding sphere even at wide angles. Its angular radius is asin(r/d).
    fn lens_scale(&self) -> f32 {
        (super::DEFAULT_FOV * 0.5).to_radians().sin() / (self.fov * 0.5).to_radians().sin()
    }
    pub fn distance(&self, extent: [u32; 2]) -> f32 {
        self.distance.unwrap_or_else(|| {
            self.radius
                * 4.8
                * self.lens_scale()
                * (16. / 9. * extent[1] as f32 / extent[0] as f32).max(1.)
        })
    }
    pub fn zoom(&mut self, extent: [u32; 2], wheel: f32) {
        let d = self.distance(extent);
        self.distance = Some((d * 0.88_f32.powf(wheel)).clamp(
            (0.05 * self.radius).min(0.05),
            (20. * self.radius * self.lens_scale().max(1.)).max(1.),
        ));
    }
}

pub(super) struct Models {
    pub shaders: std::path::PathBuf,
    pub batch: ModelLoad,
    pub poses: Vec<ModelPose>,
    pub preview: Option<Preview>,
}

impl Models {
    pub fn load(
        bank: &Bank,
        assets: &Resources,
        folder: &Path,
        external: Option<AssetId>,
        clip: Option<usize>,
        options: &super::PreviewOptions<'_>,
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
                let rig = imported.as_ref().map(|set| set.rig());
                let focus = if let Some(name) = options.focus {
                    let rig = rig.ok_or("cannot focus a joint on a model without a rig")?;
                    Some(rig.joint(name).ok_or_else(|| {
                        let names = (0..rig.skeleton().joint_count())
                            .filter_map(|i| rig.name(i))
                            .collect::<Vec<_>>();
                        format!(
                            "unknown joint {name:?}. Available joints: {}",
                            names.join(", ")
                        )
                    })?)
                } else {
                    None
                };
                preview = Some(Preview {
                    workspace: rig.map(|r| PoseWorkspace::from_bind(r.bind_pose())),
                    focus,
                    distance: options.distance,
                    fov: options.fov,
                    light: options.light,
                    center: (lo + hi) * 0.5,
                    radius: ((hi - lo).length() * 0.5).max(0.001),
                    duration,
                    tick: 0,
                    clip,
                });
                rig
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
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::{Lab, Light, Player, PreviewOptions, stage};
    use sashiko::window::KeyCode;
    use std::ffi::OsString;

    #[test]
    fn preview_arguments() -> Result<()> {
        let args = [
            "--model",
            "folder",
            "id",
            "--view",
            "-90,30",
            "--distance",
            "0.7",
            "--fov",
            "6.5",
            "--light",
            "evening",
            "--focus",
            "head",
        ]
        .map(OsString::from);
        let options = PreviewOptions::parse(&args)?;
        assert_eq!(
            options.view,
            Some([-90_f32.to_radians(), 30_f32.to_radians()])
        );
        assert_eq!(options.focus, Some("head"));
        assert_eq!(options.distance, Some(0.7));
        assert_eq!(options.fov, 6.5);
        assert_eq!(PreviewOptions::parse(&args[..3])?.fov, 28.);
        for value in ["1", "120"] {
            PreviewOptions::parse(
                &["--model", "folder", "id", "--fov", value].map(OsString::from),
            )?;
        }
        assert!(matches!(options.light, Some(Light::Evening)));
        assert!(PreviewOptions::parse(&args[3..]).is_err());
        assert!(PreviewOptions::parse(&["--fov", "28"].map(OsString::from)).is_err());
        for (key, value) in [
            ("--view", "0"),
            ("--view", "NaN,0"),
            ("--view", "0,90"),
            ("--distance", "0"),
            ("--distance", "inf"),
            ("--fov", "0.99"),
            ("--fov", "120.1"),
            ("--fov", "NaN"),
            ("--fov", ""),
            ("--light", "moon"),
            ("--focus", ""),
        ] {
            assert!(
                PreviewOptions::parse(&["--model", "folder", "id", key, value].map(OsString::from))
                    .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn camera_tracks_the_sampled_hand_and_resets() -> Result<()> {
        let bank = Bank::load(&Resources(None).characters())?;
        let set = &bank.sets[0];
        let mut p = Player {
            preview: Some(Preview {
                center: Vec3::ZERO,
                radius: 1.,
                duration: 60,
                tick: 0,
                clip: Some(set.clip("walk")?.clone()),
                workspace: Some(PoseWorkspace::from_bind(set.rig().bind_pose())),
                focus: Some(set.endpoint("arm_l")?),
                distance: Some(0.3),
                fov: 28.,
                light: None,
            }),
            lab: Lab::new(&bank)?,
            speed: 2,
            pending: 0.,
            paused: true,
            bones: false,
            yaw: 90_f32.to_radians(),
            pitch: 30_f32.to_radians(),
        };
        let size = [800, 800];
        let mut last = None;
        for tick in [0, 12] {
            let preview = p.preview.as_mut().unwrap();
            preview.tick = tick;
            preview.sample()?;
            let target = preview.target();
            assert_ne!(last.replace(target), Some(target));
            let camera = stage::view(&p, size)?.camera;
            let offset = Vec3::from_array(camera.eye()) - target;
            assert!(
                (offset.length() - 0.3).abs() < 1e-6
                    && offset.x() > 0.25
                    && (offset.y() - 0.15).abs() < 1e-6
            );
            assert!(camera.near_far()[0] < 0.01);
        }
        let preview = p.preview.as_mut().unwrap();
        preview.zoom(size, 1000.);
        assert_eq!(preview.distance, Some(0.05));
        preview.zoom(size, -1000.);
        assert_eq!(preview.distance, Some(20.));
        p.command(KeyCode::Home)?;
        let preview = p.preview.as_mut().unwrap();
        assert_eq!(preview.target(), Vec3::ZERO);
        assert_eq!(preview.distance([1440, 810]), 4.8);
        assert_eq!((p.yaw, p.pitch), (0., 0.12));
        for fov in [1., 120.] {
            let preview = p.preview.as_mut().unwrap();
            preview.fov = fov;
            let full = preview.distance([1440, 810]);
            preview.zoom([1440, 810], -1.);
            assert!(preview.distance.unwrap() > full);
            preview.distance = None;
            let camera = stage::view(&p, [1440, 810])?.camera;
            let d = Vec3::from_array(camera.eye()).length();
            assert!(d * (fov * 0.5).to_radians().sin() > 1.);
            let [near, far] = camera.near_far();
            assert!(near < d - 1. && far > d + 1.);
        }
        Ok(())
    }
}
