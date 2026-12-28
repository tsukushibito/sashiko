//! Prepare all display levels once per document. Selection only
//! changes the short list of active draws, never the renderer registries.
use super::super::geometry;
use super::{ManagedImage, Materials, Meshes, RenderObject, Result, WindowRenderer, upload};
use crate::studio::Preview;
use sashiko::vegetation::cooked::woodland::facets;
use sashiko::vegetation::forest::{
    Canopy, Cards, Detail, History, Instance, Model, Prototype, View, ViewLayout,
};
use sashiko_renderer_pbr::material::{MaterialHandle, PbrMaterial};
use sashiko_renderer_pbr::{model::LodFade, pbr::Transform};
use sashiko_vegetation_cook::Vec3;
use sashiko_vegetation_cook::{cooked, tree::TRIANGLE_BUDGETS};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Plant {
    loaded: Option<Arc<Preview>>,
    cards: Option<Cards>,
    tree: Option<(Model, Prototype)>,
    placement: Option<sashiko::vegetation::forest::Placement>,
    history: History,
    fade: LodFade<5>,
    errors: [f32; 5],
    crowns: [Option<RenderObject>; 4],
    shoots: Vec<(RenderObject, Vec<[[f32; 4]; 3]>)>,
    atlas: Vec<ManagedImage>,
    images: Vec<ManagedImage>,
    materials: [Option<MaterialHandle>; 2],
    levels: [[Option<RenderObject>; 2]; TRIANGLE_BUDGETS.len()],
}

fn parameters(images: &[ManagedImage], woodland: bool) -> Result<[PbrMaterial; 2]> {
    let texture = |map: cooked::TreeMap| images[map as usize].snapshot().clone().into();
    // No sky probe in the isolated preview. Add fill independently of
    // the directional transmission response.
    let wood = cooked::renderer::bark_material(texture, [1.; 3], Some([0.18, 0.20, 0.24]))?;
    let mut leaves = cooked::renderer::foliage_material(cooked::TreeMap::FOLIAGE.map(texture));
    leaves.fill_nits = [0.46, 0.51, 0.44];
    Ok([
        wood,
        if woodland {
            leaves.sprays(0.)?
        } else {
            leaves.material()?
        },
    ])
}

impl Plant {
    pub(super) fn additional(&self) -> usize {
        self.shoots.iter().map(|(_, frames)| frames.len()).sum()
    }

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
        for part in self.crowns.iter_mut().filter_map(Option::take) {
            meshes.remove(part.mesh)?;
        }
        for (part, _) in self.shoots.drain(..) {
            meshes.remove(part.mesh)?;
        }
        self.fade = Default::default();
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
            digest: sashiko::asset::Digest::of(&c.color),
        };
        if self.cards.is_none() && preview.canopy().is_some() && preview.lobes().is_none() {
            self.cards = Some(Cards::register(meshes)?);
        }
        let mut texture = |desc, bytes: &[u8]| {
            let image = upload(renderer, desc, bytes)?;
            let texture = image.snapshot().clone().into();
            self.atlas.push(image);
            Ok(texture)
        };
        if let Preview::Imported(tree) = preview.as_ref()
            && tree.woodland.is_none()
        {
            let model = self.cards.as_ref().unwrap().register_with_fill(
                &tree.model,
                meshes,
                materials,
                &mut texture,
                Some([0.36, 0.40, 0.37]),
            )?;
            self.tree = Some((model, bounds(&tree.model.canopy)));
            self.loaded = Some(preview.clone());
            return Ok(());
        }
        let distant = if let Preview::Tree(t) = preview.as_ref()
            && !t.maps.woodland
        {
            let c = &t.canopy;
            let [color, normal] = Canopy::descriptions();
            let params = Canopy::material(
                [texture(color, &c.color)?, texture(normal, &c.normal_depth)?],
                Some([0.36, 0.40, 0.37]),
            )?;
            let mat = materials.insert_pbr(params);
            Some((meshes.create(c.relief.render_mesh()?)?, mat, bounds(c)))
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
                Preview::Pine(_) | Preview::Grass(_) => unreachable!(),
                Preview::Imported(t) => {
                    let w = t.woodland.as_ref().ok_or("expected woodland material")?;
                    let layers = cooked::woodland::layers(&w.bank)?;
                    for (map, layer) in TreeMap::ALL.into_iter().zip(layers) {
                        images.push(upload(renderer, map.description(), layer)?);
                    }
                    parameters(&images, true)?.map(Some)
                }
                Preview::Tree(t) => {
                    for (map, layer) in TreeMap::ALL.into_iter().zip(t.maps.layers()) {
                        images.push(upload(renderer, map.description(), &layer.mips())?);
                    }
                    parameters(&images, t.maps.woodland)?.map(Some)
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
                    leaf.fill_nits = [0.38, 0.43, 0.37];
                    [None, Some(leaf.material()?)]
                }
            };
            for (slot, param) in self.materials.iter_mut().zip(params) {
                match (*slot, param) {
                    (Some(h), Some(p)) => materials.replace_pbr(h, p)?,
                    (None, Some(p)) => *slot = Some(materials.insert_pbr(p)),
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
                Preview::Pine(_) | Preview::Grass(_) => unreachable!(),
                Preview::Imported(t) => [0, 1].map(|j| Some(&t.model.parts[j].levels[i])),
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
        if let Some(lobes) = preview.lobes() {
            self.errors = lobes.errors;
            let mat = self.materials[1].ok_or("woodland leaf bank missing")?;
            if let Some(master) = preview.tree().and_then(|t| t.tree.specimen()) {
                for (mesh, branch) in master.detail.iter().zip(&master.library.branches) {
                    let part = RenderObject::new(meshes.create(mesh.render_mesh()?)?, mat);
                    let frames = branch
                        .placements
                        .iter()
                        .map(|p| {
                            let columns = p.columns();
                            let [x, y, z] = [0, 1, 2].map(|j| columns.map(|v| v[j]));
                            [x, y.map(|t| t * master.library.scale_y), z]
                        })
                        .collect();
                    self.shoots.push((part, frames));
                }
            }
            let bark = self.materials[0].ok_or("woodland bark bank missing")?;
            // Retain each uploaded handle even if a later creation fails.
            for (slot, (shape, material)) in self.crowns.iter_mut().zip([
                (geometry::model(&lobes.wood)?, bark),
                (lobes.leaves.render_mesh()?, mat),
                (lobes.distant.render_mesh()?, mat),
                (lobes.skyline.render_mesh()?, mat),
            ]) {
                *slot = Some(RenderObject::new(meshes.create(shape)?, material));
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
            .chain(self.crowns.iter().flatten().copied())
            .chain(self.shoots.iter().map(|g| g.0))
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
        if let [Some(wood), Some(leaves), Some(distant), Some(skyline)] = self.crowns
            && foliage
        {
            let canopy = editor.shown().canopy().ok_or("woodland canopy missing")?;
            let direction = view.eye - root - canopy.center * scale;
            let pose = Transform::new([
                [scale, 0., 0., root.x()],
                [0., scale, 0., root.y()],
                [0., 0., scale, root.z()],
            ])?;
            let pose = if editor.wind && editor.mode == super::Mode::Tree {
                pose.shear_xz(root.y(), [0.0115 * (2.22 * seconds).sin(), 0.])?
            } else {
                pose
            };
            if lod == 7 {
                if let Some(stem) = self.levels[0][0] {
                    draws.push(stem.with_transform(pose));
                }
                for (part, rows) in &self.shoots {
                    for matrix in rows {
                        let [x, y, z] = matrix.map(|row| row.map(|v| v * scale));
                        let mut frame = Transform::new([x, y, z])?;
                        if editor.wind {
                            frame = frame.shear_xz(0., [0.0115 * (2.22 * seconds).sin(), 0.])?;
                        }
                        draws.push(part.with_transform(frame));
                    }
                }
                return Ok(());
            }
            let mut emit = |level: usize, base| {
                if level < 3 {
                    draws.extend(
                        self.levels[level]
                            .iter()
                            .flatten()
                            .map(|part| part.with_transform(base)),
                    );
                    return;
                }
                if level == 3 {
                    draws.extend([wood.with_transform(base), leaves.with_transform(base)]);
                } else if level == 4 {
                    draws.push(distant.with_transform(base));
                } else {
                    draws.push(skyline.with_transform(base));
                }
            };
            if lod == 6 {
                let height = canopy.height() * scale;
                let errors = self.errors.map(|e| e * scale);
                let depth = facets::distance(direction.length(), direction.y(), height);
                for part in self
                    .fade
                    .select(errors, view.focal_pixels, depth, 1.)
                    .layers(255)
                {
                    emit(part.level, part.transform(pose));
                }
            } else {
                emit(lod, pose);
            }
            return Ok(());
        }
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
                self.placement = Some(sashiko::vegetation::forest::Placement::new(
                    tree, *prototype,
                )?);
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
