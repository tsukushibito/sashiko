//! Prepare the shared direction meshes once per mesh registry. All tree
//! instances, including imported primitives, then use ordinary PBR objects.
use super::{
    Archive, Budget, Canopy, CookedTree, Draw, Forest, Model, Prototype, View, ViewLayout,
    Visibility,
};
use sashiko_renderer::{
    PipelineResult as Result,
    core::graph::ImageDesc,
    material::{AlphaMode, MaterialHandle, MaterialTexture, Materials, graph as ir},
    mesh::{MeshHandle, Meshes},
    scene::RenderObject,
};
use sashiko_vegetation::{Mesh, cook::VIEW_COUNT};

/// Decode a standalone `.tree` and derive the same identity for both
/// [super::Domain::cook] and [Registered::new] from its complete contents.
pub fn decode_tree(bytes: &[u8]) -> std::io::Result<(Prototype, CookedTree)> {
    let tree = CookedTree::decode(bytes).map_err(std::io::Error::other)?;
    let prototype = Prototype {
        center: tree.canopy.center.into(),
        size: tree.canopy.size,
        digest: sashiko_asset::Digest::of(bytes),
    };
    Ok((prototype, tree))
}

/// The common path for applications with one camera and an ordered model
/// table. Register the assets once, prepare the renderer for [Self::templates]
/// and [Self::object_capacity], then call [Self::render] on each update.
pub struct Registered {
    forest: Forest,
    models: Vec<(Prototype, Model)>,
    capacity: usize,
}

impl Registered {
    pub fn new(
        archive: Archive,
        models: Vec<(Prototype, Model)>,
        first: View,
    ) -> std::io::Result<Self> {
        let max_parts = models
            .iter()
            .flat_map(|(_, m)| m.levels.iter().map(Vec::len))
            .max()
            .unwrap_or(1);
        let forest = Forest::prepare_at(
            archive,
            Budget {
                max_parts,
                ..Budget::default()
            },
            Some(first),
        )?;
        forest.check_models(|i| models.get(i).map(|(p, m)| (*p, m)))?;
        Ok(Self {
            capacity: forest.object_capacity(),
            forest,
            models,
        })
    }

    pub fn templates(&self) -> impl Iterator<Item = RenderObject> + '_ {
        self.models.iter().flat_map(|(_, m)| m.parts())
    }

    pub fn object_capacity(&self) -> usize {
        self.capacity
    }

    pub fn forest(&self) -> &Forest {
        &self.forest
    }

    /// Replace placements while keeping the registered models and the
    /// renderer's prepared object capacity. A larger population may need a
    /// fresh registration and scene preparation.
    pub fn replace(&mut self, archive: Archive, first: View) -> std::io::Result<()> {
        let limit = self.object_capacity();
        self.forest.replace(archive, Some(first), |next| {
            if next.object_capacity() > limit {
                return Err(super::invalid(
                    "replacement exceeds prepared scene capacity",
                ));
            }
            next.check_models(|i| self.models.get(i).map(|(p, m)| (*p, m)))
        })
    }

    /// Append to an already reserved scene. The standard renderer clips
    /// camera and shadow objects independently. Use [Forest::draw] instead
    /// for custom light tests or per-placement picking.
    pub fn render(&mut self, view: View, out: &mut Vec<RenderObject>) {
        self.render_with(view, out, |draw| draw);
    }

    /// Sample the same gust at the tree's root for both LOD layers.
    /// See [Draw::with_wind] for the range and direction.
    pub fn render_with_wind(
        &mut self,
        view: View,
        out: &mut Vec<RenderObject>,
        gust: impl Fn([f32; 3]) -> sashiko_math::Vec2,
    ) {
        self.render_with(view, out, |d| d.with_wind(&gust));
    }

    fn render_with(
        &mut self,
        view: View,
        out: &mut Vec<RenderObject>,
        adjust: impl Fn(Draw) -> Draw,
    ) {
        self.forest.update(view);
        self.forest.draw(
            view,
            |_| Visibility::Caster,
            |d| {
                self.models[d.instance.prototype as usize]
                    .1
                    .emit(adjust(d), out);
            },
        );
    }
}

pub struct Cards([CardSet; 2]);

struct CardSet {
    views: [MeshHandle; VIEW_COUNT],
    stands: [MeshHandle; Canopy::STAND_VIEWS],
}

impl Cards {
    /// Shared square and tall projections, each with single trees and stands.
    pub const MESHES: usize = 2 * (VIEW_COUNT + Canopy::STAND_VIEWS);

    pub fn register(meshes: &mut Meshes) -> Result<Self> {
        fn set<const N: usize>(
            meshes: &mut Meshes,
            mesh: impl Fn(usize) -> Mesh,
        ) -> Result<[MeshHandle; N]> {
            Ok((0..N)
                .map(|i| Ok(meshes.create(mesh(i).render_mesh()?)?))
                .collect::<Result<Vec<_>>>()?
                .try_into()
                .map_err(|_| "tree view count")?)
        }
        let mut register = |layout: ViewLayout| -> Result<CardSet> {
            Ok(CardSet {
                views: set(meshes, |i| layout.impostor(i))?,
                stands: set(meshes, |i| layout.stand(i))?,
            })
        };
        Ok(Self([
            register(ViewLayout::Square)?,
            register(ViewLayout::Tall)?,
        ]))
    }

    /// Attach a custom material recipe or existing mesh library to the same
    /// representation set used by [Self::register_tree].
    pub fn model(
        &self,
        layout: ViewLayout,
        levels: [Vec<RenderObject>; 3],
        relief: MeshHandle,
        atlas: MaterialHandle,
        shadow: Option<(RenderObject, usize)>,
    ) -> Model {
        let set = &self.0[layout as usize];
        Model {
            levels,
            relief: RenderObject::new(relief, atlas),
            views: set.views.map(|m| RenderObject::new(m, atlas)),
            stands: set.stands.map(|m| RenderObject::new(m, atlas)),
            tile: Default::default(),
            shadow,
        }
    }

    /// Register a decoded .tree in a fresh asset set. The caller owns the
    /// image registrations returned by `upload` and discards the staging set
    /// on failure. Reserve three meshes per part plus one relief mesh.
    pub fn register_tree(
        &self,
        tree: &CookedTree,
        meshes: &mut Meshes,
        materials: &mut Materials,
        upload: impl FnMut(ImageDesc, &[u8]) -> Result<MaterialTexture>,
    ) -> Result<Model> {
        self.register_with_fill(tree, meshes, materials, upload, None)
    }

    /// As [Self::register_tree], optionally multiplying base color by an
    /// ambient fill for isolated previews without a sky probe.
    pub fn register_with_fill(
        &self,
        tree: &CookedTree,
        meshes: &mut Meshes,
        materials: &mut Materials,
        mut upload: impl FnMut(ImageDesc, &[u8]) -> Result<MaterialTexture>,
        fill: Option<[f32; 3]>,
    ) -> Result<Model> {
        let mut levels = std::array::from_fn(|_| Vec::with_capacity(tree.parts.len()));
        for part in &tree.parts {
            let s = &part.surface;
            let [w, h] = s.extent;
            let [r, g, b, a] = s.factor;
            let color = ir::texture("color");
            let mut surface = ir::Material::dielectric().base_color(color.clone().color([r, g, b]));
            if let Some(nits) = fill {
                surface.emission_nits = color.clone().color(nits);
            }
            let mut coverage = ir::Coverage {
                double_sided: true,
                ..Default::default()
            };
            if let Some(cutoff) = s.cutoff {
                coverage.mode = AlphaMode::Mask;
                coverage.cutoff = cutoff;
                coverage.opacity = color.scaled(ir::Channel::A, a);
            }
            let material = materials.create_pbr(
                surface.with_coverage(coverage),
                &[("color", upload(ImageDesc::rgba8_srgb(w, h), &s.rgba)?)],
            )?;
            for (level, geometry) in levels.iter_mut().zip(&part.levels) {
                level.push(RenderObject::new(
                    meshes.create(geometry.render_mesh()?)?,
                    material,
                ));
            }
        }
        let [base, normal] = Canopy::descriptions();
        let atlas = materials.insert_pbr(Canopy::material(
            [
                upload(base, &tree.canopy.color)?,
                upload(normal, &tree.canopy.normal_depth)?,
            ],
            fill,
        )?);
        let relief = meshes.create(tree.canopy.relief.render_mesh()?)?;
        Ok(self.model(
            ViewLayout::for_size(tree.canopy.size),
            levels,
            relief,
            atlas,
            None,
        ))
    }
}
