//! Prepare the shared direction meshes once per mesh registry. All tree
//! instances, including imported primitives, then use ordinary PBR objects.
use super::{Archive, Budget, Canopy, CookedTree, Forest, Model, Prototype, View, Visibility};
use sashiko_renderer::{
    PipelineResult as Result,
    core::graph::ImageDesc,
    material::{AlphaMode, MaterialHandle, MaterialTexture, Materials, PbrParams},
    mesh::{MeshHandle, Meshes},
    scene::RenderObject,
};
use sashiko_vegetation::Mesh;

/// The common path for applications with one camera and an ordered model
/// table. Register the assets once, prepare the renderer for [Self::templates]
/// and [Self::object_capacity], then call [Self::render] on each update.
pub struct Registered {
    forest: Forest,
    models: Vec<(Prototype, Model)>,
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
        Ok(Self { forest, models })
    }

    pub fn templates(&self) -> impl Iterator<Item = RenderObject> + '_ {
        self.models.iter().flat_map(|(_, m)| m.parts())
    }

    pub fn object_capacity(&self) -> usize {
        self.forest.object_capacity()
    }

    pub fn forest(&self) -> &Forest {
        &self.forest
    }

    /// Append to an already reserved scene. The standard renderer clips
    /// camera and shadow objects independently. Use [Forest::draw] instead
    /// for custom light tests or per-placement picking.
    pub fn render(&mut self, view: View, out: &mut Vec<RenderObject>) {
        self.forest.update(view);
        self.forest.draw(
            view,
            |_| Visibility::Caster,
            |d| {
                self.models[d.instance.prototype as usize].1.emit(d, out);
            },
        );
    }
}

pub struct Cards {
    views: [MeshHandle; 9],
    stands: [MeshHandle; 9],
}

impl Cards {
    pub const MESHES: usize = 18;

    pub fn register(meshes: &mut Meshes) -> Result<Self> {
        let mut set = |mesh: fn(usize) -> Mesh| -> Result<[MeshHandle; 9]> {
            Ok((0..9)
                .map(|i| Ok(meshes.create(mesh(i).render_mesh()?)?))
                .collect::<Result<Vec<_>>>()?
                .try_into()
                .map_err(|_| "tree view count")?)
        };
        Ok(Self {
            views: set(Canopy::impostor)?,
            stands: set(Canopy::stand)?,
        })
    }

    /// Attach a custom material recipe or existing mesh library to the same
    /// representation set used by [Self::register_tree].
    pub fn model(
        &self,
        levels: [Vec<RenderObject>; 3],
        relief: MeshHandle,
        atlas: MaterialHandle,
        shadow: Option<(RenderObject, usize)>,
    ) -> Model {
        Model {
            levels,
            relief: RenderObject::new(relief, atlas),
            views: self.views.map(|m| RenderObject::new(m, atlas)),
            stands: self.stands.map(|m| RenderObject::new(m, atlas)),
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
        self.register_with(tree, meshes, upload, |p| Ok(materials.create_pbr(p)?))
    }

    /// As [Self::register_tree], with a caller-provided material factory
    /// for e.g. the isolated preview's ambient fill.
    pub fn register_with(
        &self,
        tree: &CookedTree,
        meshes: &mut Meshes,
        mut upload: impl FnMut(ImageDesc, &[u8]) -> Result<MaterialTexture>,
        mut material: impl FnMut(PbrParams) -> Result<MaterialHandle>,
    ) -> Result<Model> {
        let mut levels = std::array::from_fn(|_| Vec::with_capacity(tree.parts.len()));
        for part in &tree.parts {
            let s = &part.surface;
            let [w, h] = s.extent;
            let mut params = PbrParams::color(s.factor);
            params.textures.base_color = Some(upload(ImageDesc::rgba8_srgb(w, h), &s.rgba)?);
            params.factors.double_sided = true;
            if let Some(cutoff) = s.cutoff {
                params.factors.alpha_mode = AlphaMode::Mask;
                params.factors.alpha_cutoff = cutoff;
            }
            let material = material(params)?;
            for (level, geometry) in levels.iter_mut().zip(&part.levels) {
                level.push(RenderObject::new(
                    meshes.create(geometry.render_mesh()?)?,
                    material,
                ));
            }
        }
        let [base, normal] = Canopy::descriptions();
        let atlas = material(Canopy::material([
            upload(base, &tree.canopy.color)?,
            upload(normal, &tree.canopy.normal_depth)?,
        ]))?;
        let relief = meshes.create(tree.canopy.relief.render_mesh()?)?;
        Ok(self.model(levels, relief, atlas, None))
    }
}
