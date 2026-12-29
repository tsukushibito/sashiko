use sashiko_renderer::{
    PipelineResult,
    camera::Camera,
    core::{
        capacity::{GraphRequirements, Preparation, ResourceClass, WorkingSet},
        graph::{GraphError, GraphPool, ImageDesc},
        runtime::{FrameId, ManagedImage, Runtime},
    },
    instance::MaterialTable,
};
use std::sync::Arc;

/// A linear RGBA8 control image. Clones share ownership of the registration.
/// UV0 repeats. R scales paper distortion and contour tremor, G controls
/// granulation, B moves from dry to wet and A changes pigment density.
/// [128; 4] leaves the material unchanged.
#[derive(Clone)]
pub struct ControlMap(Arc<ManagedImage>);

const UPLOAD: &str = "watercolor control upload";
impl ControlMap {
    /// Reserve one persistent control image and its one-time staging graph.
    pub fn reserve_upload(p: &mut Preparation, [w, h]: [u32; 2]) -> Result<(), GraphError> {
        let bytes = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .filter(|n| *n != 0)
            .ok_or_else(|| GraphError::invalid_input("invalid watercolor map extent"))?;
        p.add_requirements(
            GraphRequirements {
                resources: 1,
                passes: 1,
                accesses: 1,
                upload_bytes: bytes,
                name_bytes: UPLOAD.len() * 2,
                ..GraphRequirements::default()
            },
            WorkingSet {
                resources: &[ResourceClass::Image {
                    desc: ImageDesc::rgba8(w, h),
                    count: 1,
                }],
                ..Default::default()
            },
        )
    }

    /// Upload raw, tightly packed RGBA control bytes. Retire the returned
    /// submission through the runtime just like a mesh upload.
    pub fn upload(
        rt: &mut Runtime,
        pool: &mut GraphPool,
        [w, h]: [u32; 2],
        rgba: &[u8],
    ) -> PipelineResult<(FrameId, Self)> {
        let (id, image) = rt.upload_texture(pool, UPLOAD, ImageDesc::rgba8(w, h), rgba)?;
        Ok((id, Self::new(image)?))
    }

    /// Retain the uploaded image for as long as any material references it.
    pub fn new(image: ManagedImage) -> Result<Self, GraphError> {
        let desc = image.snapshot().desc();
        if desc != ImageDesc::rgba8(desc.width, desc.height) {
            return Err(GraphError::invalid_input(
                "watercolor control requires a single linear RGBA8 image with one mip",
            ));
        }
        Ok(Self(Arc::new(image)))
    }
    pub(crate) fn image(&self) -> &ManagedImage {
        &self.0
    }
}

/// The opaque watercolor binding for a shared material slot. `Instance::tint`
/// multiplies RGB only. Replace a material through the table to change it.
#[derive(Clone)]
pub struct WatercolorMaterial {
    /// Undiluted pigment reflectance, 0..=1 per channel.
    pub pigment: [f32; 3],
    /// Relative pigment concentration, 0..=2.
    pub density: f32,
    /// Lift toward paper white on lit faces, 0..=1.
    pub dilution: f32,
    /// Fraction of the lit hemisphere affected by the highlight, (0, 1].
    pub dilution_area: f32,
    /// Pigment shift toward the light color, 0..=1.
    pub cangiante: f32,
    /// Relative strength of pigment variation attached to the surface, 0..=2.
    pub turbulence: f32,
    /// Local wet-in-wet diffusion mask, 0..=1. Zero keeps edges dry.
    pub wetness: f32,
    /// Relative strength of displacement by paper fibres, 0..=2.
    pub distortion: f32,
    /// Relative strength of pigment settling, 0..=2.
    pub granulation: f32,
    pub control: Option<ControlMap>,
}

impl WatercolorMaterial {
    pub fn new(pigment: [f32; 3]) -> Self {
        Self {
            pigment,
            density: 1.,
            dilution: 0.50,
            dilution_area: 0.78,
            cangiante: 0.12,
            turbulence: 1.,
            wetness: 0.24,
            distortion: 1.,
            granulation: 1.,
            control: None,
        }
    }

    pub(crate) fn check(&self) -> Result<(), GraphError> {
        if self.dilution_area > 0.
            && self.dilution_area <= 1.
            && unit(self.pigment)
            && unit([self.dilution, self.cangiante, self.wetness])
            && gains([
                self.density,
                self.turbulence,
                self.distortion,
                self.granulation,
            ])
        {
            Ok(())
        } else {
            Err(GraphError::invalid_input(
                "invalid watercolor pigment or material control",
            ))
        }
    }
}

pub type WatercolorMaterials = MaterialTable<WatercolorMaterial>;

/// A directional light and its square orthographic shadow camera. The shadow
/// volume is fixed in world space for stable strokes during camera motion.
#[derive(Clone, Copy, Debug)]
pub struct WatercolorLight {
    /// Direction from the surface to the source, any finite nonzero length.
    pub direction: [f32; 3],
    /// Highlight hue in linear RGB, 0..=1.
    pub color: [f32; 3],
    /// Shadow hue in linear RGB, 0..=1.
    pub shade: [f32; 3],
    pub center: [f32; 3],
    /// Half-width and half-depth of the shadow volume in world units.
    pub radius: f32,
}
impl Default for WatercolorLight {
    fn default() -> Self {
        Self {
            direction: [-0.5, 0.8, 0.4],
            color: [1., 0.85, 0.54],
            shade: [0.22, 0.27, 0.60],
            center: [0.; 3],
            radius: 5.,
        }
    }
}

/// Select a diagnostic in the same linear output as the final painting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum WatercolorView {
    #[default]
    Painting,
    Wash,
    Controls,
    Depth,
    Bleed,
    Edges,
    Paper,
    Shadows,
}

/// Per-camera controls. Effect gains are 0..=2, with one the nominal strength.
/// Zero turns an effect off. These can change after preparation.
#[derive(Clone, Copy, Debug)]
pub struct WatercolorSettings {
    pub view: WatercolorView,
    /// Paper reflectance and the clear color, 0..=1 per channel.
    pub paper: [f32; 3],
    pub shadows: f32,
    pub cangiante: f32,
    pub dilution: f32,
    pub turbulence: f32,
    pub tremor: f32,
    pub bleeding: f32,
    pub edge_darkening: f32,
    pub distortion: f32,
    pub granulation: f32,
    pub roughness: f32,
    /// Size of the paper pattern in display pixels relative to normal (0.25..=4).
    pub paper_scale: f32,
    /// Distances within this many world units count as the same surface (>= 0).
    pub depth_threshold: f32,
}
impl Default for WatercolorSettings {
    fn default() -> Self {
        Self {
            view: WatercolorView::Painting,
            paper: [0.99, 0.976, 0.938],
            shadows: 1.,
            cangiante: 1.,
            dilution: 1.,
            turbulence: 1.,
            tremor: 1.,
            bleeding: 1.,
            edge_darkening: 1.,
            distortion: 1.,
            granulation: 1.,
            roughness: 1.,
            paper_scale: 1.,
            depth_threshold: 0.025,
        }
    }
}

/// Finite, unshadowed source. Radius is measured in world units. Color is
/// linear Rec.709 (0..=1); intensity is an artistic gain (0..=16).
#[derive(Clone, Copy, Debug)]
pub struct WatercolorPointLight {
    pub position: [f32; 3],
    pub radius: f32,
    pub color: [f32; 3],
    pub intensity: f32,
}

/// A single curve over the maximum linear light component. It
/// preserves chromaticity. The material is applied afterwards.
#[derive(Clone, Copy, Debug)]
pub enum LightCurve {
    Highlight { knee: f32 },
}

/// Validated per-view lights. Selection and culling belong to the caller.
/// Use the default (empty) set for the original directional wash.
#[derive(Clone, Copy, Debug)]
pub struct WatercolorPointLights {
    pub(crate) rows: [[f32; 4]; 2 * Self::CAPACITY],
}
impl Default for WatercolorPointLights {
    fn default() -> Self {
        Self {
            rows: [[0.; 4]; 2 * Self::CAPACITY],
        }
    }
}
impl WatercolorPointLights {
    pub const CAPACITY: usize = 24;

    /// Create a new set without allocating. Out-of-range values and radii
    /// whose inverse square cannot be represented normally are rejected.
    pub fn new(points: &[WatercolorPointLight]) -> Result<Self, GraphError> {
        if points.len() > Self::CAPACITY {
            return Err(GraphError::invalid_input(
                "too many watercolor point lights",
            ));
        }
        let mut result = Self::default();
        for (dst, &p) in result.rows.as_chunks_mut::<2>().0.iter_mut().zip(points) {
            let inverse_square = (p.radius * p.radius).recip();
            if !p.position.into_iter().all(f32::is_finite)
                || p.radius <= 0.
                || !inverse_square.is_normal()
                || !(0.0..=16.0).contains(&p.intensity)
                || !unit(p.color)
            {
                return Err(GraphError::invalid_input("invalid watercolor point light"));
            }
            let [x, y, z] = p.position;
            let [r, g, b] = p.color.map(|v| v * p.intensity);
            dst[0] = [x, y, z, inverse_square];
            dst[1] = [r, g, b, 0.];
        }
        result.rows[1][3] = points.len() as f32;
        Ok(result)
    }

    /// Use a single linear-light wash. Set after selecting shadow sources.
    /// Source strengths use the same units and 0.1 world-unit emitter
    /// radius for all receivers. Set None to restore the wash.
    pub fn with_curve(mut self, curve: Option<LightCurve>, scale: f32) -> Result<Self, GraphError> {
        let key = match curve {
            None => 0.,
            Some(LightCurve::Highlight { knee }) if (0.0..1.).contains(&knee) && knee > 0. => knee,
            _ => return Err(GraphError::invalid_input("invalid light curve")),
        };
        if !(0.0001..=64.).contains(&scale) {
            return Err(GraphError::invalid_input("invalid light scale"));
        }
        self.rows[3][3] = key;
        self.rows[5][3] = if key == 0. { 0. } else { scale };
        Ok(self)
    }
    /// Independently compare the original finite-range attenuation and
    /// vary how strongly the already mapped local hue stains a stroke.
    /// Configure after with_curve. Both settings have no effect without it.
    pub fn with_local_response(
        mut self,
        original_range: bool,
        stain: f32,
    ) -> Result<Self, GraphError> {
        if !(0.0..=1.).contains(&stain) {
            return Err(GraphError::invalid_input("invalid local response"));
        }
        self.rows[7][3] = if original_range { 2. + stain } else { stain };
        Ok(self)
    }

    /// Set the inner radius of inverse-square sources and the extra
    /// ground-tint weight. The receiver supplies the support levels.
    /// The defaults are 0.1 world units and zero, respectively.
    pub fn with_emission(mut self, radius: f32, ground: f32) -> Result<Self, GraphError> {
        if !(0.01..=64.).contains(&radius) || !(0.0..=1.).contains(&ground) {
            return Err(GraphError::invalid_input("invalid light emitter"));
        }
        self.rows[9][3] = radius * radius;
        self.rows[11][3] = ground;
        Ok(self)
    }

    /// Limit pigment lift in a linear wash. The four unit weights control
    /// dark pigment retention, local chroma on receivers, orientation of
    /// ground fill and preservation of fine marks (instance tint alpha -2).
    /// Zero weights retain the original response.
    pub fn with_pigment_response(
        mut self,
        dark: f32,
        chroma: f32,
        oriented: f32,
        marks: f32,
    ) -> Result<Self, GraphError> {
        for (i, weight) in [dark, chroma, oriented, marks].into_iter().enumerate() {
            if !(0.0..=1.).contains(&weight) {
                return Err(GraphError::invalid_input("invalid pigment response"));
            }
            self.rows[13 + 2 * i][3] = weight;
        }
        Ok(self)
    }

    /// Map the product of linear reflectance and total irradiance once.
    /// Ambient values are linear RGB. The scale multiplies the directional
    /// light. Gray replaces non-emissive reflectance with 50% for inspection.
    /// Requires a light curve and the detailed wash.
    pub fn with_reflectance(
        mut self,
        ambient: [f32; 3],
        directional_scale: f32,
        gray: bool,
    ) -> Result<Self, GraphError> {
        if !unit(ambient) || !(0.0..=16.).contains(&directional_scale) || self.rows[3][3] == 0. {
            return Err(GraphError::invalid_input("invalid reflectance light"));
        }
        for (i, value) in ambient.into_iter().enumerate() {
            self.rows[21 + i * 2][3] = value;
        }
        self.rows[27][3] = directional_scale;
        self.rows[29][3] = if gray { 2. } else { 1. };
        Ok(self)
    }

    /// In the reflectance path, reduce chroma near the light shoulder
    /// and adapt dim areas to the supplied low-light white point.
    pub fn with_color_response(
        mut self,
        highlights: f32,
        low_light: f32,
        white: [f32; 3],
    ) -> Result<Self, GraphError> {
        if !unit([highlights, low_light]) || !unit(white) || white == [0.; 3] {
            return Err(GraphError::invalid_input("invalid color response"));
        }
        for (i, v) in [highlights, low_light, white[0], white[1], white[2]]
            .into_iter()
            .enumerate()
        {
            self.rows[31 + 2 * i][3] = v;
        }
        Ok(self)
    }

    /// Inspect unlit albedo or modulate only the shoulder of a painted
    /// reflectance wash with the material's dilution. Unit strength.
    pub fn with_wash_response(mut self, unlit: bool, dilution: f32) -> Result<Self, GraphError> {
        if !unit([dilution]) {
            return Err(GraphError::invalid_input("invalid dilution"));
        }
        self.rows[41][3] = if unlit { -1. } else { dilution };
        Ok(self)
    }

    /// Vary optical thickness on the mesh and expose the lit substrate
    /// at the peaks of the paper. Replaces the diagnostic wash response.
    /// RGB and strength have five bits each, veil has four. Zero restores the default.
    /// In the reflectance path tint alpha -4 retains a dense stroke and
    /// -5 retains a dense contact receiver. Use -3 for dry details.
    pub fn with_translucency(
        mut self,
        strength: f32,
        veil: f32,
        sheet: [f32; 3],
    ) -> Result<Self, GraphError> {
        if !unit(sheet) || !unit([strength, veil]) {
            return Err(GraphError::invalid_input("invalid substrate"));
        }
        let q = |v: f32| (31. * v).round() as u32;
        let [r, g, b] = sheet.map(q);
        let gain = (q(strength) << 4) | (15. * veil).round() as u32;
        self.rows[41][3] = if gain == 0 {
            0.
        } else {
            ((gain << 15) | (r << 10) | (g << 5) | b) as f32
        };
        Ok(self)
    }

    /// Keep highlight reserves and distant washes without an outer
    /// boundary. Suitable for use before a separate sheet finish.
    pub fn with_open_wash(mut self, darkness: f32) -> Result<Self, GraphError> {
        if !unit([darkness]) {
            return Err(GraphError::invalid_input("invalid open wash"));
        }
        self.rows[41][3] = -4. - darkness;
        Ok(self)
    }

    /// Use the camera paper for full reserves. All inputs are in 0..=1.
    /// Darkness shifts exposed highlights to local light and preserves
    /// distant pigment. Spread extends the painted area towards the edge.
    /// Edge is the transmittance (linear RGB) of the exposed pigment
    /// on diffuse layers. Unlit layers retain their original hue.
    /// Select after reflectance, with the same tint tags as `with_reserves`.
    pub fn with_backdrop(
        mut self,
        darkness: f32,
        spread: f32,
        edge: [f32; 3],
    ) -> Result<Self, GraphError> {
        if !unit([darkness, spread]) || !unit(edge) {
            return Err(GraphError::invalid_input("invalid backdrop controls"));
        }
        // Pack 6+5+3*4 bits in the mantissa of a finite float in (-4,-2].
        // Reserve codes start at -2^18 and the diagnostic uses -1.
        let [r, g, b] = edge.map(|v| (15. * v.sqrt()).round() as u32);
        let d = (63. * darkness).round() as u32;
        let s = (31. * spread).round() as u32;
        self.rows[41][3] =
            -f32::from_bits(0x4000_0000 | (d << 17) | (s << 12) | (r << 8) | (g << 4) | b);
        Ok(self)
    }

    /// Leave dry paper in distant washes and on the lit side of a
    /// stroke. Strength is 0..=1.5. Sheet RGB is the ambient paper color.
    /// As for translucency, configure this after selecting reflectance.
    /// Use tint alpha -6 for an unlit backdrop, -7 for diffuse distance
    /// layers or -8 for receding contact receivers.
    pub fn with_reserves(mut self, strength: f32, sheet: [f32; 3]) -> Result<Self, GraphError> {
        if !(0.0..=1.5).contains(&strength) || !unit(sheet) {
            return Err(GraphError::invalid_input("invalid paper reserves"));
        }
        let q = |v: f32| (63. * v).round() as u32;
        let [r, g, b] = sheet.map(q);
        let weight = q(strength / 1.5);
        self.rows[41][3] = if weight == 0 {
            0.
        } else {
            -(((weight << 18) | (r << 12) | (g << 6) | b) as f32)
        };
        Ok(self)
    }

    /// Wet boundaries in the extended contact composite. A unit gain
    /// controls spread. Use a tint alpha of -3 on dry finishing strokes.
    pub fn with_wet_edges(mut self, gain: f32) -> Result<Self, GraphError> {
        if !unit([gain]) {
            return Err(GraphError::invalid_input("invalid wet edge strength"));
        }
        self.rows[43][3] = gain;
        Ok(self)
    }

    /// Let pigment travel along broken edges, in pixels at a short
    /// side of 720. Optionally granulate half tones within a stroke.
    /// This replaces the narrow wet-edge gain. Radius zero disables it.
    pub fn with_wicking(mut self, radius: f32, pools: bool) -> Result<Self, GraphError> {
        if !(0.0..=24.0).contains(&radius) {
            return Err(GraphError::invalid_input("invalid wicking radius"));
        }
        self.rows[43][3] = if radius == 0. {
            0.
        } else {
            radius + if pools { 33. } else { 1. }
        };
        Ok(self)
    }

    /// Paper exposed at the boundary of the extended composite. The
    /// reflectance is linear RGB. Four six-bit fields fit exactly in f32.
    pub fn with_paper_margin(mut self, spread: f32, paper: [f32; 3]) -> Result<Self, GraphError> {
        if !unit(paper) || !unit([spread]) {
            return Err(GraphError::invalid_input("invalid paper margin"));
        }
        let encode = |v: f32| (v * 63.).round() as u32;
        let rgb = paper.map(encode);
        let width = encode(spread);
        self.rows[45][3] = if width == 0 {
            0.
        } else {
            ((width << 18) | (rgb[0] << 12) | (rgb[1] << 6) | rgb[2]) as f32
        };
        Ok(self)
    }

    /// Expose paper only in isolated dry patches and at the corners.
    /// This replaces a continuous margin. Zero removes either margin.
    pub fn with_broken_margin(self, spread: f32, paper: [f32; 3]) -> Result<Self, GraphError> {
        let mut v = self.with_paper_margin(spread, paper)?;
        v.rows[45][3] = -v.rows[45][3];
        Ok(v)
    }

    /// Attach up to two (source index, emitter radius, opacity) entries.
    /// The last light slot holds the selection. Each capsule consumes
    /// one otherwise unused light slot, without changing the light count.
    /// Only detail washes and tagged receivers use this information.
    pub fn with_shadows(
        mut self,
        selected: &[(usize, f32, f32)],
        blockers: &[sashiko_renderer::geometry::ShadowCapsule],
    ) -> Result<Self, GraphError> {
        if selected.len() > 2
            || selected.iter().any(|&(i, r, w)| {
                i >= self.len() || !r.is_normal() || r <= 0. || !(0.0..=1.).contains(&w)
            })
            || (selected.len() == 2 && selected[0].0 == selected[1].0)
        {
            return Err(GraphError::invalid_input("invalid point shadow source"));
        }
        let n = self.len();
        // Parameters share the spare fourth channel in light color rows.
        for (i, row) in self.rows.iter_mut().enumerate().skip((2 * n).max(2)) {
            let w = if i <= 45 && i % 2 == 1 { row[3] } else { 0. };
            *row = [0., 0., 0., w];
        }
        if selected.is_empty() || blockers.is_empty() {
            return Ok(self);
        }
        if blockers.len() >= Self::CAPACITY - n {
            return Err(GraphError::invalid_input("point shadow page full"));
        }
        let end = self.rows.len() - 2;
        for (k, &(id, r, w)) in selected.iter().enumerate() {
            self.rows[end + k] = [(id + 1) as f32, r, w, 0.];
        }
        self.rows[end + 1][3] = -(blockers.len() as f32);
        for (i, c) in blockers.iter().enumerate() {
            let [[x, y, z], [u, v, w]] = c.endpoints();
            self.rows[end - 2 - 2 * i] = [x, y, z, c.radius()];
            let last = end - 1 - 2 * i;
            self.rows[last] = [u, v, w, self.rows[last][3]];
        }
        Ok(self)
    }

    pub fn len(&self) -> usize {
        self.rows[1][3] as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WatercolorCamera {
    pub points: WatercolorPointLights,
    pub camera: Camera,
    pub light: WatercolorLight,
    pub settings: WatercolorSettings,
}
impl WatercolorCamera {
    pub fn new(camera: Camera) -> Self {
        Self {
            camera,
            light: WatercolorLight::default(),
            points: WatercolorPointLights::default(),
            settings: WatercolorSettings::default(),
        }
    }

    pub(crate) fn check(&self) -> Result<(), GraphError> {
        let s = self.settings;
        let l = self.light;
        if !unit(s.paper)
            || !unit(l.shade)
            || !unit(l.color)
            || !gains([
                s.shadows,
                s.dilution,
                s.cangiante,
                s.turbulence,
                s.tremor,
                s.bleeding,
                s.edge_darkening,
                s.distortion,
                s.granulation,
                s.roughness,
            ])
            || !(0.25..=4.).contains(&s.paper_scale)
            || !s.depth_threshold.is_finite()
            || s.depth_threshold < 0.
            || !l.radius.is_normal()
            || l.radius < 0.
            || l.direction == [0.; 3]
            || !l.direction.into_iter().chain(l.center).all(f32::is_finite)
        {
            return Err(GraphError::invalid_input(
                "invalid watercolor light or camera controls",
            ));
        }
        Ok(())
    }
}

fn unit<const N: usize>(values: [f32; N]) -> bool {
    values.into_iter().all(|v| (0.0..=1.0).contains(&v))
}
fn gains<const N: usize>(values: [f32; N]) -> bool {
    values.into_iter().all(|v| (0.0..=2.0).contains(&v))
}
