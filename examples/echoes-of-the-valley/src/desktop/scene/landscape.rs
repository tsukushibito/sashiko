use super::*;

pub(super) fn instances(peak: world::Population) -> Result<usize> {
    let bytes = peak.parts * size_of::<Placement>();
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
    pub fn place(&self, models: [Piece; 2]) -> Placement {
        let mut o = models[self.index].object(self.transform);
        o.casts_shadow = false;
        Placement {
            #[cfg(feature = "review")]
            generated: 0,
            lod: None,
            o,
            pos: self.pos,
            near: 0.,
            far: self.far,
            sway: true,
        }
    }
}

#[derive(Clone)]
pub(super) struct Palette {
    ridge: Piece,
    pub(super) soil: MaterialHandle,
    pub(super) cliff: MaterialHandle,
    quiver: Prototype,
    forest: Arc<BTreeMap<usize, Prototype>>,
    rock: Piece,
    bushes: [Piece; 3],
}
impl Palette {
    pub(super) fn prepare(&self, v: &mut Vec<RenderObject>) {
        for piece in self
            .quiver
            .levels
            .into_iter()
            .flatten()
            .chain(self.bushes)
            .chain(
                self.forest
                    .values()
                    .flat_map(|p| p.levels.into_iter().flatten()),
            )
            .chain([self.rock, self.ridge])
        {
            v.push(piece.object(Transform::IDENTITY))
        }
    }

    pub(super) fn placements(
        &self,
        r: sashiko::regions::RegionId,
        surface: &Surface,
    ) -> (Vec<Placement>, Vec<Flower>) {
        let Self {
            rock: near_rock,
            ridge,
            bushes,
            ..
        } = *self;
        let position = |[x, z]: Site| Vec3::new(x, surface.layout.height(x, z), z);
        let mut world = Vec::with_capacity(surface.layout.population(r).parts);
        let mut place = |piece: Piece,
                         prop: &Scenery,
                         transform: Transform,
                         lod: Option<ModelLod>,
                         far: f32,
                         sway: bool| {
            let pos = prop.position;
            let mut o = piece.object(transform);
            if sway || far < 25. {
                o.casts_shadow = false;
            }
            world.push(Placement {
                #[cfg(feature = "review")]
                generated: prop.id,
                lod,
                o,
                pos,
                near: 0.,
                far,
                sway,
            });
        };
        let mut seed = 6318u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16777216.
        };

        for prop in &surface.props {
            let Scenery {
                kind,
                position: p,
                size,
                yaw,
                ..
            } = *prop;
            let t = pose(p, size, yaw);
            match kind {
                Prop::Tree | Prop::Fir => {
                    let prototype = prop
                        .tree
                        .map_or(&self.quiver, |tree| &self.forest[&tree.index]);
                    let [near, mid, far] = prototype.levels;
                    let scale = size.x().max(size.y()).max(size.z());
                    for i in 0..2 {
                        let lod = ModelLod::tree(mid[i], far[i], scale, prototype.radius);
                        place(near[i], prop, t, Some(lod), 145., false);
                    }
                }
                Prop::Boulder => {
                    if size.x() < 5. {
                        // Artist estimate of displacement at unit scale.
                        let error = 0.025 * size.x().max(size.y()).max(size.z());
                        place(
                            near_rock,
                            prop,
                            t,
                            Some(ModelLod::rock(ridge, error)),
                            174.,
                            false,
                        );
                    } else {
                        place(ridge, prop, t, None, 410., false);
                    }
                }
                Prop::Bush => {
                    for piece in bushes {
                        place(piece, prop, t, None, 59., true);
                    }
                }
            }
        }
        let mut flowers = Vec::new();
        let mut flower = |index: usize, pos: Vec3, transform: Transform, far: f32| {
            if id(pos) == r {
                flowers.push(Flower {
                    index,
                    pos,
                    transform,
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
                let p = position([x, z]);
                flower(
                    0,
                    p,
                    pose(p, Vec3::ONE * (1.4 + random()), random() * 6.),
                    39.,
                );
            }
        }
        for site in [CAMP, BLOOMS[0], BLOOMS[1], BLOOMS[2], ALTAR, BELLS[1]] {
            for i in 0..80 {
                let a = random() * std::f32::consts::TAU;
                let d = random() * 11. + 1.;
                let p = position([site[0] + a.cos() * d, site[1] + a.sin() * d]);
                let (piece, s) = if i % 11 == 0 { (1, 1.85) } else { (0, 2.4) };
                flower(piece, p, pose(p, Vec3::ONE * s, a), 25.);
            }
        }

        (world, flowers)
    }
    pub(super) fn draw(&self, layout: &Layout, item: Placed, v: &mut Vec<RenderObject>) {
        let t = pose(layout.position(item), item.size(), item.yaw());
        let parts: &[Piece] = match item.prop {
            Prop::Tree => &self.quiver.levels[0],
            Prop::Fir => &self.forest[&trees::AUTHORED_FIR].levels[0],
            Prop::Boulder => std::slice::from_ref(&self.rock),
            Prop::Bush => &self.bushes,
        };
        v.extend(parts.iter().map(|piece| piece.object(t)));
    }
}

#[derive(Clone, Copy)]
struct Prototype {
    levels: [[Piece; 2]; 3],
    radius: f32,
}

impl Prototype {
    fn load(
        lib: &mut Library,
        folder: &Path,
        key: &str,
        parts: [(&str, MaterialHandle); 2],
        read: impl Fn(&Path, &str) -> Result<(MeshData, f32)>,
    ) -> Result<Self> {
        let mut radius = 0f32;
        let mut piece = |n: usize, (part, mat): (&str, MaterialHandle)| {
            let (mesh, reach) = read(folder, &format!("{key}-{n}-{part}"))?;
            radius = radius.max(reach);
            lib.shape(mesh, mat)
        };
        let mut level =
            |n| -> Result<[Piece; 2]> { Ok([piece(n, parts[0])?, piece(n, parts[1])?]) };
        let levels = [level(0)?, level(1)?, level(2)?];
        Ok(Self { levels, radius })
    }
}

/// The region worker can only see surfaces from these two prepared worlds.
/// Load the union at scene creation. Editing may place the default fir at
/// any time, even where no biome currently scatters it.
fn prototypes(
    lib: &mut Library,
    folder: &Path,
    worlds: [Option<&world::Landscape>; 2],
) -> Result<Arc<BTreeMap<usize, Prototype>>> {
    let mut used = [false; trees::COUNT];
    used[trees::AUTHORED_FIR] = true;
    for scene in worlds.into_iter().flatten() {
        for i in scene.trees.required() {
            used[i] = true;
        }
    }
    let mut models = BTreeMap::new();
    let mut materials = BTreeMap::new();
    for (i, _) in used.into_iter().enumerate().filter(|(_, v)| *v) {
        let (species, key) = trees::key(i);
        let [wood, leaves] = match materials.entry(species) {
            std::collections::btree_map::Entry::Occupied(entry) => *entry.get(),
            std::collections::btree_map::Entry::Vacant(entry) => *entry.insert([
                lib.paint(&format!("{species}-bark"), [1.; 3], 0.)?,
                lib.leaf_cluster(species)?,
            ]),
        };
        let parts = [("wood", wood), ("leaves", leaves)];
        models.insert(i, Prototype::load(lib, folder, &key, parts, tree_model)?);
    }
    #[cfg(feature = "capture")]
    eprintln!("tree prototypes {}/{} prepared", models.len(), trees::COUNT);
    Ok(Arc::new(models))
}
pub(super) fn generate(
    lib: &mut Library,
    folder: &Path,
    layout: &Layout,
    worlds: [Option<&world::Landscape>; 2],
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
    let quiver = Prototype::load(lib, folder, "quiver", parts, quiver_model)?;
    let forest = prototypes(lib, folder, worlds)?;
    let mut world = Vec::new();
    let mut place =
        |piece: Piece, pos: Vec3, transform: Transform, near: f32, far: f32, sway: bool| {
            let mut o = piece.object(transform);
            if sway || far < 25. || near > 80. {
                o.casts_shadow = false;
            }
            world.push(Placement {
                #[cfg(feature = "review")]
                generated: 0,
                lod: None,
                o,
                pos,
                near,
                far,
                sway,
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
            0.,
            1200.,
            false,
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
            0.,
            1200.,
            false,
        );
        let q = pos * 0.865 - Vec3::Y * 5.;
        place(
            ridge,
            q,
            pose(q, Vec3::new(28., h * 0.53, 22.), a),
            0.,
            1200.,
            false,
        );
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
                    0.,
                    900.,
                    false,
                );
            }
        }
        let obelisk = Vec3::new(s * 8., 50., -208.);
        place(
            slab,
            obelisk,
            pose(obelisk, Vec3::new(3.4, 15., 3.4), 0.),
            0.,
            900.,
            false,
        );
        place(
            amber,
            obelisk + Vec3::Y * 14.,
            pose(obelisk + Vec3::Y * 14., Vec3::new(3.6, 1., 3.6), 0.),
            0.,
            900.,
            false,
        );
    }
    place(
        rock,
        at([0., -210.]),
        pose(Vec3::new(0., 69., -207.), Vec3::new(4., 8., 4.), 0.),
        0.,
        900.,
        false,
    );
    monuments(|p, r| {
        place(slab, p, pose(p, r, 0.), 0., 1200., false);
        if r.y() > 2.5 && r.x() < 2. {
            let q = p + Vec3::Y * (r.y() * 0.55);
            place(
                amber,
                q,
                pose(q, Vec3::new(r.x() + 0.04, 0.065, r.z() + 0.04), 0.),
                0.,
                295.,
                false,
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
                0.,
                420.,
                false,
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
            0.,
            300.,
            false,
        );
        let mast = camp + Vec3::Z * (s * 2.6) + Vec3::Y;
        place(
            timber,
            mast,
            pose(mast, Vec3::new(0.08, 1.8, 0.08), 0.),
            0.,
            200.,
            false,
        );
    }
    for j in 0..4 {
        let p = camp + Vec3::X * (j as f32 * 0.9) + Vec3::Z * 3.3 + Vec3::Y * 0.3;
        place(
            timber,
            p,
            pose(p, Vec3::new(0.39, 0.31, 0.34), j as f32 * 0.17),
            0.,
            80.,
            false,
        );
    }
    let lamp = camp + Vec3::Y * 1.8 - Vec3::Z * 2.8;
    place(
        amber,
        lamp,
        pose(lamp, Vec3::new(0.13, 0.23, 0.13), 0.),
        0.,
        93.,
        false,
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
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_reserves_the_larger_patch_without_dropping_parts() {
        let limit = stream::PLACEMENT_BYTES / size_of::<Placement>();
        let patch = |parts| world::Population {
            parts,
            prop_draws: 2 * parts,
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
