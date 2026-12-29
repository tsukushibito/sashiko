//! Mixed, instanced canopies. The species/material table is independent
//! of placement order, camera coverage, collision and the pine study.
use super::*;
use crate::vegetation::cooked::woodland::facets;
mod budget;
mod detail;
mod district;
mod floor;
mod horizon;
mod pages;
mod reflections;
mod ridge;
use crate::vegetation::{
    Mesh,
    cooked::{TreeMap, renderer as recipe, woodland as bank},
    model::{Canopy, CookedTree},
};
use budget::ShadowBudget;
pub(in crate::landscape::render) use district::Index;
pub(super) use district::Page;
use pages::needles;
use sashiko_renderer_pbr::{
    core::runtime::ManagedImage, model::LodFade, pipeline::AssetPreparation,
    scene::IndirectShadowSource,
};
use std::{collections::BTreeMap, sync::Arc};

const NEAR_MOTION: usize = 40;
const MOTION_BASE: u64 = 1 << 46;
const PARTS: usize = 2;
// Levels 0 through 3 use the bark and leaf materials separately. The
// two outer levels each use a single instanced mesh, including the stem.
const DISTANT: usize = 4 * PARTS;
const VIEWS: usize = crate::vegetation::model::VIEW_COUNT;
const STEM: usize = DISTANT + 2;
const MESHES: usize = STEM + VIEWS + 1;
// Reuse the last individual-leaf mesh, but never batch its light-only
// instances together with the camera. Include both sides of each fade.
const LEAF_SHADOW: usize = 3 * PARTS - 1;
const BRANCH_SHADOWS: usize = 2;
const RUNS: usize = MESHES + 1;
// Each distant placement may show two volumes in a fade. Nearby trees
// can also need a separate bark draw on each side of a transition.
const DETAILED: usize = 1024;
fn cameras(sites: usize) -> usize {
    let nearby = sites.min(DETAILED);
    2 * PARTS * nearby + 2 * (sites - nearby) + sites.min(pages::LIMIT) * pages::EXTRA
}
fn capacity(sites: usize, casters: usize) -> usize {
    cameras(sites) + casters + 2 * casters.min(DETAILED)
}

struct Prototype {
    bank: usize,
    tree: CookedTree,
    needles: Option<bank::branch::Library>,
    volumes: bank::volume::Volumes,
}
pub(in crate::landscape::render) struct Source {
    models: Vec<Prototype>,
    banks: Vec<Arc<[u8]>>,
    sites: Vec<Site>,
}
struct Site {
    key: usize,
    pose: Transform,
    root: Vec3,
    center: Vec3,
    radius: f32,
    height: f32,
    width: f32,
    errors: [f32; 5],
    trunk: f32,
    phase: f32,
    horizon: horizon::Horizon,
    bed: f32,
    parent: f32,
    lift: f32,
    detail: f32,
    shadow_lean: [f32; 2],
    importance: f32,
    history: LodFade<5>,
    had_bark: bool,
    light: facets::Aspect,
    turn: [f32; 2],
}

pub(in crate::landscape::render) struct Handles {
    bark: Vec<[MaterialHandle; 3]>,
}
impl Handles {
    pub(in crate::landscape::render) fn preload(&self, scene: &mut SceneAssets<'_>) {
        for &handle in self.bark.iter().flatten() {
            scene.preload_material(handle);
        }
    }
}

impl Source {
    pub(in crate::landscape::render) fn reserve(
        &self,
        materials: &mut Materials,
        graph: &ir::MaterialGraph,
    ) -> Result<Handles> {
        let bark = (0..self.banks.len())
            .map(|_| {
                Ok([
                    materials.reserve_pbr(graph.clone())?,
                    materials.reserve_pbr(graph.clone())?,
                    materials.reserve_pbr(graph.clone())?,
                ])
            })
            .collect::<Result<_>>()?;
        Ok(Handles { bark })
    }
    pub(super) fn load(
        ground: &Ground,
        read: impl Fn(&str) -> Result<Arc<[u8]>>,
    ) -> Result<Option<Self>> {
        let scene = &ground.scene;
        if scene.woodland.is_empty() {
            return Ok(None);
        }
        let mut keys = BTreeMap::new();
        let mut models = Vec::new();
        let mut banks = Vec::new();
        let mut sites = Vec::new();
        for (id, material) in &scene.woodland {
            let key = models.len();
            let b = if let Some(k) = keys.get(material) {
                *k
            } else {
                let k = banks.len();
                banks.push(read(&format!("{material}.foliage"))?);
                keys.insert(material, k);
                k
            };
            let (model, library) = CookedTree::decode_with_library(&read(&format!("{id}.tree"))?)?;
            let library = library.ok_or("woodland tree has no shoot library")?;
            bank::check(&model, &banks[b])?;
            let canopy = &model.canopy;
            let [w, h] = canopy.size;
            let volumes = bank::volume::build(
                canopy,
                &model.parts[0].levels[2],
                &model.parts[1].levels[2],
                library.shoot_count(),
            )?;
            let needles =
                Some(library).filter(|l| l.branches.iter().any(|b| !b.needles.is_empty()));
            let radius = 0.5 * (2. * w * w + h * h).sqrt();
            for p in scene.plants.iter().filter(|p| p.asset == *id) {
                let [x, z] = p.xz;
                let k = p.scale;
                let bed = ground.detail.height(p.xz).ok_or("tree outside terrain")?;
                let surface = match ground.atlas.as_ref() {
                    Some(atlas) => atlas.source().overview(),
                    None => ground.detail.base(),
                };
                let parent = surface.query(p.xz).ok_or("missing tree support")?;
                let y = bed - k * 0.03;
                let h = if ground.atlas.is_some() {
                    parent.elevation
                } else {
                    bed
                };
                let parent = district::collar(h, parent.slope_rad, p.trunk * k) - bed;
                let (s, c) = p.yaw.sin_cos();
                let pose = Transform::new([
                    [k * c, 0., -k * s, x],
                    [0., k, 0., y],
                    [k * s, 0., k * c, z],
                ])?;
                sites.push(Site {
                    key,
                    pose,
                    root: Vec3::new(x, y, z),
                    trunk: p.trunk * k,
                    center: pose.transform_point(canopy.center.into()).into(),
                    radius: (radius + 0.3) * k,
                    height: canopy.height() * k,
                    width: w * k,
                    errors: volumes.errors.map(|e| e * k),
                    phase: x * 0.83 - z * 0.39,
                    horizon: Default::default(),
                    bed,
                    parent,
                    lift: parent,
                    detail: 1.,
                    shadow_lean: [0.; 2],
                    importance: 1.,
                    history: Default::default(),
                    had_bark: false,
                    light: Default::default(),
                    turn: [s, c],
                });
            }
            models.push(Prototype {
                bank: b,
                tree: model,
                needles,
                volumes,
            });
        }
        horizon::Horizon::prepare(&mut sites);
        Ok(Some(Self {
            models,
            banks,
            sites,
        }))
    }
    pub(in crate::landscape::render) fn meshes(&self) -> usize {
        self.models.len() * MESHES
            + self
                .models
                .iter()
                .filter_map(|s| s.needles.as_ref())
                .map(|t| t.branches.len())
                .sum::<usize>()
    }
    pub(in crate::landscape::render) fn motion_slots(&self) -> usize {
        self.sites.len().min(NEAR_MOTION) * 4
            + self.sites.len().min(pages::LIMIT) * pages::EXTRA
            + if self.models.iter().any(|m| m.needles.is_some()) {
                needles::RESERVE
            } else {
                0
            }
    }
    pub(in crate::landscape::render) fn rays(&self, rays: &mut Rays) {
        let p = rays.probes;
        let center = p.map_or_else(
            || std::array::from_fn(|i| 0.5 * (rays.bounds[0][i] + rays.bounds[1][i])),
            |a| [(a.min[0] + a.max[0]) * 0.5, (a.min[2] + a.max[2]) * 0.5],
        );
        let from = rays.len();
        for tree in &self.sites {
            let a = tree.root;
            let h = tree.height;
            if (a.x() - center[0]).hypot(a.z() - center[1]) > 56. + tree.radius {
                continue;
            }
            if tree.trunk > 0. {
                cover::proxy(
                    rays,
                    a,
                    tree.trunk,
                    h * 0.82,
                    tree.trunk,
                    [0.088, 0.062, 0.046],
                );
            }
            let r = tree.width * 0.31;
            cover::proxy(
                rays,
                a + Vec3::Y * (h * 0.26),
                r,
                h * 0.68,
                r,
                [0.058, 0.112, 0.029],
            );
        }
        rays.group(SHRUB, from);
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct WoodlandCounts {
    pub total: usize,
    /// Detailed placements available from the current district window.
    pub resident: usize,
    pub grounded: usize,
    /// Fully hidden by the intervening terrain, after frustum culling.
    pub behind_ridge: usize,
    pub levels: [usize; 6],
    pub triangles: usize,
    pub shadow_triangles: usize,
    /// Spatial crowns drawn into the shadow map, including outgoing ones.
    pub branch_shadows: usize,
    pub transitions: usize,
    /// Complete close-up shoots actually instanced this frame.
    pub shoots: usize,
    pub casters: usize,
    /// Conservative upper bound over all eye and sun directions.
    pub caster_limit: usize,
}

struct Piece {
    mesh: MeshHandle,
    triangles: usize,
    materials: [MaterialHandle; 3],
}
impl Piece {
    fn draw(&self, wet: usize, pose: Transform, shadow: bool) -> RenderObject {
        let mut d = RenderObject::new(self.mesh, self.materials[wet]).with_transform(pose);
        d.camera_visible = !shadow;
        d.casts_shadow = shadow;
        d.surface.indirect_shadow_source = IndirectShadowSource::Disabled;
        d
    }
}
struct Prepared {
    shadows: ShadowBudget,
    ridge: ridge::Ridge,
    crowns: Vec<ridge::Crown>,
    _images: Vec<ManagedImage>,
    models: Vec<Vec<Piece>>,
    foliage: Vec<[pages::Pages; 4]>,
    bark: Vec<[pages::Pages; 4]>,
    sprigs: Vec<Option<needles::Sprigs>>,
    extra: usize,
    sites: Vec<Site>,
    order: Vec<(f32, usize, bool, bool)>,
    batches: Draws,
    visible: Vec<RenderObject>,
}
#[derive(Default)]
pub struct Woodland {
    prepared: Option<Prepared>,
    pub counts: WoodlandCounts,
}

/// Bark uses its original UV chart for both texture channels. Only the
/// LOD 2 branches are large enough to benefit from partitioning for VSM.
/// Cull the small stem and light-facing crown as whole instances.
enum Surface {
    Bark,
    BranchShadow,
}
fn surface(mesh: &Mesh, kind: Surface) -> Result<MeshData> {
    use sashiko_renderer_pbr::mesh::ShadowPartition::Labels;
    let vertices = mesh
        .vertices
        .iter()
        .map(|v| PbrVertex::new(v.position.into(), v.normal.into(), v.tangent, v.uv))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(match kind {
        Surface::Bark => {
            let chart: Vec<_> = mesh.vertices.iter().map(|v| v.uv).collect();
            MeshData::surface_uv1(&vertices, &chart, &mesh.indices)?
        }
        Surface::BranchShadow => MeshData::surface_with_shadow_meshlets(
            &vertices,
            &mesh.indices,
            Labels(&pages::branch_groups(mesh)),
        )?,
    })
}

impl Woodland {
    pub(in crate::landscape::render) fn cut(&mut self) {
        if let Some(p) = &mut self.prepared {
            for s in &mut p.sites {
                s.history = Default::default();
                s.light = Default::default();
                s.shadow_lean = [0.; 2];
            }
        }
    }
    pub(in crate::landscape::render) fn prepare(
        source: Option<(Source, Handles)>,
        renderer: &mut WindowRenderer,
        meshes: &mut Meshes,
        materials: &mut Materials,
        base: usize,
    ) -> Result<Self> {
        let Some((
            Source {
                models,
                banks,
                sites,
            },
            handles,
        )) = source
        else {
            return Ok(Self::default());
        };
        let mut images = TreeMap::ALL.map(TreeMap::description).repeat(banks.len());
        images.extend(Canopy::descriptions().repeat(models.len()));
        if renderer
            .replace_asset_reservations("woodland", &[], &images, &[Default::default()])?
            .is_pending()
        {
            return Err("woodland upload requires an idle renderer".into());
        }
        let mut owners = Vec::with_capacity(images.len());
        let mut atlas = Vec::new();
        for (bytes, handles) in banks.into_iter().zip(handles.bark) {
            let first = owners.len();
            for (map, image) in TreeMap::ALL.into_iter().zip(bank::layers(&bytes)?) {
                owners.push(textures::upload_group(
                    renderer,
                    map.description(),
                    image,
                    "woodland",
                )?);
            }
            let texture = |map: TreeMap| owners[first + map as usize].snapshot().clone().into();
            let mut make = |bark: MaterialHandle, wet: f32| -> Result<_> {
                // The branching design has no separate bark plates. Use
                // the full opening in normal.a for the shared AO curve.
                materials.bind_pbr(
                    bark,
                    &[
                        ("grain", texture(TreeMap::Bark)),
                        ("normal", texture(TreeMap::BarkNormal)),
                        ("orm", texture(TreeMap::BarkOrm)),
                        ("contact", texture(TreeMap::BarkNormal)),
                    ],
                )?;
                materials.set_parameter(
                    bark,
                    ir::Scope::Instance,
                    "tint",
                    &[1. - 0.29 * wet; 3],
                )?;
                materials.set_parameter(
                    bark,
                    ir::Scope::Instance,
                    "relief",
                    &[0.65 - 0.12 * wet],
                )?;
                materials.set_parameter(bark, ir::Scope::Instance, "rough", &[1. - 0.55 * wet])?;
                let mut leaf = recipe::foliage_material(TreeMap::FOLIAGE.map(texture));
                leaf.fill_nits = [0.045, 0.055, 0.066];
                let k = 1. - 0.22 * wet;
                leaf.tint = [k, k, k, 1.];
                Ok(materials.insert_pbr(leaf.sprays(wet)?))
            };
            let leaves = [
                make(handles[0], 0.)?,
                make(handles[1], 0.5)?,
                make(handles[2], 1.)?,
            ];
            atlas.push([handles, leaves]);
        }
        let mut groups = Vec::with_capacity(models.len());
        let mut foliage = Vec::with_capacity(models.len());
        let mut bark = Vec::with_capacity(models.len());
        let mut crowns = Vec::with_capacity(models.len());
        let mut buckets = models.len() * RUNS;
        let mut sprigs = Vec::with_capacity(models.len());
        let mut extra = 0;
        for Prototype {
            bank: key,
            tree: mut m,
            needles: library,
            mut volumes,
        } in models
        {
            let [leaf, medium, reduced] = &mut m.parts[1].levels;
            let close = if let Some(library) = library {
                let (pages, shoots) = needles::Sprigs::new(
                    library,
                    Arc::make_mut(leaf),
                    &m.canopy,
                    meshes,
                    atlas[key][1],
                    &mut buckets,
                )?;
                extra = needles::RESERVE;
                sprigs.push(Some(shoots));
                pages
            } else {
                sprigs.push(None);
                pages::Pages::build(Arc::make_mut(leaf), &m.canopy)
            };
            foliage.push([
                close,
                pages::Pages::build(Arc::make_mut(medium), &m.canopy),
                pages::Pages::build(Arc::make_mut(reduced), &m.canopy),
                pages::Pages::build(&mut volumes.leaves, &m.canopy),
            ]);
            let wood = &m.parts[0].levels;
            bark.push([
                pages::Pages::bark(&wood[0]),
                pages::Pages::bark(&wood[1]),
                pages::Pages::bark(&wood[2]),
                pages::Pages::bark(&volumes.wood),
            ]);
            let mut group = Vec::new();
            for lod in 0..3 {
                for (i, part) in m.parts.iter().enumerate() {
                    let mesh = &part.levels[lod];
                    let vertex = match (i, lod) {
                        (0, _) => surface(mesh, Surface::Bark)?,
                        (1, 2) => surface(mesh, Surface::BranchShadow)?,
                        _ => mesh.render_mesh()?,
                    };
                    group.push(Piece {
                        mesh: meshes.create(vertex)?,
                        triangles: mesh.indices.len() / 3,
                        materials: atlas[key][i],
                    });
                }
            }
            let first = owners.len();
            let surfaces = std::array::from_fn::<_, VIEWS, _>(|i| facets::surface(&m.canopy, i));
            for (desc, src) in Canopy::descriptions()
                .into_iter()
                .zip(facets::foliage(&m.canopy))
            {
                owners.push(textures::upload_group(renderer, desc, &src, "woodland")?);
            }
            let mut far = |wet: f32| -> Result<_> {
                let mut leaf = recipe::foliage_material([
                    textures::fixed(&owners[first])?,
                    textures::fixed(&owners[first + 1])?,
                ]);
                let k = 1. - 0.22 * wet;
                leaf.tint = [k, k, k, 1.];
                leaf.fill_nits = [0.045, 0.055, 0.066];
                Ok(materials.insert_pbr(leaf.crown_view(wet)?))
            };
            let distant = [far(0.)?, far(0.5)?, far(1.)?];
            crowns.push(ridge::Crown::new(
                &volumes.distant,
                &volumes.skyline,
                m.canopy.height(),
            ));
            group.push(Piece {
                mesh: meshes.create(surface(&volumes.wood, Surface::Bark)?)?,
                triangles: volumes.wood.indices.len() / 3,
                materials: atlas[key][0],
            });
            for shape in [&volumes.leaves, &volumes.distant, &volumes.skyline] {
                group.push(Piece {
                    mesh: meshes.create(shape.render_mesh()?)?,
                    triangles: shape.indices.len() / 3,
                    materials: atlas[key][1],
                });
            }
            let stem = facets::stem(&m.parts[0].levels[2]);
            group.push(Piece {
                mesh: meshes.create(surface(&stem, Surface::Bark)?)?,
                triangles: stem.indices.len() / 3,
                materials: atlas[key][0],
            });
            for (view, shape) in surfaces.into_iter().enumerate() {
                let crown = facets::crown(shape, view, &m.parts[1].levels[0]);
                group.push(Piece {
                    mesh: meshes.create(crown.render_mesh()?)?,
                    triangles: crown.indices.len() / 3,
                    materials: distant,
                });
            }
            groups.push(group);
        }
        let shadows = ShadowBudget::new(sites.iter().map(|s| (s.center, s.radius)));
        let limit = capacity(sites.len(), shadows.limit) + extra;
        let prepared = Prepared {
            shadows,
            ridge: ridge::Ridge::default(),
            crowns,
            sprigs,
            extra,
            _images: owners,
            order: Vec::with_capacity(sites.len()),
            sites,
            batches: Draws {
                counts: vec![0; buckets],
                draws: Vec::with_capacity(limit),
            },
            visible: Vec::with_capacity(base + limit),
            models: groups,
            foliage,
            bark,
        };
        Ok(Self {
            prepared: Some(prepared),
            counts: WoodlandCounts::default(),
        })
    }
    /// Additional independent camera and shadow-only copies respectively.
    pub(in crate::landscape::render) fn register(&self, scene: &mut SceneAssets<'_>) -> [usize; 2] {
        let Some(g) = &self.prepared else {
            return [0; 2];
        };
        for model in &g.models {
            for (i, piece) in model.iter().enumerate() {
                // Shadow proxies always use the dry alpha and displacement.
                let count = if i >= STEM { 1 } else { piece.materials.len() };
                for &h in &piece.materials[..count] {
                    scene.preload_pair(piece.mesh, h);
                }
            }
        }
        for s in g.sprigs.iter().flatten() {
            s.register(scene);
        }
        let n = g.sites.len();
        [
            cameras(n) + g.extra,
            capacity(n, g.shadows.limit) - cameras(n),
        ]
    }
    pub(in crate::landscape::render) fn plan(
        &mut self,
        lens: Lens,
        extent: [u32; 2],
        sun: Option<Vec3>,
        env: &Snapshot,
        wet: f32,
        region: Option<&Region>,
    ) -> Result<()> {
        let Some(p) = &mut self.prepared else {
            return Ok(());
        };
        let camera = outcrops::Camera::new(lens, extent, sun, None);
        let focal = 0.5 * FOCAL * extent[1] as f32;
        let wet = (wet.clamp(0., 1.) * 2.).round() as usize;
        let seconds = (env.time.wind as f64 / crate::environment::SECOND as f64) as f32;
        let wind = env.background.wind;
        let wind = wind * (0.0115 / wind.dot(wind).max(36.).sqrt());
        let mut counts = WoodlandCounts {
            total: p.sites.len(),
            caster_limit: p.shadows.limit,
            ..Default::default()
        };
        if let Some(region) = region {
            for s in &mut p.sites {
                s.lift = s.parent;
                s.detail = 0.;
            }
            region.forest(camera.eye, |page, weights| {
                counts.resident += page.seat(weights, &mut p.sites);
            });
        } else {
            counts.resident = counts.total;
        }
        p.batches.clear();
        p.order.clear();
        let beam = horizon::Beam::new(sun);
        let strip = sun.map(|dir| p.shadows.strip(camera.eye, dir));
        let mut budget = detail::Budget::default();
        let mut available = BRANCH_SHADOWS;
        let mut requests = BRANCH_SHADOWS;
        let forward = lens.axes()[2];
        p.ridge.update(region, camera.eye, forward, extent);
        for (i, s) in p.sites.iter_mut().enumerate() {
            let center = s.center + Vec3::Y * s.lift;
            if s.detail > 0. {
                counts.grounded += 1;
            }
            let visible = camera.depth(center, s.radius).is_some();
            if !visible {
                s.history = Default::default();
            }
            let casts = strip.as_ref().is_some_and(|b| b.covers(center, s.radius))
                && camera.casts(center, s.radius);
            if !casts {
                s.light = Default::default();
                s.shadow_lean = [0.; 2];
            } else if s.light.branches() {
                available -= 1;
            }
            if visible || casts {
                let v = center - camera.eye;
                let d2 = v.dot(v);
                if visible {
                    let linear = d2.sqrt().max(0.01);
                    let depth = facets::distance(linear, v.y(), s.height);
                    // Allow a crown at the edge to merge slightly
                    // earlier than one under the crosshair. The bound
                    // also covers an eye inside a tall tree's crown.
                    let weight = (v.dot(forward) / linear + 0.12).clamp(0.45, 1.);
                    s.importance = weight + (1. - weight) * (1. - depth / 4.).clamp(0., 1.);
                    let scale = s.detail * s.importance * focal / depth;
                    budget.observe(s.errors[0] * scale);
                    let tree = &p.models[s.key];
                    budget.count(s.errors[2] * scale, tree[2 * PARTS + 1].triangles);
                }
                p.order.push((d2, i, visible, casts));
            }
        }
        p.order
            .sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let reach = budget.reach();
        let mut tips = detail::Tips::default();
        for (rank, &(d2, i, visible, _)) in p.order.iter().take(pages::LIMIT).enumerate() {
            let s = &p.sites[i];
            if !visible || p.sprigs[s.key].is_some() || s.detail <= 0. {
                continue;
            }
            // The stem can be far off axis while its nearest leaves
            // cover the screen. At twice the usual projected error the
            // two most exposed broadleaf crowns can hold on to LOD 1.
            let range = s.errors[1] * focal * s.detail / 2.;
            if d2 < (range * 1.25 + s.radius).powi(2) {
                let pose = s
                    .pose
                    .with_translation((s.root + Vec3::Y * s.lift).to_array())?;
                let near = p.foliage[s.key][1].nearest(lens, extent, pose);
                tips.offer(rank, range / near);
            }
        }
        let mut budget_runs = p.sites.len().min(pages::LIMIT) * pages::EXTRA;
        for (rank, &(d2, i, visible, casts)) in p.order.iter().enumerate() {
            let site = &mut p.sites[i];
            let detailed = rank < DETAILED;
            let root = site.root + Vec3::Y * site.lift;
            let rest = site.pose.with_translation(root.to_array())?;
            let depth = d2.sqrt().max(0.01);
            let group = &p.models[site.key];
            let keys = |j: usize| j * p.models.len() + site.key;
            let activity = ((26. - depth) / 14.).clamp(0., 1.) * site.detail;
            let moving = activity > 0. && rank < NEAR_MOTION;
            let bend = if moving {
                let t = seconds * 1.3 + site.phase;
                let wave = 0.5 + 0.29 * t.sin() + 0.21 * (1.73 * t + site.phase).cos();
                (wind * (activity * wave)).to_array()
            } else {
                [0.; 2]
            };
            let pose = if moving {
                rest.shear_xz(root.y(), bend)?
            } else {
                rest
            };
            let [s, c] = site.turn;
            let local = |v: Vec3| Vec3::new(c * v.x() + s * v.z(), v.y(), -s * v.x() + c * v.z());
            if let Some(direction) = sun.filter(|_| casts) {
                // Keep the bole attached to the receiver, including under
                // overhead light. The light-space crown can change
                // representation without disturbing this static caster.
                if detailed && site.detail > 0. {
                    let wood = &group[STEM];
                    p.batches.push(keys(STEM), wood.draw(0, rest, true));
                    counts.shadow_triangles += wood.triangles;
                }
                // Hold the light-space transform until the displacement
                // at the very top exceeds a fraction of a leaf. A small
                // movement of the crown should not invalidate the bole's
                // pages. Colour and motion still follow every wind sample.
                let error = (bend[0] - site.shadow_lean[0]).hypot(bend[1] - site.shadow_lean[1])
                    * site.height;
                if !moving || error > (0.005 + depth * 0.0009).min(0.022) {
                    site.shadow_lean = bend;
                }
                let pose = if moving {
                    rest.shear_xz(root.y(), site.shadow_lean)?
                } else {
                    rest
                };
                // A wide crown can fill the view well before the eye
                // reaches the trunk. Switch independently of colour LOD.
                let nearby = detailed
                    && site.detail > 0.
                    && site
                        .light
                        .request_branches(depth, site.height, site.width, &mut requests);
                let layers = site
                    .light
                    .update(local(direction), detailed, nearby, &mut available);
                for (k, (shape, weight)) in layers.into_iter().enumerate() {
                    if weight == 0 {
                        continue;
                    }
                    let t = if weight == 255 {
                        pose
                    } else if k == 0 {
                        pose.with_virtual_shadow_coverage(weight, false)
                    } else {
                        pose.with_virtual_shadow_coverage(255 - weight, true)
                    };
                    let (key, part) = match shape {
                        facets::Shadow::Branches => {
                            counts.branch_shadows += 1;
                            (MESHES, &group[LEAF_SHADOW])
                        }
                        facets::Shadow::Projection(view) => {
                            let i = STEM + usize::from(view) + 1;
                            (i, &group[i])
                        }
                    };
                    let mut shade = part.draw(0, t, true);
                    if weight < 255 || moving {
                        shade.surface.shadow_update =
                            sashiko_renderer_pbr::scene::ShadowUpdate::InterleaveFoliage;
                    }
                    p.batches.push(keys(key), shade);
                    counts.shadow_triangles += part.triangles;
                }
                counts.casters += 1;
            }
            if !visible {
                continue;
            }
            // A whole tree inside the view needs no per-branch tests.
            // Reuse local planes for both materials and both sides of a fade.
            let clips = (rank < pages::CLIP_LIMIT
                && !camera.contains_sphere(site.center + Vec3::Y * site.lift, site.radius))
            .then(|| pages::Frustum::new(lens, extent, pose));
            let [sky, direct] = site.horizon.cover(&beam, depth);
            // Graph bark stages consume the entire LOD word. Keep the
            // neighbouring-canopy payload on the typed leaf passes only.
            let canopy = pose.with_foliage_occlusion(sky, direct);
            let distance = facets::distance(
                depth,
                site.center.y() + site.lift - camera.eye.y(),
                site.height,
            );
            let errors = if detailed {
                let mut errors = budget.balance(
                    std::array::from_fn(|j| site.errors[j] * site.detail * site.importance),
                    group[PARTS + 1].triangles,
                    reach,
                );
                tips.keep(rank, distance / focal, &mut errors);
                errors
            } else {
                // Do not carry a two-part mesh into a single-part budget.
                // Keep the history of the outer pair between frames.
                if site.had_bark {
                    site.history = Default::default();
                }
                [0.; 4]
            };
            let outer = site.errors[4] * site.importance;
            let errors = [errors[0], errors[1], errors[2], errors[3], outer];
            let selection = site.history.select(errors, focal, distance, 1.);
            site.had_bark = false;
            for layer in selection.layers(255) {
                let level = layer.level;
                site.had_bark |= level < 4;
                if level >= 4
                    && !moving
                    && p.ridge
                        .hides(root - camera.eye, site.height, p.crowns[site.key])
                {
                    counts.behind_ridge += 1;
                    continue;
                }
                counts.levels[level] += 1;
                if layer.coverage() < 255 {
                    counts.transitions += 1;
                }
                let transform = layer.transform(canopy);
                let (start, end) = if level >= 4 {
                    let index = DISTANT + (level - 4);
                    (index, index + 1)
                } else {
                    (PARTS * level, PARTS * (level + 1))
                };
                for (j, part) in group.iter().enumerate().take(end).skip(start) {
                    let surface = if level < 4 && j == start {
                        layer.transform(pose)
                    } else {
                        transform
                    };
                    let emit = |draw: RenderObject, index: usize| {
                        if !moving {
                            return draw;
                        }
                        // Distinct ranges may share the same transform. Keep
                        // motion tied to their bud, even as neighbours enter.
                        let slot = MOTION_BASE + (((i * MESHES + j) as u64) << 25);
                        let mut draw = draw;
                        if level < 4 && (level >= 2 || j == start) {
                            draw.surface.motion_anchor = Some(MotionId {
                                instance: slot,
                                generation: 0,
                            });
                        }
                        draw.with_motion(MotionId {
                            instance: slot + index as u64,
                            generation: 0,
                        })
                    };
                    let draw = part.draw(wet, surface, false);
                    let leaf = j == start + 1;
                    // Preserve the near leaf ranges used for shoot selection
                    // even when other parts have spent the split budget.
                    let near_leaf = leaf && level < 2 && rank < pages::LIMIT;
                    let split = clips.as_ref().filter(|_| budget_runs >= pages::RUNS - 1);
                    if level < 4 && (near_leaf || split.is_some()) {
                        let pages = if leaf {
                            &p.foliage[site.key][level]
                        } else {
                            &p.bark[site.key][level]
                        };
                        let ranges = split.map_or_else(
                            || pages::Ranges::full((part.triangles * 3) as u32),
                            |frustum| pages.ranges(frustum),
                        );
                        budget_runs -= ranges.extra_draws();
                        if leaf
                            && level == 0
                            && rank < pages::LIMIT
                            && layer.coverage() == 255
                            && counts.shoots < needles::BUDGET
                            && let Some(sprigs) = &p.sprigs[site.key]
                        {
                            let view = needles::View {
                                pose,
                                eye: camera.eye,
                                focal,
                                light: [sky, direct],
                                surface: keys(j),
                                wet,
                            };
                            sprigs.draw(view, part, &mut p.batches, &ranges, &mut counts, emit)?;
                            continue;
                        }
                        for (k, indices) in ranges.iter().enumerate() {
                            counts.triangles += indices.len() / 3;
                            p.batches
                                .push(keys(j), emit(draw.with_index_range(indices)?, k));
                        }
                    } else {
                        p.batches.push(keys(j), emit(draw, 0));
                        counts.triangles += part.triangles;
                    }
                }
            }
        }
        #[cfg(feature = "frame-profiling")]
        if let Some(row) = sashiko_renderer_pbr::core::profiling::trace::FrameCounters::current() {
            for (k, v) in [
                "woodland.lod0",
                "woodland.lod1",
                "woodland.lod2",
                "woodland.lod3",
                "woodland.lod4",
                "woodland.lod5",
            ]
            .into_iter()
            .zip(counts.levels)
            {
                row.count(k, v as u64);
            }
            row.count("woodland.behind_ridge", counts.behind_ridge as u64);
            row.count("woodland.shoots", counts.shoots as u64);
            row.count("woodland.branch_shadows", counts.branch_shadows as u64);
            row.count("woodland.triangles", counts.triangles as u64);
            row.count("woodland.shadow_triangles", counts.shadow_triangles as u64);
            row.count("woodland.transitions", counts.transitions as u64);
        }
        self.counts = counts;
        Ok(())
    }
    pub(in crate::landscape::render) fn draw<'a>(
        &'a mut self,
        base: &'a [RenderObject],
    ) -> &'a [RenderObject] {
        let Some(p) = &mut self.prepared else {
            return base;
        };
        p.visible.clear();
        p.visible.extend_from_slice(base);
        p.batches.append(&mut p.visible);
        &p.visible
    }
}
