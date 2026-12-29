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
mod plan;
mod reflections;
mod ridge;
use crate::vegetation::{
    Mesh,
    cooked::{TreeMap, renderer as recipe, woodland as bank},
    model::{Canopy, CookedTree},
};
use budget::{CameraBudget, ShadowBudget};
pub(in crate::landscape::render) use district::Index;
pub(super) use district::Page;
use pages::needles;
use sashiko_renderer_pbr::{
    core::runtime::ManagedImage,
    model::LodFade,
    pipeline::AssetPreparation,
    scene::{IndirectShadowSource, RigidMotion, ShadowUpdate},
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

struct Prototype {
    bank: usize,
    tree: CookedTree,
    needles: Option<bank::branch::Library>,
    volumes: bank::volume::Volumes,
}
pub(in crate::landscape::render) struct Source {
    budget: CameraBudget,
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
    importance: f32,
    turn: [f32; 2],
}

#[derive(Clone, Copy, Default)]
struct PlacementHistory {
    lod: LodFade<5>,
    had_bark: bool,
    light: facets::Aspect,
    shadow_lean: [f32; 2],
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
                    importance: 1.,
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
            budget: CameraBudget::new(sites.len(), models.iter().any(|m| m.needles.is_some())),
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
        self.budget.motion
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
    budget: CameraBudget,
    sites: Vec<Site>,
    history: camera::PlanHistory<PlacementHistory>,
    order: Vec<plan::Candidate>,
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
    pub(in crate::landscape::render) fn prepare(
        source: Option<(Source, Handles)>,
        renderer: &mut WindowRenderer,
        meshes: &mut Meshes,
        materials: &mut Materials,
        base: usize,
    ) -> Result<Self> {
        let Some((
            Source {
                budget,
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
                leaf.fill_nits = FOLIAGE_FILL_NITS;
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
                leaf.fill_nits = FOLIAGE_FILL_NITS;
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
        let limit = budget.draws + shadows.draws();
        let prepared = Prepared {
            shadows,
            ridge: ridge::Ridge::default(),
            crowns,
            sprigs,
            budget,
            _images: owners,
            order: Vec::with_capacity(sites.len()),
            history: camera::PlanHistory::new(sites.len()),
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
        [g.budget.draws, g.shadows.draws()]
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
        let counts = plan::build(p, lens, extent, sun, env, wet, region)?;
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
