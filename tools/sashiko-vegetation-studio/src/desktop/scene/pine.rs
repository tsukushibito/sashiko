//! The studio keeps one full-resolution pine resident. Wind is a continuous
//! displacement field. Wood, sheaths, cones and needles sample the same field,
//! even across primitive boundaries. No deformation is baked into the glTF.
use super::{
    Editor, ImageDesc, ManagedImage, Materials, Meshes, Mode, RenderObject, Result, Transform,
    WindowRenderer, upload,
};
use crate::desktop::pine::SCALE;
use crate::{studio::Preview, texture::pine::Bank};
use sashiko_renderer_pbr::{
    material::{LeafCluster, MaterialHandle, PbrMaterial},
    mesh::{ComputeSkinProgram, JointWeights, MeshData},
    pbr::PbrVertex,
};
use sashiko_vegetation_cook::{Vec3, tree::pine::Surface};
use std::sync::Arc;

fn desc(map: &crate::texture::pine::Maps, channel: usize) -> ImageDesc {
    let width = map.color.side as u32;
    let height = map.color.height() as u32;
    let mut d = if channel == 0 {
        ImageDesc::rgba8_srgb(width, height)
    } else {
        ImageDesc::rgba8(width, height)
    };
    d.mip_levels = width.max(height).ilog2() + 1;
    d
}
pub(super) fn descriptions(bank: &Bank) -> Vec<ImageDesc> {
    bank.0
        .iter()
        .flat_map(|m| (0..3).map(|c| desc(m, c)))
        .collect()
}

#[derive(PartialEq, Clone, Copy)]
struct Climate {
    cloud: bool,
    wet: f32,
}
impl Climate {
    fn new(e: &Editor) -> Self {
        Self {
            cloud: e.meadow.cloud,
            wet: e.meadow.values[0],
        }
    }

    fn material(self, images: &[ManagedImage], surface: Surface) -> Result<PbrMaterial> {
        let tex = |i: usize| images[i].snapshot().clone().into();
        // Colour is fully opaque. Only needle detail maps carry transmission.
        let mut m = LeafCluster::new(tex(0), tex(1), 0.5);
        let k = if surface == Surface::Needle {
            1.1
        } else {
            0.82
        };
        let fill = if self.cloud {
            [0.87, 1.02, 1.18]
        } else {
            [0.33, 0.41, 0.53]
        };
        m.fill_nits = fill.map(|v| v * k);
        Ok(m.blade(tex(2), self.wet, 0)?)
    }
}

pub(super) struct Specimen {
    loaded: Arc<Preview>,
    materials: Vec<(MaterialHandle, Vec<ManagedImage>)>,
    pub parts: Vec<(Surface, RenderObject)>,
    instances: Vec<Instance>,
    climate: Climate,
}

struct Instance {
    objects: Vec<(Surface, RenderObject)>,
    placements: Vec<(Transform, JointWeights)>,
}

fn placed(
    transform: Transform,
    weights: &JointWeights,
    palette: &[Transform; JOINTS],
) -> Result<Transform> {
    let base = transform.transform_point([0.; 3]);
    let mut delta = Vec3::ZERO;
    for (&index, &w) in weights.joints.iter().zip(&weights.weights) {
        delta += Vec3::from(palette[index as usize].transform_point([0.; 3])) * w;
    }
    Ok(transform.with_translation((Vec3::from(base) + delta * SCALE).into())?)
}

// A 5x5x5 lattice, with a fixed layer at the base of the crown. Simplex
// interpolation needs just four joint slots per vertex and is continuous
// across the diagonals of each cell.
const JOINTS: usize = 125;
fn weights(p: Vec3) -> JointWeights {
    let coord = [2. + p.x() * 0.36, (p.y() - 1.5) * 0.34, 2. + p.z() * 0.36];
    let mut order = [(0., 1u16), (0., 5), (0., 25)];
    let mut index = 0;
    for ((f, stride), t) in order.iter_mut().zip(coord) {
        let t = t.clamp(0., 4.);
        let floor = (t as u16).min(3);
        index += floor * *stride;
        *f = t - floor as f32;
    }
    order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let [(a, i), (b, j), (c, k)] = order;
    JointWeights {
        joints: [index, index + i, index + i + j, index + i + j + k],
        weights: [1. - a, a - b, b - c, c],
    }
}

fn gust(seconds: f32, wet: f32) -> Result<[Transform; JOINTS]> {
    let mut palette = [Transform::IDENTITY; JOINTS];
    for (i, t) in palette.iter_mut().enumerate() {
        let base = (i / 5) % 5;
        if base == 0 {
            continue;
        }
        let h = base as f32 * 0.25;
        let x = (i % 5) as f32 - 2.;
        let z = (i / 25) as f32 - 2.;
        let reach = (x * x + z * z).min(3.) * 0.33;
        let phase = seconds * 1.66 - x * 0.97 + z * 0.4 - h * 0.63;
        let wave =
            phase.sin() * 0.61 + (phase * 2.2 + z).cos() * 0.33 + (phase * 5.6 - x).sin() * 0.12;
        let lean = (seconds * 1.3 - h * 0.58).sin() * 0.058 * h * h;
        let bend = (0.022 * h + 0.08 * reach) * wave;
        *t = Transform::new([
            [1., 0., 0., lean + bend],
            [0., 1., 0., -reach * (0.017 * wet + 0.32 * bend * x)],
            [0., 0., 1., bend * 0.53 + h * (phase * 1.5).cos() * 0.012],
        ])?;
    }
    Ok(palette)
}

impl Specimen {
    pub fn matches(&self, e: &Editor) -> bool {
        Arc::ptr_eq(&self.loaded, e.shown()) && self.climate == Climate::new(e)
    }

    pub fn new(
        e: &Editor,
        r: &mut WindowRenderer,
        meshes: &mut Meshes,
        materials: &mut Materials,
        program: &ComputeSkinProgram,
    ) -> Result<Self> {
        let Preview::Pine(p) = e.shown().as_ref() else {
            unreachable!()
        };
        let climate = Climate::new(e);
        let mut surfaces = Vec::new();
        for (map, kind) in p.maps.0.iter().zip(Surface::ALL) {
            let mut images = Vec::new();
            for c in 0..3 {
                let pixels = map.levels(kind, c);
                images.push(upload(r, desc(map, c), &pixels)?);
            }
            let m = materials.insert_pbr(climate.material(&images, kind)?);
            surfaces.push((m, images));
        }
        let mut specimen = Self {
            loaded: e.shown().clone(),
            materials: surfaces,
            parts: Vec::new(),
            climate,
            instances: Vec::new(),
        };
        specimen.install(meshes, program)?;
        Ok(specimen)
    }

    fn install(&mut self, meshes: &mut Meshes, program: &ComputeSkinProgram) -> Result<()> {
        let Preview::Pine(p) = self.loaded.as_ref() else {
            unreachable!()
        };
        let surfaces = &self.materials;
        let parts = &mut self.parts;
        for part in &p.model.parts {
            let source = &part.mesh;
            let data = if part.surface.is_site() || part.surface == Surface::Root {
                source.render_mesh()?
            } else {
                let mut bind = Vec::with_capacity(source.vertices.len());
                let mut skin = Vec::with_capacity(source.vertices.len());
                for v in &source.vertices {
                    bind.push(PbrVertex::new(
                        v.position.into(),
                        v.normal.into(),
                        v.tangent,
                        v.uv,
                    )?);
                    skin.push(weights(v.position));
                }
                MeshData::skinned_surface(&bind, &source.indices, JOINTS, &skin)?
                    .with_compute_skin(program)?
            };
            let mesh = meshes.create(data)?;
            let mut obj = RenderObject::new(mesh, surfaces[part.surface as usize].0);
            obj.transform = Transform::new([
                [SCALE, 0., 0., 0.],
                [0., SCALE, 0., 0.],
                [0., 0., SCALE, 0.],
            ])?;
            if !part.surface.is_site() && part.surface != Surface::Root {
                obj.pose = Some(meshes.create_pose(mesh)?);
            }
            parts.push((part.surface, obj));
        }
        let instances = &mut self.instances;
        for shoot in &p.model.shoots {
            let mut objects = Vec::new();
            for part in &shoot.parts {
                let mesh = meshes.create(part.mesh.render_mesh()?)?;
                objects.push((
                    part.surface,
                    RenderObject::new(mesh, surfaces[part.surface as usize].0),
                ));
            }
            let mut placements = Vec::with_capacity(shoot.placements.len());
            for &p in &shoot.placements {
                let cols = p.columns();
                let matrix = std::array::from_fn(|row| cols.map(|col| col[row] * SCALE));
                placements.push((Transform::new(matrix)?, weights(p.base)));
            }
            instances.push(Instance {
                objects,
                placements,
            });
        }
        Ok(())
    }

    pub fn additional(&self) -> usize {
        self.instances
            .iter()
            .map(|s| s.objects.len() * s.placements.len())
            .sum()
    }
    pub fn register(&self, a: &mut super::SceneAssets<'_>) {
        for &(_, object) in &self.parts {
            a.add_object(object);
        }
        for group in &self.instances {
            for &(_, object) in &group.objects {
                a.add_object(object);
            }
        }
        a.reserve_repeated_pbr_instances(self.additional().max(super::field::CAPACITY));
    }

    // Pine maps are independent of the design. Seed changes and A/B swaps
    // only replace the geometry, retaining the same uploaded material bank.
    pub fn refresh(
        &mut self,
        e: &Editor,
        meshes: &mut Meshes,
        materials: &mut Materials,
        program: &ComputeSkinProgram,
    ) -> Result<()> {
        if !Arc::ptr_eq(&self.loaded, e.shown()) {
            self.remove_geometry(meshes)?;
            self.loaded = e.shown().clone();
            self.install(meshes, program)?;
        }
        let climate = Climate::new(e);
        if self.climate == climate {
            return Ok(());
        }
        self.climate = climate;
        for ((m, images), kind) in self.materials.iter().zip(Surface::ALL) {
            materials.replace_pbr(*m, self.climate.material(images, kind)?)?;
        }
        Ok(())
    }
    fn remove_geometry(&mut self, meshes: &mut Meshes) -> Result<()> {
        for group in self.instances.drain(..) {
            for (_, obj) in group.objects {
                meshes.remove(obj.mesh)?;
            }
        }
        for (_, o) in self.parts.drain(..) {
            if let Some(pose) = o.pose {
                meshes.remove_pose(pose);
            }
            meshes.remove(o.mesh)?;
        }
        Ok(())
    }
    pub fn release(mut self, meshes: &mut Meshes, materials: &mut Materials) -> Result<()> {
        self.remove_geometry(meshes)?;
        for (m, _) in self.materials {
            materials.remove(m)?;
        }
        Ok(())
    }
    pub fn pose(
        &self,
        e: &Editor,
        seconds: f32,
        meshes: &mut Meshes,
        objects: &mut Vec<RenderObject>,
    ) -> Result<()> {
        let palette = if e.wind {
            gust(seconds, self.climate.wet)?
        } else {
            [Transform::IDENTITY; JOINTS]
        };
        for &(surface, object) in &self.parts {
            if (!e.site_visible && surface.is_site())
                || (e.mode == Mode::Bare && surface == Surface::Needle)
            {
                continue;
            }
            if let Some(pose) = object.pose {
                meshes.set_joint_transforms(pose, &palette)?;
            }
            objects.push(object);
        }
        if e.mode != Mode::Bare {
            for group in &self.instances {
                for &(_, mut object) in &group.objects {
                    for (transform, w) in &group.placements {
                        object.transform = if e.wind {
                            placed(*transform, w, &palette)?
                        } else {
                            *transform
                        };
                        objects.push(object);
                    }
                }
            }
        }
        Ok(())
    }
}
