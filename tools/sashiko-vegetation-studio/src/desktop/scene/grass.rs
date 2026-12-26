use super::*;
use crate::{desktop::meadow::View, grass::Reference, texture::grass::Maps};
use sashiko_environment::{
    Environment, Gust, Keyframe, SECOND, Settings, Time, Weather, WindSettings,
};
use sashiko_renderer_pbr::{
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
pub(super) struct SurfaceMaps {
    images: Vec<ManagedImage>,
    pub(super) material: MaterialHandle,
}

// Field::simulate_contact already includes the manual setting in the
// per-species water passed to meadow_surface. Only the lit GPU strips
// use that path. The original mesh, projected ground and channel views
// still read their wetting mask from the material.
fn layer_wetness(gpu: bool, level: usize, channel: u32, manual: f32) -> f32 {
    if gpu && level < 5 && channel == 0 {
        0.
    } else {
        manual
    }
}

impl SurfaceMaps {
    pub(super) fn layer(&self, v: &View, l: usize) -> Result<PbrMaterial> {
        let image = |i: usize| self.images[i].snapshot().clone().into();
        let mut leaf = LeafCluster::new(image(0), image(1), crate::texture::TWIG_CUTOFF as f32);
        leaf.fill_nits = if v.cloud {
            [1.13, 1.26, 1.47]
        } else {
            [0.44, 0.51, 0.61]
        };
        if l == 5 {
            leaf.tint = [0.62, 0.65, 0.58, 1.];
        }
        if v.colors {
            let [r, g, b] = [
                [1., 0.06, 0.05],
                [1., 0.6, 0.03],
                [0.12, 1., 0.09],
                [0.05, 0.82, 1.],
                [0.04, 0.13, 1.],
                [0.72, 0.05, 1.],
            ][l];
            leaf.tint = [r, g, b, 1.];
            leaf.fill_nits = [r * 6., g * 3., b * 12.];
        }
        let wetness = layer_wetness(v.gpu, l, v.channel, v.values[0]);
        Ok(leaf.blade(image(2), wetness, v.channel)?)
    }
    fn params(images: &[ManagedImage], v: &View, soil: bool) -> Result<PbrMaterial> {
        let image = |i: usize| images[i].snapshot().clone().into();
        let mut leaf = LeafCluster::new(image(0), image(1), crate::texture::TWIG_CUTOFF as f32);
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
    pub(super) fn new(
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
    pub field: Option<super::field::Field>,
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
    Ok(MeshData::surface(&vertices, &indices)?)
}
impl Meadow {
    pub fn matches(&self, g: &Reference, v: &View) -> bool {
        Arc::ptr_eq(&g.mesh, &self.mesh)
            && Arc::ptr_eq(&g.maps, &self.maps)
            && Self::state(v) == self.state
            && match (&self.field, &g.levels) {
                (Some(f), Some(levels)) => f.matches(levels, v),
                (None, Some(_)) => {
                    !v.gpu && !v.automatic && !v.prairie && v.level == 0 && !v.colors
                }
                (None, None) => true,
                _ => false,
            }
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
            field: None,
        };
        me.build(m)?;
        me.prepare_field(g, v, r, m, a)?;
        Ok(me)
    }
    fn prepare_field(
        &mut self,
        g: &Reference,
        v: &View,
        r: &mut WindowRenderer,
        m: &mut Meshes,
        a: &mut Materials,
    ) -> Result<()> {
        if let Some(levels) = &g.levels {
            if self.field.is_none()
                && (v.gpu || v.prairie || v.automatic || v.level != 0 || v.colors)
            {
                self.field = Some(super::field::Field::new(levels, v, r, a)?);
            }
            if let Some(field) = &mut self.field {
                field.update(g, &self.blades, v, r, m, a)?;
            }
        } else if let Some(field) = self.field.take() {
            field.release(m, a)?;
        }
        Ok(())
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
            let data = MeshData::skinned_surface(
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
        self.prepare_field(g, v, r, m, a)
    }
    pub fn pose(
        &mut self,
        e: &Editor,
        camera: CameraView,
        m: &mut Meshes,
        seconds: f32,
        objects: &mut Vec<RenderObject>,
    ) -> Result<()> {
        if e.mode == Mode::Tree
            && (e.meadow.gpu
                || e.in_field()
                || e.meadow.automatic
                || e.meadow.level > 0
                || e.meadow.colors)
            && let Some(f) = &mut self.field
        {
            let wind = self
                .wind
                .snapshot(Time {
                    wind: ((seconds + 30.) * SECOND as f32) as u64,
                    ..Default::default()
                })
                .wind;
            return f.draw(e, camera, self.ground, &wind, seconds, objects);
        }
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

#[cfg(test)]
mod tests {
    use super::layer_wetness;

    #[test]
    fn manual_wetness_is_not_reapplied_to_lit_gpu_blades() {
        for lod in 0..5 {
            assert_eq!(layer_wetness(true, lod, 0, 0.75), 0.);
            assert_eq!(layer_wetness(false, lod, 0, 0.75), 0.75);
            for channel in 1..=5 {
                assert_eq!(layer_wetness(true, lod, channel, 0.75), 0.75);
            }
        }
        assert_eq!(layer_wetness(true, 5, 0, 0.75), 0.75);
    }
}
