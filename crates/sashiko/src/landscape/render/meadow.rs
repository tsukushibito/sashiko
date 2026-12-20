//! Resident prototype meshes and per-metre placement. All objects are prepared
//! before walking. A camera move changes only the submitted instances.
use super::*;
use crate::vegetation::grass::{
    package::{DIVISIONS, FAR, Profile, Prototype},
    render,
};
use sashiko_renderer::pipeline::AssetPreparation;
use sashiko_renderer::{
    core::{graph::ImageDesc, runtime::ManagedImage},
    material::LeafCluster,
    model::ScreenLod,
    pbr::PbrVertex,
};
mod field;
pub(super) use field::Field;
pub const LIMIT: usize = 12288;
pub(super) const MESHES: usize = 3 * 16 * (16 + 4 + 4 + 1 + 1);

#[derive(Clone, Copy)]
struct Part {
    object: RenderObject,
    triangles: usize,
}
struct Stand {
    profile: Profile,
    footprint: Vec<[u8; 4]>,
    levels: [Vec<Option<Part>>; 5],
}
#[derive(Default)]
pub struct Grass {
    stands: Vec<Stand>,
    owners: Vec<ManagedImage>,
    materials: Vec<MaterialHandle>,
    meshes: Vec<MeshHandle>,
    visible: Vec<RenderObject>,
    /// Diagnostic override within two metres only. Never changes the authored profile.
    pub close_level: Option<u8>,
    pub triangles: [usize; 6],
    pub instances: [usize; 6],
}
fn images() -> [ImageDesc; 5] {
    let color = ImageDesc::rgba8_srgb(2048, 2048);
    let linear = ImageDesc::rgba8(2048, 2048);
    [color, linear, linear, color, linear].map(|d| d.with_mip_levels(5))
}
impl Grass {
    pub fn active(&self) -> bool {
        !self.stands.is_empty()
    }
    pub fn register(&self, scene: &mut SceneAssets<'_>) {
        if self.stands.is_empty() {
            return;
        }
        for stand in &self.stands {
            for p in stand.levels.iter().flatten().flatten() {
                scene.add_object(p.object);
            }
        }
        scene.reserve_repeated_pbr_instances(LIMIT);
    }
    pub fn release(self, m: &mut Meshes, a: &mut Materials) -> Result<()> {
        for h in self.meshes {
            m.remove(h)?;
        }
        for h in self.materials {
            a.remove(h)?;
        }
        Ok(())
    }
    pub fn load(
        r: &mut WindowRenderer,
        root: &Path,
        ground: &Ground,
        package: Option<(&crate::asset::ObjectStore, &super::super::TerrainAsset)>,
        m: &mut Meshes,
        a: &mut Materials,
    ) -> Result<Self> {
        let mut set = Self::default();
        let Some(layout) = ground.scene.meadow.as_ref() else {
            return Ok(set);
        };
        if r.replace_asset_reservations("grass", &[], &images().repeat(6), &[Default::default()])?
            .is_pending()
        {
            return Err("grass upload requires an idle renderer".into());
        }
        let result = (|| -> Result<()> {
            for id in &layout.stands {
                let name = format!("{id}.grass");
                if let Some((store, assets)) = package {
                    let data = store.load(assets.vegetation.get(&name).ok_or("missing stand")?)?;
                    set.add(Prototype::read(&data)?, r, m, a)?;
                } else {
                    let data = std::fs::read(root.join("plants").join(name))?;
                    set.add(Prototype::read(&data)?, r, m, a)?;
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            set.release(m, a)?;
            return Err(e);
        }
        set.visible.reserve(LIMIT);
        Ok(set)
    }
    fn add(
        &mut self,
        proto: Prototype<'_>,
        r: &mut WindowRenderer,
        m: &mut Meshes,
        a: &mut Materials,
    ) -> Result<()> {
        let base = self.owners.len();
        for (desc, b) in images().into_iter().zip(proto.images) {
            self.owners
                .push(textures::upload_group(r, desc, b, "grass")?);
        }
        let tex = |n: usize| textures::fixed(&self.owners[base + n]);
        let mut blade = LeafCluster::new(
            tex(0)?,
            tex(1)?,
            crate::vegetation::cooked::ALPHA_CUTOFF as f32,
        );
        blade.fill_nits = [0.045, 0.055, 0.066];
        let fine = a.insert_pbr(blade.blade(tex(2)?, 0., 0)?);
        self.materials.push(fine);
        let mut cards = LeafCluster::new(
            tex(3)?,
            tex(4)?,
            crate::vegetation::cooked::ALPHA_CUTOFF as f32,
        );
        cards.tint = [0.41, 0.43, 0.36, 1.];
        cards.fill_nits = [0.045, 0.055, 0.066];
        let coarse = a.insert_pbr(cards.material()?);
        self.materials.push(coarse);
        let mut levels: [Vec<Option<Part>>; 5] = Default::default();
        for (l, cells) in proto.lod.into_iter().enumerate() {
            for c in cells {
                if c.faces.is_empty() {
                    levels[l].push(None);
                    continue;
                }
                let mut vertices = Vec::with_capacity(c.vertices.len());
                for p in c.vertices {
                    let data = p.as_chunks::<4>().0;
                    let f = |i| f32::from_le_bytes(data[i]);
                    vertices.push(PbrVertex::new(
                        [f(0), f(1), f(2)],
                        [f(3), f(4), f(5)],
                        [f(6), f(7), f(8), f(9)],
                        [f(10), f(11)],
                    )?);
                }
                let indices: Vec<_> = c.faces.iter().copied().map(u32::from_le_bytes).collect();
                let h = m.create(MeshData::pbr(&vertices, &indices)?)?;
                self.meshes.push(h);
                let mut object = RenderObject::new(h, if l < 3 { fine } else { coarse });
                object.casts_shadow = l == 2;
                levels[l].push(Some(Part {
                    object,
                    triangles: indices.len() / 3,
                }));
            }
        }
        self.stands.push(Stand {
            profile: proto.profile,
            footprint: proto.footprint.to_vec(),
            levels,
        });
        Ok(())
    }
    pub(super) fn draw(
        &mut self,
        field: &mut Field,
        ground: &Ground,
        lens: Lens,
        extent: [u32; 2],
        env: &Snapshot,
        base: &[RenderObject],
    ) -> Result<&[RenderObject]> {
        self.visible.clear();
        self.visible.extend_from_slice(base);
        self.instances = [0; 6];
        self.triangles = [0; 6];
        let eye = lens.eye;
        let [right, up, front] = lens.axes();
        // The projected vertical sheets expose their cross section from above.
        // Extend the reduced blade representation and fade sheets into the chart.
        let overhead = ((-front.y() - 0.50) * 6.5).clamp(0., 1.);
        let focal = (extent[1] as f32 / 1080. * FOCAL * 0.532).clamp(0.55, 1.4);
        let width = extent[0] as f32 / extent[1] as f32 / FOCAL;
        let seconds = (env.time.wind as f64 / crate::environment::SECOND as f64) as f32;
        let limit = self
            .stands
            .iter()
            .map(|s| s.profile.ends[4] * (1. + s.profile.fade[4]) * focal)
            .fold(0f32, f32::max);
        // Expand outwards: a bounded overflow sacrifices only distant cards.
        let center = field.index([eye.x(), eye.z()]);
        let [nx, nz] = field.dim;
        let outer = limit.ceil() as i32 + 1;
        for (inner, span) in [(-1, 20), (20, outer)] {
            for z in (center[1] - span).max(0)..(center[1] + span + 1).min(nz as i32) {
                let row = z as usize * nx;
                for x in (center[0] - span).max(0)..(center[0] + span + 1).min(nx as i32) {
                    if (x - center[0]).abs().max((z - center[1]).abs()) <= inner {
                        continue;
                    }
                    let cell = &mut field.cells[row + x as usize];
                    if cell.main.fill == 0 {
                        continue;
                    }
                    let q = cell.center - eye;
                    let depth = q.dot(front);
                    if depth < -1.6
                        || q.dot(right).abs() > depth * width + 1.65
                        || q.dot(up).abs() > depth / FOCAL + 1.65
                    {
                        continue;
                    }
                    let dist = q.length();
                    let stand = &self.stands[cell.main.kind as usize];
                    let d = stand.profile;
                    let pick = render::select(&mut cell.lod, dist, focal, |l| {
                        let end = if l == 2 {
                            (d.ends[l] * (1. + overhead * 0.55)).min(d.ends[3] - 0.1)
                        } else {
                            d.ends[l]
                        };
                        (end, d.fade[l])
                    });
                    let bend = if dist < limit {
                        render::bend(
                            cell.center,
                            d.flex,
                            env.wind.bend(cell.center).to_array(),
                            seconds,
                        )
                    } else {
                        [0.; 2]
                    };
                    let (cos, sin) = [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)][cell.turn];
                    let [dx, dz] = cell.gradient;
                    let transform = |anchor: Vec3, h: f32, site: field::Site| {
                        let scale = 0.42 + 0.58 * site.fill as f32 / 255.;
                        Transform::new([
                            [cos * scale, bend[0], sin * scale, anchor.x()],
                            [
                                (dx * cos - dz * sin) * scale,
                                site.height as f32 / 150.,
                                (dx * sin + dz * cos) * scale,
                                h - 0.004,
                            ],
                            [-sin * scale, bend[1], cos * scale, anchor.z()],
                        ])
                    };
                    // VSM replays casters over several overlapping clip levels.
                    // Give the shadow a single, stable representative per half metre,
                    // independent of camera cutout transitions.
                    let index = |n: usize, j: usize, side: usize| {
                        let [u, v] = field::rotate(
                            x as usize * n + j % n,
                            z as usize * n + j / n,
                            n * side,
                            cell.turn,
                        );
                        v * n * side + u
                    };
                    let coarse = cell.sites[10];
                    if dist < 4.5 {
                        for j in 0..4 {
                            let site = cell.sites[(j % 2) * 2 + (j / 2) * 8 + 5];
                            if site.fill == 0 {
                                continue;
                            }
                            let source = &self.stands[site.kind as usize];
                            let Some(part) = source.levels[2][index(2, j, source.profile.side)]
                            else {
                                continue;
                            };
                            let anchor = cell.center
                                + Vec3::new(
                                    (j % 2) as f32 * 0.5 - 0.25,
                                    0.,
                                    (j / 2) as f32 * 0.5 - 0.25,
                                );
                            let Some(hit) = ground.detail.hit([anchor.x(), anchor.z()]) else {
                                continue;
                            };
                            let mut shade = part.object;
                            shade.transform = transform(anchor, hit.ground.elevation, site)?;
                            shade.camera_visible = false;
                            self.visible.push(shade);
                            if self.visible.len() == LIMIT {
                                return Ok(&self.visible);
                            }
                        }
                    }
                    let fixed = self.close_level.filter(|&l| l < 5 && dist < 2.);
                    let pick = if fixed.is_some() {
                        sashiko_renderer::model::LodSelection::FINEST
                    } else {
                        pick
                    };
                    let coverage =
                        1. - overhead * ((dist / d.ends[2] / focal - 0.99) * 2.).clamp(0., 1.);
                    let coverage = (coverage * 255.).round() as u8;
                    if coverage == 0 {
                        self.instances[5] += 1;
                    }
                    for mut layer in pick.layers(coverage) {
                        if let Some(l) = fixed {
                            layer.level = l as usize;
                        }
                        let l = layer.level;
                        if l == 5 {
                            self.instances[l] += 1;
                            continue;
                        }
                        let n = DIVISIONS[l];
                        for j in 0..n * n {
                            let site = match n {
                                4 => cell.sites[j],
                                2 => cell.sites[(j % 2) * 2 + (j / 2) * 8 + 5],
                                _ => coarse,
                            };
                            if site.fill == 0 {
                                continue;
                            }
                            let source = &self.stands[site.kind as usize];
                            let Some(part) = source.levels[l][index(n, j, source.profile.side)]
                            else {
                                continue;
                            };
                            let offset = |k: usize| (k as f32 + 0.5) / n as f32 - 0.5;
                            let (a, b) = (offset(j % n), offset(j / n));
                            let anchor = cell.center + Vec3::new(a, 0., b);
                            let pos = [anchor.x(), anchor.z()];

                            let h = if n == 2 {
                                let Some(hit) = ground.detail.hit(pos) else {
                                    continue;
                                };
                                if ground
                                    .pools
                                    .river()
                                    .visible_height(hit, 0.)
                                    .is_some_and(|y| y > hit.ground.elevation)
                                {
                                    continue;
                                }
                                hit.ground.elevation
                            } else if n == 4 {
                                ground
                                    .detail
                                    .hit(pos)
                                    .map_or(anchor.y(), |v| v.ground.elevation)
                            } else {
                                anchor.y()
                            };
                            let mut obj = render::instance(
                                part.object,
                                transform(anchor, h, site)?,
                                l,
                                Some(layer),
                            );
                            obj.casts_shadow = false;
                            self.triangles[l] += part.triangles;
                            self.instances[l] += 1;
                            self.visible.push(obj);
                            if self.visible.len() == LIMIT {
                                return Ok(&self.visible);
                            }
                        }
                    }
                }
            }
        }
        Ok(&self.visible)
    }
}
