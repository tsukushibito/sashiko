//! GPU camera population and a separate light-space shadow proxy.
use super::*;
use crate::vegetation::grass::{
    package::{DIVISIONS, FAR, Profile, Prototype},
    render,
};
use render::atlas::{Image, PITCH, Table};
use sashiko_renderer_pbr::meadow as gpu;
use sashiko_renderer_pbr::pipeline::AssetPreparation;
use sashiko_renderer_pbr::{
    core::{graph::ImageDesc, runtime::ManagedImage},
    material::LeafCluster,
    pbr::PbrVertex,
};
mod field;
fn upload(
    r: &mut WindowRenderer,
    img: Image,
    group: &'static str,
    other: &[ImageDesc],
) -> Result<ManagedImage> {
    let desc = ImageDesc::texture_2d(
        PITCH as u32,
        img.height,
        sashiko_renderer_pbr::core::ImageFormat::Rgba32Float,
    );
    let mut reserved = other.to_vec();
    reserved.extend([desc; 2]);
    if r.replace_asset_reservations(group, &[], &reserved, &[Default::default()])?
        .is_pending()
    {
        return Err("meadow replacement requires an idle renderer".into());
    }
    textures::upload_group(r, desc, &img.bytes, group)
}
pub(super) use field::{Field, PlacementUpdate};
mod shadow;
use shadow::LIMIT;
pub(super) const MAX_CASTERS: usize = LIMIT;
pub(super) const MESHES: usize = 3 * 16 * (4 + 1);

#[derive(Clone, Copy)]
struct Part {
    object: RenderObject,
    triangles: usize,
    bounds: Bounds,
}
pub(super) mod canopy;
struct Stand {
    leaves: canopy::Leaves,
    profile: Profile,
    footprint: field::Footprint,
    casters: shadow::Casters,
}
#[derive(Default)]
pub struct Grass {
    pub motion: crate::vegetation::grass::interaction::GrassInteractionField,
    stands: Vec<Stand>,
    owners: Vec<ManagedImage>,
    atlas: Option<ManagedImage>,
    work: Option<gpu::Workspace>,
    pub(super) has_shoots: bool,
    keys: Vec<(ImageDesc, [u8; 32])>,
    materials: Vec<MaterialHandle>,
    meshes: Vec<MeshHandle>,
    visible: Vec<RenderObject>,
    /// Diagnostic override within two metres only. Never changes the authored profile.
    pub close_level: Option<u8>,
    pub shadow_triangles: usize,
    pub shadow_instances: usize,
}
fn images() -> [ImageDesc; 3] {
    use sashiko_renderer_pbr::core::ImageFormat;
    let color = ImageDesc::texture_2d(2048, 2048, ImageFormat::Bc3RgbaSrgb);
    let linear = ImageDesc::texture_2d(2048, 2048, ImageFormat::Bc3RgbaUnorm);
    [color, linear, linear].map(|d| d.with_mip_levels(5))
}
impl Grass {
    pub(super) fn reserve_game_draws(&mut self, draws: usize) -> Result<()> {
        if draws != 0 && self.active() {
            self.visible
                .try_reserve_exact(LIMIT + geometry::STATIC_DRAWS + draws)?;
        }
        Ok(())
    }
    pub fn active(&self) -> bool {
        !self.stands.is_empty()
    }
    pub(super) fn register(
        &self,
        scene: &mut SceneAssets<'_>,
        shared: usize,
        [camera, shadow]: [usize; 2],
    ) {
        let mut registered = 0;
        for stand in &self.stands {
            for p in stand.casters.parts() {
                scene.add_object(p.object);
                registered += 1;
            }
        }
        for &handle in &self.materials {
            scene.preload_material(handle);
        }
        // add_object already reserves one PBR draw, transform and caster
        // per template. Only the copies beyond those slots are additional.
        let patches = if self.stands.is_empty() {
            0
        } else {
            LIMIT.saturating_sub(registered)
        };
        // The camera may split a close crown or trunk into independent
        // index ranges. Projection-only crowns and grass use the VSM
        // caster list and do not need an entry in the colour table.
        let casters = shared + shadow + patches;
        scene.reserve_pbr_instances_by_pass(casters + camera, shared + camera, casters);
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
        shoots: &[crate::vegetation::model::relief::Shoot],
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
            let mut atlas = Table::stands();
            let mut segments = [[1; 10]; 3];
            for (slot, id) in layout.stands.iter().enumerate() {
                let load = |name: &str| -> Result<Vec<u8>> {
                    if let Some((store, assets)) = package {
                        Ok(store
                            .load(
                                assets
                                    .vegetation
                                    .get(name)
                                    .ok_or("missing grass dependency")?,
                            )?
                            .to_vec())
                    } else {
                        Ok(std::fs::read(root.join("plants").join(name))?)
                    }
                };
                let data = load(&format!("{id}.grass"))?;
                let proto = Prototype::read(&data)?;
                let mut slots = [0; 3];
                for (i, key) in images().into_iter().zip(proto.images).enumerate() {
                    let name = format!("{id}.{i}.gmap");
                    if let Some(slot) = set.keys.iter().position(|k| *k == key) {
                        // Check every logical reference, including aliases. A
                        // packaged object has already been read by its digest.
                        let valid = if let Some((_, assets)) = package {
                            assets.vegetation.get(&name).is_some_and(|entry| {
                                entry.hash.to_bytes() == key.1
                                    && entry.size
                                        == crate::vegetation::grass::package::MAP_BYTES as u64
                            })
                        } else {
                            crate::asset::Digest::of(&load(&name)?).to_bytes() == key.1
                        };
                        if !valid {
                            return Err("mismatched shared grass texture".into());
                        }
                        slots[i] = slot;
                    } else {
                        let bytes = load(&name)?;
                        if bytes.len() != crate::vegetation::grass::package::MAP_BYTES
                            || crate::asset::Digest::of(&bytes).to_bytes() != key.1
                        {
                            return Err("invalid stand texture, recook the grass".into());
                        }
                        set.owners
                            .push(textures::upload_group(r, key.0, &bytes, "grass")?);
                        set.keys.push(key);
                        slots[i] = set.keys.len() - 1;
                    }
                }
                segments[slot] = atlas.add(slot, &proto)?;
                set.add(proto, slots, m, a)?;
            }
            // Keep the same blade pipeline and fill without depending on a
            // particular grass texel being opaque in the needle prepass.
            if !shoots.is_empty() && shoots.len() <= gpu::MAX_SHOOTS {
                set.has_shoots = true;
                let tex = |i: usize| textures::fixed(&set.owners[i]);
                let mut leaf = LeafCluster::new(tex(0)?, tex(1)?, 0.);
                leaf.fill_nits = geometry::FOLIAGE_FILL_NITS;
                set.materials
                    .push(a.insert_pbr(leaf.blade(tex(2)?, 0., 0)?));
            }
            // Append an aligned, immutable block. Counts come from the same
            // paired tree detail. Oversized models stay on the masked path.
            let mut image = atlas.finish()?;
            if set.has_shoots {
                image.height += (shoots.len() * 4).div_ceil(PITCH) as u32;
                for shoot in shoots {
                    for row in [shoot.base, shoot.bud, shoot.up, shoot.variation] {
                        image
                            .bytes
                            .extend_from_slice(row.map(f32::to_le_bytes).as_flattened());
                    }
                }
                image.bytes.resize(image.height as usize * PITCH * 16, 0);
            }
            set.atlas = Some(upload(r, image, "meadow profiles", &images().repeat(6))?);
            set.work = Some(gpu::Workspace::new(segments)?);
            Ok(())
        })();
        if let Err(e) = result {
            set.release(m, a)?;
            return Err(e);
        }
        set.visible.reserve(LIMIT + geometry::STATIC_DRAWS);
        Ok(set)
    }
    fn add(
        &mut self,
        proto: Prototype<'_>,
        slots: [usize; 3],
        m: &mut Meshes,
        a: &mut Materials,
    ) -> Result<()> {
        let tex = |n: usize| textures::fixed(&self.owners[slots[n]]);
        let mut blade = LeafCluster::new(
            tex(0)?,
            tex(1)?,
            crate::vegetation::cooked::ALPHA_CUTOFF as f32,
        );
        blade.fill_nits = geometry::FOLIAGE_FILL_NITS;
        let fine = a.insert_pbr(blade.blade(tex(2)?, 0., 0)?);
        self.materials.push(fine);
        let casters = shadow::Casters::build(&proto, fine, m, &mut self.meshes)?;
        self.stands.push(Stand {
            profile: proto.profile,
            leaves: canopy::Leaves::new(&proto),
            footprint: field::Footprint::from_stand(&proto),
            casters,
        });
        Ok(())
    }
    pub(super) fn draw<'a>(
        &'a mut self,
        (field, ground): (&Field, &Ground),
        (lens, sun): (Lens, Option<Vec3>),
        env: &Snapshot,
        base: &[RenderObject],
        crowns: gpu::Crowns,
        frame: &mut Frame<'_>,
    ) -> Result<(&'a [RenderObject], gpu::Draw<'a>)> {
        self.visible.clear();
        self.visible.extend_from_slice(base);
        self.shadow_instances = 0;
        self.shadow_triangles = 0;
        let extent = frame.scene_view().extent;
        let eye = lens.eye;
        let [right, up, front] = lens.axes();
        let focal = (extent[1] as f32 / 1080. * FOCAL * 0.532).clamp(0.55, 1.4);
        let width = extent[0] as f32 / extent[1] as f32 / FOCAL;
        let seconds = (env.time.wind as f64 / crate::environment::SECOND as f64) as f32;
        let limit = self
            .stands
            .iter()
            .map(|s| s.profile.ends[4] * (1. + s.profile.fade[4]) * focal)
            .fold(0f32, f32::max);
        let mut view = [[0.; 4]; 13];
        let row = |p: Vec3, w: f32| [p.x(), p.y(), p.z(), w];
        view[0] = row(eye, focal);
        view[1] = row(right, width);
        view[2] = row(up, 1. / FOCAL);
        view[3] = row(front, seconds);
        view[4] = [
            field.origin[0],
            field.origin[1],
            field.dim[0] as f32,
            field.dim[1] as f32,
        ];
        view[5] = [
            self.close_level.map_or(-1., f32::from),
            limit.ceil() + 1.,
            0.,
            -1.,
        ];
        view[6..].copy_from_slice(&env.wind.uniforms());
        self.motion.prepare(
            [eye.x(), eye.z()],
            std::array::from_fn(|i| {
                self.stands
                    .get(i)
                    .unwrap_or(&self.stands[0])
                    .profile
                    .response
            }),
        );
        if sun.is_some() {
            self.cast(
                field,
                ground,
                geometry::Camera::new(lens, extent, sun),
                env,
                seconds,
            )?;
        }
        let draw = self
            .work
            .as_mut()
            .ok_or("meadow workspace missing")?
            .record(
                frame,
                [
                    field.gpu.as_ref().ok_or("placement missing")?.snapshot(),
                    self.atlas.as_ref().ok_or("meadow missing")?.snapshot(),
                ],
                view,
                self.motion.bytes(),
                std::array::from_fn(|i| {
                    self.materials
                        .get(i / 5)
                        .copied()
                        .unwrap_or(self.materials[0])
                }),
                crowns,
            )?;
        Ok((&self.visible, draw))
    }
}
