//! Prepare the three display levels once per document. Selection only
//! changes the short list of active draws, never the renderer registries.
use super::super::geometry;
use super::{ManagedImage, Materials, Meshes, RenderObject, Result, WindowRenderer, upload};
use crate::studio::Preview;
use sashiko_renderer::material::{MaterialHandle, PbrParams};
use sashiko_vegetation::{cooked, tree::TRIANGLE_BUDGETS};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Plant {
    loaded: Option<Arc<Preview>>,
    images: Vec<ManagedImage>,
    materials: [Option<MaterialHandle>; 2],
    levels: [[Option<RenderObject>; 2]; TRIANGLE_BUDGETS.len()],
}

fn parameters(images: &[ManagedImage]) -> [PbrParams; 2] {
    let [mut wood, mut leaves] =
        cooked::renderer::tree_materials(|map| images[map as usize].snapshot().clone().into());
    // No sky probe in the isolated preview. Add fill independently of
    // the directional transmission response.
    wood.textures.emissive = wood.textures.base_color.clone();
    wood.factors.emissive_nits = [0.18, 0.20, 0.24];
    leaves.factors.emissive_nits = [0.46, 0.51, 0.44];
    [wood, leaves]
}

impl Plant {
    pub(super) fn matches(&self, preview: &Arc<Preview>) -> bool {
        self.loaded
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, preview))
    }

    /// Only called at a preparation boundary after the last GPU use.
    pub(super) fn prepare(
        &mut self,
        preview: &Arc<Preview>,
        renderer: &mut WindowRenderer,
        meshes: &mut Meshes,
        materials: &mut Materials,
    ) -> Result<()> {
        let old = self.loaded.as_deref().and_then(Preview::tree);
        let reuse = old
            .zip(preview.tree())
            .is_some_and(|(a, b)| Arc::ptr_eq(&a.maps, &b.maps));
        if !reuse {
            use cooked::TreeMap;
            let mut images = Vec::new();
            let params = match preview.as_ref() {
                Preview::Tree(t) => {
                    for (map, layer) in TreeMap::ALL.into_iter().zip(t.maps.layers()) {
                        images.push(upload(renderer, map.description(), &layer.mips())?);
                    }
                    parameters(&images).map(Some)
                }
                Preview::Herb(h) => {
                    for (map, bytes) in TreeMap::FOLIAGE
                        .into_iter()
                        .zip([h.maps.color_bytes(), h.maps.detail_bytes()])
                    {
                        images.push(upload(renderer, map.description(), &bytes)?);
                    }
                    let mut leaf = cooked::renderer::foliage_material(std::array::from_fn(|i| {
                        images[i].snapshot().clone().into()
                    }));
                    leaf.factors.emissive_nits = [0.38, 0.43, 0.37];
                    [None, Some(leaf)]
                }
            };
            for (slot, param) in self.materials.iter_mut().zip(params) {
                match (*slot, param) {
                    (Some(h), Some(p)) => materials.update_pbr(h, p)?,
                    (None, Some(p)) => *slot = Some(materials.create_pbr(p)?),
                    (Some(h), None) => {
                        materials.remove(h)?;
                        *slot = None;
                    }
                    (None, None) => {}
                }
            }
            self.images = images;
        }
        for (i, slots) in self.levels.iter_mut().enumerate() {
            let parts = match preview.as_ref() {
                Preview::Tree(t) => {
                    let l = &t.asset.lods[i];
                    [Some(&l.wood), Some(&l.foliage)]
                }
                Preview::Herb(h) => [None, Some(&h.asset.lods[i])],
            };
            for (part, (mesh, slot)) in parts.into_iter().zip(slots).enumerate() {
                let Some(mesh) = mesh.filter(|m| !m.indices.is_empty()) else {
                    if let Some(o) = slot.take() {
                        meshes.remove(o.mesh)?;
                    }
                    continue;
                };
                if old.is_some_and(|t| {
                    let o = &t.asset.lods[i];
                    Arc::ptr_eq(mesh, [&o.wood, &o.foliage][part])
                }) {
                    continue;
                }
                if let Some(o) = slot {
                    meshes.update(o.mesh, geometry::model(mesh)?)?;
                } else {
                    let handle = meshes.create(geometry::model(mesh)?)?;
                    *slot = Some(RenderObject::new(
                        handle,
                        self.materials[part].expect("visible plant material"),
                    ));
                }
            }
        }
        self.loaded = Some(preview.clone());
        Ok(())
    }

    pub(super) fn parts(&self) -> impl Iterator<Item = &RenderObject> {
        self.levels.iter().flatten().flatten()
    }

    pub(super) fn select(&self, lod: usize, foliage: bool, draws: &mut Vec<RenderObject>) {
        let [wood, leaves] = self.levels[lod];
        draws.extend(wood);
        if foliage {
            draws.extend(leaves);
        }
    }
}
