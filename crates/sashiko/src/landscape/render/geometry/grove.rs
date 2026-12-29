//! A small stand of instanced, authored trees. The ray model, camera LODs,
//! bark clusters and shadow proxies have independent visibility contracts.
use super::*;
use crate::vegetation::model::{
    CookedTree,
    relief::{Page as FlakePage, Skin, TreeDetail},
};
use sashiko_renderer_pbr::{
    core::{ImageFormat, graph::ImageDesc, runtime::ManagedImage},
    material::LeafCluster,
    model::{LodFade, LodSelection},
    pipeline::AssetPreparation,
    scene::IndirectShadowSource,
};

const PARTS: usize = 4;
const LEVELS: usize = 3;
const WET: usize = 3;
const PATCH_LIMIT: usize = TREE_LIMIT;
const TREE_LIMIT: usize = crate::terrain::TerrainLayout::GROVE_CAPACITY;
const PART_DRAWS: usize = PARTS * 2 + 2;
const MOTION_BASE: u64 = 1 << 44;

pub(in crate::landscape::render) struct Source {
    tree: CookedTree,
    pub(in crate::landscape::render) detail: TreeDetail,
    sites: Vec<Site>,
}

struct Site {
    root: Vec3,
    tip: Vec3,
    center: Vec3,
    radius: f32,
    pose: Transform,
    scale: f32,
    phase: f32,
    crown_bounds: [Vec3; 2],
}

fn point(pose: Transform, p: Vec3) -> Vec3 {
    pose.transform_point(p.to_array()).into()
}

/// A viewer beside the upper bole can be many metres from the root.
/// Use the same sloping reference line at every mesh level.
fn stem_range(root: Vec3, tip: Vec3, eye: Vec3) -> f32 {
    let axis = tip - root;
    let offset = eye - root;
    let t = (offset.dot(axis) / axis.dot(axis).max(1e-6)).clamp(0., 1.);
    (offset - axis * t).length()
}

impl Source {
    pub(in crate::landscape::render) fn motion_slots(&self) -> usize {
        self.sites.len() * PARTS * 2 + PATCH_LIMIT
    }
    pub(super) fn new(ground: &Ground, id: &str, bytes: &[u8], extra: &[u8]) -> Result<Self> {
        let tree = CookedTree::decode(bytes)?;
        if tree.parts.len() != PARTS
            || tree
                .parts
                .iter()
                .enumerate()
                .any(|(i, p)| p.surface.cutoff.is_some() != (i == 3))
        {
            return Err("expected roots, trunk, branches and masked shoots".into());
        }
        let detail = TreeDetail::decode(extra, crate::asset::Digest::of(bytes).to_bytes())?;
        if detail.shoots.len() * 12 != tree.parts[3].levels[0].vertices.len() {
            return Err("invalid tree shoot count".into());
        }
        let tip = tree.parts[1].levels[0]
            .vertices
            .iter()
            .map(|v| v.position)
            .max_by(|a, b| a.y().total_cmp(&b.y()))
            .ok_or("empty pine stem")?;
        let mut sites = Vec::new();
        for p in ground.scene.plants.iter().filter(|p| p.asset == id) {
            if p.trunk <= 0. || sites.len() >= TREE_LIMIT {
                return Err("invalid tree stand or too many instances".into());
            }
            let [x, z] = p.xz;
            let y = crate::terrain::TreeGrove::foundation(&ground.detail, p)
                .ok_or("tree outside the terrain")?;
            let k = p.scale;
            let root = Vec3::new(x, y, z);
            let (s, c) = p.yaw.sin_cos();
            let pose = Transform::new([
                [k * c, 0., -k * s, x],
                [0., k, 0., root.y()],
                [k * s, 0., k * c, z],
            ])?;
            let center = point(pose, tree.canopy.center);
            let [w, h] = tree.canopy.size;
            // A camera can touch the tips several metres from the stem.
            // Compute bounds at load, never walk all tips in a frame.
            let mut low = [f32::INFINITY; 3];
            let mut high = [f32::NEG_INFINITY; 3];
            for tip in &detail.shoots {
                let [x, y, z, _] = tip.base;
                let [a, b, c, _] = tip.bud;
                let mid = point(pose, Vec3::new(x + a * 0.5, y + b * 0.5, z + c * 0.5)).to_array();
                for j in 0..3 {
                    low[j] = low[j].min(mid[j]);
                    high[j] = high[j].max(mid[j]);
                }
            }
            sites.push(Site {
                crown_bounds: [low.into(), high.into()],
                root,
                tip: point(pose, tip),
                center,
                radius: (0.5 * w.hypot(h) + 0.4) * k,
                pose,
                scale: k,
                phase: x * 0.46 + z * 0.71,
            });
        }
        Ok(Self {
            tree,
            detail,
            sites,
        })
    }

    /// Keep probe light stable when the camera moves from a clearing
    /// into the canopy. Only the sunlight proxy follows the wind.
    pub(in crate::landscape::render) fn rays(&self, rays: &mut Rays) {
        let shadow = &self.detail.shadow;
        let (wood, crown) = shadow.faces.split_at(shadow.wood);
        let dims = rays.bounds;
        let center = rays
            .probes
            .map(|p| [(p.min[0] + p.max[0]) * 0.5, (p.min[2] + p.max[2]) * 0.5])
            .unwrap_or_else(|| std::array::from_fn(|i| 0.5 * (dims[0][i] + dims[1][i])));
        for (faces, kind, rgb) in [
            (wood, ROCK, [0.10, 0.055, 0.033]),
            (crown, SHRUB, [0.038, 0.079, 0.019]),
        ] {
            let first = rays.len();
            for site in &self.sites {
                let [x, z] = [site.root.x(), site.root.z()];
                if (x - center[0]).hypot(z - center[1]) > 56. + site.radius {
                    continue;
                }
                for &face in faces {
                    rays.push(face.map(|p| point(site.pose, p)), rgb);
                }
            }
            rays.group(kind, first);
        }
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct GroveCounts {
    pub levels: [usize; LEVELS],
    /// Submitted before GPU frustum culling. Raster triangles below exclude these.
    pub needle_shoots: usize,
    pub triangles: usize,
    pub shadow_triangles: usize,
    pub bark_meshlets: usize,
    pub bark_draws: usize,
}

struct Piece {
    mesh: MeshHandle,
    triangles: usize,
    surfaces: [MaterialHandle; WET],
}
impl Piece {
    fn object(&self, wet: usize, pose: Transform) -> RenderObject {
        let mut d = RenderObject::new(self.mesh, self.surfaces[wet]).with_transform(pose);
        d.surface.indirect_shadow_source = IndirectShadowSource::Disabled;
        d.casts_shadow = false;
        d
    }
    fn preload(&self, scene: &mut SceneAssets<'_>) {
        for &material in &self.surfaces {
            scene.preload_pair(self.mesh, material);
        }
    }
}

struct Prepared {
    shoots: usize,
    _textures: Vec<ManagedImage>,
    sites: Vec<Site>,
    history: camera::PlanHistory<LodFade<2>>,
    levels: Vec<Vec<Piece>>,
    wood: Piece,
    shadow: Piece,
    mask: Piece,
    bark: Option<Piece>,
    pages: Vec<FlakePage>,
    batches: Draws,
    visible: Vec<RenderObject>,
}

#[derive(Default)]
pub struct Grove {
    prepared: Option<Prepared>,
    pub counts: GroveCounts,
    /// A/B inspection switch. Does not invalidate or replace GPU assets.
    pub hide_relief: bool,
    /// Keep the masked crown for matched measurements.
    pub cards_only: bool,
}

/// Bound the shadow meshlets spatially so that a page on the trunk
/// does not rasterize a whole tree. Wood and sprays have separate buffers.
fn shadow_groups(mesh: &Buffer) -> Vec<u32> {
    let mut groups = std::collections::BTreeMap::new();
    let mut next = 0_u32;
    let mut labels = Vec::new();
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let p = triangle
            .iter()
            .map(|&v| Vec3::from(mesh.vertices[v as usize].position()))
            .fold(Vec3::ZERO, |a, v| a + v)
            / 3.;
        let cell = (p / 0.5).to_array().map(|x| x.floor() as i32);
        let (label, vertices, count) = groups.entry(cell).or_insert((0, Vec::new(), 0));
        let missing = triangle.iter().filter(|v| !vertices.contains(*v)).count();
        if *count == 0 || vertices.len() + missing > 64 || *count == 124 {
            *label = next;
            next += 1;
            vertices.clear();
            *count = 0;
        }
        for &v in triangle {
            if !vertices.contains(&v) {
                vertices.push(v);
            }
        }
        *count += 1;
        labels.push(*label);
    }
    labels
}

pub(super) fn caster_mesh(buf: &Buffer) -> Result<MeshData> {
    let groups = shadow_groups(buf);
    Ok(MeshData::surface_with_shadow_meshlets(
        &buf.vertices,
        &buf.indices,
        sashiko_renderer_pbr::mesh::ShadowPartition::Labels(&groups),
    )?)
}

fn descriptions(skin: &Skin) -> Result<[ImageDesc; 3]> {
    let [w, h] = skin.extent;
    let mips = Skin::mips(skin.extent)?;
    let color = ImageDesc::texture_2d(w, h, ImageFormat::Bc3RgbaSrgb);
    let linear = ImageDesc::texture_2d(w, h, ImageFormat::Bc3RgbaUnorm);
    Ok([color, linear, linear].map(|d| d.with_mip_levels(mips)))
}

// Reuse the stem AO material for plates. Linear sampling between the two
// texel centres decodes their interpolated vertex visibility in alpha.
const PLATE_RAMP: [u8; 8] = [128, 128, 0, 0, 128, 128, 0, 255];

fn contact_mesh(mesh: &crate::vegetation::Mesh, chart: &[[f32; 2]]) -> Result<MeshData> {
    let vertices = mesh
        .vertices
        .iter()
        .map(|v| PbrVertex::new(v.position.into(), v.normal.into(), v.tangent, v.uv))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(MeshData::surface_uv1(&vertices, chart, &mesh.indices)?)
}

impl Grove {
    pub(in crate::landscape::render) fn begin_plan(&mut self, previous: Option<u64>, current: u64) {
        if let Some(p) = &mut self.prepared {
            p.history.begin(previous, current);
        }
    }
    pub(in crate::landscape::render) fn cut(&mut self) {
        if let Some(p) = &mut self.prepared {
            p.history.cut();
        }
    }
    // Include the one additional UV1 template in the initial pipeline
    // budget, before the renderer exists and images can be uploaded.
    pub(in crate::landscape::render) fn reserve_contact(
        materials: &mut Materials,
        graph: &ir::MaterialGraph,
    ) -> Result<[[MaterialHandle; WET]; 4]> {
        let mut row = || -> Result<_> {
            Ok([
                materials.reserve_pbr(graph.clone())?,
                materials.reserve_pbr(graph.clone())?,
                materials.reserve_pbr(graph.clone())?,
            ])
        };
        Ok([row()?, row()?, row()?, row()?])
    }
    pub(in crate::landscape::render) const MESHES: usize = PARTS * LEVELS + 4;
    pub(in crate::landscape::render) fn prepare(
        r: &mut WindowRenderer,
        source: Source,
        meshes: &mut Meshes,
        materials: &mut Materials,
        rocks: &Outcrops,
        opaque: MaterialHandle,
        contact: [[MaterialHandle; WET]; 4],
    ) -> Result<Self> {
        let Source {
            mut tree,
            detail,
            sites,
        } = source;
        let mut proxy = Buffer::default();
        let mut indices = std::collections::BTreeMap::new();
        for &v in detail.shadow.faces[..detail.shadow.wood].iter().flatten() {
            let index = match indices.entry(v.to_array().map(f32::to_bits)) {
                std::collections::btree_map::Entry::Occupied(i) => *i.get(),
                std::collections::btree_map::Entry::Vacant(i) => {
                    let index = proxy.vertices.len() as u32;
                    proxy.add(v, Vec3::Y, [0.; 2])?;
                    i.insert(index);
                    index
                }
            };
            proxy.indices.push(index);
        }
        let shadow = Piece {
            mesh: meshes.create(caster_mesh(&proxy)?)?,
            triangles: detail.shadow.wood,
            surfaces: [opaque; WET],
        };
        let mut images = Vec::new();
        for skin in &detail.skins {
            images.extend(descriptions(skin)?);
        }
        let ramp = ImageDesc::rgba8(2, 1);
        let bed = descriptions(&detail.skins[1])?[1];
        images.extend([ramp, bed]);
        if r.replace_asset_reservations("grove", &[], &images, &[Default::default()])?
            .is_pending()
        {
            return Err("tree upload requires an idle renderer".into());
        }
        let mut owners = vec![
            textures::upload_group(r, ramp, &PLATE_RAMP, "grove")?,
            textures::upload_group(r, bed, &detail.stem_visibility, "grove")?,
        ];
        let mut levels: Vec<Vec<Piece>> = Vec::new();
        let mut bark = None;
        let mut wood = None;
        for (i, skin) in detail.skins.iter().enumerate() {
            let first = owners.len();
            for (descriptor, bytes) in descriptions(skin)?.into_iter().zip(&skin.channels) {
                owners.push(textures::upload_group(r, descriptor, bytes, "grove")?);
            }
            let make = |wet: usize| -> Result<MaterialHandle> {
                let [a, b, c] = [&owners[first], &owners[first + 1], &owners[first + 2]];
                // Baked root and stem store the opening fraction for AO
                // in the alpha channel of the normal map.
                if !(2..PARTS).contains(&i) {
                    let (row, opening) = if i < 2 {
                        (i, b)
                    } else {
                        (2 + i - PARTS, &owners[i - PARTS])
                    };
                    let h = contact[row][wet];
                    materials.bind_pbr(
                        h,
                        &[
                            ("grain", textures::fixed(a)?),
                            ("normal", textures::fixed(b)?),
                            ("orm", textures::fixed(c)?),
                            ("contact", textures::fixed(opening)?),
                        ],
                    )?;
                    // Match the wetting response of the other wood layers.
                    let uptake = if i == PARTS { 146. } else { 210. };
                    let film = wet as f32 / (WET - 1) as f32 * uptake / 255.;
                    materials.set_parameter(
                        h,
                        ir::Scope::Instance,
                        "tint",
                        &[1. - 0.27 * film; 3],
                    )?;
                    materials.set_parameter(
                        h,
                        ir::Scope::Instance,
                        "rough",
                        &[1. - 0.66 * film],
                    )?;
                    materials.set_parameter(
                        h,
                        ir::Scope::Instance,
                        "relief",
                        &[1. - 0.3 * film],
                    )?;
                    return Ok(h);
                }
                let mut layer = LeafCluster::new(
                    textures::fixed(a)?,
                    textures::fixed(b)?,
                    if i == 3 {
                        crate::vegetation::cooked::ALPHA_CUTOFF as f32
                    } else {
                        0.5
                    },
                );
                layer.fill_nits = [0.04, 0.05, 0.06];
                if i == 3 {
                    let darken = 1. - 0.13 * wet as f32;
                    layer.tint = [darken, darken, darken, 1.];
                    return Ok(materials.insert_pbr(layer.needles(textures::fixed(c)?)?));
                }
                Ok(materials.insert_pbr(layer.blade(
                    textures::fixed(c)?,
                    wet as f32 / (WET - 1) as f32,
                    0,
                )?))
            };
            let mut make = make;
            let surfaces = [make(0)?, make(1)?, make(2)?];
            let mut piece =
                |m: &crate::vegetation::Mesh, uv1: Option<&[[f32; 2]]>| -> Result<Piece> {
                    Ok(Piece {
                        mesh: meshes.create(match uv1 {
                            None => m.render_mesh()?,
                            Some(chart) => contact_mesh(m, chart)?,
                        })?,
                        triangles: m.indices.len() / 3,
                        surfaces,
                    })
                };
            if let Some(part) = tree.parts.get(i) {
                let mut group = Vec::new();
                for m in &part.levels {
                    if i < 2 {
                        let chart: Vec<_> = m.vertices.iter().map(|v| v.uv).collect();
                        group.push(piece(m, Some(&chart))?);
                    } else {
                        group.push(piece(m, None)?);
                    }
                }
                levels.push(group);
            } else if i == 5 {
                let fine = std::sync::Arc::make_mut(&mut tree.parts[1].levels[0]);
                let chart: Vec<_> = fine.vertices.iter().map(|v| v.uv).collect();
                detail.expose_wood(fine)?;
                wood = Some(piece(fine, Some(&chart))?);
            } else if !detail.bark.pages.is_empty() {
                let chart: Vec<_> = detail
                    .plate_visibility
                    .iter()
                    .map(|&v| [0.25 + v as f32 / 510., 0.5])
                    .collect();
                bark = Some(piece(&detail.bark.mesh, Some(&chart))?);
            }
        }
        let mut cover = Buffer::default();
        let shadow_faces = &detail.shadow.faces[detail.shadow.wood..];
        for (face, uvs) in shadow_faces.iter().zip(&detail.shadow.crown_uv) {
            for (&p, &uv) in face.iter().zip(uvs) {
                cover.indices.push(cover.vertices.len() as u32);
                cover.add(p, Vec3::Y, uv)?;
            }
        }
        let mask = Piece {
            mesh: meshes.create(caster_mesh(&cover)?)?,
            triangles: shadow_faces.len(),
            surfaces: levels[3][2].surfaces,
        };
        let limit = rocks.draw_capacity() + sites.len() * PART_DRAWS + PATCH_LIMIT;
        Ok(Self {
            prepared: Some(Prepared {
                batches: Draws {
                    counts: vec![0; 2 + PARTS * LEVELS],
                    draws: Vec::with_capacity(sites.len() * PART_DRAWS),
                },
                shoots: detail.shoots.len(),
                _textures: owners,
                levels,
                bark,
                shadow,
                mask,
                wood: wood.ok_or("missing exposed stem")?,
                pages: detail.bark.pages,
                history: camera::PlanHistory::new(sites.len()),
                sites,
                visible: Vec::with_capacity(limit),
            }),
            ..Default::default()
        })
    }

    pub(in crate::landscape::render) fn draw_capacity(&self, rocks: &Outcrops) -> usize {
        self.prepared
            .as_ref()
            .map_or_else(|| rocks.draw_capacity(), |p| p.visible.capacity())
    }
    pub(in crate::landscape::render) fn register(&self, scene: &mut SceneAssets<'_>) -> usize {
        let Some(g) = &self.prepared else { return 0 };
        for part in g.levels.iter().flatten() {
            part.preload(scene);
        }
        g.wood.preload(scene);
        scene.preload_pair(g.shadow.mesh, g.shadow.surfaces[0]);
        scene.preload_pair(g.mask.mesh, g.mask.surfaces[0]);
        if let Some(p) = &g.bark {
            p.preload(scene);
            // Independent ranges are direct draws, not repeated whole meshes.
            for _ in 0..PATCH_LIMIT {
                scene.add_object(p.object(0, Transform::IDENTITY));
            }
        }
        g.sites.len() * PART_DRAWS
    }
}

struct View {
    camera: Camera,
    wet: usize,
    seconds: f32,
    wind: Vec2,
}

#[derive(Clone, Copy, Default)]
struct Candidate {
    index: usize,
    distance_sq: f32,
    stem: f32,
    selection: Option<LodSelection>,
    casts: bool,
    relief: bool,
}

impl View {
    // Count the same placements that can consume the finite bark budget.
    // Keep the selection so neither hysteresis nor the fade advances twice.
    fn select<'a>(
        &self,
        sites: &[Site],
        history: &mut camera::PlanHistory<LodFade<2>>,
        order: &'a mut [Candidate; TREE_LIMIT],
    ) -> (&'a [Candidate], usize) {
        let mut near = 0;
        let mut count = 0;
        let eye = self.camera.eye;
        for (index, site) in sites.iter().enumerate() {
            let visible = self.camera.depth(site.center, site.radius).is_some();
            let lod = history.start(index, visible);
            let casts = self.camera.casts(site.center, site.radius);
            if !visible && !casts {
                continue;
            }
            let stem = stem_range(site.root, site.tip, eye) / site.scale;
            let selection = visible.then(|| {
                let [lo, hi] = site.crown_bounds.map(Vec3::to_array);
                let eye = eye.to_array();
                let delta =
                    Vec3::from(std::array::from_fn(|j| eye[j] - eye[j].clamp(lo[j], hi[j])));
                // Match the finest wood to the new twigs. Keep the coarse
                // boundary governed by the stem, even in asymmetric crowns.
                let depth = stem.min((delta.length() / site.scale).max(0.1));
                lod.select(
                    [0.0037, 0.0235 * depth / stem.max(0.001)],
                    self.camera.focal,
                    depth,
                    1.,
                )
            });
            let relief = stem < 0.0045 * self.camera.focal
                && selection.is_some_and(|s| s.layers(255).any(|l| l.level == 0));
            near += usize::from(relief);
            let v = site.center - eye;
            order[count] = Candidate {
                index,
                distance_sq: v.dot(v),
                stem,
                selection,
                casts,
                relief,
            };
            count += 1;
        }
        let order = &mut order[..count];
        order.sort_unstable_by(|a, b| {
            a.distance_sq
                .total_cmp(&b.distance_sq)
                .then(a.index.cmp(&b.index))
        });
        (order, PATCH_LIMIT / near.max(1))
    }

    fn pose(&self, site: &Site, distance: f32) -> Result<Transform> {
        let t = self.seconds * 1.47 + site.phase;
        let wave =
            0.50 + 0.30 * t.sin() + 0.14 * (t * 1.83 + site.phase).cos() + 0.06 * (t * 3.8).sin();
        let active = ((24. - distance) / 12.).clamp(0., 1.);
        if active == 0. {
            return Ok(site.pose);
        }
        let slope = self.wind * (wave * active * 0.0115 / self.wind.dot(self.wind).max(36.).sqrt());
        Ok(site.pose.shear_xz(site.root.y(), slope.to_array())?)
    }
}

impl Grove {
    pub(in crate::landscape::render) fn plan(
        &mut self,
        lens: Lens,
        extent: [u32; 2],
        sun: Option<Vec3>,
        environment: &Snapshot,
        wet: f32,
        mut crowns: Option<&mut sashiko_renderer_pbr::meadow::Crowns>,
    ) -> Result<()> {
        let Some(g) = &mut self.prepared else {
            return Ok(());
        };
        let view = View {
            camera: Camera::new(lens, extent, sun),
            wet: (wet.clamp(0., 1.) * (WET - 1) as f32).round() as usize,
            wind: environment.background.wind,
            seconds: (environment.time.wind as f64 / crate::environment::SECOND as f64) as f32,
        };
        let counts = &mut self.counts;
        *counts = Default::default();
        let out = &mut g.visible;
        out.clear();

        g.batches.clear();
        // Preserve stable motion IDs even when the nearest crown changes.
        // Reuse the opaque depth from the foreground before drawing more sprays.
        let mut entries = [Candidate::default(); TREE_LIMIT];
        let (order, budget) = view.select(&g.sites, &mut g.history, &mut entries);
        for candidate in order {
            let i = candidate.index;
            let site = &g.sites[i];
            let distance = candidate.stem;
            let pose = view.pose(site, distance)?;
            if candidate.casts {
                let mut draw = g.shadow.object(0, pose);
                draw.casts_shadow = true;
                draw.camera_visible = false;
                g.batches.push(0, draw);
                counts.shadow_triangles += g.shadow.triangles;
                let spray = &g.mask;
                let mut mask = spray.object(0, pose);
                mask.casts_shadow = true;
                mask.camera_visible = false;
                g.batches.push(1, mask);
                counts.shadow_triangles += spray.triangles;
            }
            let Some(selection) = candidate.selection else {
                continue;
            };
            let key = MOTION_BASE + i as u64 * 0x10000;
            for layer in selection.layers(255) {
                counts.levels[layer.level] += 1;
                let transform = layer.transform(pose);
                for (j, part) in g.levels.iter().enumerate() {
                    if !self.cards_only
                        && j == 3
                        && layer.level == 0
                        && crowns
                            .as_deref_mut()
                            .is_some_and(|batch| batch.push(g.shoots, pose, layer.coverage(), wet))
                    {
                        counts.needle_shoots += g.shoots;
                        continue;
                    }
                    let piece = if j == 1 && layer.level == 0 && !self.hide_relief {
                        &g.wood
                    } else {
                        &part[layer.level]
                    };
                    let mut object = piece.object(view.wet, transform);
                    if distance < 24. {
                        object = object.with_motion(MotionId {
                            instance: key + (layer.level * PARTS + j) as u64,
                            generation: 0,
                        });
                    }
                    g.batches.push(2 + j * LEVELS + layer.level, object);
                    counts.triangles += piece.triangles;
                }
            }
            if !self.hide_relief
                && let Some(bark) = &g.bark
                && candidate.relief
            {
                let coverage = |i| view.coverage(site, pose, &g.pages[i]);
                for (run, alpha) in ranges(g.pages.len(), budget, coverage) {
                    let first = &g.pages[run.start];
                    let last = &g.pages[run.end - 1];
                    let indices = first.indices.start..last.indices.end;
                    // Match the exposed stem's screen-door ranks. The
                    // coarser levels already carry a baked bark surface.
                    let Some(fine) = selection.layers(alpha).find(|l| l.level == 0) else {
                        continue;
                    };
                    let t = fine.transform(pose);
                    let d = bark
                        .object(view.wet, t)
                        .with_index_range(indices.clone())?
                        .with_motion(MotionId {
                            instance: key + 32 + run.start as u64,
                            generation: 0,
                        });
                    out.push(d);
                    counts.bark_draws += 1;
                    counts.bark_meshlets += last.meshlets.end - first.meshlets.start;
                    counts.triangles += indices.len() / 3;
                }
            }
        }
        Ok(())
    }

    pub(in crate::landscape::render) fn draw<'a>(
        &'a mut self,
        base: &'a [RenderObject],
    ) -> &'a [RenderObject] {
        let Some(g) = &mut self.prepared else {
            return base;
        };
        let out = &mut g.visible;
        out.extend_from_slice(base);
        out.rotate_right(base.len());
        g.batches.append(out);
        out
    }
}

impl View {
    fn coverage(&self, site: &Site, pose: Transform, page: &FlakePage) -> u8 {
        let p = point(pose, page.center);
        let r = page.radius * site.scale * 1.02;
        if self.camera.depth(p, r).is_none() {
            return 0;
        }
        let range = (p - self.camera.eye).length() - r;
        // 2.4 mm is the approximate thickness of a typical plate. Keep
        // it fully opaque near the lens and fade it below one pixel.
        let pixels = 0.0024 * site.scale * self.camera.focal / range.max(0.075);
        ((pixels - 0.78) * 15. / 0.52).clamp(0., 15.).round() as u8 * 17
    }
}

/// Coalesce adjacent ranges before submission. If several trees overlap
/// the eye, coarsen the culling granularity rather than cutting off a stem.
fn ranges(
    n: usize,
    budget: usize,
    coverage: impl Fn(usize) -> u8,
) -> impl Iterator<Item = (Range<usize>, u8)> {
    let stride =
        if n > budget && (0..n).filter(|&i| coverage(i) > 0).take(budget + 1).count() > budget {
            n.div_ceil(budget)
        } else {
            1
        };
    let mut groups = (0..n)
        .step_by(stride)
        .map(move |i| {
            let run = i..(i + stride).min(n);
            let alpha = run.clone().map(&coverage).max().unwrap_or(0);
            (run, alpha)
        })
        .peekable();
    std::iter::from_fn(move || {
        let (mut run, alpha) = groups.find(|(_, a)| *a != 0)?;
        while let Some((next, _)) = groups.next_if(|(_, a)| *a == alpha) {
            run.end = next.end;
        }
        Some((run, alpha))
    })
}

#[cfg(test)]
mod tests;
