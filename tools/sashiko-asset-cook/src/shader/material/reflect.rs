//! Check the generated part of the raster ABI, including stage/register spaces.
//! DXC may prune any unused input, e.g. the entire opaque coverage block.
use super::*;
use sashiko_renderer_pbr::material::ArgumentLayout;
use std::collections::BTreeSet;

#[derive(Default)]
struct Interface {
    block: Option<usize>,
    images: BTreeSet<u32>,
    samplers: BTreeSet<u32>,
}
impl Interface {
    fn resource(&mut self, name: &str, kind: &str, binding: u32) -> Result<(), Error> {
        if !match kind {
            "sampler" => self.samplers.insert(binding),
            "texture2D" => self.images.insert(binding),
            _ => false,
        } {
            return Err(format!("unexpected or duplicate {name} at {binding}").into());
        }
        Ok(())
    }
    fn spirv(&mut self, reflection: &[u8]) -> Result<(), Error> {
        #[derive(Deserialize)]
        struct Item {
            set: u32,
            binding: u32,
            name: String,
            #[serde(rename = "type")]
            kind: String,
            block_size: Option<usize>,
        }
        let data: BTreeMap<String, serde_json::Value> = serde_json::from_slice(reflection)?;
        if !data.contains_key("entryPoints") {
            return Err("no SPIR-V entry point".into());
        }
        for key in [
            "ubos",
            "ssbos",
            "separate_images",
            "separate_samplers",
            "images",
            "textures",
        ] {
            let Some(group) = data.get(key) else { continue };
            for item in Vec::<Item>::deserialize(group)? {
                if item.set == 1 {
                    self.resource(&item.name, &item.kind, item.binding)?;
                } else if item.set == 0 && item.binding == 1 {
                    if key != "ubos" || self.block.is_some() {
                        return Err("invalid b1 descriptor".into());
                    }
                    self.block = Some(item.block_size.ok_or("missing block size")?);
                }
            }
        }
        Ok(())
    }
    fn dxil(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let text = std::str::from_utf8(bytes)?;
        let (header, resources) = text
            .split_once("; Resource Bindings:")
            .ok_or("missing DXIL resources")?;
        for row in resources
            .lines()
            .take_while(|s| s.is_empty() || s.starts_with(';'))
        {
            let words: Vec<_> = row.split_ascii_whitespace().collect();
            let [";", name, kind, _, dim, _, slot, count] = words[..] else {
                continue;
            };
            if slot == "cb1" {
                if name != "arguments" || kind != "cbuffer" || count != "1" || self.block.is_some()
                {
                    return Err("invalid b1 descriptor".into());
                }
                let size = header
                    .lines()
                    .find_map(|line| {
                        line.contains("} arguments;")
                            .then(|| line.split_once("Size:"))
                            .flatten()
                    })
                    .ok_or("missing arguments block size")?
                    .1;
                self.block = Some(size.trim().parse()?);
            } else if let Some(reg) = slot.strip_suffix(",space1") {
                let (prefix, ty) = match (kind, dim, count) {
                    ("texture", "2d", "1") => ('t', "texture2D"),
                    ("sampler", _, "1") => ('s', "sampler"),
                    _ => return Err(format!("unexpected {name} in space1").into()),
                };
                self.resource(
                    name,
                    ty,
                    reg.strip_prefix(prefix)
                        .ok_or("wrong register class")?
                        .parse()?,
                )?;
            }
        }
        Ok(())
    }
}

pub(super) fn check(
    layout: ArgumentLayout,
    format: ShaderFormat,
    bytes: &[u8],
) -> Result<(), Error> {
    let mut interface = Interface::default();
    match format {
        ShaderFormat::SpirV => interface.spirv(bytes)?,
        ShaderFormat::Dxil => interface.dxil(bytes)?,
        ShaderFormat::Wgsl => return Err("unsupported reflection".into()),
    }
    let Interface {
        block,
        images,
        samplers,
    } = interface;
    if block.is_some_and(|size| size != layout.bytes)
        || images.len() != samplers.len()
        || images.iter().any(|&slot| {
            slot as usize >= layout.maps
                || !samplers.contains(&ArgumentLayout::sampler_slot(slot as usize))
        })
        || !images.is_empty() && block.is_none()
    {
        return Err(format!(
            "expected {layout:?}, found {block:?} bytes, t{images:?}, s{samplers:?}"
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_registers_and_buffer_size_on_both_targets() {
        let layout = ArgumentLayout {
            projection: sashiko_renderer_pbr::material::MaterialProjection::Surface,
            maps: 1,
            bytes: 32,
            uv0: true,
            uv1: false,
            omit_tangent: false,
        };
        let dxil = "; } arguments; ; Offset: 0 Size: 32\n; Resource Bindings:\n; arguments cbuffer NA NA CB0 cb1 1\n; map0 texture f32 2d T0 t0,space1 1\n; state0 sampler NA NA S0 s12,space1 1";
        let spirv = r#"{"entryPoints":[{}],"ubos":[{"name":"Arguments","type":"_1","set":0,"binding":1,"block_size":32}],"separate_images":[{"type":"texture2D","set":1,"binding":0,"name":"map0"}],"separate_samplers":[{"type":"sampler","set":1,"binding":12,"name":"state0"}]}"#;
        for (format, data) in [(ShaderFormat::Dxil, dxil), (ShaderFormat::SpirV, spirv)] {
            check(layout, format, data.as_bytes()).unwrap();
            for bad in [data.replace("32", "16"), data.replace("12", "11")] {
                assert!(check(layout, format, bad.as_bytes()).is_err());
            }
        }
    }
}
