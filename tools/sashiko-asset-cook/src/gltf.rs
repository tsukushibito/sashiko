//! glTF 2 equipment importer. The selected scene defines model-local space.
use glam::Mat4;
use gltf::{
    Document,
    mesh::{Mode, Semantic},
};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    error::Error,
    fs,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use crate::texture::{ImageRecipe, TexturePolicy};
mod accessor;
mod clip;
mod document;
pub(crate) mod equipment;
mod geometry;
pub(crate) mod material;
mod rig;
mod skin;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod tree;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(crate) use crate::image::ImageRole;

struct Part {
    node: usize,
    morph: Vec<f32>,
    mesh: usize,
    primitive: usize,
    transform: Mat4,
    material: Arc<material::SourceMaterial>,
}

pub(crate) struct Source {
    path: PathBuf,
    printed: RefCell<HashSet<String>>,
    document: Document,
    rig: rig::Rig,
    notes: Vec<String>,
    buffers: Vec<Vec<u8>>,
    images: Vec<Option<Vec<u8>>>,
    parts: Vec<Part>,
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
        let mut source = Self::load(path, source_root, policy, overrides, None)?;
        for message in std::mem::take(&mut source.notes) {
            source.print_note(message);
        }
        Ok(source)
    }

    fn load(
        path: &Path,
        source_root: &Path,
        policy: &TexturePolicy,
        overrides: &BTreeMap<usize, PathBuf>,
        scale: Option<f64>,
    ) -> Result<Self> {
        let bytes = fs::read(path)?;
        let mut notes = Vec::new();
        let gltf = document::parse(&bytes, &mut notes)?;
        let document = gltf.document;
        let asset = &document.as_json().asset;
        if asset.version != "2.0" || asset.min_version.as_deref().is_some_and(|v| v != "2.0") {
            return Err(format!(
                "unsupported glTF version {} (minimum {:?})",
                asset.version, asset.min_version
            )
            .into());
        }
        if scale.is_none()
            && (document.animations().next().is_some() || document.skins().next().is_some())
        {
            return Err("scene and tree require static models without skins or animations".into());
        }
        let root = path
            .canonicalize()?
            .parent()
            .ok_or("missing source directory")?
            .to_owned();
        let mut bin = gltf.blob;
        let mut buffers = Vec::new();
        for buffer in document.buffers() {
            let data = match buffer.source() {
                gltf::buffer::Source::Uri(uri) => read_uri(source_root, &root, uri)?,
                gltf::buffer::Source::Bin => bin.take().ok_or("missing BIN chunk")?,
            };
            if data.len() < buffer.length() {
                return Err(
                    format!("buffer {} shorter than declared byteLength", buffer.index()).into(),
                );
            }
            buffers.push(data);
        }
        let scene = rig::Scene::read(&document, scale.unwrap_or(1.), &mut notes)?;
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
            &scene,
            &mut notes,
        )?;
        let selected = selected_images(&parts);
        let mut images = Vec::new();
        for image in document.images() {
            let data = if selected.contains(&image.index()) {
                Some(match image.source() {
                    gltf::image::Source::Uri { uri, .. } => read_uri(source_root, &root, uri)
                        .map_err(|e| {
                            format!(
                                "image {} {}: {e}",
                                image.index(),
                                image.name().unwrap_or("")
                            )
                        })?,
                    gltf::image::Source::View { view, .. } => view_bytes(&view, &buffers)?.to_vec(),
                })
            } else {
                None
            };
            images.push(data);
        }
        images.extend(extra);
        Ok(Self {
            path: model,
            printed: RefCell::default(),
            document,
            buffers,
            parts,
            rig: scene.rig,
            notes,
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

    pub(crate) fn cook_mesh(&self, i: usize) -> Result<Vec<u8>> {
        let mut notes = Vec::new();
        let result = self.static_mesh(i, self.parts[i].transform, &mut notes);
        self.print_mesh_notes(i, &notes);
        result
    }

    fn print_note(&self, message: String) {
        let mut printed = self.printed.borrow_mut();
        if !printed.contains(&message) {
            eprintln!("{}: {message}", self.path.display());
            printed.insert(message);
        }
    }

    pub(crate) fn print_mesh_notes(&self, i: usize, notes: &[String]) {
        let (mesh, primitive) = self.local_primitive(i);
        for message in notes {
            self.print_note(format!("mesh {mesh} primitive {primitive}: {message}"));
        }
    }

    fn static_mesh(&self, i: usize, transform: Mat4, notes: &mut Vec<String>) -> Result<Vec<u8>> {
        let part = &self.parts[i];
        let input = geometry::read(
            &self.primitive(i),
            &self.buffers,
            &part.material,
            &part.morph,
            Vec::new(),
            notes,
        )?;
        Ok(crate::geometry::triangles(input, transform)?
            .mesh
            .encode()?)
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

    pub(crate) fn cook_local_mesh(&self, i: usize, notes: &mut Vec<String>) -> Result<Vec<u8>> {
        self.static_mesh(i, Mat4::IDENTITY, notes)
    }

    pub(crate) fn local_mesh_inputs(&self, i: usize) -> Result<Vec<u8>> {
        let mut hash = Sha256::new();
        hash.update(self.parts[i].material.geometry_key());
        for set in self.parts[i].material.sets {
            hash.update(set.to_le_bytes());
        }
        for w in &self.parts[i].morph {
            hash.update(w.to_le_bytes());
        }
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
        recipe.cook(self.image_inputs(i)?).map_err(|e| {
            let name = self
                .document
                .images()
                .nth(i)
                .and_then(|v| {
                    v.name().or_else(|| match v.source() {
                        gltf::image::Source::Uri { uri, .. } if !uri.starts_with("data:") => {
                            Some(uri)
                        }
                        _ => None,
                    })
                })
                .unwrap_or("");
            format!("image {i} {name}: {e}").into()
        })
    }
}

fn view_bytes<'a>(view: &gltf::buffer::View<'_>, buffers: &'a [Vec<u8>]) -> Result<&'a [u8]> {
    let end = view
        .offset()
        .checked_add(view.length())
        .ok_or("buffer view size overflow")?;
    let buffer = view.buffer();
    if end > buffer.length() {
        return Err(format!("buffer view {} exceeds declared buffer", view.index()).into());
    }
    buffers
        .get(buffer.index())
        .and_then(|b| b.get(view.offset()..end))
        .ok_or_else(|| "invalid bufferView range".into())
}

fn scene_parts(
    document: &Document,
    policy: &TexturePolicy,
    model: &Path,
    mut materials: HashMap<Option<usize>, Arc<material::SourceMaterial>>,
    scene: &rig::Scene,
    notes: &mut Vec<String>,
) -> Result<Vec<Part>> {
    let mut parts = Vec::new();
    let nodes: Vec<_> = document.nodes().collect();
    for &index in &scene.order {
        let node = &nodes[index];
        let transform = scene.transforms[index];
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                let label = format!(
                    "mesh {} primitive {} on node {index}",
                    mesh.index(),
                    primitive.index()
                );
                if !matches!(
                    primitive.mode(),
                    Mode::Triangles | Mode::TriangleFan | Mode::TriangleStrip
                ) {
                    notes.push(format!("Skipped {label} ({:?}).", primitive.mode()));
                    continue;
                }
                if node.skin().is_none() && !transform.inverse().is_finite() {
                    notes.push(format!("Skipped {label} with singular transform."));
                    continue;
                }
                if primitive.morph_targets().len() > 0 {
                    notes.push(format!("Imported morph targets at rest on {label}."));
                }
                if node.skin().is_none()
                    && primitive
                        .attributes()
                        .any(|(s, _)| matches!(s, Semantic::Joints(_) | Semantic::Weights(_)))
                {
                    notes.push(format!("Ignored skin attributes on unskinned {label}."));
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
                            notes,
                        )?)))
                    }
                };
                for set in material.missing_uvs(&primitive) {
                    notes.push(format!("Used zeros for missing TEXCOORD_{set} on {label}."));
                }
                parts.push(Part {
                    node: index,
                    morph: node
                        .weights()
                        .or_else(|| mesh.weights())
                        .unwrap_or_default()
                        .to_vec(),
                    mesh: mesh.index(),
                    primitive: primitive.index(),
                    transform,
                    material,
                });
            }
        }
    }
    if parts.is_empty() {
        return Err(format!("scene contains no triangle primitives. {}", notes.join(" ")).into());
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
        parts: usize,
        sampled: bool,
        slot: usize,
        role: ImageRecipe,
    },
}

pub(super) fn external_uses(
    bytes: &[u8],
    policy: &TexturePolicy,
    model: &Path,
) -> Result<Vec<(PathBuf, ExternalUse)>> {
    let document = document::parse(bytes, &mut Vec::new())?.document;
    let scene = rig::Scene::read(&document, 1., &mut Vec::new())?;
    let mut uses = Vec::new();
    for buffer in document.buffers() {
        if let gltf::buffer::Source::Uri(uri) = buffer.source()
            && !uri.starts_with("data:")
        {
            uses.push((decode_uri(uri)?, ExternalUse::Buffer));
        }
    }
    let images: Vec<_> = document.images().collect();
    let parts = scene_parts(
        &document,
        policy,
        model,
        HashMap::new(),
        &scene,
        &mut Vec::new(),
    )?;
    for (primitive, part) in parts.iter().enumerate() {
        for (slot, (index, role)) in part.material.images.iter().enumerate() {
            if let gltf::image::Source::Uri { uri, .. } = images[*index].source()
                && !uri.starts_with("data:")
            {
                uses.push((
                    decode_uri(uri)?,
                    ExternalUse::Image {
                        primitive,
                        parts: parts.len(),
                        sampled: part.material.needs_pixels(),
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
    let decoded = unescape(uri)?;
    let name = std::str::from_utf8(&decoded)?;
    external_path(name, uri)
}

fn unescape(uri: &str) -> Result<Vec<u8>> {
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
    Ok(decoded)
}

fn external_path(name: &str, uri: &str) -> Result<PathBuf> {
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
    if let Some(data) = uri.strip_prefix("data:") {
        use base64::Engine;
        let (media, encoded) = data.split_once(',').ok_or("invalid data URI")?;
        if !media.ends_with(";base64") {
            return Err("expected base64 data URI".into());
        }
        let decoded;
        let bytes = if encoded.contains('%') {
            decoded = unescape(encoded)?;
            &decoded[..]
        } else {
            encoded.as_bytes()
        };
        let engine = if bytes.len().is_multiple_of(4) {
            base64::engine::general_purpose::STANDARD
        } else {
            base64::engine::general_purpose::STANDARD_NO_PAD
        };
        return Ok(engine.decode(bytes)?);
    }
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
mod comparison {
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

        source.parts[0].transform = Mat4::from_scale(glam::vec3(-2., 3., 1.5));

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
