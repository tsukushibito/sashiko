use super::*;
use sashiko_vegetation::{
    Preset,
    cooked::{self, PrototypeId, TreeMap},
};

pub(super) fn instances(peak: world::Population) -> Result<usize> {
    let bytes = peak.props * size_of::<lod::Instance>();
    if bytes > stream::PLACEMENT_BYTES {
        return Err(format!(
            "scenery patch needs {bytes} bytes, available {}",
            stream::PLACEMENT_BYTES
        )
        .into());
    }
    // The 450 trail and 480 landmark flowers are split across the world.
    Ok(peak.prop_draws + 930)
}
pub(super) struct Flower {
    pub pos: Vec3,
    index: usize,
    transform: Transform,
    far: f32,
}
impl Flower {
    pub(super) fn draw(
        &self,
        view: &LodView<'_>,
        models: [Piece; 2],
        visible: &mut Vec<RenderObject>,
    ) {
        let coverage = fade((self.pos - view.focus).length(), self.far * view.scale);
        view.sway(
            self.pos,
            self.transform,
            coverage,
            std::slice::from_ref(&models[self.index]),
            false,
            visible,
        );
    }
}

pub(super) struct Palette {
    pub(super) ridge: Piece,
    pub(super) soil: MaterialHandle,
    pub(super) cliff: MaterialHandle,
    quiver: Prototype,
    forest: [Option<Prototype>; cooked::COUNT],
    pub(super) rock: Piece,
    pub(super) bushes: [Piece; 3],
    pub(super) fern: Piece,
}
impl Palette {
    pub(super) fn prepare(&self, v: &mut Vec<RenderObject>) {
        for piece in self
            .quiver
            .levels
            .into_iter()
            .flatten()
            .chain(self.bushes)
            .chain(self.forest.iter().flatten().flat_map(|p| {
                p.levels
                    .into_iter()
                    .flatten()
                    .chain(p.shadow.map(|s| s.piece))
            }))
            .chain([self.rock, self.ridge, self.fern])
        {
            v.push(piece.object(Transform::IDENTITY))
        }
    }

    pub(super) fn tree(&self, tree: Option<trees::Tree>) -> &Prototype {
        tree.map_or(&self.quiver, |tree| self.prototype(tree.prototype))
    }

    fn prototype(&self, id: PrototypeId) -> &Prototype {
        self.forest[id.index()]
            .as_ref()
            .expect("tree in prepared world")
    }

    pub(super) fn draw(&self, layout: &Layout, item: Placed, v: &mut Vec<RenderObject>) {
        let t = pose(layout.position(item), item.size(), item.yaw());
        let parts: &[Piece] = match item.prop {
            Prop::Tree => &self.quiver.levels[0],
            Prop::Fir => {
                self.prototype(trees::AUTHORED_FIR).emit(
                    t,
                    sashiko_renderer::model::LodSelection::FINEST,
                    255,
                    true,
                    v,
                );
                return;
            }
            Prop::Boulder => std::slice::from_ref(&self.rock),
            Prop::Bush => &self.bushes,
            Prop::Fern => std::slice::from_ref(&self.fern),
        };
        v.extend(parts.iter().map(|piece| piece.object(t)));
    }
}

pub(super) fn flowers(r: sashiko::regions::RegionId, surface: &Surface) -> Vec<Flower> {
    let mut seed = 6318u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };

    let mut flowers = Vec::new();
    // Consume the same random values in every region. Only sample terrain
    // and construct a transform for flowers owned by this patch.
    let mut flower = |index: usize, [x, z]: Site, scale: f32, yaw: f32, far: f32| {
        if id(Vec3::new(x, 0., z)) == r {
            let pos = Vec3::new(x, surface.layout.height(x, z), z);
            flowers.push(Flower {
                index,
                pos,
                transform: pose(pos, Vec3::ONE * scale, yaw),
                far,
            })
        }
    };
    // Golden flowers mark both outward trails. The blue flowers grow beside seals.
    for sign in [-1., 1.] {
        for k in 0..225 {
            let t = k as f32 / 225.;
            let x = sign * (2. + 158. * t + random() * 2.);
            let z = 194. - 154. * t + random() * 4. - 2.;
            flower(0, [x, z], 1.4 + random(), random() * 6., 39.);
        }
    }
    for site in [CAMP, BLOOMS[0], BLOOMS[1], BLOOMS[2], ALTAR, BELLS[1]] {
        for i in 0..80 {
            let a = random() * std::f32::consts::TAU;
            let d = random() * 11. + 1.;
            let xz = [site[0] + a.cos() * d, site[1] + a.sin() * d];
            let (piece, s) = if i % 11 == 0 { (1, 1.85) } else { (0, 2.4) };
            flower(piece, xz, s, a, 25.);
        }
    }

    flowers
}
#[derive(Clone, Copy)]
pub(super) struct Prototype {
    pub(super) levels: [[Piece; 2]; 3],
    pub(super) shadow: Option<TreeShadow>,
    pub(super) radius: f32,
}

#[derive(Clone, Copy)]
pub(super) struct TreeShadow {
    pub(super) piece: Piece,
    pub(super) first_lod: usize,
}

impl Prototype {
    fn load(
        lib: &mut Library,
        folder: &Path,
        key: &str,
        parts: [(&str, MaterialHandle); 2],
        read: impl Fn(&Path, &str, usize) -> Result<(MeshData, f32)>,
    ) -> Result<Self> {
        let mut radius = 0f32;
        let mut piece = |n: usize, (part, mat): (&str, MaterialHandle)| {
            let (mesh, reach) = read(folder, &format!("{key}-{n}-{part}"), n)?;
            radius = radius.max(reach);
            lib.shape(mesh, mat)
        };
        let mut level =
            |n| -> Result<[Piece; 2]> { Ok([piece(n, parts[0])?, piece(n, parts[1])?]) };
        let levels = [level(0)?, level(1)?, level(2)?];
        Ok(Self {
            levels,
            radius,
            shadow: None,
        })
    }
}

/// Reserve and load from the same union. Editing can place the default fir
/// even if neither base nor comparison currently scatters it.
pub(super) struct TreeSet {
    used: [bool; cooked::COUNT],
}

impl TreeSet {
    pub(super) fn new(required: impl Iterator<Item = PrototypeId>) -> Self {
        let mut used = [false; cooked::COUNT];
        used[trees::AUTHORED_FIR.index()] = true;
        for id in required {
            used[id.index()] = true;
        }
        Self { used }
    }

    fn ids(&self) -> impl Iterator<Item = PrototypeId> {
        PrototypeId::all().filter(|id| self.used[id.index()])
    }

    pub(super) fn mesh_count(&self) -> usize {
        // Reserve a separate caster only for procedural trees.
        let count = self.ids().count();
        (count + 1) * sashiko_vegetation::TRIANGLE_BUDGETS.len() * cooked::PARTS.len() + count
    }

    fn species(&self) -> impl Iterator<Item = Preset> {
        Preset::ALL
            .into_iter()
            .filter(|name| self.ids().any(|id| id.species() == *name))
    }

    pub(super) fn textures(&self) -> impl Iterator<Item = (String, bool)> {
        self.species().flat_map(|species| {
            TreeMap::ALL.map(|kind| (kind.name(species.name()), kind.is_srgb()))
        })
    }

    fn load(
        &self,
        lib: &mut Library,
        folder: &Path,
        options: super::super::shadows::ShadowOptions,
    ) -> Result<[Option<Prototype>; cooked::COUNT]> {
        let mut models = [None; cooked::COUNT];
        let caster = if let Some(level) = options.tree_proxy_from {
            let mut opaque = PbrParams::color([1.; 4]);
            opaque.factors.double_sided = true;
            Some((lib.materials.create_pbr(opaque)?, level))
        } else {
            None
        };
        for species in self.species() {
            let [wood, leaves] = cooked::materials(|kind| {
                lib.maps.images[&kind.name(species.name())]
                    .snapshot()
                    .clone()
                    .into()
            });
            let foliage = lib.materials.create_pbr(leaves)?;
            // Linear reflectance multipliers for neutral, weathered and
            // reddish bark. Every variant shares the same texture handles.
            const BARK: [[f32; 4]; 3] = [[1.; 4], [0.61, 0.76, 0.84, 1.], [0.77, 0.57, 0.51, 1.]];
            let mut bark = [None; BARK.len()];
            for id in self.ids().filter(|id| id.species() == species) {
                let shade = match (id.stand(), id.seed() % 4) {
                    (Some(_), 0 | 2) => 1,
                    (Some(_), 1) => 2,
                    _ => 0,
                };
                let trunk = match bark[shade] {
                    Some(handle) => handle,
                    None => {
                        let mut params = wood.clone();
                        params.factors.base_color = BARK[shade];
                        *bark[shade].insert(lib.materials.create_pbr(params)?)
                    }
                };
                let parts = [(cooked::PARTS[0], trunk), (cooked::PARTS[1], foliage)];
                let key = id.key();
                let mut tree = Prototype::load(lib, folder, &key, parts, |path, name, lod| {
                    tree_model(
                        path,
                        name,
                        options.tree_meshlets()
                            && options.tree_proxy_from.is_none_or(|first| lod < first),
                    )
                })?;
                if let Some((mat, first_lod)) = caster {
                    let (mesh, reach) =
                        tree_model(folder, &format!("{key}-shadow"), options.tree_meshlets())?;
                    tree.radius = tree.radius.max(reach);
                    tree.shadow = Some(TreeShadow {
                        piece: lib.shape(mesh, mat)?,
                        first_lod,
                    });
                }
                models[id.index()] = Some(tree);
            }
        }
        #[cfg(feature = "capture")]
        eprintln!(
            "tree prototypes {}/{} prepared, {} maps",
            self.ids().count(),
            cooked::COUNT,
            self.species().count() * TreeMap::ALL.len()
        );
        Ok(models)
    }
}

pub(super) fn generate(
    lib: &mut Library,
    folder: &Path,
    layout: &Layout,
    trees: &TreeSet,
    options: super::super::shadows::ShadowOptions,
) -> Result<(Vec<Placement>, Palette)> {
    let sand = if let Some(scene) = &layout.landscape {
        lib.terrain(scene, None)?
    } else {
        lib.paint("gravelly_sand", [0.86, 0.72, 0.54], 0.)?
    };
    let stone = lib.paint("cliff_side", [0.95, 0.74, 0.58], 0.)?;
    let slab = lib.shape(cube()?, stone)?;
    let rock = lib.shape(globe(true)?, stone)?;
    let amber = lib.solid(slab.mesh, [1., 0.52, 0.09], 7300.)?;
    let canvas = lib.solid(slab.mesh, [0.72, 0.40, 0.15], 0.)?;
    let timber = lib.solid(slab.mesh, [0.14, 0.054, 0.022], 0.)?;
    let mut load = |name: &str, image: &str| -> Result<Piece> {
        let paint = lib.paint(image, [1.; 3], 0.)?;
        lib.shape(model(folder, name)?, paint)
    };
    let bushes = [
        load("bush", "bush")?,
        load("leaves", "bush")?,
        load("tips", "bush")?,
    ];
    let ridge = load("ridge", "boulder")?;
    let near_rock = load("boulder", "boulder")?;
    let parts = [
        ("trunk", lib.paint("trunk", [1.; 3], 0.)?),
        ("crown", lib.paint("crown", [1.; 3], 0.)?),
    ];
    let quiver = Prototype::load(lib, folder, "quiver", parts, |path, name, _| {
        quiver_model(path, name)
    })?;
    let forest = trees.load(lib, folder, options)?;
    // The editor always keeps the cedar atlas resident. The ground layer
    // can share its cutout, lighting and mip coverage at no texture cost.
    let cedar = forest[trees::AUTHORED_FIR.index()].as_ref().unwrap();
    let fern = lib.shape(fern_clump()?, cedar.levels[0][1].mat)?;
    let mut world = Vec::new();
    let mut place = |piece: Piece, pos: Vec3, transform: Transform, far: f32| {
        world.push(Placement {
            o: piece.object(transform),
            pos,
            far,
        });
    };
    let mut seed = 6318u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    for i in 0..25 {
        let r = cell(i);
        let center = at([(r.x - 2) as f32 * 100., (r.z - 2) as f32 * 100.]);
        place(
            lib.shape(proxy(i, layout)?, sand)?,
            center,
            Transform::IDENTITY,
            1200.,
        );
    }
    for j in 0..88 {
        let a = j as f32 * std::f32::consts::TAU / 88.;
        let r = (312. + 30. * random()) / a.cos().abs().max(a.sin().abs());
        let pos = Vec3::new(a.cos() * r, 0., a.sin() * r);
        let h = 35. + random() * 56.;
        place(
            ridge,
            pos,
            pose(pos, Vec3::new(60., h, 70.), a + random()),
            1200.,
        );
        let q = pos * 0.865 - Vec3::Y * 5.;
        place(ridge, q, pose(q, Vec3::new(28., h * 0.53, 22.), a), 1200.);
    }
    // Flank the approach with eroded terraces, leaving the central sight line open.
    for s in [-1., 1.] {
        if s > 0. {
            for k in 3..10 {
                let q = Vec3::new(0., 20. + k as f32 * 3., -210.);
                place(
                    slab,
                    q,
                    pose(q, Vec3::new(39. - k as f32 * 3., 1.6, 10.), 0.),
                    900.,
                );
            }
        }
        let obelisk = Vec3::new(s * 8., 50., -208.);
        place(
            slab,
            obelisk,
            pose(obelisk, Vec3::new(3.4, 15., 3.4), 0.),
            900.,
        );
        place(
            amber,
            obelisk + Vec3::Y * 14.,
            pose(obelisk + Vec3::Y * 14., Vec3::new(3.6, 1., 3.6), 0.),
            900.,
        );
    }
    place(
        rock,
        at([0., -210.]),
        pose(Vec3::new(0., 69., -207.), Vec3::new(4., 8., 4.), 0.),
        900.,
    );
    monuments(|p, r| {
        place(slab, p, pose(p, r, 0.), 1200.);
        if r.y() > 2.5 && r.x() < 2. {
            let q = p + Vec3::Y * (r.y() * 0.55);
            place(
                amber,
                q,
                pose(q, Vec3::new(r.x() + 0.04, 0.065, r.z() + 0.04), 0.),
                295.,
            );
        }
    });
    for site in BLOOMS.into_iter().chain(BELLS).chain([ALTAR, RELIC]) {
        let p = at(site);
        for j in 0..3 {
            let r = 1.25 - j as f32 * 0.28;
            place(
                slab,
                p,
                pose(p + Vec3::Y * (j as f32 * 0.28), Vec3::new(r, 0.15, r), 0.),
                420.,
            );
        }
    }
    // Survey camp: ridge tent, guy poles, instrument cases and a lantern.
    let camp = at([-12., 194.]);
    for s in [-1., 1.] {
        let p = camp + Vec3::X * (s * 1.1) + Vec3::Y * 1.3;
        place(
            canvas,
            p,
            basis(
                p,
                Vec3::new(1.2, -1.4 * s, 0.),
                Vec3::new(s * 0.07, 0.06, 0.),
                Vec3::Z * 2.8,
            ),
            300.,
        );
        let mast = camp + Vec3::Z * (s * 2.6) + Vec3::Y;
        place(
            timber,
            mast,
            pose(mast, Vec3::new(0.08, 1.8, 0.08), 0.),
            200.,
        );
    }
    for j in 0..4 {
        let p = camp + Vec3::X * (j as f32 * 0.9) + Vec3::Z * 3.3 + Vec3::Y * 0.3;
        place(
            timber,
            p,
            pose(p, Vec3::new(0.39, 0.31, 0.34), j as f32 * 0.17),
            80.,
        );
    }
    let lamp = camp + Vec3::Y * 1.8 - Vec3::Z * 2.8;
    place(
        amber,
        lamp,
        pose(lamp, Vec3::new(0.13, 0.23, 0.13), 0.),
        93.,
    );
    Ok((
        world,
        Palette {
            ridge,
            soil: sand,
            cliff: stone,
            quiver,
            forest,
            rock: near_rock,
            bushes,
            fern,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_and_mesh_reservations_follow_the_same_union() {
        let empty = TreeSet::new(std::iter::empty());
        assert_eq!(empty.mesh_count(), 13);
        assert_eq!(empty.textures().count(), 5);
        let edge = PrototypeId::new(Preset::Keyaki, sashiko_vegetation::Habitat::Edge, 1);
        let forest = PrototypeId::new(Preset::Keyaki, sashiko_vegetation::Habitat::Forest, 2);
        let set = TreeSet::new([edge, edge, forest, trees::AUTHORED_FIR].into_iter());
        assert_eq!(set.mesh_count(), 27);
        let names: BTreeMap<_, _> = set.textures().collect();
        assert_eq!(names.len(), 10);
        assert!(names["sugi-twigs"] && names["keyaki-bark"]);
        assert!(!names["keyaki-twigs-detail"]);
        assert!(!names.contains_key("akamatsu-bark"));
    }

    #[test]
    fn comparison_reserves_the_larger_patch_without_dropping_parts() {
        let limit = stream::PLACEMENT_BYTES / size_of::<lod::Instance>();
        let patch = |props| world::Population {
            props,
            prop_draws: 4 * props,
            ..Default::default()
        };
        let base = patch(2);
        let dense = patch(limit);
        assert_eq!(
            instances(base.union(dense)).unwrap(),
            instances(dense).unwrap()
        );
        assert!(instances(patch(limit + 1).union(base)).is_err());
    }
}
