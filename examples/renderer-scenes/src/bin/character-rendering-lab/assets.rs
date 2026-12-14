use super::{Model, PipelineResult, Shot, Variant, WAIT};
use glam::{Mat4, Quat, Vec3};
use sashiko_asset::AssetPackage;
use sashiko_renderer::{
    core::{graph::ImageDesc, runtime::ManagedImage},
    material::{
        AlphaMode, CharacterControls, EyeParams, MaterialTexture, Materials, PbrParams, SkinParams,
    },
    mesh::{MeshCapacity, MeshData, Meshes},
    pbr::{PbrVertex, Transform},
    pipeline::{AssetPreparation, EnvironmentMaps, RenderObject, SceneAssets, SceneRenderer},
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::Read;

const PARTS: [&str; 6] = ["ira", "eyeL", "eyeR", "brows", "lashes", "lee"];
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
        Ok(MeshData::pbr(&vertices, &indices)?)
    }
}

pub struct Studio {
    pub meshes: Meshes,
    pub materials: Materials,
    pub parts: Vec<RenderObject>,
    pub manifest: Manifest,
    pub textures: BTreeMap<String, ManagedImage>,
}

impl Studio {
    pub fn load(package: &AssetPackage) -> PipelineResult<Self> {
        let manifest: Manifest = serde_json::from_reader(package.open_file("heads.json")?)?;
        if manifest.version != 1 || manifest.shots.is_empty() || manifest.maps.len() > 32 {
            return Err("unsupported character package".into());
        }
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: PARTS.len(),
            retired_mesh_versions: 1,
        })?;
        let mut materials = Materials::default();
        let mut parts = Vec::new();
        for name in PARTS {
            let geometry = manifest.meshes.get(name).ok_or("missing head mesh")?;
            let handle = meshes.create(geometry.load(package, name)?)?;
            let mat = materials.create_pbr(paint(name))?;
            parts.push(RenderObject::new(handle, mat));
        }
        for (index, name) in PARTS.into_iter().enumerate() {
            let mut object = parts[index];
            object.material = match name {
                "ira" | "lee" => materials.create_skin(SkinParams::default())?,
                "eyeL" | "eyeR" => materials.create_eye(EyeParams::default())?,
                _ => {
                    let mut hair = paint(name);
                    hair.factors.alpha_mode = AlphaMode::Blend;
                    object.casts_shadow = false;
                    materials.create_pbr(hair)?
                }
            };
            parts.push(object);
        }
        Ok(Self {
            meshes,
            materials,
            parts,
            manifest,
            textures: BTreeMap::new(),
        })
    }

    pub fn assets(&mut self) -> SceneAssets<'_> {
        let mut assets = SceneAssets::new(&mut self.meshes, &mut self.materials, &self.parts);
        assets.reserve_pbr_instances(10);
        assets
    }

    pub fn images(&self) -> PipelineResult<Vec<(String, ImageDesc)>> {
        let mut descriptors = Vec::new();
        for (name, map) in &self.manifest.maps {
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
        images: Vec<(String, ImageDesc)>,
    ) -> PipelineResult<()> {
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
        for (index, name) in PARTS.into_iter().enumerate() {
            let part = self.parts[index];
            let specialized = self.parts[index + PARTS.len()].material;
            let mut params = paint(name);
            let surface = match name {
                "eyeL" | "eyeR" => "eye",
                _ => name,
            };
            let map = |name: &str| -> PipelineResult<Option<MaterialTexture>> {
                Ok(Some(
                    self.textures
                        .get(name)
                        .ok_or("missing surface map")?
                        .snapshot()
                        .clone()
                        .into(),
                ))
            };
            params.textures.base_color = map(surface)?;
            if !matches!(name, "lashes" | "brows") {
                params.textures.normal = map(&format!("{surface}-normal"))?;
            }
            self.materials.update_pbr(part.material, params)?;
            let geometry = &self.manifest.meshes[name];
            match name {
                "ira" | "lee" => self.materials.update_skin(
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
                "eyeL" | "eyeR" => self.materials.update_eye(
                    specialized,
                    EyeParams {
                        sclera: map("sclera")?,
                        normal: map("eye-normal")?,
                        iris: map("iris")?,
                        contact: map(if name == "eyeL" {
                            "contactL"
                        } else {
                            "contactR"
                        })?,
                        center: geometry.pivot,
                        metres_per_uv: geometry.metres_per_uv,
                        ..EyeParams::default()
                    },
                )?,
                _ => {
                    let mut hair = paint(name);
                    hair.factors.alpha_mode = AlphaMode::Blend;
                    hair.textures.base_color = map(name)?;
                    self.materials.update_pbr(specialized, hair)?;
                }
            }
        }
        self.materials.collect_gpu(renderer.runtime())?;
        renderer.prepare_assets(self.assets())?;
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

    pub fn pose<'a>(
        &self,
        shot: &Shot,
        out: &'a mut [RenderObject; 15],
    ) -> PipelineResult<&'a [RenderObject]> {
        if !(1..=3).contains(&shot.heads) {
            return Err("expected one to three heads".into());
        }
        let parts = match shot.model {
            Model::Ira => 0..5,
            Model::Lee => 5..6,
        };
        let offset = if shot.variant == Variant::Pbr {
            0
        } else {
            PARTS.len()
        };
        let mut settings = CharacterControls::default();
        settings.diffusion = shot.diffusion;
        settings.transmission = shot.transmission;
        settings.dual_lobe = shot.dual_lobe;
        settings.refraction = shot.variant == Variant::Extended && shot.refraction;
        settings.eyelid_contact = shot.variant == Variant::Extended && shot.contact;
        let mut count = 0;
        for i in 0..shot.heads {
            let translation = Vec3::X * (i as f32 - (shot.heads - 1) as f32 * 0.5) * 0.27;
            for index in parts.clone() {
                let selected = if matches!(index, 3 | 4) {
                    if shot.masked { 0 } else { PARTS.len() }
                } else {
                    offset
                };
                let mut part = self.parts[selected + index];
                let mut transform = Mat4::from_translation(translation);
                part.character = settings;
                if matches!(index, 1 | 2) {
                    let pivot = Vec3::from(self.manifest.meshes[PARTS[index]].pivot);
                    let angle = if let Some(point) = shot.fixation {
                        let relative = Vec3::from(point) - pivot - translation;
                        if relative.z <= 0. {
                            return Err("fixation must be in front of the face".into());
                        }
                        [
                            relative.x.atan2(relative.z),
                            relative.y.atan2(relative.x.hypot(relative.z)),
                        ]
                    } else {
                        shot.gaze.map(f32::to_radians)
                    };
                    let rotation = Quat::from_rotation_y(angle[0].clamp(-0.55, 0.55))
                        * Quat::from_rotation_x(-angle[1].clamp(-0.35, 0.35));
                    transform *= Mat4::from_translation(pivot)
                        * Mat4::from_quat(rotation)
                        * Mat4::from_translation(-pivot);
                    part.character = settings.with_eye(shot.pupil, rotation.to_array())?;
                }
                part.transform =
                    Transform::new(std::array::from_fn(|i| transform.row(i).to_array()))?;
                out[count] = part;
                count += 1;
            }
        }
        Ok(&out[..count])
    }
}

fn pixel(rgb: [f32; 3]) -> Vec<u8> {
    [rgb[0], rgb[1], rgb[2], 1.]
        .into_iter()
        .flat_map(|x| half::f16::from_f32(x).to_le_bytes())
        .collect()
}

fn paint(name: &str) -> PbrParams {
    let mut p = PbrParams::default();
    p.factors.roughness = match name {
        "eyeL" | "eyeR" => {
            p.factors.normal_scale = 0.05;
            0.16
        }
        "brows" | "lashes" => {
            p.factors.alpha_mode = AlphaMode::Mask;
            p.factors.alpha_cutoff = if name == "brows" { 0.38 } else { 0.415 };
            p.factors.double_sided = true;
            0.75
        }
        _ => 0.51,
    };
    p
}
