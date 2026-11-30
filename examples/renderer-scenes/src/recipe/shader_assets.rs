//! Opt-in Bistro acceptance for the offline material shader bundle.
//!
//! The shader bundle is verified against the reviewed Bistro programs before
//! the frame recipe uses those programs.

use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

use sashiko_renderer::{passes::pbr::ForwardPass, shader_assets::ShaderFormat};
use sashiko_renderer_core::program::ManagedRasterProgram;
use serde_json::Value;

use super::{Error, digest};

const MATERIAL: &str = "bistro/pbr";

#[derive(Clone, Debug)]
pub(super) struct Selection {
    pub manifest: PathBuf,
    pub programs: Option<Programs>,
}

#[derive(Clone, Debug)]
pub(super) struct Programs {
    pub forward: ManagedRasterProgram,
    pub blend: ManagedRasterProgram,
    pub shadow: ManagedRasterProgram,
}

impl Selection {
    pub(super) fn prepare(&mut self, api: &str) -> Result<(), Error> {
        let manifest: Value = serde_json::from_slice(&fs::read(&self.manifest)?)?;
        if manifest["schema_version"].as_u64() != Some(1) {
            return Err("unsupported Bistro shader manifest schema_version".into());
        }
        let bundle = Bundle {
            directory: self
                .manifest
                .parent()
                .ok_or("shader manifest has no parent")?,
            entries: manifest["programs"]
                .as_array()
                .ok_or("shader manifest has no programs array")?,
        };
        let format = match api {
            "vulkan" if cfg!(feature = "vulkan") => ShaderFormat::SpirV,
            "d3d12" if cfg!(all(windows, feature = "d3d12")) => ShaderFormat::Dxil,
            _ => return Err(invalid(format!("shader bundle backend {api} unavailable"))),
        };
        let (vertex, fragment) = bundle.raster(format, "bistro/forward")?;
        let forward = ForwardPass::Opaque
            .import(format, &vertex, &fragment)
            .map_err(|err| invalid(format!("bistro/forward opaque: {err}")))?;
        let blend = ForwardPass::Blend
            .import(format, &vertex, &fragment)
            .map_err(|err| invalid(format!("bistro/forward blend: {err}")))?;
        let (vertex, fragment) = bundle.raster(format, "bistro/shadow")?;
        let shadow = ForwardPass::Shadow
            .import(format, &vertex, &fragment)
            .map_err(|err| invalid(format!("bistro/shadow: {err}")))?;
        self.programs = Some(Programs {
            forward,
            blend,
            shadow,
        });
        Ok(())
    }
}

struct Bundle<'a> {
    directory: &'a Path,
    entries: &'a [Value],
}

impl Bundle<'_> {
    fn raster(&self, format: ShaderFormat, template: &str) -> Result<(Vec<u8>, Vec<u8>), Error> {
        let mut matches = self
            .entries
            .iter()
            .filter(|entry| entry["template"] == template && entry["material"] == MATERIAL);
        let entry = matches
            .next()
            .ok_or_else(|| invalid(format!("shader bundle has no {template} for {MATERIAL}")))?;
        if matches.next().is_some() {
            return Err(invalid(format!(
                "shader bundle repeats {template} for {MATERIAL}"
            )));
        }
        let extension = format.extension();
        Ok((
            self.read(&entry["vertex"], extension)?,
            self.read(&entry["fragment"], extension)?,
        ))
    }

    fn read(&self, stage: &Value, format: &str) -> Result<Vec<u8>, Error> {
        let path = stage[format]
            .as_str()
            .ok_or_else(|| invalid(format!("shader stage has no {format}")))?;
        let path = Path::new(path);
        if path.as_os_str().is_empty()
            || path
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(invalid(
                "shader artifact path must be relative to the bundle directory",
            ));
        }
        let path = self.directory.join(path);
        let bytes = fs::read(&path)?;
        if stage[format!("{format}_sha256")].as_str() != Some(digest(&bytes).as_str()) {
            return Err(invalid(format!(
                "shader artifact differs from the reviewed Bistro stage: {}",
                path.display()
            )));
        }
        Ok(bytes)
    }
}

fn invalid(message: impl Into<String>) -> Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into()).into()
}
