//! Character surfaces use the standard four maps and 64-byte material slot.
//! The first two flag words stay opaque and single-sided for the shadow pass.
use super::{
    AlphaMode, GraphError, MaterialHandle, MaterialMode, MaterialTexture, MaterialTextures,
    Materials, PbrMaterial, PbrSource,
};

/// Skin inputs in model metres. Normal RGB stores a tangent-space direction,
/// alpha stores sqrt(clamp(curvature / 500 m^-1)). Transmission RGB is sRGB,
/// its linear alpha is normal-incidence reflectance. The diffusion LUT stores
/// integrated directional and shadow responses in the upper and lower halves.
#[derive(Clone, Debug)]
pub struct SkinParams {
    pub albedo: Option<MaterialTexture>,
    pub normal_curvature: Option<MaterialTexture>,
    pub diffusion_lut: Option<MaterialTexture>,
    pub transmission_specular: Option<MaterialTexture>,
    pub tint: [f32; 3],
    pub metres_per_uv: f32,
    pub diffusion_radius: f32,
    pub transmission_radius: f32,
    pub transmission_gain: f32,
    pub normal_strength: f32,
    pub roughness: [f32; 2],
    pub second_lobe_weight: f32,
    pub reflectance: f32,
}

impl Default for SkinParams {
    fn default() -> Self {
        Self {
            albedo: None,
            normal_curvature: None,
            diffusion_lut: None,
            transmission_specular: None,
            tint: [1.; 3],
            metres_per_uv: 0.45,
            diffusion_radius: 0.0027,
            transmission_radius: 0.006,
            transmission_gain: 0.25,
            normal_strength: 1.,
            roughness: [0.58, 0.29],
            second_lobe_weight: 0.08,
            reflectance: 0.05,
        }
    }
}

/// Opaque corneal interface over a separate sclera and iris.
/// The optional contact map is a front projection of the lids in head space.
/// Supply the socket centre and projection width in unscaled model metres.
#[derive(Clone, Debug)]
pub struct EyeParams {
    pub sclera: Option<MaterialTexture>,
    pub normal: Option<MaterialTexture>,
    pub contact: Option<MaterialTexture>,
    pub iris: Option<MaterialTexture>,
    pub center: [f32; 3],
    pub contact_width: f32,
    pub iris_source_radius: f32,
    pub iris_radius: f32,
    pub iris_depth: f32,
    pub metres_per_uv: f32,
    pub cornea_ior: f32,
    pub roughness: f32,
    pub sclera_roughness: f32,
    pub limbus: f32,
}

impl Default for EyeParams {
    fn default() -> Self {
        Self {
            sclera: None,
            normal: None,
            contact: None,
            iris: None,
            center: [0.; 3],
            contact_width: 0.035,
            iris_source_radius: 0.455,
            iris_radius: 0.23,
            iris_depth: 0.0022,
            metres_per_uv: 0.043,
            cornea_ior: 1.376,
            roughness: 0.101,
            sclera_roughness: 0.24,
            limbus: 0.24,
        }
    }
}

/// Per-draw adjustments. Change these alongside an object's transform without
/// editing a shared material or uploading another texture or uniform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterControls {
    /// Filter shadows and scatter light in this draw's skin or sclera.
    pub diffusion: bool,
    pub transmission: bool,
    pub dual_lobe: bool,
    pub refraction: bool,
    pub eyelid_contact: bool,
    pupil: f32,
    eye_rotation: [f32; 4],
}
impl Default for CharacterControls {
    fn default() -> Self {
        Self {
            diffusion: true,
            transmission: true,
            dual_lobe: true,
            refraction: true,
            eyelid_contact: true,
            pupil: 0.5,
            eye_rotation: [0., 0., 0., 1.],
        }
    }
}
impl CharacterControls {
    /// Set dilation and the eye's additional rotation relative to the head.
    /// Provide the same rotation used about the socket in the model transform,
    /// as an XYZW quaternion. This keeps contact shading attached to the lids.
    pub fn with_eye(mut self, pupil: f32, rotation: [f32; 4]) -> Result<Self, GraphError> {
        let length = rotation.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !(0.0..=0.9).contains(&pupil) || !length.is_finite() || length < 1e-6 {
            return Err(invalid());
        }
        self.pupil = pupil;
        self.eye_rotation = rotation.map(|x| x / length);
        Ok(self)
    }
    pub(crate) fn words(self, first: u32) -> [u32; 8] {
        let mask = u32::from(self.diffusion)
            | u32::from(self.transmission) << 1
            | u32::from(self.dual_lobe) << 2
            | u32::from(self.refraction) << 3
            | u32::from(self.eyelid_contact) << 4;
        let [x, y, z, w] = self.eye_rotation.map(f32::to_bits);
        [first, mask, self.pupil.to_bits(), 0, x, y, z, w]
    }
}

fn invalid() -> GraphError {
    GraphError::invalid_input("invalid skin or eye parameters")
}
fn valid_unit(value: f32) -> bool {
    (0.0..=1.).contains(&value)
}
fn valid_scale(value: f32) -> bool {
    (1e-5..=1e4).contains(&value)
}
fn valid_roughness(value: f32) -> bool {
    (0.045..=1.).contains(&value)
}

impl PbrMaterial {
    fn character_surface(
        factors: [f32; 12],
        kind: u32,
        maps: MaterialTextures<Option<MaterialTexture>>,
    ) -> Result<Self, GraphError> {
        let present = u32::from(maps.base_color.is_some())
            | u32::from(maps.normal.is_some()) << 1
            | u32::from(maps.orm.is_some()) << 2
            | u32::from(maps.emissive.is_some()) << 3;
        let mut bytes = [0; crate::passes::pbr::MATERIAL_BYTES];
        for (destination, value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(
            factors
                .map(f32::to_bits)
                .into_iter()
                .chain([0, 0, kind, present]),
        ) {
            *destination = value.to_le_bytes();
        }
        let mut surface = Self::from_source(
            PbrSource::Inline(bytes),
            MaterialMode::Standard(AlphaMode::Opaque),
            maps,
            Default::default(),
        )?;
        surface.character = true;
        Ok(surface)
    }
}

impl SkinParams {
    fn material(self) -> Result<PbrMaterial, GraphError> {
        let [r, g, b] = self.tint;
        let [wide, tight] = self.roughness;
        if !self.tint.into_iter().all(valid_unit)
            || !valid_scale(self.metres_per_uv)
            || !(1e-5..=0.1).contains(&self.diffusion_radius)
            || !(1e-5..=0.1).contains(&self.transmission_radius)
            || !(0.0..=10.).contains(&self.transmission_gain)
            || !(0.0..=4.).contains(&self.normal_strength)
            || !self.roughness.into_iter().all(valid_roughness)
            || !valid_unit(self.second_lobe_weight)
            || !valid_unit(self.reflectance)
        {
            return Err(invalid());
        }
        PbrMaterial::character_surface(
            [
                r,
                g,
                b,
                self.metres_per_uv,
                self.diffusion_radius,
                self.transmission_radius,
                self.transmission_gain,
                self.normal_strength,
                wide,
                tight,
                self.second_lobe_weight,
                self.reflectance,
            ],
            1,
            MaterialTextures {
                base_color: self.albedo,
                normal: self.normal_curvature,
                orm: self.diffusion_lut,
                emissive: self.transmission_specular,
            },
        )
    }
}
impl EyeParams {
    fn material(self) -> Result<PbrMaterial, GraphError> {
        let [x, y, z] = self.center;
        if !self.center.into_iter().all(f32::is_finite)
            || !valid_scale(self.contact_width)
            || !valid_scale(self.metres_per_uv)
            || !(0.01..=0.5).contains(&self.iris_source_radius)
            || !(0.01..=0.5).contains(&self.iris_radius)
            || !(0.0..=0.02).contains(&self.iris_depth)
            || !(1.0..=2.5).contains(&self.cornea_ior)
            || !valid_roughness(self.roughness)
            || !valid_roughness(self.sclera_roughness)
            || !valid_unit(self.limbus)
        {
            return Err(invalid());
        }
        PbrMaterial::character_surface(
            [
                x,
                y,
                z,
                self.contact_width,
                self.iris_source_radius,
                self.iris_radius,
                self.iris_depth,
                self.metres_per_uv,
                self.cornea_ior,
                self.roughness,
                self.sclera_roughness,
                self.limbus,
            ],
            2,
            MaterialTextures {
                base_color: self.sclera,
                normal: self.normal,
                orm: self.contact,
                emissive: self.iris,
            },
        )
    }
}

impl Materials {
    pub fn create_skin(&mut self, params: SkinParams) -> Result<MaterialHandle, GraphError> {
        Ok(self.create_resident_pbr(params.material()?))
    }
    pub fn update_skin(
        &mut self,
        handle: MaterialHandle,
        params: SkinParams,
    ) -> Result<(), GraphError> {
        self.update_resident_pbr(handle, params.material()?)
    }
    pub fn create_eye(&mut self, params: EyeParams) -> Result<MaterialHandle, GraphError> {
        Ok(self.create_resident_pbr(params.material()?))
    }
    pub fn update_eye(
        &mut self,
        handle: MaterialHandle,
        params: EyeParams,
    ) -> Result<(), GraphError> {
        self.update_resident_pbr(handle, params.material()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::MaterialInstance;

    #[test]
    fn failed_material_updates_preserve_registered_surface() {
        let mut materials = Materials::default();
        let head = materials.create_skin(SkinParams::default()).unwrap();
        let eye = materials.create_eye(EyeParams::default()).unwrap();
        let original = materials.snapshot(head).unwrap();
        let revision = materials.revision(head).unwrap();
        for invalid in [
            SkinParams {
                diffusion_radius: 0.,
                ..Default::default()
            },
            SkinParams {
                metres_per_uv: f32::INFINITY,
                ..Default::default()
            },
            SkinParams {
                roughness: [0.5, f32::NAN],
                ..Default::default()
            },
        ] {
            assert!(materials.update_skin(head, invalid).is_err());
        }
        assert_eq!(materials.revision(head).unwrap(), revision);
        assert!(std::sync::Arc::ptr_eq(
            &original,
            &materials.snapshot(head).unwrap()
        ));
        for invalid in [
            EyeParams {
                cornea_ior: 0.5,
                ..Default::default()
            },
            EyeParams {
                center: [0., f32::NAN, 0.],
                ..Default::default()
            },
            EyeParams {
                iris_radius: 0.,
                ..Default::default()
            },
        ] {
            assert!(materials.update_eye(eye, invalid).is_err());
        }
        let copy = materials.duplicate(head).unwrap();
        materials
            .update_skin(
                head,
                SkinParams {
                    tint: [0.5, 0.6, 0.7],
                    ..Default::default()
                },
            )
            .unwrap();
        assert_ne!(materials.revision(head).unwrap(), revision);
        assert!(std::sync::Arc::ptr_eq(
            &original,
            &materials.snapshot(copy).unwrap()
        ));
        assert!(matches!(materials.get(copy).unwrap(), MaterialInstance::Pbr(m) if m.character));
        materials.remove(eye).unwrap();
        assert!(materials.update_eye(eye, EyeParams::default()).is_err());
    }

    #[test]
    fn character_uniform_keeps_shadow_flags_and_packed_optics_distinct() {
        let skin = SkinParams::default();
        let eye = EyeParams::default();
        for (material, kind, property) in [
            (skin.clone().material().unwrap(), 1, skin.diffusion_radius),
            (eye.clone().material().unwrap(), 2, eye.iris_source_radius),
        ] {
            assert_eq!(material.mode.alpha(), AlphaMode::Opaque);
            let PbrSource::Inline(bytes) = material.source else {
                panic!()
            };
            let words = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&w| u32::from_le_bytes(w))
                .collect::<Vec<_>>();
            assert_eq!(words.len(), 16);
            assert_eq!(&words[12..], &[0, 0, kind, 0]);
            assert_eq!(f32::from_bits(words[4]), property);
        }
    }

    #[test]
    fn draw_overrides_normalize_eye_rotation_and_leave_other_instances_alone() {
        let first = CharacterControls::default();
        for invalid in [-0.01, 0.91, f32::NAN] {
            assert!(first.with_eye(invalid, [0., 0., 0., 1.]).is_err());
        }
        for invalid in [[0.; 4], [0., 0., f32::NAN, 1.], [f32::INFINITY; 4]] {
            assert!(first.with_eye(0.3, invalid).is_err());
        }
        let mut second = first.with_eye(0.3, [0., 2., 0., 2.]).unwrap();
        second.eyelid_contact = false;
        let data = second.words(19);
        assert_eq!(&data[..4], &[19, 15, 0.3_f32.to_bits(), 0]);
        assert!((f32::from_bits(data[5]) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert_eq!(data[5], data[7]);
        assert_eq!(&first.words(3)[..4], &[3, 31, 0.5_f32.to_bits(), 0]);
    }
}
