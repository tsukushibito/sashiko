use crate::Error;
use sashiko_material::{DiffuseModel, Material};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};

pub const POLICY_FILE: &str = "diffuse-policy.json";

#[derive(Clone, Copy, Deserialize)]
#[serde(remote = "DiffuseModel", rename_all = "lowercase")]
enum ModelName {
    Lambert,
    Burley2012,
    Chan2018,
    Eon,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    #[serde(with = "ModelName")]
    default: DiffuseModel,
    materials: BTreeMap<String, Override>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Override {
    #[serde(with = "ModelName")]
    model: DiffuseModel,
    roughness: Option<f32>,
}

impl Policy {
    pub fn load(root: &Path) -> Result<Self, Error> {
        match fs::read(root.join(POLICY_FILE)) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn apply(&self, path: &Path, index: Option<usize>, factors: &mut Material) {
        factors.diffuse_model = self.default;
        factors.diffuse_roughness = None;
        if self.materials.is_empty() {
            return;
        }
        if let Some(index) = index {
            let key = format!(
                "{}#material:{index}",
                path.to_string_lossy().replace('\\', "/")
            );
            if let Some(value) = self.materials.get(&key) {
                factors.diffuse_model = value.model;
                factors.diffuse_roughness = value.roughness.map(Into::into);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_material_override_preserves_specular_roughness() {
        let config: Policy = serde_json::from_str(r#"{"default":"eon","materials":{"props/stone.glb#material:2":{"model":"burley2012","roughness":0.8}}}"#).unwrap();
        let mut factors = Material {
            roughness: 0.3.into(),
            ..Default::default()
        };
        let path = Path::new("props/stone.glb");
        config.apply(path, Some(2), &mut factors);
        assert_eq!(
            (
                factors.diffuse_model,
                factors.diffuse_roughness.clone(),
                factors.roughness.clone()
            ),
            (DiffuseModel::Burley2012, Some(0.8.into()), 0.3.into())
        );
        config.apply(path, Some(1), &mut factors);
        assert_eq!(
            (factors.diffuse_model, factors.diffuse_roughness),
            (DiffuseModel::Eon, None)
        );
        assert!(serde_json::from_str::<Policy>(r#"{"default":"unknown"}"#).is_err());
    }
}
