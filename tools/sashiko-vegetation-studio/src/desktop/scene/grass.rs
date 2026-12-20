use super::*;
use crate::{desktop::meadow::View, grass::Reference, texture::grass::Maps};
use sashiko_environment::{
    Environment, Gust, Keyframe, SECOND, Settings, Time, Weather, WindSettings,
};
use sashiko_renderer::{
    material::{LeafCluster, MaterialHandle, PbrMaterial},
    mesh::{ComputeSkinProgram, JointWeights, MeshData},
    pbr::PbrVertex,
};
use sashiko_vegetation_cook::grass::GrassReference;
use std::path::Path;

pub(super) fn descriptions() -> [ImageDesc; 3] {
    let a = ImageDesc::rgba8(2048, 2048);
    [ImageDesc::rgba8_srgb(2048, 2048), a, a].map(|mut d| {
        d.mip_levels = 5;
        d
    })
}
struct SurfaceMaps {
    images: Vec<ManagedImage>,
    material: MaterialHandle,
}
impl SurfaceMaps {
    fn params(images: &[ManagedImage], v: &View, soil: bool) -> Result<PbrMaterial> {
        let image = |i: usize| images[i].snapshot().clone().into();
        let mut leaf = LeafCluster::new(image(0), image(1), 0.32);
        leaf.fill_nits = if v.cloud {
            [1.13, 1.26, 1.47]
        } else {
            [0.44, 0.51, 0.61]
        };
        if soil {
            leaf.tint = [0.43, 0.42, 0.39, 1.]
        }
        Ok(leaf.blade(image(2), v.values[0], if soil { 0 } else { v.channel })?)
    }
    fn new(
        maps: &Maps,
        r: &mut WindowRenderer,
        materials: &mut Materials,
        v: &View,
        soil: bool,
    ) -> Result<Self> {
        let mut images = Vec::new();
        for (i, d) in descriptions().into_iter().enumerate() {
            images.push(upload(r, d, &maps.levels(i))?)
        }
        let material = materials.insert_pbr(Self::params(&images, v, soil)?);
        Ok(Self { images, material })
    }
}
pub(super) struct Meadow {
    program: ComputeSkinProgram,
    blades: SurfaceMaps,
    soil: SurfaceMaps,
    ground: RenderObject,
    pub parts: Vec<RenderObject>,
    mesh: Arc<GrassReference>,
    maps: Arc<Maps>,
    pub state: (f32, u32, bool, [f32; 4]),
    wind: Environment,
}
fn weather(v: &View) -> Result<Environment> {
    let [_, speed, angle, turbulence_mps, gust_mps, ..] = v.values;
    let (s, c) = angle.to_radians().sin_cos();
    let settings = Settings {
        wind: WindSettings {
            gust: Gust {
                direction: [s, c].into(),
                wavelength_m: 2.8,
                period_s: 3,
            },
            ..Default::default()
        },
        ..Default::default()
    };
    Ok(Environment::new(
        settings,
        [Keyframe {
            at: 0,
            weather: Weather {
                wind: [s * speed, c * speed].into(),
                gust_mps,
                turbulence_mps,
                ..Default::default()
            },
        }],
    )?)
}
fn bed() -> Result<MeshData> {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for x in 0..5 {
        for z in 0..5 {
            let i = vertices.len() as u32;
            for [u, v] in [[0., 0.], [0., 1.], [1., 1.], [1., 0.]] {
                vertices.push(PbrVertex::new(
                    [(x as f32 + u) * 0.8 - 2., 0., (z as f32 + v) * 0.8 - 2.],
                    [0., 1., 0.],
                    [1., 0., 0., -1.],
                    [u, v],
                )?);
            }
            indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
        }
    }
    Ok(MeshData::pbr(&vertices, &indices)?)
}
impl Meadow {
    pub fn matches(&self, g: &Reference, v: &View) -> bool {
        Arc::ptr_eq(&g.mesh, &self.mesh)
            && Arc::ptr_eq(&g.maps, &self.maps)
            && Self::state(v) == self.state
    }
    pub fn state(v: &View) -> (f32, u32, bool, [f32; 4]) {
        (
            v.values[0],
            v.channel,
            v.cloud,
            v.values[1..5].try_into().unwrap(),
        )
    }
    pub fn new(
        g: &Reference,
        v: &View,
        r: &mut WindowRenderer,
        m: &mut Meshes,
        a: &mut Materials,
        program: ComputeSkinProgram,
        dir: &Path,
    ) -> Result<Self> {
        let soil = SurfaceMaps::new(&Maps::soil(dir).map_err(|e| e.to_string())?, r, a, v, true)?;
        let blades = SurfaceMaps::new(&g.maps, r, a, v, false)?;
        let ground = RenderObject::new(m.create(bed()?)?, soil.material);
        let mut me = Self {
            program,
            soil,
            blades,
            ground,
            mesh: g.mesh.clone(),
            maps: g.maps.clone(),
            parts: vec![],
            state: Self::state(v),
            wind: weather(v)?,
        };
        me.build(m)?;
        Ok(me)
    }
    fn build(&mut self, m: &mut Meshes) -> Result<()> {
        self.parts.push(self.ground);
        for section in &self.mesh.sections {
            let mut weights = Vec::new();
            let mut vertices = Vec::new();
            for (v, &joint) in section.mesh.vertices.iter().zip(&section.joint) {
                vertices.push(PbrVertex::new(
                    v.position.into(),
                    v.normal.into(),
                    v.tangent,
                    v.uv,
                )?);
                weights.push(JointWeights {
                    joints: [0, joint, 0, 0],
                    weights: [1. - v.wind[0], v.wind[0], 0., 0.],
                });
            }
            let data = MeshData::skinned_pbr(
                &vertices,
                &section.mesh.indices,
                section.joints.len() + 1,
                &weights,
            )?
            .with_compute_skin(&self.program)?;
            let mesh = m.create(data)?;
            let mut o = RenderObject::new(mesh, self.blades.material);
            o.pose = Some(m.create_pose(mesh)?);
            self.parts.push(o);
        }
        Ok(())
    }
    pub fn refresh(
        &mut self,
        g: &Reference,
        v: &View,
        r: &mut WindowRenderer,
        m: &mut Meshes,
        a: &mut Materials,
    ) -> Result<()> {
        if !Arc::ptr_eq(&g.maps, &self.maps) {
            let blades = SurfaceMaps::new(&g.maps, r, a, v, false)?;
            for o in &mut self.parts[1..] {
                o.material = blades.material
            }
            a.remove(self.blades.material)?;
            self.blades = blades;
            self.maps = g.maps.clone();
        }
        if self.state != Self::state(v) {
            self.state = Self::state(v);
            self.wind = weather(v)?;
            for (surface, soil) in [(&self.blades, false), (&self.soil, true)] {
                a.replace_pbr(
                    surface.material,
                    SurfaceMaps::params(&surface.images, v, soil)?,
                )?;
            }
        }
        if !Arc::ptr_eq(&g.mesh, &self.mesh) {
            for o in self.parts.drain(1..) {
                m.remove_pose(o.pose.unwrap());
                m.remove(o.mesh)?;
            }
            self.parts.clear();
            self.mesh = g.mesh.clone();
            self.build(m)?;
        }
        Ok(())
    }
    pub fn pose(
        &self,
        e: &Editor,
        m: &mut Meshes,
        seconds: f32,
        objects: &mut Vec<RenderObject>,
    ) -> Result<()> {
        if e.meadow.soil {
            let mut soil = self.ground;
            if let crate::studio::Preview::Grass(g) = e.shown().as_ref() {
                let s = if g.design.single().is_some() {
                    0.25
                } else {
                    g.design.stand.side * 0.25
                };
                soil.transform =
                    Transform::new([[s, 0., 0., 0.], [0., 1., 0., 0.], [0., 0., s, 0.]])?;
            }
            objects.push(soil);
        }
        if e.mode != Mode::Tree && e.mode != Mode::Normals {
            return Ok(());
        }
        let sample = |t: f32| {
            self.wind
                .snapshot(Time {
                    wind: ((t + 30.) * SECOND as f32) as u64,
                    ..Default::default()
                })
                .wind
        };
        let current = sample(seconds);
        let delayed = sample(seconds - 0.18);
        let mut palette = [Transform::IDENTITY; 128];
        for (section, o) in self.mesh.sections.iter().zip(&self.parts[1..]) {
            for (j, axis) in section.joints.iter().enumerate() {
                let wind = if axis.lag >= 0.5 { delayed } else { current };
                palette[j + 1] = Transform::IDENTITY.shear_xz(
                    axis.root.y(),
                    axis.slope(wind.bend(axis.root).to_array(), seconds),
                )?;
            }
            m.set_joint_transforms(o.pose.unwrap(), &palette[..section.joints.len() + 1])?;
            objects.push(*o);
        }
        Ok(())
    }
}
