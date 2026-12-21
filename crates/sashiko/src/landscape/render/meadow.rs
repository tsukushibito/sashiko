//! GPU camera population and a separate light-space shadow proxy.
use super::*;
use crate::vegetation::grass::{
    package::{DIVISIONS, FAR, Profile, Prototype},
    render,
};
use render::atlas::{Image, PITCH, Table};
use sashiko_renderer::meadow as gpu;
use sashiko_renderer::pipeline::AssetPreparation;
use sashiko_renderer::{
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
        sashiko_renderer::core::ImageFormat::Rgba32Float,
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
// At most four shadow proxies in each of the 11 x 11 visited cells.
const LIMIT: usize = 4 * 11 * 11;
pub(super) const MESHES: usize = 3 * 16 * 4;

#[derive(Clone, Copy)]
struct Part {
    object: RenderObject,
    triangles: usize,
}
pub(super) mod canopy;
struct Stand {
    leaves: canopy::Leaves,
    profile: Profile,
    footprint: Vec<[u8; 4]>,
    casters: Vec<Option<Part>>,
}
#[derive(Default)]
pub struct Grass {
    pub motion: crate::vegetation::grass::interaction::GrassInteractionField,
    stands: Vec<Stand>,
    owners: Vec<ManagedImage>,
    atlas: Option<ManagedImage>,
    work: Option<gpu::Workspace>,
    keys: Vec<(ImageDesc, [u8; 32])>,
    materials: Vec<MaterialHandle>,
    meshes: Vec<MeshHandle>,
    visible: Vec<RenderObject>,
    /// Diagnostic override within two metres only. Never changes the authored profile.
    pub close_level: Option<u8>,
    pub shadow_triangles: usize,
    pub shadow_instances: usize,
}
fn images() -> [ImageDesc; 5] {
    use sashiko_renderer::core::ImageFormat;
    let color = ImageDesc::texture_2d(2048, 2048, ImageFormat::Bc3RgbaSrgb);
    let linear = ImageDesc::texture_2d(2048, 2048, ImageFormat::Bc3RgbaUnorm);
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
            for p in stand.casters.iter().flatten() {
                scene.add_object(p.object);
            }
        }
        for &handle in &self.materials {
            scene.preload_material(handle);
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
                let mut slots = [0; 5];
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
            set.atlas = Some(upload(
                r,
                atlas.finish()?,
                "meadow profiles",
                &images().repeat(6),
            )?);
            set.work = Some(gpu::Workspace::new(segments)?);
            Ok(())
        })();
        if let Err(e) = result {
            set.release(m, a)?;
            return Err(e);
        }
        set.visible.reserve(LIMIT + geometry::OBJECTS + 1);
        Ok(set)
    }
    fn add(
        &mut self,
        proto: Prototype<'_>,
        slots: [usize; 5],
        m: &mut Meshes,
        a: &mut Materials,
    ) -> Result<()> {
        let tex = |n: usize| textures::fixed(&self.owners[slots[n]]);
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
        // Only the half-metre VSM proxy needs a CPU mesh. LOD 0 through 4
        // in the camera pass are entirely generated from the atlas.
        let n = DIVISIONS[2];
        let width = proto.profile.side * n;
        let off = |i: usize| (i as f32 + 0.5) / n as f32 - proto.profile.side as f32 * 0.5;
        let mut casters = Vec::with_capacity(width * width);
        for (id, cell) in proto.lod[2].iter().enumerate() {
            if cell.strips.is_empty() {
                casters.push(None);
                continue;
            }
            let center = Vec3::new(off(id % width), 0., off(id / width));
            let mut mesh = crate::vegetation::Mesh::default();
            for strip in &cell.strips {
                let mut axis = proto.axes[strip.axis as usize];
                axis.width = strip.width;
                axis.emit(&mut mesh, strip.grid);
            }
            let mut vertices = Vec::with_capacity(mesh.vertices.len());
            for v in mesh.vertices {
                vertices.push(PbrVertex::new(
                    (v.position - center).to_array(),
                    v.normal.to_array(),
                    v.tangent,
                    v.uv,
                )?);
            }
            // Wind invalidates overlapping virtual tiles. Bound replay by
            // nearby leaves in the same XZ ranges, keeping the full proxy
            // available for renderers without grouped shadow draws.
            let h = m.create(MeshData::pbr_with_shadow_meshlets(
                &vertices,
                &mesh.indices,
                sashiko_renderer::mesh::ShadowPartition::Ground,
            )?)?;
            self.meshes.push(h);
            let mut object = RenderObject::new(h, fine);
            object.casts_shadow = true;
            object.camera_visible = false;
            casters.push(Some(Part {
                object,
                triangles: mesh.indices.len() / 3,
            }));
        }
        self.stands.push(Stand {
            profile: proto.profile,
            leaves: canopy::Leaves::new(&proto),
            footprint: proto.footprint.to_vec(),
            casters,
        });
        Ok(())
    }
    pub(super) fn draw<'a>(
        &'a mut self,
        field: &Field,
        ground: &Ground,
        lens: Lens,
        env: &Snapshot,
        base: &[RenderObject],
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
                std::array::from_fn(|i| self.materials[(i / 5) * 2 + usize::from(i % 5 >= 3)]),
            )?;
        // The shadow pass has its own conservative reach. A camera rotation
        // must never remove a caster between the sun and a visible receiver.
        let center = field.index([eye.x(), eye.z()]);
        let [nx, nz] = field.dim;
        for z in (center[1] - 5).max(0)..(center[1] + 6).min(nz as i32) {
            for x in (center[0] - 5).max(0)..(center[0] + 6).min(nx as i32) {
                let cell = &field.cells[z as usize * nx + x as usize];
                if cell.main.fill == 0 || (cell.center - eye).length() >= 4.5 {
                    continue;
                }
                let d = self.stands[cell.main.kind as usize].profile;
                let bend = render::bend(
                    cell.center,
                    d.flex,
                    env.wind.bend(cell.center).to_array(),
                    seconds,
                );
                let (cos, sin) = [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)][cell.turn];
                let [dx, dz] = cell.gradient;
                let transform = |anchor: Vec3, h: f32, site: field::Site| {
                    let contact = self
                        .motion
                        .bend([anchor.x(), anchor.z()], usize::from(site.kind != 1));
                    let down = 0.76 * (contact[0] * contact[0] + contact[1] * contact[1]).min(1.);
                    let bend = [
                        bend[0] * (1. - down) + contact[0],
                        bend[1] * (1. - down) + contact[1],
                    ];
                    let scale = 0.42 + 0.58 * site.fill as f32 / 255.;
                    Transform::new([
                        [cos * scale, bend[0], sin * scale, anchor.x()],
                        [
                            (dx * cos - dz * sin) * scale,
                            site.height as f32 / 150. * (1. - down),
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
                for j in 0..4 {
                    let site = cell.sites[(j % 2) * 2 + (j / 2) * 8 + 5];
                    if site.fill == 0 {
                        continue;
                    }
                    let source = &self.stands[site.kind as usize];
                    let Some(part) = source.casters[index(2, j, source.profile.side)] else {
                        continue;
                    };
                    let anchor = cell.center
                        + Vec3::new((j % 2) as f32 * 0.5 - 0.25, 0., (j / 2) as f32 * 0.5 - 0.25);
                    let Some(hit) = ground.detail.hit([anchor.x(), anchor.z()]) else {
                        continue;
                    };
                    let mut shade = part.object;
                    shade.transform = transform(anchor, hit.ground.elevation, site)?;
                    self.visible.push(shade);
                    self.shadow_triangles += part.triangles;
                    self.shadow_instances += 1;
                }
            }
        }
        Ok((&self.visible, draw))
    }
}
