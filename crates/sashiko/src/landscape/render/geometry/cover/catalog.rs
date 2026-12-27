//! The project owns plant IDs. Prototype and atlas order is independent
//! of placement order, edit history and catalog insertion order.
use super::*;
use crate::vegetation::model::CookedTree;
use std::{collections::BTreeSet, sync::Arc};

pub(super) struct Catalog {
    separate: Option<String>,
    tree_ids: Vec<String>,
    herb_ids: Vec<String>,
    trees: Vec<CookedTree>,
    herbs: Vec<[Model; 3]>,
}
impl Models {
    pub fn is_project(&self) -> bool {
        self.catalog.is_some()
    }
    pub fn project(
        ground: &Ground,
        root: &Path,
        package: Option<(&crate::asset::ObjectStore, &crate::landscape::TerrainAsset)>,
    ) -> Result<Self> {
        // A self-contained tree is independent of the static prop atlas.
        // Use the same declaration for raw inputs and published objects.
        let separate = ground.scene.grove.as_ref().map(|g| g.asset.as_str());
        let load = |key: &str| -> Result<Arc<[u8]>> {
            if let Some((store, a)) = package {
                Ok(store
                    .load(a.vegetation.get(key).ok_or("missing plant prototype")?)?
                    .to_vec()
                    .into())
            } else {
                Ok(std::fs::read(root.join("plants").join(key))?.into())
            }
        };
        let ids = |tree: bool| {
            ground
                .scene
                .plants
                .iter()
                .filter(|p| (p.trunk > 0.) == tree)
                .filter(|p| Some(p.asset.as_str()) != separate)
                .filter(|p| !ground.scene.woodland.contains_key(&p.asset))
                .map(|p| p.asset.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        };
        let tree_ids = ids(true);
        let herb_ids = ids(false);
        if tree_ids.len().max(herb_ids.len()) > 16 {
            return Err("plant atlas capacity exceeded".into());
        }
        let mut trees = Vec::new();
        for id in &tree_ids {
            let tree = CookedTree::decode(&load(&format!("{id}.tree"))?)?;
            if tree.parts.len() != 2 {
                return Err("expected wood and foliage".into());
            }
            trees.push(tree);
        }
        let mut herbs = Vec::new();
        for id in &herb_ids {
            let bytes = load(&format!("{id}.herb"))?;
            let mut data = bytes.as_ref();
            let mut level = || -> Result<Model> {
                let header = data.get(..8).ok_or("truncated herb header")?;
                let len = 8 + word(&header[..4]) as usize * 32 + word(&header[4..]) as usize * 4;
                let (part, rest) = data.split_at_checked(len).ok_or("truncated herb mesh")?;
                data = rest;
                Model::decode(part)
            };
            herbs.push([level()?, level()?, level()?]);
            if !data.is_empty() {
                return Err("unexpected herb data".into());
            }
        }
        Ok(Self {
            sample: None,
            woodland: woodland::Source::load(ground, load)?,
            grove: separate
                .map(|id| {
                    grove::Source::new(
                        ground,
                        id,
                        &load(&format!("{id}.tree"))?,
                        &load(&format!("{id}.bark"))?,
                    )
                })
                .transpose()?,
            catalog: Some(Catalog {
                separate: separate.map(str::to_owned),
                tree_ids,
                herb_ids,
                trees,
                herbs,
            }),
        })
    }
}
pub(super) fn atlas(uv: [f32; 2], variant: usize, count: usize) -> [f32; 2] {
    if count <= 1 {
        return uv;
    }
    let n = if count <= 4 { 2 } else { 4 };
    let axis = |u: f32, offset: usize| {
        let u = if (0.0..=1.).contains(&u) {
            u
        } else {
            u.rem_euclid(1.)
        };
        (u.clamp(0.004, 0.996) + offset as f32) / n as f32
    };
    [axis(uv[0], variant % n), axis(uv[1], variant / n)]
}
impl Catalog {
    pub(super) fn scatter(&self, surface: TerrainSurface<'_>) -> Result<Cover> {
        let mut c = Cover::default();
        let origin = surface.scene.spawn(surface.detail.base().grid());
        for rock in &surface.scene.rocks {
            let [x, z] = rock.xz;
            let y = surface
                .detail
                .height(rock.xz)
                .ok_or("missing rock support")?;
            c.rocks[0].push(Instance {
                p: Vec3::new(x, y, z),
                size: rock.size,
                yaw: rock.yaw,
                variant: 0,
                lod: 0,
            });
        }
        let mut triangles = 0;
        for plant in &surface.scene.plants {
            if self.separate.as_deref() == Some(plant.asset.as_str())
                || surface.scene.woodland.contains_key(&plant.asset)
            {
                continue;
            }
            let [x, z] = plant.xz;
            let y = surface
                .detail
                .height(plant.xz)
                .ok_or("missing plant support")?;
            let tree = plant.trunk > 0.;
            let ids = if tree { &self.tree_ids } else { &self.herb_ids };
            let variant = ids
                .binary_search(&plant.asset)
                .map_err(|_| "missing vegetation ID")?;
            let d = (x - origin[0]).hypot(z - origin[1]);
            let lod = if d < 9. {
                0
            } else if d < 23. {
                1
            } else {
                2
            };
            let item = Instance {
                p: Vec3::new(x, y - 0.02 * plant.scale, z),
                lod,
                size: [plant.scale; 3],
                yaw: plant.yaw,
                variant,
            };
            if tree {
                for part in &self.trees[variant].parts {
                    triangles += part.levels[lod].indices.len() / 3
                }
                c.trees.push(item);
            } else {
                triangles += self.herbs[variant][lod].indices.len() / 3;
                c.plants[usize::from(d > 12.)].push(item);
            }
            if triangles > 900_000 {
                return Err("vegetation exceeds resident triangle budget".into());
            }
        }
        Ok(c)
    }
    pub(super) fn raster(
        &self,
        cover: &Cover,
        old: Option<&Cover>,
        out: &mut Vec<Page>,
    ) -> Result<()> {
        let mut push = |slot, kind, buf: Buffer| -> Result<()> {
            out.push(Page {
                slot,
                kind,
                mesh: buf.caster()?,
            });
            Ok(())
        };
        if old.map_or(!cover.rocks[0].is_empty(), |c| c.rocks[0] != cover.rocks[0]) {
            let mut page = Buffer::default();
            for rock in &cover.rocks[0] {
                boulder(rock, &mut page)?;
            }
            push(TILES.len(), ROCK, page)?;
        }
        for (k, slot) in [TILES.len(), OBJECTS - 4].into_iter().enumerate() {
            if old.is_some_and(|c| c.plants[k] == cover.plants[k]) {
                continue;
            }
            let mut page = Buffer::default();
            for a in &cover.plants[k] {
                self.herbs[a.variant][a.lod].place(
                    &mut page,
                    a.p,
                    a.size,
                    a.yaw,
                    (a.variant, self.herbs.len()),
                )?;
            }
            push(slot + 1, SHRUB, page)?;
        }
        if old.is_some_and(|c| c.trees == cover.trees) {
            return Ok(());
        }
        let mut wood = Buffer::default();
        let mut leaves = Buffer::default();
        for a in &cover.trees {
            let (s, c) = a.yaw.sin_cos();
            let rotate = |v: Vec3| Vec3::new(c * v.x() - s * v.z(), v.y(), s * v.x() + c * v.z());
            for (part, b) in self.trees[a.variant]
                .parts
                .iter()
                .zip([&mut wood, &mut leaves])
            {
                let mesh = &part.levels[a.lod];
                let first = b.vertices.len() as u32;
                for v in &mesh.vertices {
                    b.add(
                        a.p + rotate(v.position) * a.size[0],
                        rotate(v.normal),
                        atlas(v.uv, a.variant, self.trees.len()),
                    )?;
                }
                b.indices.extend(mesh.indices.iter().map(|j| j + first));
            }
        }
        push(OBJECTS - 2, BARK, wood)?;
        push(OBJECTS - 1, TWIGS, leaves)
    }
}
impl Cover {
    pub(crate) fn pivots(&self) -> [f32; 3] {
        let mid = |v: &[Instance]| v.iter().map(|i| i.p.y()).sum::<f32>() / v.len().max(1) as f32;
        [mid(&self.plants[0]), mid(&self.plants[1]), mid(&self.trees)]
    }
}

// A compact irregular outcrop anchored to the edited bed. Texture coordinates
// remain in metres as the project changes the size of a rock.
fn boulder(rock: &Instance, out: &mut Buffer) -> Result<()> {
    const SIDES: u32 = 12;
    let base = out.vertices.len() as u32;
    let [w, h, d] = rock.size;
    let (s, c) = rock.yaw.sin_cos();
    let rotate = |v: Vec3| Vec3::new(c * v.x() - s * v.z(), v.y(), s * v.x() + c * v.z());
    for (row, (height, radius)) in [
        (-0.5, 0.28),
        (-0.06, 0.49),
        (0.22, 0.45),
        (0.39, 0.31),
        (0.46, 0.),
    ]
    .into_iter()
    .enumerate()
    {
        for i in 0..=SIDES {
            let u = i as f32 / SIDES as f32;
            let a = std::f32::consts::TAU * u;
            let (x, z) = a.sin_cos();
            let r = radius * (1. + 0.13 * (a * 3. + height * 4.).sin() + 0.06 * (a * 5.).cos());
            let p = Vec3::new(
                w * (x * r + height * 0.15),
                h * (height + r * z * 0.1),
                d * z * r,
            );
            let n =
                rotate(Vec3::new(x * radius / w, height / h, z * radius / d)).normalize_or_zero();
            out.add(
                rock.p + rotate(p),
                n,
                [u * (w + d) * 0.24, -height * h / 6.5],
            )?;
            if row > 0 && i > 0 {
                let j = base + row as u32 * (SIDES + 1) + i;
                let k = j - SIDES - 1;
                out.indices.extend([k - 1, k, j - 1]);
                if radius > 0. {
                    out.indices.extend([j - 1, k, j]);
                }
            }
        }
    }
    Ok(())
}
