//! Resolve the selected glTF scene through the same checked importer used
//! by equipment. Tree captures need only the base colour and coverage.
use super::{Result, Source, TexturePolicy};
use sashiko_asset::MeshBlob;
use sashiko_vegetation_cook::{
    Mesh, Vertex,
    cook::{Surface, TreeSource, cook_tree},
};
use std::{fs, path::Path, sync::Arc};

pub(crate) fn run(source: &Path, output: &Path) -> Result<()> {
    if output.extension().is_none_or(|ext| ext != "tree") {
        return Err("expected a .tree destination".into());
    }
    let path = source.canonicalize()?;
    if output.canonicalize().is_ok_and(|p| p == path) {
        return Err("tree output cannot overwrite its source".into());
    }
    let model = Source::open(
        &path,
        path.parent().ok_or("missing source directory")?,
        &TexturePolicy::default(),
    )?;
    let mut primitives = Vec::with_capacity(model.len());
    for i in 0..model.len() {
        let blob = MeshBlob::decode(&model.cook_mesh(i)?)?;
        let uv = model.parts[i].material.base_uv();
        let vertices = blob
            .vertices
            .into_iter()
            .map(|v| Vertex {
                position: v.position.into(),
                normal: v.normal.into(),
                uv: uv.apply(if uv.set == 1 {
                    v.uv1.expect("material UV was checked while cooking")
                } else {
                    v.uv
                }),
                tangent: v.tangent,
                wind: [0.; 2],
            })
            .collect();
        let mesh = Mesh {
            vertices,
            indices: blob.indices,
        };
        let material = model.primitive(i).material();
        let base = material.pbr_metallic_roughness();
        let mut surface = Surface::solid([255; 4]);
        if let Some(info) = base.base_color_texture() {
            let index = info.texture().source().index();
            let data = crate::image::decode(model.image_inputs(index)?)?;
            surface.extent = [data.width, data.height];
            surface.rgba = data.rgba.into();
        }
        surface.factor = base.base_color_factor();
        surface.cutoff = match material.alpha_mode() {
            gltf::material::AlphaMode::Opaque => None,
            gltf::material::AlphaMode::Mask => Some(material.alpha_cutoff().unwrap_or(0.5)),
            gltf::material::AlphaMode::Blend => {
                return Err("trees require opaque or masked materials".into());
            }
        };
        primitives.push((Arc::new(mesh), surface));
    }
    let tree = cook_tree(TreeSource::Static(primitives))?;
    fs::write(output, tree.encode())?;
    println!("{} parts, 4 mesh levels, 9 views", tree.parts.len());
    Ok(())
}
