//! Static glTF 2 equipment importer. The selected scene defines model-local space.
use glam::Mat4;
use gltf::{
    Document,
    mesh::{Mode, Semantic},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    error::Error,
    fs,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use crate::texture::{ImageRecipe, TexturePolicy};
mod geometry;
mod material;
pub(crate) mod tree;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(crate) use crate::image::ImageRole;

struct Part {
    mesh: usize,
    primitive: usize,
    transform: Mat4,
    material: Arc<material::SourceMaterial>,
}

pub(crate) struct Source {
    document: Document,
    buffers: Vec<Vec<u8>>,
    images: Vec<Option<Vec<u8>>>,
    parts: Vec<Part>,
}

// gltf-json's required-extension list is tied to its compiled-in features.
// We parse additional extensions below. Keep full core validation, including
// all checked indices, before following *any* document reference.
fn parse(bytes: &[u8]) -> Result<gltf::Gltf> {
    let file = gltf::Gltf::from_slice_without_validation(bytes)?;
    let mut root = file.document.into_json();
    for name in std::mem::take(&mut root.extensions_required) {
        match name.as_str() {
            "KHR_materials_emissive_strength"
            | "KHR_materials_ior"
            | "KHR_materials_specular"
            | "KHR_materials_clearcoat"
            | "KHR_materials_sheen"
            | "KHR_texture_transform" => (),
            _ => return Err(format!("unsupported required extension {name}").into()),
        }
    }
    Ok(gltf::Gltf {
        document: Document::from_json(root)?,
        blob: file.blob,
    })
}

impl Source {
    pub(crate) fn open(path: &Path, source_root: &Path, policy: &TexturePolicy) -> Result<Self> {
        Self::with_materials(path, source_root, policy, &BTreeMap::new())
    }

    pub(crate) fn with_materials(
        path: &Path,
        source_root: &Path,
        policy: &TexturePolicy,
        overrides: &BTreeMap<usize, PathBuf>,
    ) -> Result<Self> {
        let bytes = fs::read(path)?;
        let gltf = parse(&bytes)?;
        let document = gltf.document;
        let asset = &document.as_json().asset;
        if asset.version != "2.0" || asset.min_version.as_deref().is_some_and(|v| v != "2.0") {
            return Err(format!(
                "unsupported glTF version {} (minimum {:?})",
                asset.version, asset.min_version
            )
            .into());
        }
        if document.animations().next().is_some() || document.skins().next().is_some() {
            return Err("equipment requires a static, unskinned scene".into());
        }
        let root = path
            .canonicalize()?
            .parent()
            .ok_or("missing source directory")?
            .to_owned();
        let mut buffers = Vec::new();
        for buffer in document.buffers() {
            let data = match buffer.source() {
                gltf::buffer::Source::Uri(uri) => read_uri(source_root, &root, uri)?,
                gltf::buffer::Source::Bin => gltf.blob.clone().ok_or("missing BIN chunk")?,
            };
            if data.len() < buffer.length() {
                return Err(
                    format!("buffer {} shorter than declared byteLength", buffer.index()).into(),
                );
            }
            buffers.push(data);
        }
        for view in document.views() {
            let end = view
                .offset()
                .checked_add(view.length())
                .ok_or("buffer view size overflow")?;
            if end > view.buffer().length() {
                return Err(format!("buffer view {} exceeds declared buffer", view.index()).into());
            }
        }

        let model = path.canonicalize()?;
        let mut authored = HashMap::new();
        let mut loaded = HashMap::new();
        let mut extra = Vec::new();
        for (&index, path) in overrides {
            if index >= document.materials().len() {
                return Err(format!("no glTF material {index} to override").into());
            }
            let value = material::SourceMaterial::authored(
                path,
                policy,
                document.images().len(),
                &mut extra,
                &mut loaded,
            )
            .map_err(|e| format!("material {index}, {}: {e}", path.display()))?;
            authored.insert(Some(index), Arc::new(value));
        }
        let parts = scene_parts(
            &document,
            policy,
            model.strip_prefix(source_root)?,
            authored,
        )?;
        let selected = selected_images(&parts);
        let mut images = Vec::new();
        for image in document.images() {
            let data = if selected.contains(&image.index()) {
                Some(match image.source() {
                    gltf::image::Source::Uri { uri, .. } => read_uri(source_root, &root, uri)?,
                    gltf::image::Source::View { view, .. } => buffers[view.buffer().index()]
                        [view.offset()..view.offset() + view.length()]
                        .to_vec(),
                })
            } else {
                None
            };
            images.push(data);
        }
        images.extend(extra);
        Ok(Self {
            document,
            buffers,
            parts,
            images,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.parts.len()
    }

    fn primitive(&self, i: usize) -> gltf::Primitive<'_> {
        let part = &self.parts[i];
        self.document
            .meshes()
            .nth(part.mesh)
            .unwrap()
            .primitives()
            .nth(part.primitive)
            .unwrap()
    }

    pub(crate) fn mesh_inputs(&self, i: usize) -> Result<Vec<u8>> {
        let mut hash = Sha256::new();
        for v in self.parts[i].transform.to_cols_array() {
            hash.update(v.to_le_bytes());
        }
        hash.update(self.parts[i].material.geometry_key());
        geometry::hash_inputs(self.primitive(i), &self.buffers, &mut hash)?;
        Ok(hash.finalize().to_vec())
    }

    pub(crate) fn cook_mesh(&self, i: usize) -> Result<Vec<u8>> {
        geometry::cook(
            self.primitive(i),
            &self.buffers,
            self.parts[i].transform,
            &self.parts[i].material,
        )
    }

    pub(crate) fn material_index(&self, i: usize) -> Option<usize> {
        self.primitive(i).material().index()
    }

    pub(crate) fn local_primitive(&self, i: usize) -> (usize, usize) {
        (self.parts[i].mesh, self.parts[i].primitive)
    }

    pub(crate) fn placement(&self, i: usize) -> [[f32; 4]; 4] {
        self.parts[i].transform.to_cols_array_2d()
    }

    pub(crate) fn cook_local_mesh(&self, i: usize) -> Result<Vec<u8>> {
        geometry::cook(
            self.primitive(i),
            &self.buffers,
            Mat4::IDENTITY,
            &self.parts[i].material,
        )
    }

    pub(crate) fn local_mesh_inputs(&self, i: usize) -> Result<Vec<u8>> {
        let mut hash = Sha256::new();
        hash.update(self.parts[i].material.geometry_key());
        geometry::hash_inputs(self.primitive(i), &self.buffers, &mut hash)?;
        Ok(hash.finalize().to_vec())
    }

    pub(crate) fn material_inputs(
        &self,
        i: usize,
        images: &[sashiko_asset::BlobRef],
    ) -> Result<Vec<u8>> {
        self.parts[i].material.inputs(images)
    }

    pub(crate) fn cook_material(
        &self,
        i: usize,
        output: &Path,
        images: &[sashiko_asset::BlobRef],
    ) -> Result<Vec<u8>> {
        self.parts[i].material.cook(output, images)
    }

    pub(crate) fn images(&self, i: usize) -> &[(usize, ImageRecipe)] {
        &self.parts[i].material.images
    }

    pub(crate) fn image_inputs(&self, i: usize) -> Result<&[u8]> {
        self.images
            .get(i)
            .and_then(Option::as_deref)
            .ok_or_else(|| format!("missing image {i}").into())
    }

    pub(crate) fn cook_image(&self, i: usize, recipe: ImageRecipe) -> Result<Vec<u8>> {
        recipe.cook(self.image_inputs(i)?)
    }
}

fn scene_parts(
    document: &Document,
    policy: &TexturePolicy,
    model: &Path,
    mut materials: HashMap<Option<usize>, Arc<material::SourceMaterial>>,
) -> Result<Vec<Part>> {
    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next())
        .ok_or("missing scene")?;
    let mut nodes: Vec<_> = scene.nodes().map(|node| (node, Mat4::IDENTITY)).collect();
    nodes.reverse();
    let mut visited = HashSet::new();
    let mut parts = Vec::new();
    while let Some((node, parent)) = nodes.pop() {
        if !visited.insert(node.index()) {
            return Err(format!("repeated or cyclic node {}", node.index()).into());
        }
        let transform = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        if !transform.is_finite() || transform.row(3) != glam::Vec4::W {
            return Err(format!("node {} has invalid affine transform", node.index()).into());
        }
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                if primitive.mode() != Mode::Triangles || primitive.morph_targets().len() != 0 {
                    return Err(format!(
                        "mesh {} primitive {} needs static triangles without morph targets",
                        mesh.index(),
                        primitive.index()
                    )
                    .into());
                }
                for (semantic, _) in primitive.attributes() {
                    if !matches!(
                        semantic,
                        Semantic::Positions
                            | Semantic::Normals
                            | Semantic::Tangents
                            | Semantic::TexCoords(0 | 1)
                    ) {
                        return Err(format!(
                            "mesh {} unsupported attribute {semantic:?}",
                            mesh.index()
                        )
                        .into());
                    }
                }
                // A named glTF material has one graph for the whole document.
                // Vertex requirements still apply separately to each primitive.
                let material = match materials.entry(primitive.material().index()) {
                    std::collections::hash_map::Entry::Occupied(e) => Arc::clone(e.get()),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        Arc::clone(e.insert(Arc::new(material::SourceMaterial::read(
                            document,
                            primitive.material(),
                            policy,
                            model,
                        )?)))
                    }
                };
                material.check_uvs(&primitive)?;
                parts.push(Part {
                    mesh: mesh.index(),
                    primitive: primitive.index(),
                    transform,
                    material,
                });
            }
        }
        let children: Vec<_> = node.children().collect();
        nodes.extend(children.into_iter().rev().map(|child| (child, transform)));
    }
    if parts.is_empty() {
        return Err("scene contains no static mesh primitives".into());
    }
    Ok(parts)
}

fn selected_images(parts: &[Part]) -> HashSet<usize> {
    parts
        .iter()
        .flat_map(|p| p.material.images.iter().map(|(i, _)| *i))
        .collect()
}

/// Record the source path for each catalog image slot while resolving the exact
/// same scene/material selection used by the full importer. A .png can also
/// be used as a glTF buffer, in which case an image-only update is insufficient.
pub(super) enum ExternalUse {
    Buffer,
    Image {
        primitive: usize,
        slot: usize,
        role: ImageRecipe,
    },
}

pub(super) fn external_uses(
    bytes: &[u8],
    policy: &TexturePolicy,
    model: &Path,
) -> Result<Vec<(PathBuf, ExternalUse)>> {
    let document = parse(bytes)?.document;
    let mut uses = Vec::new();
    for buffer in document.buffers() {
        if let gltf::buffer::Source::Uri(uri) = buffer.source() {
            uses.push((decode_uri(uri)?, ExternalUse::Buffer));
        }
    }
    let images: Vec<_> = document.images().collect();
    for (primitive, part) in scene_parts(&document, policy, model, HashMap::new())?
        .iter()
        .enumerate()
    {
        for (slot, (index, role)) in part.material.images.iter().enumerate() {
            if let gltf::image::Source::Uri { uri, .. } = images[*index].source() {
                uses.push((
                    decode_uri(uri)?,
                    ExternalUse::Image {
                        primitive,
                        slot,
                        role: *role,
                    },
                ));
            }
        }
    }
    Ok(uses)
}

pub(super) fn decode_uri(uri: &str) -> Result<std::path::PathBuf> {
    // External relative files only. Resolve escaped UTF-8 before checking the path.
    let mut bytes = uri.bytes();
    let mut decoded = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let mut hex = || {
                bytes
                    .next()
                    .and_then(|b| char::from(b).to_digit(16))
                    .ok_or("invalid URI escape")
            };
            decoded.push((16 * hex()? + hex()?) as u8);
        } else {
            decoded.push(byte);
        }
    }
    let name = std::str::from_utf8(&decoded)?;
    if name.contains([':', '\\', '?', '#', '\0'])
        || name.is_empty()
        || Path::new(name).components().any(|c| {
            !matches!(
                c,
                Component::Normal(_) | Component::CurDir | Component::ParentDir
            )
        })
    {
        return Err(format!("unsupported asset URI {uri}").into());
    }
    Ok(name.into())
}

fn read_uri(source_root: &Path, directory: &Path, uri: &str) -> Result<Vec<u8>> {
    let resolved = directory
        .join(decode_uri(uri)?)
        .canonicalize()
        .map_err(|e| format!("reading {uri}: {e}"))?;
    if !resolved.starts_with(source_root) {
        return Err(format!("asset URI escapes source directory: {uri}").into());
    }
    Ok(fs::read(resolved)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_asset::{MaterialBlob, MeshBlob};

    #[test]
    fn comparison_equipment_preserves_mikk_uvs_and_mirrored_basis() -> Result<()> {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/equipment/source/comparison.gltf");
        let mut source = Source::open(
            &path,
            &path.parent().unwrap().canonicalize()?,
            &TexturePolicy::default(),
        )?;
        let mesh = MeshBlob::decode(&source.cook_mesh(0)?)?;
        // Indexed triangle corners from verification/scenes/renderer/pipeline/bistro/cook.py cook_primitive with
        // the pinned MikkTSpace generator and an identity model transform. Compare
        // attributes in draw order so equivalent vertex table layouts are accepted.
        let expected = [
            [-0.35, 0., 0.9916721, -0.12878859, -0.25, 0.1],
            [0.35, 0., 0.99825555, 0.05904074, 0.75, 0.2],
            [-0.175, 0.75, 0.97282594, 0.23153758, -0.1, 0.95],
            [0.35, 0., 0.99825555, 0.05904074, 0.75, 0.2],
            [0.175, 0.75, 0.85285133, 0.5221538, 0.9, 0.8],
            [-0.175, 0.75, 0.97282594, 0.23153758, -0.1, 0.95],
        ];
        assert_eq!(mesh.indices.len(), expected.len());
        for (&index, [x, y, tx, ty, u, v]) in mesh.indices.iter().zip(expected) {
            let vertex = mesh.vertices[index as usize];
            assert_eq!(vertex.position, [x, y, 0.5]);
            assert_eq!(vertex.normal, [0., 0., -1.]);
            assert_eq!(vertex.tangent[3], -1., "glTF tangent handedness");
            assert_eq!(vertex.uv, [u, v]);
            for (actual, reference) in vertex.tangent[..3].iter().zip([tx, ty, 0.]) {
                assert!(
                    (actual - reference).abs() <= 2e-6,
                    "{actual} vs {reference}"
                );
            }
        }

        let material = MaterialBlob::decode(&source.parts[0].material.blob.encode()?)?;
        let t = material.template();
        let [sashiko_material::Operation::Surface(surface)] = t.operations() else {
            panic!("expected one substrate")
        };
        let base = surface.base_color.sample.unwrap().0;
        let emission = surface.emission_nits.sample.unwrap().0;
        assert_eq!(source.images(0)[base], source.images(0)[emission]);
        assert_ne!(
            t.maps()[base].texture.sampler,
            t.maps()[emission].texture.sampler
        );
        let initial_key = source.mesh_inputs(0)?;
        source.parts[0].transform = Mat4::from_scale(glam::vec3(-2., 3., 1.5));
        assert_ne!(source.mesh_inputs(0)?, initial_key);
        let mirrored = MeshBlob::decode(&source.cook_mesh(0)?)?;
        for (original, reflected) in mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .zip(mirrored.indices.as_chunks::<3>().0)
        {
            for (&a, b) in original
                .iter()
                .zip([reflected[0], reflected[2], reflected[1]])
            {
                let a = mesh.vertices[a as usize];
                let b = mirrored.vertices[b as usize];
                assert_eq!(
                    b.position,
                    [-2. * a.position[0], 3. * a.position[1], 1.5 * a.position[2]]
                );
                assert_eq!(b.tangent[3], -a.tangent[3]);
                assert_eq!(b.uv, a.uv);
            }
        }
        Ok(())
    }
}
