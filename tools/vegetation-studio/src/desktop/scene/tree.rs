//! Prepare the three display levels once per document. Selection only
//! changes the short list of active draws, never the renderer registries.
use super::super::geometry;
use super::{
    ManagedImage, Materials, Meshes, RenderObject, Result, WindowRenderer, descriptions, upload,
};
use crate::studio::Preview;
use sashiko_renderer::material::{MaterialHandle, PbrParams};
use sashiko_vegetation::{TRIANGLE_BUDGETS, cooked};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Tree {
    loaded: Option<Arc<Preview>>,
    images: Vec<ManagedImage>,
    materials: Option<[MaterialHandle; 2]>,
    levels: [[Option<RenderObject>; 2]; TRIANGLE_BUDGETS.len()],
}

fn parameters(images: &[ManagedImage]) -> [PbrParams; 2] {
    let [mut wood, mut leaves] =
        cooked::materials(|map| images[map as usize].snapshot().clone().into());
    // No sky probe in the isolated preview. Add fill independently of
    // the directional transmission response.
    wood.textures.emissive = wood.textures.base_color.clone();
    wood.factors.emissive_nits = [0.18, 0.20, 0.24];
    leaves.factors.emissive_nits = [0.46, 0.51, 0.44];
    [wood, leaves]
}

impl Tree {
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
        if self
            .loaded
            .as_ref()
            .is_none_or(|p| !Arc::ptr_eq(&p.maps, &preview.maps))
        {
            let maps = &preview.maps;
            let mut images = Vec::with_capacity(cooked::TreeMap::ALL.len());
            for (desc, layer) in descriptions(maps).into_iter().zip(maps.layers()) {
                images.push(upload(renderer, desc, &layer.mips())?);
            }
            let [wood, leaves] = parameters(&images);
            if let Some([bark, twigs]) = self.materials {
                materials.update_pbr(bark, wood)?;
                materials.update_pbr(twigs, leaves)?;
            } else {
                self.materials = Some([materials.create_pbr(wood)?, materials.create_pbr(leaves)?]);
            }
            self.images = images;
        }
        let handles = self
            .materials
            .expect("the first preview installs materials");
        for (i, (level, slots)) in preview.asset.lods.iter().zip(&mut self.levels).enumerate() {
            let old = self.loaded.as_ref().map(|p| &p.asset.lods[i]);
            for (part, (mesh, slot)) in [&level.wood, &level.foliage]
                .into_iter()
                .zip(slots)
                .enumerate()
            {
                if old.is_some_and(|o| Arc::ptr_eq(mesh, [&o.wood, &o.foliage][part])) {
                    continue;
                }
                if mesh.indices.is_empty() {
                    if let Some(o) = slot.take() {
                        meshes.remove(o.mesh)?;
                    }
                } else if let Some(o) = slot {
                    meshes.update(o.mesh, geometry::model(mesh)?)?;
                } else {
                    let handle = meshes.create(geometry::model(mesh)?)?;
                    *slot = Some(RenderObject::new(handle, handles[part]));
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
