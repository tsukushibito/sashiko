use super::{Model, PipelineResult, Shot, Variant, WAIT};
use sashiko::{
    math::{LocalTransform, Rotation3, Vec3},
    view::render_transform,
};
use sashiko_asset::AssetPackage;
use sashiko_renderer_pbr::{
    core::{graph::ImageDesc, runtime::ManagedImage},
    material::{
        AlphaMode, CharacterControls, EyeParams, MaterialTexture, Materials, SkinParams,
        graph as ir,
    },
    mesh::{MeshCapacity, MeshData, Meshes},
    pbr::PbrVertex,
    pipeline::{AssetPreparation, EnvironmentMaps, SceneAssets, SceneRenderer},
    scene::RenderObject,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::Read;

#[derive(Clone, Copy)]
enum Surface {
    Skin,
    Eye(&'static str),
    Hair,
}

const IRA: [(&str, Surface); 5] = [
    ("ira", Surface::Skin),
    ("eyeL", Surface::Eye("contactL")),
    ("eyeR", Surface::Eye("contactR")),
    ("brows", Surface::Hair),
    ("lashes", Surface::Hair),
];
const LEE: [(&str, Surface); 1] = [("lee", Surface::Skin)];
const MAX_HEADS: usize = 3;
const MAX_DRAWS: usize = MAX_HEADS * IRA.len();

fn parts() -> impl Iterator<Item = (&'static str, Surface)> {
    IRA.into_iter().chain(LEE)
}

pub const CHARCOAL: f32 = 13. / 255.;

#[derive(Deserialize)]
pub struct Manifest {
    version: u32,
    pub meshes: BTreeMap<String, Geometry>,
    maps: BTreeMap<String, Map>,
    pub shots: Vec<Shot>,
}

#[derive(Deserialize)]
pub struct Geometry {
    vertices: usize,
    indices: usize,
    pub pivot: [f32; 3],
    pub metres_per_uv: f32,
}
#[derive(Deserialize)]
struct Map {
    size: u32,
    srgb: bool,
}

fn bytes(package: &AssetPackage, name: &str, expected: u64) -> PipelineResult<Vec<u8>> {
    let mut file = package.open_file(name)?;
    if file.metadata()?.len() != expected {
        return Err(format!("unexpected length for {name}").into());
    }
    let mut data = vec![0; usize::try_from(expected)?];
    file.read_exact(&mut data)?;
    Ok(data)
}

impl Geometry {
    fn load(&self, package: &AssetPackage, name: &str) -> PipelineResult<MeshData> {
        if self.vertices == 0
            || self.vertices > 1_000_000
            || self.indices > 6_000_000
            || !(0.001..10.).contains(&self.metres_per_uv)
            || !self.pivot.iter().all(|p| p.is_finite())
        {
            return Err("invalid character geometry".into());
        }
        let size = 48 * self.vertices;
        let data = bytes(
            package,
            &format!("{name}.mesh"),
            (size + 4 * self.indices) as u64,
        )?;
        let mut vertices = Vec::with_capacity(self.vertices);
        for chunk in data[..size].as_chunks::<48>().0 {
            let mut floats = chunk
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&x| f32::from_le_bytes(x));
            let mut next = || floats.next().unwrap();
            vertices.push(PbrVertex::new(
                std::array::from_fn(|_| next()),
                std::array::from_fn(|_| next()),
                std::array::from_fn(|_| next()),
                std::array::from_fn(|_| next()),
            )?);
        }
        let indices = data[size..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&x| u32::from_le_bytes(x))
            .collect::<Vec<_>>();
        Ok(MeshData::surface(&vertices, &indices)?)
    }
}

pub struct Studio {
    pub meshes: Meshes,
    pub materials: Materials,
    // Each mesh has a PBR baseline and a specialized material (blended for hair).
    parts: Vec<[RenderObject; 2]>,
    pub manifest: Manifest,
    textures: BTreeMap<String, ManagedImage>,
}

impl Studio {
    pub fn load(package: &AssetPackage) -> PipelineResult<Self> {
        let manifest: Manifest = serde_json::from_reader(package.open_file("heads.json")?)?;
        if manifest.version != 1 || manifest.shots.is_empty() || manifest.maps.len() > 32 {
            return Err("unsupported character package".into());
        }
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: IRA.len() + LEE.len(),
            retired_mesh_versions: 1,
        })?;
        let mut materials = Materials::default();
        let mut pairs = Vec::new();
        for (name, surface) in parts() {
            let geometry = manifest.meshes.get(name).ok_or("missing head mesh")?;
            let handle = meshes.create(geometry.load(package, name)?)?;
            let base =
                RenderObject::new(handle, materials.reserve_pbr(paint(surface, name, false))?);
            let mut special = base;
            special.material = match surface {
                Surface::Skin => materials.create_skin(SkinParams::default())?,
                Surface::Eye(_) => materials.create_eye(EyeParams::default())?,
                Surface::Hair => {
                    special.casts_shadow = false;
                    materials.reserve_pbr(paint(surface, name, true))?
                }
            };
            pairs.push([base, special]);
        }
        Ok(Self {
            meshes,
            materials,
            parts: pairs,
            manifest,
            textures: BTreeMap::new(),
        })
    }

    pub fn assets(&mut self) -> SceneAssets<'_> {
        let mut assets = SceneAssets::new(
            &mut self.meshes,
            &mut self.materials,
            self.parts.as_flattened(),
        );
        assets.reserve_pbr_instances((MAX_HEADS - 1) * IRA.len());
        assets
    }

    fn images(&self) -> PipelineResult<Vec<(String, ImageDesc)>> {
        let mut descriptors = Vec::new();
        for (name, map) in &self.manifest.maps {
            if matches!(name.as_str(), "irradiance" | "reflection" | "brdf") {
                return Err("character map conflicts with the studio environment".into());
            }
            let s = map.size;
            if !s.is_power_of_two() || s > 4096 {
                return Err("unsupported character map dimensions".into());
            }
            let desc = if map.srgb {
                ImageDesc::rgba8_srgb(s, s)
            } else {
                ImageDesc::rgba8(s, s)
            };
            descriptors.push((name.clone(), desc.with_mip_levels(s.ilog2() + 1)));
        }
        for name in ["irradiance", "reflection", "brdf"] {
            descriptors.push((name.to_owned(), ImageDesc::rgba16_float(1, 1)));
        }
        Ok(descriptors)
    }

    pub fn upload(
        &mut self,
        renderer: &mut SceneRenderer,
        package: &AssetPackage,
    ) -> PipelineResult<()> {
        let images = self.images()?;
        // All images stay resident. The single outstanding transfer needs
        // staging space for the largest mip chain in each execution slot.
        let descriptors: Vec<_> = images.iter().map(|(_, desc)| *desc).collect();
        if renderer
            .replace_asset_reservations("character", &[], &descriptors, &[])?
            .is_pending()
        {
            return Err("unexpected presentation during headless asset preparation".into());
        }
        for (name, desc) in images {
            let data = match name.as_str() {
                "irradiance" => pixel([std::f32::consts::PI; 3]),
                "reflection" => pixel([1.; 3]),
                "brdf" => pixel([1., 0., 0.]),
                _ => bytes(
                    package,
                    &format!("{name}.rgba"),
                    desc.byte_len().ok_or("invalid texture")?,
                )?,
            };
            let (id, owner) = renderer.upload_texture("character", desc, &data)?;
            renderer
                .runtime()
                .wait_for_frame(id, WAIT)?
                .ok_or("texture upload timeout")?;
            self.textures.insert(name, owner);
        }
        self.bind_textures()?;
        self.materials.collect_gpu(renderer.runtime())?;
        renderer.prepare_assets(self.assets())?;
        Ok(())
    }

    fn bind_textures(&mut self) -> PipelineResult<()> {
        for ((name, kind), [part, special]) in parts().zip(&self.parts) {
            let specialized = special.material;
            let surface = if matches!(kind, Surface::Eye(_)) {
                "eye"
            } else {
                name
            };
            let texture = |name: &str| -> PipelineResult<MaterialTexture> {
                Ok(self
                    .textures
                    .get(name)
                    .ok_or("missing surface map")?
                    .snapshot()
                    .clone()
                    .into())
            };
            let base = texture(surface)?;
            if matches!(kind, Surface::Hair) {
                self.materials.bind_pbr(part.material, &[("base", base)])?;
            } else {
                self.materials.bind_pbr(
                    part.material,
                    &[
                        ("base", base),
                        ("normal", texture(&format!("{surface}-normal"))?),
                    ],
                )?;
            }
            let map = |name: &str| texture(name).map(Some);
            let geometry = &self.manifest.meshes[name];
            match kind {
                Surface::Skin => self.materials.update_skin(
                    specialized,
                    SkinParams {
                        albedo: map(name)?,
                        normal_curvature: map(&format!("{name}-normal"))?,
                        diffusion_lut: map("diffusion")?,
                        transmission_specular: map(&format!("{name}-deep"))?,
                        metres_per_uv: geometry.metres_per_uv,
                        ..SkinParams::default()
                    },
                )?,
                Surface::Eye(contact) => self.materials.update_eye(
                    specialized,
                    EyeParams {
                        sclera: map("sclera")?,
                        normal: map("eye-normal")?,
                        iris: map("iris")?,
                        contact: map(contact)?,
                        center: geometry.pivot,
                        metres_per_uv: geometry.metres_per_uv,
                        ..EyeParams::default()
                    },
                )?,
                Surface::Hair => {
                    self.materials
                        .bind_pbr(specialized, &[("base", texture(name)?)])?;
                }
            }
        }
        Ok(())
    }

    pub fn environment(&self, strength: f32) -> EnvironmentMaps {
        let map = |name: &str| self.textures[name].snapshot().clone();
        EnvironmentMaps {
            irradiance: map("irradiance"),
            reflection: map("reflection"),
            brdf_lut: map("brdf"),
            nits_per_unit: strength * CHARCOAL,
            max_prefilter_lod: 0,
            yaw_radians: 0.,
        }
    }

    pub fn instance_buffer(&self) -> [RenderObject; MAX_DRAWS] {
        [self.parts[0][0]; MAX_DRAWS]
    }

    pub fn pose<'a>(
        &self,
        shot: &Shot,
        out: &'a mut [RenderObject; MAX_DRAWS],
    ) -> PipelineResult<&'a [RenderObject]> {
        if !(1..=MAX_HEADS).contains(&shot.heads) {
            return Err("expected one to three heads".into());
        }
        let (rig, pairs) = match shot.model {
            Model::Ira => (&IRA[..], &self.parts[..IRA.len()]),
            Model::Lee => (&LEE[..], &self.parts[IRA.len()..]),
        };
        let mut count = 0;
        for i in 0..shot.heads {
            let translation = Vec3::X * (i as f32 - (shot.heads - 1) as f32 * 0.5) * 0.27;
            for (&(name, kind), pair) in rig.iter().zip(pairs) {
                let special = match kind {
                    Surface::Hair => !shot.masked,
                    _ => shot.variant != Variant::Pbr,
                };
                let mut part = pair[usize::from(special)];
                let mut transform =
                    LocalTransform::new(translation, Rotation3::IDENTITY, Vec3::ONE);
                part.surface.character = shot.controls(kind);
                if let Surface::Eye(_) = kind {
                    let pivot = Vec3::from(self.manifest.meshes[name].pivot);
                    let rotation = eye_rotation(pivot + translation, shot.fixation, shot.gaze)?;
                    // Translate back from the rotated pivot to keep the socket fixed.
                    transform.translation += pivot - rotation.rotate_vector(pivot);
                    transform.rotation = rotation;
                    part.surface.character = part
                        .surface
                        .character
                        .with_eye(shot.pupil, rotation.into())?;
                }
                part.transform = render_transform(transform)?;
                out[count] = part;
                count += 1;
            }
        }
        Ok(&out[..count])
    }
}

impl Shot {
    fn controls(&self, kind: Surface) -> CharacterControls {
        let mut settings = CharacterControls::default();
        settings.diffusion = match kind {
            Surface::Eye(_) => self.sclera_diffusion,
            Surface::Skin => self.diffusion,
            Surface::Hair => false,
        };
        settings.transmission = self.transmission;
        settings.dual_lobe = self.dual_lobe;
        settings.refraction = self.variant == Variant::Extended && self.refraction;
        settings.eyelid_contact = self.variant == Variant::Extended && self.contact;
        settings
    }
}

fn eye_rotation(
    socket: Vec3,
    fixation: Option<[f32; 3]>,
    gaze: [f32; 2],
) -> PipelineResult<Rotation3> {
    let [yaw, pitch] = if let Some(point) = fixation {
        let relative = Vec3::from(point) - socket;
        if relative.z() <= 0. {
            return Err("fixation must be in front of the face".into());
        }
        [
            relative.x().atan2(relative.z()),
            relative.y().atan2(relative.x().hypot(relative.z())),
        ]
    } else {
        gaze.map(f32::to_radians)
    };
    let yaw = Rotation3::from_axis_angle(Vec3::Y, yaw.clamp(-0.55, 0.55))?;
    let pitch = Rotation3::from_axis_angle(Vec3::X, -pitch.clamp(-0.35, 0.35))?;
    Ok(yaw.compose(pitch))
}

fn pixel(rgb: [f32; 3]) -> Vec<u8> {
    [rgb[0], rgb[1], rgb[2], 1.]
        .into_iter()
        .flat_map(|x| half::f16::from_f32(x).to_le_bytes())
        .collect()
}

fn paint(surface: Surface, name: &str, blend: bool) -> ir::MaterialGraph {
    let color = ir::texture("base");
    let p = ir::Material::dielectric().base_color(color.clone());
    match surface {
        Surface::Eye(_) | Surface::Skin => {
            let (scale, roughness) = if matches!(surface, Surface::Skin) {
                (1., 0.51)
            } else {
                (0.05, 0.16)
            };
            p.roughness(roughness)
                .normal(ir::NormalMap {
                    scale: ir::Factor::Value(scale),
                    ..ir::texture("normal").into()
                })
                .into()
        }
        Surface::Hair => p.roughness(0.75).with_coverage(ir::Coverage {
            mode: if blend {
                AlphaMode::Blend
            } else {
                AlphaMode::Mask
            },
            opacity: color.channel(ir::Channel::A),
            cutoff: if name == "brows" { 0.38 } else { 0.415 },
            double_sided: true,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_and_sclera_diffusion_can_be_isolated() -> PipelineResult<()> {
        let mut shot: Shot = serde_json::from_str(
            r#"{"name":"front","model":"ira","eye":[0,0,1],"target":[0,0,0],"fov":0.5,"light":[0,0,1]}"#,
        )?;
        let eye = Surface::Eye("contactL");
        assert!(shot.controls(eye).diffusion && shot.controls(Surface::Skin).diffusion);
        shot.diffusion = false;
        assert!(shot.controls(eye).diffusion && !shot.controls(Surface::Skin).diffusion);
        shot.diffusion = true;
        shot.sclera_diffusion = false;
        assert!(!shot.controls(eye).diffusion && shot.controls(Surface::Skin).diffusion);
        Ok(())
    }

    #[test]
    fn eyes_converge_on_a_world_target_at_different_angles() -> PipelineResult<()> {
        let target = Vec3::new(0.02, 0.06, 0.5);
        for socket in [Vec3::X * -0.033, Vec3::X * 0.033] {
            let rotation = eye_rotation(socket, Some(target.to_array()), [0.; 2])?;
            let facing = rotation.rotate_vector(Vec3::Z);
            assert!(facing.distance_squared((target - socket).normalize_or_zero()) < 1e-12);
        }
        assert!(eye_rotation(Vec3::ZERO, Some([0., 0., -1.]), [0.; 2]).is_err());
        Ok(())
    }
}
