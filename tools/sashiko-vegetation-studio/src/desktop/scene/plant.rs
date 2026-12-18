//! Prepare all display levels once per document. Selection only
//! changes the short list of active draws, never the renderer registries.
use super::super::geometry;
use super::{ManagedImage, Materials, Meshes, RenderObject, Result, WindowRenderer, upload};
use crate::studio::Preview;
use sashiko::forest::{
    Canopy, Cards, Detail, History, Instance, Model, Prototype, View, ViewLayout,
};
use sashiko_renderer::material::{MaterialHandle, PbrParams};
use sashiko_vegetation::Vec3;
use sashiko_vegetation::{cooked, tree::TRIANGLE_BUDGETS};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Plant {
    loaded: Option<Arc<Preview>>,
    cards: Option<Cards>,
    tree: Option<(Model, Prototype)>,
    placement: Option<sashiko::forest::Placement>,
    history: History,
    atlas: Vec<ManagedImage>,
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
        if let Some((old, _)) = self.tree.take() {
            meshes.remove(old.relief.mesh)?;
            materials.remove(old.relief.material)?;
            if matches!(self.loaded.as_deref(), Some(Preview::Imported(_))) {
                for part in &old.levels[0] {
                    materials.remove(part.material)?;
                }
                for part in old.levels.iter().flatten() {
                    meshes.remove(part.mesh)?;
                }
            }
        }
        self.atlas.clear();
        self.placement = None;
        self.history = History::default();
        let bounds = |c: &Canopy| Prototype {
            center: c.center.into(),
            size: c.size,
            digest: sashiko_asset::Digest::of(&c.color),
        };
        if self.cards.is_none() && preview.canopy().is_some() {
            self.cards = Some(Cards::register(meshes)?);
        }
        let mut texture = |desc, bytes: &[u8]| {
            let image = upload(renderer, desc, bytes)?;
            let texture = image.snapshot().clone().into();
            self.atlas.push(image);
            Ok(texture)
        };
        if let Preview::Imported(tree) = preview.as_ref() {
            let model = self.cards.as_ref().unwrap().register_with(
                tree,
                meshes,
                &mut texture,
                |mut p| {
                    p.textures.emissive = p.textures.base_color.clone();
                    p.factors.emissive_nits = [0.36, 0.40, 0.37];
                    Ok(materials.create_pbr(p)?)
                },
            )?;
            self.tree = Some((model, bounds(&tree.canopy)));
            self.loaded = Some(preview.clone());
            return Ok(());
        }
        let distant = if let Preview::Tree(t) = preview.as_ref() {
            let c = &t.canopy;
            let [color, normal] = Canopy::descriptions();
            let mut params =
                Canopy::material([texture(color, &c.color)?, texture(normal, &c.normal_depth)?]);
            params.textures.emissive = params.textures.base_color.clone();
            params.factors.emissive_nits = [0.36, 0.40, 0.37];
            Some((
                meshes.create(c.relief.render_mesh()?)?,
                materials.create_pbr(params)?,
                bounds(c),
            ))
        } else {
            None
        };
        let old = self.loaded.as_deref().and_then(Preview::tree);
        let reuse = old
            .zip(preview.tree())
            .is_some_and(|(a, b)| Arc::ptr_eq(&a.maps, &b.maps));
        if !reuse {
            use cooked::TreeMap;
            let mut images = Vec::new();
            let params = match preview.as_ref() {
                Preview::Imported(_) => unreachable!(),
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
                Preview::Imported(_) => unreachable!(),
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
        if let Some((relief, atlas, prototype)) = distant {
            let levels = self.levels.map(|pair| pair.into_iter().flatten().collect());
            let layout = ViewLayout::for_size(prototype.size);
            let model = self
                .cards
                .as_ref()
                .unwrap()
                .model(layout, levels, relief, atlas, None);
            self.tree = Some((model, prototype));
        }
        self.loaded = Some(preview.clone());
        Ok(())
    }

    pub(super) fn parts(&self) -> impl Iterator<Item = RenderObject> + '_ {
        self.levels
            .iter()
            .flatten()
            .flatten()
            .copied()
            .filter(|_| self.tree.is_none())
            .chain(self.tree.iter().flat_map(|(model, _)| model.parts()))
    }

    pub(super) fn select(
        &mut self,
        editor: &super::Editor,
        scale: f32,
        root: Vec3,
        view: View,
        seconds: f32,
        draws: &mut Vec<RenderObject>,
    ) -> Result<()> {
        let foliage = editor.mode != super::Mode::Bare;
        let lod = editor.display_lod();
        if let Some((model, prototype)) = &self.tree
            && foliage
        {
            let level = [
                Detail::Full,
                Detail::Medium,
                Detail::Low,
                Detail::Relief,
                Detail::Impostor,
                Detail::Auto,
            ][lod];
            let tree = Instance {
                root: root.into(),
                scale: [scale; 3],
                members: 1,
                ..Instance::default()
            };
            if self.placement.as_ref().is_none_or(|p| p.instance != tree) {
                self.placement = Some(sashiko::forest::Placement::new(tree, *prototype)?);
            }
            self.history
                .single(self.placement.as_ref().unwrap(), view, level, |d| {
                    let d = if editor.wind && editor.mode == super::Mode::Tree {
                        d.with_wind(|_| [(2.22 * seconds).sin(), 0.].into())
                    } else {
                        d
                    };
                    model.emit(d, draws);
                });
        } else {
            let [wood, leaves] = self.levels[lod];
            draws.extend(wood);
            if foliage {
                draws.extend(leaves);
            }
        }
        Ok(())
    }
}
