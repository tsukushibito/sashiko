use super::{Result, Source, TexturePolicy, clip::Clip, geometry, skin};
use crate::{cache::Cache, read_sidecar, sidecar};
use sashiko_asset::{AssetId, Digest, Equipment, MeshBlob, Primitive, SkinBlob};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

pub(crate) fn cook(
    id: AssetId,
    path: &Path,
    root: &Path,
    policy: &TexturePolicy,
    output: &Path,
    cache: &mut Cache<'_>,
) -> Result<Equipment> {
    let meta = read_sidecar(&sidecar(path))?;
    let mut src = Source::load(path, root, policy, &BTreeMap::new(), Some(meta.scale))?;
    let mut notes = std::mem::take(&mut src.notes);
    let mut asset = Equipment::default();
    let mut names = HashSet::new();
    if !src.rig.joints.is_empty() {
        let bytes = src.rig.rest.encode()?;
        asset.rig = Some(
            cache.convert(id, "rig", &meta.scale.to_string(), &bytes, || {
                Ok(bytes.clone())
            })?,
        );
    }
    for animation in src.document.animations() {
        let Some(clip) = Clip::read(animation, &src.buffers, &src.rig, &mut names, &mut notes)?
        else {
            continue;
        };
        let digest = asset.rig.ok_or("animation without a rig")?.hash;
        let looping = meta.loops.contains(&clip.name);
        let mut inputs = clip.inputs.clone();
        inputs.extend(digest.to_bytes());
        inputs.extend(meta.scale.to_le_bytes());
        inputs.push(looping.into());
        for j in &src.rig.joints {
            for value in j.local.s.to_array().into_iter().chain(j.basis.to_array()) {
                inputs.extend(value.to_le_bytes());
            }
        }
        let recipe = cache.annotated(id, "clip", &clip.name, &inputs, |info| {
            clip.encode(&src.rig, digest, looping, &mut info.notes)
        })?;
        notes.extend(recipe.details.notes);
        asset.clips.insert(clip.name, recipe.object);
    }
    for name in &meta.loops {
        if !asset.clips.contains_key(name) {
            return Err(format!(
                "unknown loop {name:?}. Available clips: {:?}",
                asset.clips.keys().collect::<Vec<_>>()
            )
            .into());
        }
    }
    for note in notes {
        cache.note(id, note);
    }
    for i in 0..src.len() {
        let images = src
            .images(i)
            .iter()
            .map(|&(index, role)| {
                cache.convert(id, "image", &role.key(), src.image_inputs(index)?, || {
                    src.cook_image(index, role)
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let material = cache.convert(
            id,
            "material",
            "",
            &src.material_inputs(i, &images)?,
            || src.cook_material(i, output, &images),
        )?;

        let part = &src.parts[i];
        let node = src
            .document
            .nodes()
            .nth(part.node)
            .ok_or("missing mesh node")?;
        let attached = node.skin().is_some() || src.rig.nearest[part.node].is_some();
        let skeleton = asset.rig.map(|r| r.hash).filter(|_| attached);
        let key = src.geometry_key(i, &node, meta.scale)?;
        let mut skin_key = key.clone();
        if let Some(digest) = skeleton {
            skin_key.extend(digest.to_bytes());
        }

        // Either stage can miss independently, including during repair.
        let mut built = None;
        let mut build =
            |n: usize, skin: bool, info: &mut crate::cache::Details| -> Result<Vec<u8>> {
                if built.is_none() {
                    built = Some(src.draws(i, node.clone(), skeleton, &mut info.notes)?);
                }
                let draws = built.as_ref().unwrap();
                info.draws = Some(draws.len());
                let (mesh, palette) = draws.get(n).ok_or("invalid cached split count")?;
                if skin {
                    Ok(palette.as_ref().ok_or("missing skin")?.encode()?)
                } else {
                    Ok(mesh.encode()?)
                }
            };
        let mut count = 1;
        let mut n = 0;
        while n < count {
            let variant = n.to_string();
            let recipe =
                cache.annotated(id, "mesh", &variant, &key, |info| build(n, false, info))?;
            if n == 0 {
                count = recipe.details.draws.ok_or("missing cached draw count")?;
                for message in recipe.details.notes {
                    cache.note(
                        id,
                        format!(
                            "Mesh {} primitive {} on node {}. {message}",
                            part.mesh, part.primitive, part.node
                        ),
                    );
                }
            }
            let skin = if attached {
                Some(cache.convert(id, "skin", &variant, &skin_key, || {
                    build(n, true, &mut Default::default())
                })?)
            } else {
                None
            };
            asset.primitives.push(Primitive {
                mesh: recipe.object,
                material,
                images: images.clone(),
                skin,
            });
            n += 1;
        }
    }
    Ok(asset)
}

impl Source {
    fn geometry_key(&self, i: usize, node: &gltf::Node<'_>, scale: f64) -> Result<Vec<u8>> {
        use sha2::{Digest as _, Sha256};
        let mut hash = Sha256::new();
        hash.update(self.local_mesh_inputs(i)?);
        hash.update(scale.to_le_bytes());
        if let Some(skin) = node.skin() {
            hash.update([1]);
            for node in skin.joints() {
                let j =
                    self.rig.indices[node.index()].ok_or("skin joint outside selected scene")?;
                let joint = &self.rig.joints[j];
                hash.update(j.to_le_bytes());
                for value in joint
                    .world
                    .to_cols_array()
                    .into_iter()
                    .chain(joint.basis.to_array())
                {
                    hash.update(value.to_le_bytes());
                }
            }
            if let Some(a) = skin.inverse_bind_matrices() {
                super::accessor::Reader::new(a, &self.buffers)?.hash(&mut hash);
            }
        } else {
            hash.update([0]);
            for value in self.parts[i].transform.to_cols_array() {
                hash.update(value.to_le_bytes());
            }
            if let Some(j) = self.rig.nearest[node.index()] {
                hash.update(j.to_le_bytes());
            }
        }
        Ok(hash.finalize().to_vec())
    }

    fn draws(
        &self,
        i: usize,
        node: gltf::Node<'_>,
        skeleton: Option<Digest>,
        notes: &mut Vec<String>,
    ) -> Result<Vec<(MeshBlob, Option<SkinBlob>)>> {
        let part = &self.parts[i];
        let p = self.primitive(i);
        let influences = if let Some(skin) = node.skin() {
            let count = p
                .get(&gltf::Semantic::Positions)
                .ok_or("missing POSITION")?
                .count();
            skin::influences(&p, &self.buffers, count, skin.joints().len(), notes)?
        } else {
            Vec::new()
        };
        let mut surface = geometry::read(
            &p,
            &self.buffers,
            &part.material,
            &part.morph,
            influences,
            notes,
        )?;
        let binding =
            skin::Binding::read(node, &self.rig, &self.buffers, &mut surface, part.transform)?;
        let draws = binding.draws(&surface);
        if draws.len() > 1 {
            notes.push(format!(
                "Split into {} draws for the 128 joint limit.",
                draws.len()
            ));
        }
        // MikkTSpace must see faces across split boundaries.
        let full = crate::geometry::triangles(surface, binding.transform)?;
        let Some(skeleton) = skeleton else {
            return Ok(vec![(full.mesh, None)]);
        };
        let mut parts = Vec::new();
        for draw in draws {
            let mut palette = draw.palette(&binding, skeleton)?;
            let cooked = draw.extract(&full)?;
            palette.influences = cooked.influences;
            parts.push((cooked.mesh, Some(palette)));
        }
        Ok(parts)
    }
}
