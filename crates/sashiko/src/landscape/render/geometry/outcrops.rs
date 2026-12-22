//! Static rock placements. Only the exposed ground is a unique mesh. The
//! immutable prototypes are reused for colour and for one independent
//! shadow LOD. The ray scene has its own much smaller closed shells.
use super::*;
use crate::terrain::{RockField, RockInstance, RockKind, RockPose, RockPrototype};
use sashiko_renderer::{
    model::{LodSelection, ScreenLod},
    pbr::AtlasTile,
    scene::IndirectShadowSource,
};

const LEVELS: usize = 3;

struct Site {
    center: Vec3,
    radius: f32,
    errors: [f32; 2],
    transform: Transform,
    history: [ScreenLod; 2],
    kind: RockKind,
}

fn site_transform(rock: &RockInstance, mineral: bool, quality: bool) -> Result<Transform> {
    let RockPose { size, center, .. } = rock.pose;
    let a = rock.pose.rotate(Vec3::X * size.x());
    let b = rock.pose.rotate(Vec3::Y * size.y());
    let c = rock.pose.rotate(Vec3::Z * size.z());
    let mut t = Transform::new(std::array::from_fn(|i| [a[i], b[i], c[i], center[i]]))?;
    if mineral {
        // The mineral layer reads two unit-range site controls from UV0.
        // Starting at the centre of the chart, the standard atlas transform
        // selects their 16x16 bin. World-space grain gradients are unchanged.
        let cell = |x: f32| (x * 16.).min(15.) as u8;
        t = t.with_atlas_tile(AtlasTile::new(
            16,
            cell(rock.weathering),
            cell(rock.wetness),
        )?);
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
        Ok(Self {
            center: rock.pose.center,
            radius: half.length() + 0.002,
            errors: [prototype.error[1] * scale, prototype.error[2] * scale],
            transform: site_transform(rock, mineral, quality)?,
            history: Default::default(),
            kind: rock.kind,
        })
    }
}

#[derive(Clone, Copy)]
struct Camera {
    eye: Vec3,
    axes: [Vec3; 3],
    slopes: [f32; 2],
    norms: [f32; 2],
    focal: f32,
}
impl Camera {
    fn new(lens: Lens, [width, height]: [u32; 2]) -> Self {
        let focal = 0.5 * FOCAL * height as f32;
        // Include temporal jitter and raster sample positions at the edge.
        let slopes = [width, height].map(|n| (0.5 * n as f32 + 2.) / focal);
        Self {
            eye: lens.eye,
            axes: lens.axes(),
            slopes,
            norms: slopes.map(|s| s.hypot(1.)),
            focal,
        }
    }
    fn depth(&self, p: Vec3, radius: f32) -> Option<f32> {
        let v = p - self.eye;
        let depth = v.dot(self.axes[2]);
        if depth + radius < 0.075
            || depth - radius > 550.
            || (0..2).any(|i| {
                v.dot(self.axes[i]).abs() > self.slopes[i] * depth + self.norms[i] * radius
            })
        {
            return None;
        }
        Some(depth - radius)
    }
}

/// All counts refer to this view. A transition emits both camera meshes but
/// never a second shadow draw. Visibility and GPU page culling run afterwards.
#[derive(Debug, Default, Clone, Copy)]
pub struct RockDraws {
    pub instances: usize,
    pub camera: [usize; LEVELS],
    pub transitions: usize,
    pub shadows: usize,
    pub triangles: usize,
    pub shadow_triangles: usize,
}

#[derive(Default)]
struct Family {
    sites: Vec<Site>,
    levels: Vec<Level>,
}
struct Level {
    template: RenderObject,
    triangles: usize,
    camera: Vec<RenderObject>,
    shadows: Vec<RenderObject>,
}

impl Family {
    fn select(&mut self, camera: Camera, counts: &mut RockDraws) {
        for l in &mut self.levels {
            l.camera.clear();
            l.shadows.clear();
        }
        for s in &mut self.sites {
            counts.instances += 1;
            let distance = (s.center - camera.eye).length() - s.radius;
            // Off-screen solids still occlude sunlit receivers. A stable
            // caster also avoids invalidating the VSM during a camera fade.
            let shadow = match s.kind {
                RockKind::Wall => Some(1),
                RockKind::Block => Some(2),
                RockKind::Scree => (distance < 32.).then_some(2),
            };
            if let Some(i) = shadow {
                let level = &mut self.levels[i];
                let mut draw = level.template.with_transform(s.transform);
                draw.camera_visible = false;
                level.shadows.push(draw);
                counts.shadows += 1;
                counts.shadow_triangles += level.triangles;
            }
            let Some(depth) = camera.depth(s.center, s.radius) else {
                continue;
            };
            let coverage = if s.kind == RockKind::Scree && depth > 0. {
                let diameter = 2. * s.radius * camera.focal / depth;
                ((diameter - 1.5) * 102.).clamp(0., 255.) as u8
            } else {
                255
            };
            let selection = LodSelection::select(&mut s.history, s.errors, camera.focal, depth, 4.);
            for (k, layer) in selection.layers(coverage).enumerate() {
                let level = &mut self.levels[layer.level];
                let mut draw = level.template.with_transform(layer.transform(s.transform));
                draw.casts_shadow = false;
                level.camera.push(draw);
                counts.camera[layer.level] += 1;
                counts.triangles += level.triangles;
                counts.transitions += k;
            }
        }
    }
}

#[derive(Default)]
pub struct Outcrops {
    families: Vec<Family>,
    visible: Vec<RenderObject>,
    limit: usize,
    pub counts: RockDraws,
}

impl Outcrops {
    pub fn mesh_count(field: Option<&RockField>) -> usize {
        field.map_or(0, |f| f.library.prototypes.len() * LEVELS)
    }
    pub fn load(
        meshes: &mut Meshes,
        field: Option<&RockField>,
        material: MaterialHandle,
        quality: bool,
    ) -> Result<Self> {
        let Some(field) = field.filter(|f| !f.instances.is_empty()) else {
            return Ok(Self::default());
        };
        let n = field.instances.len();
        let limit = n.checked_mul(3).ok_or("rock instance capacity")?;
        let mut set = Self {
            visible: Vec::with_capacity(limit + super::super::meadow::MAX_CASTERS + OBJECTS + 1),
            limit,
            ..Default::default()
        };
        if let Err(e) = set.populate(meshes, field, material, quality) {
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
    ) -> Result<()> {
        for (id, prototype) in field.library.prototypes.iter().enumerate() {
            let mut rocks = field
                .instances
                .iter()
                .filter(|r| r.prototype as usize == id)
                .peekable();
            if rocks.peek().is_none() {
                continue;
            }
            let mut dims = [0_f32; 3];
            for point in prototype.lods.iter().flat_map(|m| &m.positions) {
                for i in 0..3 {
                    dims[i] = dims[i].max(point[i].abs());
                }
            }
            let sites = rocks
                .map(|r| Site::new(r, prototype, dims.into(), field.mineral_surface, quality))
                .collect::<Result<Vec<_>>>()?;
            let count = sites.len();
            self.families.push(Family {
                sites,
                levels: Vec::with_capacity(LEVELS),
            });
            let family = self.families.last_mut().unwrap();
            for (i, shell) in prototype.lods.iter().enumerate() {
                let mut b = Buffer::default();
                for (&p, n) in shell.positions.iter().zip(shell.normals()) {
                    let uv = if field.mineral_surface {
                        [0.5; 2]
                    } else {
                        [p.x(), -p.z()]
                    };
                    b.add(p, n, uv)?;
                }
                b.indices.extend(shell.triangles.iter().flatten().copied());
                let mesh = if field.mineral_surface {
                    // All instanced vertices have a site below one. The
                    // sediment transition and its UV1 chart only cover bed.
                    let chart = vec![[0.; 2]; b.vertices.len()];
                    if i == 1 {
                        MeshData::pbr_uv1_with_shadow_meshlets(
                            &b.vertices,
                            &chart,
                            &b.indices,
                            sashiko_renderer::mesh::ShadowPartition::Spatial,
                        )?
                    } else {
                        MeshData::pbr_uv1(&b.vertices, &chart, &b.indices)?
                    }
                } else {
                    MeshData::pbr(&b.vertices, &b.indices)?
                };
                let mut template = RenderObject::new(meshes.create(mesh)?, material);
                template.indirect_shadow_source = IndirectShadowSource::Disabled;
                family.levels.push(Level {
                    template,
                    triangles: shell.triangles.len(),
                    camera: Vec::with_capacity(count),
                    shadows: Vec::with_capacity(if i == 0 { 0 } else { count }),
                });
            }
        }
        Ok(())
    }
    pub fn release(self, meshes: &mut Meshes) -> Result<()> {
        for level in self.families.into_iter().flat_map(|g| g.levels) {
            meshes.remove(level.template.mesh)?;
        }
        Ok(())
    }
    /// The grass caster copies and all rock instances share one reservation.
    pub fn register(&self, scene: &mut SceneAssets<'_>, grass: &meadow::Grass) {
        for level in self.families.iter().flat_map(|group| &group.levels) {
            scene.preload_pair(level.template.mesh, level.template.material);
        }
        grass.register(scene, self.limit);
    }

    pub(in crate::landscape::render) fn draw<'a>(
        &'a mut self,
        lens: Lens,
        extent: [u32; 2],
        base: &'a [RenderObject],
    ) -> &'a [RenderObject] {
        if self.families.is_empty() {
            return base;
        }
        self.visible.clear();
        self.visible.extend_from_slice(base);
        self.counts = RockDraws::default();
        let camera = Camera::new(lens, extent);
        for family in &mut self.families {
            family.select(camera, &mut self.counts);
            for level in &family.levels {
                self.visible.extend_from_slice(&level.camera);
                self.visible.extend_from_slice(&level.shadows);
            }
        }
        &self.visible
    }
}
