//! Static rock placements. Only the exposed ground is a unique mesh. The
//! colour and shadow passes share each visible silhouette. The ray scene
//! has its own much smaller closed shells.
use super::*;
use crate::terrain::{RockField, RockInstance, RockKind, RockPose, RockPrototype};
use sashiko_renderer_pbr::{
    model::{LodFade, LodSelection},
    pbr::AtlasTile,
    scene::IndirectShadowSource,
};
use std::sync::{Arc, Weak};
mod crease;
mod shadow;

const LEVELS: usize = 4;
const PIXEL_ERROR: f32 = 4.;
const HULL_DIAMETER: f32 = 16.;
/// Large parent outcrops in an authored landscape are skyline landmarks.
/// The resident field already owns their poses. Keep screen-error LOD on
/// them across sector boundaries instead of thinning to one hull per cell.
pub(super) fn landmark(r: &RockInstance) -> bool {
    r.parent.is_none() && r.kind == RockKind::Wall && r.pose.size.y() >= 6.
}
fn stream_rock_capacity(total: usize, landmarks: usize) -> usize {
    if total == 0 {
        4096
    } else {
        landmarks + (total - landmarks).min(4096)
    }
}
#[cfg(test)]
mod tests;

struct Site {
    center: Vec3,
    radius: f32,
    errors: [f32; LEVELS - 1],
    transform: Transform,
    history: LodFade<{ LEVELS - 1 }>,
    kind: RockKind,
}

fn site_transform(rock: &RockInstance, mineral: bool, quality: bool) -> Result<Transform> {
    let RockPose { size, center, .. } = rock.pose;
    let a = rock.pose.rotate(Vec3::X * size.x());
    let b = rock.pose.rotate(Vec3::Y * size.y());
    let c = rock.pose.rotate(Vec3::Z * size.z());
    let mut t = Transform::new(std::array::from_fn(|i| [a[i], b[i], c[i], center[i]]))?;
    if mineral {
        let [age, damp] = mineral::site(rock);
        t = t.with_atlas_tile(AtlasTile::new(mineral::BINS, age, damp)?);
    }
    if quality {
        t = t.with_capture_token(OUTCROP as u32 + 1)?;
    }
    Ok(t)
}

impl Site {
    fn new(
        rock: &RockInstance,
        prototype: &RockPrototype,
        extent: Vec3,
        mineral: bool,
        quality: bool,
    ) -> Result<Self> {
        let size = rock.pose.size;
        let scale = size.x().max(size.y()).max(size.z());
        let half = Vec3::new(
            extent.x() * size.x(),
            extent.y() * size.y(),
            extent.z() * size.z(),
        );
        let radius = half.length() + 0.002;
        let far = prototype.error[2] * scale;
        // The last step is a size threshold on the entire placement.
        // Express it in the same units as the two measured errors so it
        // shares their hysteresis and complementary coverage on reversal.
        let hull = (2. * radius * PIXEL_ERROR / HULL_DIAMETER).max(far);
        Ok(Self {
            center: rock.pose.center,
            radius,
            errors: [prototype.error[1] * scale, far, hull],
            transform: site_transform(rock, mineral, quality)?,
            history: Default::default(),
            kind: rock.kind,
        })
    }
}

#[derive(Clone, Copy)]
pub(in crate::landscape::render) struct Camera {
    pub(in crate::landscape::render) eye: Vec3,
    axes: [Vec3; 3],
    slopes: [f32; 2],
    norms: [f32; 2],
    far: f32,
    focal: f32,
    sun: Option<Vec3>,
    fixed: Option<usize>,
}
impl Camera {
    pub(in crate::landscape::render) fn new(
        lens: Lens,
        [width, height]: [u32; 2],
        sun: Option<Vec3>,
        fixed: Option<usize>,
    ) -> Self {
        let focal = 0.5 * FOCAL * height as f32;
        // Include temporal jitter and raster sample positions at the edge.
        let slopes = [width, height].map(|n| (0.5 * n as f32 + 2.) / focal);
        Self {
            eye: lens.eye,
            axes: lens.axes(),
            slopes,
            norms: slopes.map(|s| s.hypot(1.)),
            far: lens.far_m,
            focal,
            sun,
            fixed,
        }
    }
    pub(super) fn depth(&self, p: Vec3, radius: f32) -> Option<f32> {
        let v = p - self.eye;
        let depth = v.dot(self.axes[2]);
        if depth + radius < 0.075
            || depth - radius > self.far
            || (0..2).any(|i| {
                v.dot(self.axes[i]).abs() > self.slopes[i] * depth + self.norms[i] * radius
            })
        {
            return None;
        }
        Some(depth - radius)
    }
    /// Shrink the same five side/near planes and far plane by the sphere
    /// radius. Even the outermost point must lie inside the padded view.
    pub(super) fn contains_sphere(&self, center: Vec3, radius: f32) -> bool {
        self.depth(center, -radius).is_some()
    }
    // VSM requests come from visible depths within SHADOW_DISTANCE of
    // the eye. Sweep the caster toward those receivers along the sunlight.
    // First intersect the range sphere, then clip that interval against
    // each frustum half-space expanded by the caster and filter footprint.
    pub(in crate::landscape::render) fn casts(&self, p: Vec3, radius: f32) -> bool {
        let Some(sun) = self.sun else {
            return false;
        };
        let radius = radius + 1.;
        let v = p - self.eye;
        let closest = v.dot(sun);
        let q = v - sun * closest;
        let d = (SHADOW_DISTANCE + radius).powi(2) - q.dot(q);
        if d < 0. {
            return false;
        }
        let mut enter = (closest - d.sqrt()).max(0.);
        let mut leave = closest + d.sqrt();
        if leave < enter {
            return false;
        }
        let f = self.axes[2];
        let mut clip = |normal: Vec3, pad: f32| {
            let origin = v.dot(normal) + pad;
            let k = sun.dot(normal);
            if k > 0. {
                leave = leave.min(origin / k);
            } else if k < 0. {
                enter = enter.max(origin / k);
            } else if origin < 0. {
                return false;
            }
            leave >= enter
        };
        clip(f, radius)
            && (0..2).all(|i| {
                let a = f * self.slopes[i];
                let pad = radius * self.norms[i];
                clip(a + self.axes[i], pad) && clip(a - self.axes[i], pad)
            })
    }
}

/// All counts refer to this view. A transition emits both camera meshes but
/// never a second shadow draw. Visibility and GPU page culling run afterwards.
#[derive(Debug, Default, Clone, Copy)]
pub struct RockDraws {
    pub instances: usize,
    pub dropped: usize,
    pub camera: [usize; LEVELS],
    pub transitions: usize,
    pub shadows: usize,
    pub triangles: usize,
    pub shadow_triangles: usize,
}

#[derive(Default)]
struct Family {
    prototype: usize,
    sites: Vec<Site>,
    levels: Arc<Vec<Level>>,
}
struct Level {
    template: RenderObject,
    triangles: usize,
}

// Prepared on the reader. Track LOD history per placement, independently
// of the lifetime of a camera draw and of the shared prototype.
pub(super) struct Sites(Vec<Placement>);
struct Placement {
    family: usize,
    site: Site,
    local: [f32; 2],
    lift: f32,
}

fn extent(prototype: &RockPrototype) -> Vec3 {
    let mut dims = [0_f32; 3];
    for point in prototype
        .lods
        .iter()
        .chain([&prototype.indirect])
        .flat_map(|m| &m.positions)
    {
        for i in 0..3 {
            dims[i] = dims[i].max(point[i].abs());
        }
    }
    dims.into()
}

pub(super) struct Library {
    field: Option<std::sync::Arc<RockField>>,
    extents: Vec<Vec3>,
    supports: Vec<[Vec3; 14]>,
    quality: bool,
}
impl Library {
    pub(super) fn new(field: Option<std::sync::Arc<RockField>>, quality: bool) -> Self {
        let extents = field
            .iter()
            .flat_map(|f| &f.library.prototypes)
            .map(extent)
            .collect();
        let supports = field
            .iter()
            .flat_map(|f| &f.library.prototypes)
            .map(|p| region::supports(&p.indirect))
            .collect();
        Self {
            field,
            extents,
            supports,
            quality,
        }
    }
    pub(super) fn prepare(
        &self,
        rocks: &[RockInstance],
        coarse: &crate::terrain::TerrainSnapshot,
        bed: &crate::terrain::TerrainSnapshot,
    ) -> Result<Sites> {
        let mut sites = Vec::with_capacity(rocks.len());
        let [lo, hi] = bed.grid().bounds();
        if let Some(f) = &self.field {
            for r in rocks {
                if !f.instances.is_empty() && landmark(r) {
                    continue;
                }
                let family = r.prototype as usize;
                let p = &f.library.prototypes[family];
                let site = Site::new(r, p, self.extents[family], f.mineral_surface, self.quality)?;
                let [x, _, z] = site.center.to_array();
                let a = [x.clamp(lo[0], hi[0]), z.clamp(lo[1], hi[1])];
                let local = std::array::from_fn(|i| (a[i] - lo[i]) / (hi[i] - lo[i]));
                let lift = coarse.height(a).ok_or("missing coarse surface")?
                    - bed.height(a).ok_or("missing sector")?;
                // The centre is insufficient on a steep slope. Use the
                // same footprint as the aggregate at the start of a morph.
                let samples = self.supports[family].map(|v| r.pose.point(v));
                let lift = lift.min(region::seat(samples, coarse, r.pose.size.y()));
                sites.push(Placement {
                    family,
                    site,
                    local,
                    lift,
                });
            }
        }
        // Keep silhouettes in front of loose debris if a dense page
        // exhausts the fixed draw reservation.
        sites.sort_by_key(|p| match p.site.kind {
            RockKind::Wall => 0,
            RockKind::Scree => 2,
            _ => 1,
        });
        Ok(Sites(sites))
    }
}

impl Draws {
    fn emit(&mut self, family: usize, level: usize, draw: RenderObject) {
        let key = 2 * (family * LEVELS + level) + usize::from(!draw.camera_visible);
        self.push(key, draw);
    }
}

struct Selection<'a> {
    camera: Camera,
    counts: &'a mut RockDraws,
    output: &'a mut Draws,
}
impl Selection<'_> {
    fn site(&mut self, family: usize, levels: &[Level], s: &mut Site, fade: u8, lift: f32) {
        let camera = self.camera;
        let counts = &mut *self.counts;
        let center = s.center + Vec3::Y * lift;
        counts.instances += 1;
        let screen = camera.depth(center, s.radius);
        if screen.is_none() || camera.fixed.is_some() {
            s.history = LodFade::default();
        }
        let casts = fade >= 128
            && (s.kind != RockKind::Scree || (center - camera.eye).length() - s.radius < 32.)
            && camera.casts(center, s.radius);
        if screen.is_none() && !casts {
            return;
        }
        let transform = if lift == 0. {
            s.transform
        } else {
            s.transform
                .with_translation(center.to_array())
                .expect("finite terrain lift")
        };
        let Some(depth) = screen else {
            let k = if s.kind == RockKind::Wall { 1 } else { 2 };
            let level = &levels[k];
            let mut draw = level.template.with_transform(transform);
            draw.camera_visible = false;
            self.output.emit(family, k, draw);
            counts.shadows += 1;
            counts.shadow_triangles += level.triangles;
            return;
        };
        let coverage = if s.kind == RockKind::Scree && depth > 0. {
            let diameter = 2. * s.radius * camera.focal / depth;
            ((diameter - 1.5) * 102.).clamp(0., f32::from(fade)) as u8
        } else {
            fade
        };
        let selection = if camera.fixed.is_some() {
            LodSelection::FINEST
        } else {
            s.history.select(s.errors, camera.focal, depth, PIXEL_ERROR)
        };
        for (k, layer) in selection.layers(coverage).enumerate() {
            // During the short aggregate handoff the complementary
            // coverage belongs to the distant hull. Keep only the
            // primary per-object level until the handoff is done.
            if fade < 255 && !layer.casts_shadow {
                continue;
            }
            let lod = camera.fixed.unwrap_or(layer.level);
            let level = &levels[lod];
            let t = if fade < 255 {
                transform.with_lod_coverage(coverage, false)
            } else {
                layer.transform(transform)
            };
            let mut draw = level.template.with_transform(t);
            draw.casts_shadow = casts && layer.casts_shadow;
            if draw.casts_shadow {
                counts.shadows += 1;
                counts.shadow_triangles += level.triangles;
            }
            self.output.emit(family, lod, draw);
            counts.camera[lod] += 1;
            counts.triangles += level.triangles;
            counts.transitions += usize::from(k > 0 && fade == 255);
        }
    }
}

#[derive(Default)]
pub struct Outcrops {
    library: Weak<crate::terrain::RockLibrary>,
    families: Vec<Family>,
    output: Draws,
    visible: Vec<RenderObject>,
    limit: usize,
    pub counts: RockDraws,
    fixed: Option<usize>,
}

impl Outcrops {
    // The asset format permits up to 256 prototypes. Reserve only handles,
    // not GPU buffers, until an editable document actually has placements.
    pub(in crate::landscape::render) const EDIT_SLOTS: usize = 256 * LEVELS;
    pub fn mesh_count(field: Option<&RockField>) -> usize {
        field.map_or(0, |f| f.library.prototypes.len() * LEVELS)
    }
    /// Stage a new placement set while the installed set is still drawable.
    /// Both sets use the same mesh registry. Release either on abort or commit.
    pub fn edited(
        &self,
        meshes: &mut Meshes,
        field: Option<&RockField>,
        material: MaterialHandle,
        quality: bool,
    ) -> Result<Self> {
        self.prepare(meshes, field, material, quality, false)
    }
    pub(in crate::landscape::render) fn registered(
        meshes: &mut Meshes,
        field: Option<&RockField>,
        material: MaterialHandle,
        quality: bool,
        stream: bool,
    ) -> Result<Self> {
        Self::default().prepare(meshes, field, material, quality, stream)
    }
    fn prepare(
        &self,
        meshes: &mut Meshes,
        field: Option<&RockField>,
        material: MaterialHandle,
        quality: bool,
        stream: bool,
    ) -> Result<Self> {
        let extra = if stream { super::region::MAX_DRAWS } else { 0 };
        let Some(field) = field.filter(|f| stream || !f.instances.is_empty()) else {
            if stream {
                return Ok(Self {
                    visible: Vec::with_capacity(
                        extra + super::super::meadow::MAX_CASTERS + STATIC_DRAWS,
                    ),
                    ..Self::default()
                });
            }
            return Ok(Self::default());
        };
        let n = if stream {
            // A resident document already lists every rock, each owned
            // by one sector or by the landmark set. A standalone atlas
            // supplies only the prototype library at registration.
            let parents = field.instances.iter().filter(|r| landmark(r)).count();
            stream_rock_capacity(field.instances.len(), parents)
        } else {
            field.instances.len()
        };
        let limit = n.checked_mul(2).ok_or("rock instance capacity")?;
        let mut set = Self {
            library: Arc::downgrade(&field.library),
            output: Draws {
                counts: vec![0; field.library.prototypes.len() * LEVELS * 2],
                draws: Vec::with_capacity(limit),
            },
            visible: Vec::with_capacity(
                extra + limit + super::super::meadow::MAX_CASTERS + STATIC_DRAWS,
            ),
            limit,
            ..Default::default()
        };
        let shared = if set.library.ptr_eq(&self.library) {
            &self.families[..]
        } else {
            &[]
        };
        if let Err(e) = set.populate(meshes, field, material, quality, stream, shared) {
            set.release(meshes)?;
            return Err(e);
        }
        Ok(set)
    }
    fn populate(
        &mut self,
        meshes: &mut Meshes,
        field: &RockField,
        material: MaterialHandle,
        quality: bool,
        stream: bool,
        shared: &[Family],
    ) -> Result<()> {
        for (id, prototype) in field.library.prototypes.iter().enumerate() {
            let mut rocks = field
                .instances
                .iter()
                .filter(|r| r.prototype as usize == id && (!stream || landmark(r)))
                .peekable();
            if !stream && rocks.peek().is_none() {
                continue;
            }
            let dims = extent(prototype);
            let sites = rocks
                .map(|r| Site::new(r, prototype, dims, field.mineral_surface, quality))
                .collect::<Result<Vec<_>>>()?;
            if let Some(old) = shared
                .iter()
                .find(|g| g.prototype == id && g.levels[0].template.material == material)
            {
                self.families.push(Family {
                    prototype: id,
                    sites,
                    levels: Arc::clone(&old.levels),
                });
                continue;
            }
            self.families.push(Family {
                prototype: id,
                sites,
                levels: Arc::new(Vec::with_capacity(LEVELS)),
            });
            let levels = Arc::get_mut(&mut self.families.last_mut().unwrap().levels).unwrap();
            for i in 0..LEVELS {
                let mut b = Buffer::default();
                let mut vertex = |p: Vec3, n| {
                    let uv = if field.mineral_surface {
                        mineral::chart(p)
                    } else {
                        [p.x(), -p.z()]
                    };
                    b.add(p, n, uv)
                };
                if let Some(shell) = prototype.lods.get(i) {
                    let normals = if i < 2 && field.mineral_surface {
                        crease::normals(shell)
                    } else {
                        shell.normals()
                    };
                    for (&p, n) in shell.positions.iter().zip(normals) {
                        vertex(p, n)?;
                    }
                    b.indices.extend(shell.triangles.iter().flatten().copied());
                } else {
                    let shell = region::Shell::new(&prototype.indirect);
                    for (p, n) in shell.vertices {
                        vertex(p, n)?;
                    }
                    b.indices.extend(shell.indices);
                }
                let mesh = if field.mineral_surface {
                    // All instanced vertices have an age below one. The
                    // sediment transition and its UV1 chart only cover bed.
                    let chart = vec![[0.; 2]; b.vertices.len()];
                    if i < 2 {
                        use sashiko_renderer_pbr::mesh::ShadowPartition;
                        let labels = shadow::tiles(&prototype.lods[i]);
                        MeshData::surface_uv1_with_shadow_meshlets(
                            &b.vertices,
                            &chart,
                            &b.indices,
                            labels
                                .as_deref()
                                .map_or(ShadowPartition::Spatial, ShadowPartition::Labels),
                        )?
                    } else {
                        MeshData::surface_uv1(&b.vertices, &chart, &b.indices)?
                    }
                } else {
                    MeshData::surface(&b.vertices, &b.indices)?
                };
                let mut template = RenderObject::new(meshes.create(mesh)?, material);
                template.surface.indirect_shadow_source = IndirectShadowSource::Disabled;
                levels.push(Level {
                    template,
                    triangles: b.indices.len() / 3,
                });
            }
        }
        Ok(())
    }
    pub fn release(self, meshes: &mut Meshes) -> Result<()> {
        for level in self
            .families
            .into_iter()
            .filter_map(|g| Arc::into_inner(g.levels))
            .flatten()
        {
            meshes.remove(level.template.mesh)?;
        }
        Ok(())
    }
    /// The grass caster copies and all rock instances share one reservation.
    pub fn register(&self, scene: &mut SceneAssets<'_>, grass: &meadow::Grass) {
        self.register_with(scene, grass, 0, [0; 2]);
    }
    pub(in crate::landscape::render) fn register_with(
        &self,
        scene: &mut SceneAssets<'_>,
        grass: &meadow::Grass,
        trees: usize,
        crowns: [usize; 2],
    ) {
        for level in self.families.iter().flat_map(|group| group.levels.iter()) {
            scene.preload_pair(level.template.mesh, level.template.material);
        }
        grass.register(scene, self.limit + trees, crowns);
    }
    /// Grove and woodland derive their own capacities from this prefix.
    pub(in crate::landscape::render) fn reserve_game_draws(&mut self, draws: usize) -> Result<()> {
        if draws != 0 {
            self.visible
                .try_reserve_exact(self.draw_capacity() + draws)?;
        }
        Ok(())
    }
    pub(super) fn draw_capacity(&self) -> usize {
        self.visible
            .capacity()
            .max(super::super::meadow::MAX_CASTERS + STATIC_DRAWS)
    }

    /// Survey override for the camera. Collision and GI stay unchanged.
    pub fn force_lod(&mut self, level: Option<u8>) -> Result<()> {
        if level.is_some_and(|v| usize::from(v) >= LEVELS) {
            return Err("unknown rock LOD".into());
        }
        self.fixed = level.map(usize::from);
        Ok(())
    }

    pub(in crate::landscape::render) fn draw<'a>(
        &'a mut self,
        lens: Lens,
        extent: [u32; 2],
        sun: Option<Vec3>,
        base: &'a [RenderObject],
    ) -> &'a [RenderObject] {
        if self.families.is_empty() {
            return base;
        }
        self.visible.clear();
        self.visible.extend_from_slice(base);
        self.counts = RockDraws::default();
        let camera = Camera::new(lens, extent, sun, self.fixed);
        self.output.clear();
        let mut select = Selection {
            camera,
            counts: &mut self.counts,
            output: &mut self.output,
        };
        for (id, family) in self.families.iter_mut().enumerate() {
            for site in &mut family.sites {
                select.site(id, &family.levels, site, 255, 0.);
            }
        }
        self.output.append(&mut self.visible);
        &self.visible
    }

    pub(in crate::landscape::render) fn draw_region(
        &mut self,
        lens: Lens,
        extent: [u32; 2],
        sun: Option<Vec3>,
        base: &[RenderObject],
        region: &mut super::Region,
    ) -> Result<&[RenderObject]> {
        self.visible.clear();
        self.visible.extend_from_slice(base);
        self.counts = RockDraws::default();
        self.output.clear();
        let camera = Camera::new(lens, extent, sun, self.fixed);
        let mut select = Selection {
            camera,
            counts: &mut self.counts,
            output: &mut self.output,
        };
        for (id, family) in self.families.iter_mut().enumerate() {
            for site in &mut family.sites {
                select.site(id, &family.levels, site, 255, 0.);
            }
        }
        region.render(camera, &mut self.visible, |sites, weights, fade| {
            for p in &mut sites.0 {
                if select.output.draws.len() + 2 > self.limit {
                    select.counts.dropped += 1;
                    continue;
                }
                let k = p.family;
                let lift = p.lift * (1. - super::region::blend(weights, p.local));
                select.site(k, &self.families[k].levels, &mut p.site, fade, lift);
            }
        })?;
        region.count(self.counts);
        self.output.append(&mut self.visible);
        Ok(&self.visible)
    }
}
