//! Optional per-camera HDR processing. Reserve the largest requested configuration
//! at a preparation boundary. The same kernels can be used from a custom Graph.
#[allow(unsafe_code)]
mod kernel;
mod profile;
mod surface;
#[cfg(test)]
mod tests;
use crate::shader_assets::ShaderFormat;
use kernel::Pass;
pub use profile::*;
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation},
    graph::{
        Binding, BindingResource, BufferDesc, BufferHandle, Graph, GraphError, ImageDesc,
        ImageHandle,
    },
    program::ManagedProgram,
};
pub(crate) use surface::Surface;
const SIZE: u64 = 25 * 16;
const PARAMS: &str = "camera post settings";

/// The three pixel grids used by one camera's post-processing passes.
/// Each size is [width, height] in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PostProcessExtents {
    /// Scene depth, velocity, occlusion and reflections.
    pub raster: [u32; 2],
    /// HDR for optics and bloom, after any temporal resolve and history reduction.
    pub resolved: [u32; 2],
    /// Display effects and UI.
    pub output: [u32; 2],
}

impl PostProcessExtents {
    /// All stages render directly at the display size.
    pub fn native(extent: [u32; 2]) -> Self {
        Self {
            raster: extent,
            resolved: extent,
            output: extent,
        }
    }
}

/// Reprojection inputs for a camera's post-processing passes.
/// Both offsets use the current raster's pixel units, before reconstruction.
#[derive(Clone, Copy, Debug, Default)]
pub struct CameraMotion {
    /// Last accepted raster camera. None after a cut.
    pub previous: Option<crate::pbr::ViewInput>,
    /// Previous sample location minus the current one.
    pub jitter_delta: [f32; 2],
    /// Accepted frame count used to vary stochastic effects.
    pub frame_index: u64,
    /// Current sample location relative to the pixel centre.
    pub raster_shift: [f32; 2],
}

#[derive(Clone)]
pub struct PostProcessPrograms {
    kernels: Vec<(Pass, ManagedProgram)>,
    levels: usize,
    surfaces: usize,
}
impl PostProcessProfile {
    fn levels(&self) -> usize {
        if self.base.bloom <= 0. && !self.zones.iter().any(|v| v.bloom.is_some_and(|x| x > 0.)) {
            return 0;
        }
        match self.base.quality {
            PostProcessQuality::Low => 1,
            PostProcessQuality::Balanced => 3,
            PostProcessQuality::High => 5,
        }
    }
    fn passes(&self, levels: usize) -> impl Iterator<Item = Pass> + Clone {
        use Pass::*;
        let s = self.base;
        let grade =
            s.grade != ColorGrade::default() || self.zones.iter().any(|z| z.grade.is_some());
        let groups: [(bool, &'static [Pass]); _] = [
            (s.blur(), &[Blur]),
            (s.max_coc_pixels > 0., &[Defocus, Focus]),
            (s.ssr > 0., &[ZPair, ZReduce, Trace, Reflect]),
            (s.lens(), &[Lens]),
            (s.sun_flare > 0., &[Flare]),
            (s.gtao > 0., &[Horizon, Occlude]),
            (s.sharpen > 0., &[Sharpen]),
            (levels > 0, &[Extract]),
            (levels > 1, &[Down, Up]),
            (levels > 0, &[Finish]),
            (grade, &[Grade]),
        ];
        groups
            .into_iter()
            .filter(|(on, _)| *on)
            .flat_map(|(_, group)| group.iter().copied())
    }

    #[cfg(feature = "shader-planning")]
    pub(crate) fn modules(&self) -> (usize, impl Iterator<Item = &'static str>) {
        let passes = self.passes(self.levels());
        (surface_count(passes.clone()), passes.map(|p| p.layout().0))
    }
}

fn surface_count(passes: impl Iterator<Item = Pass>) -> usize {
    passes
        .map(|pass| match pass {
            Pass::Reflect => 3,
            Pass::Horizon => 2,
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

impl PostProcessPrograms {
    pub fn import<E: From<sashiko_renderer_core::program::ShaderImportError>>(
        profile: &PostProcessProfile,
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        let levels = profile.levels();
        let mut kernels = Vec::new();
        for pass in profile.passes(levels) {
            kernels.push((pass, pass.import(format, &read(pass.layout().0)?)?));
        }
        let surfaces = surface_count(kernels.iter().map(|(pass, _)| *pass));
        Ok(Self {
            kernels,
            levels,
            surfaces,
        })
    }
    fn has(&self, k: Pass) -> bool {
        self.kernels.iter().any(|v| v.0 == k)
    }
    fn kernel(&self, k: Pass) -> Result<&ManagedProgram, GraphError> {
        self.kernels
            .iter()
            .find(|p| p.0 == k)
            .map(|p| &p.1)
            .ok_or_else(|| GraphError::invalid_input("post effect not prepared"))
    }
    /// A reload may change parameters but cannot silently grow the prepared set.
    pub fn supports(&self, profile: &PostProcessProfile) -> bool {
        self.supports_settings(profile.base)
            && profile.levels() <= self.levels
            && (self.has(Pass::Grade) || profile.zones.iter().all(|v| v.grade.is_none()))
    }
    fn supports_settings(&self, s: PostProcessSettings) -> bool {
        (!s.blur() || self.motion_required())
            && (s.max_coc_pixels == 0. || self.has(Pass::Focus))
            && (!s.lens() || self.has(Pass::Lens))
            && (s.sun_flare == 0. || self.has(Pass::Flare))
            && (s.ssr == 0. || self.has(Pass::Reflect))
            && (s.sharpen == 0. || self.has(Pass::Sharpen))
            && (s.gtao == 0. || self.has(Pass::Horizon))
            && (s.bloom == 0. || self.levels > 0)
            && (s.grade == ColorGrade::default() || self.has(Pass::Grade))
    }
    fn reserve_pass(
        &self,
        p: &mut Preparation,
        k: Pass,
        extent: [u32; 2],
    ) -> Result<(), GraphError> {
        let name = k.layout().0;
        p.reserve_transient_image(name, ImageDesc::rgba16_float(extent[0], extent[1]))?;
        p.reserve_dispatch(name, self.kernel(k)?)
    }
    /// Whether this prepared set requires motion/depth even without TAA.
    pub fn motion_required(&self) -> bool {
        self.has(Pass::Blur)
    }
    pub(crate) fn depth_required(&self) -> bool {
        self.surface_count() > 0
            || self.motion_required()
            || self.has(Pass::Focus)
            || self.has(Pass::Flare)
    }
    pub(crate) fn surface_count(&self) -> usize {
        self.surfaces
    }
    pub fn reserve(
        &self,
        p: &mut Preparation,
        sizes: PostProcessExtents,
    ) -> Result<(), GraphError> {
        let PostProcessExtents {
            raster: extent,
            resolved,
            output,
        } = sizes;
        if self.kernels.is_empty() {
            return Ok(());
        }
        p.reserve_buffer(BufferDesc { size: SIZE }, 1)?;
        p.add_graph_requirements(GraphRequirements {
            resources: 1,
            passes: 1,
            accesses: 1,
            upload_bytes: SIZE as usize,
            name_bytes: PARAMS.len() * 2,
            ..Default::default()
        })?;
        if self.has(Pass::Sharpen) {
            self.reserve_pass(p, Pass::Sharpen, output)?;
        }
        if self.surface_count() > 0 {
            let desc = ImageDesc::rgba16_float(extent[0], extent[1]);
            for &name in &PLANES[..self.surface_count()] {
                p.reserve_transient_image(name, desc)?;
            }
            p.add_graph_requirements(GraphRequirements {
                attachments: 6,
                accesses: 8,
                passes: 1,
                name_bytes: 40,
                ..Default::default()
            })?;
        }
        let half = extent.map(|x| x.div_ceil(2));
        if self.has(Pass::Reflect) {
            self.reserve_pass(p, Pass::ZPair, half)?;
            for divisor in [4, 8] {
                self.reserve_pass(p, Pass::ZReduce, extent.map(|x| x.div_ceil(divisor)))?;
            }
            self.reserve_pass(p, Pass::Trace, half)?;
            self.reserve_pass(p, Pass::Reflect, extent)?;
        }
        if self.has(Pass::Horizon) {
            self.reserve_pass(p, Pass::Horizon, half)?;
            self.reserve_pass(p, Pass::Occlude, extent)?;
        }
        for i in 0..self.levels {
            let level = resolved.map(|x| x.div_ceil(2 << i));
            self.reserve_pass(p, if i == 0 { Pass::Extract } else { Pass::Down }, level)?;
            if i + 1 < self.levels {
                self.reserve_pass(p, Pass::Up, level)?;
            }
        }
        if self.has(Pass::Lens) {
            self.reserve_pass(p, Pass::Lens, output)?;
        }
        if self.has(Pass::Defocus) {
            self.reserve_pass(p, Pass::Defocus, resolved.map(|x| x.div_ceil(2)))?;
        }
        for k in [
            Pass::Finish,
            Pass::Grade,
            Pass::Blur,
            Pass::Focus,
            Pass::Flare,
        ] {
            if self.has(k) {
                self.reserve_pass(p, k, resolved)?;
            }
        }
        Ok(())
    }
    fn pass(
        &self,
        g: &mut Graph,
        params: BufferHandle,
        k: Pass,
        src: &[ImageHandle],
        extent: [u32; 2],
    ) -> Result<ImageHandle, GraphError> {
        let (name, images) = k.layout();
        let dst = g.image(name, ImageDesc::rgba16_float(extent[0], extent[1]))?;
        let mut bs = [Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::Buffer {
                buffer: params,
                offset: 0,
                size: SIZE,
            },
        }; 12];
        assert_eq!(src.len(), images.len());
        for (i, &h) in src.iter().enumerate() {
            bs[1 + i] = Binding {
                group: 0,
                binding: 1 + i as u32,
                resource: BindingResource::ImageView(g.image_view(h, 0, 0)?),
            };
        }
        bs[src.len() + 1] = Binding {
            group: 1,
            binding: 0,
            resource: BindingResource::ImageView(g.image_view(dst, 0, 0)?),
        };
        g.dispatch(name, self.kernel(k)?, &bs[..src.len() + 2])?;
        Ok(dst)
    }
    pub fn begin(
        &self,
        g: &mut Graph,
        camera: CameraEffects,
        view: crate::pbr::ViewInput,
        sun: crate::pbr::Sun,
        motion: CameraMotion,
    ) -> Result<PostProcessFrame<'_>, GraphError> {
        let s = camera.0;
        if !self.supports_settings(s) {
            return Err(GraphError::invalid_input(
                "camera requests an unprepared post effect",
            ));
        }
        let grade = s.grade;
        let mut rows = [[0.; 4]; 25];
        let CameraMotion {
            previous,
            jitter_delta: jitter,
            frame_index: index,
            raster_shift: shift,
        } = motion;
        rows[16] = [
            s.object_blur,
            s.camera_blur,
            s.shutter_degrees / 360.,
            s.max_blur_pixels,
        ];
        rows[17] = [s.focus_m, s.focal_length_mm, s.f_stop, s.max_coc_pixels];
        rows[18..22].copy_from_slice(&previous.unwrap_or(view).clip_from_world());
        rows[22] = [jitter[0], jitter[1], (index % 1024) as f32, s.ssr];
        rows[24] = [s.grain, s.chromatic_pixels, s.vignette, s.roughness_cutoff];
        if s.sun_flare > 0. {
            let m = view.clip_from_world();
            let [x, y, z] = sun.direction();
            let clip = |i: usize| m[0][i] * x + m[1][i] * y + m[2][i] * z;
            let w = clip(3);
            if w > 0.0001 {
                let intensity = sun.rgb_lux().into_iter().fold(0., f32::max) * view.pre_exposure;
                rows[23] = [
                    0.5 + clip(0) * 0.5 / w,
                    0.5 + clip(1) * 0.5 / w,
                    s.sun_flare * intensity.min(8.),
                    0.,
                ];
            }
        }
        rows[0] = [s.bloom, s.threshold, s.knee, s.spread];
        rows[1] = [grade.saturation, grade.contrast, shift[0], shift[1]];
        let warmth = (6500. / grade.kelvin).sqrt();
        rows[2] = [warmth, 1. - 0.25 * grade.tint, 1. / warmth, 0.];
        rows[3][..3].copy_from_slice(&grade.lift);
        rows[4][..3].copy_from_slice(&grade.gamma.map(|x| 1. / x));
        rows[5][..3].copy_from_slice(&grade.gain);
        rows[6] = [
            s.gtao,
            s.radius_m,
            s.sharpen,
            if s.quality == PostProcessQuality::High {
                1.
            } else {
                0.
            },
        ];
        if self.surface_count() > 0 || s.max_coc_pixels > 0. || s.blur() {
            let m = view.clip_from_world();
            let inverse = crate::pbr_deferred::passes::inverse_bytes(m)?;
            for (target, bytes) in rows[7..11]
                .iter_mut()
                .flatten()
                .zip(inverse.as_chunks::<4>().0)
            {
                *target = f32::from_le_bytes(*bytes);
            }
            rows[11..15].copy_from_slice(&m);
            rows[15][..3].copy_from_slice(&view.eye());
            rows[15][3] = 0.5 * (m[0][1] * m[0][1] + m[1][1] * m[1][1] + m[2][1] * m[2][1]).sqrt();
        }
        let params = if self.kernels.is_empty() {
            None
        } else {
            let h = g.buffer(PARAMS, BufferDesc { size: SIZE })?;
            g.upload_buffer(
                PARAMS,
                h,
                0,
                rows.map(|r| r.map(f32::to_le_bytes))
                    .as_flattened()
                    .as_flattened(),
            )?;
            Some(h)
        };
        Ok(PostProcessFrame {
            programs: self,
            params,
            s,
        })
    }
}
const PLANES: [&str; 3] = [
    "PBR normal and roughness",
    "indirect diffuse and AO",
    "environment specular",
];
#[derive(Clone, Copy)]
pub struct PostProcessFrame<'a> {
    programs: &'a PostProcessPrograms,
    params: Option<BufferHandle>,
    s: PostProcessSettings,
}
impl PostProcessFrame<'_> {
    pub fn display(&self, g: &mut Graph, input: ImageHandle) -> Result<ImageHandle, GraphError> {
        let d = g.image_desc(input)?;
        let mut image = input;
        if let Some(b) = self.params {
            for (k, enabled) in [
                (Pass::Sharpen, self.s.sharpen > 0.),
                (Pass::Lens, self.s.lens()),
            ] {
                if enabled {
                    image = self.programs.pass(g, b, k, &[image], [d.width, d.height])?;
                }
            }
        }
        Ok(image)
    }
    /// Indirect diffuse already includes material occlusion, which is in alpha.
    pub fn gtao(
        &self,
        g: &mut Graph,
        hdr: ImageHandle,
        depth: ImageHandle,
        normal: ImageHandle,
        diffuse: ImageHandle,
    ) -> Result<ImageHandle, GraphError> {
        let Some(b) = self.params.filter(|_| self.s.gtao > 0.) else {
            return Ok(hdr);
        };
        let d = g.image_desc(hdr)?;
        let size = [d.width, d.height];
        let ao = self.programs.pass(
            g,
            b,
            Pass::Horizon,
            &[normal, depth],
            size.map(|v| v.div_ceil(2)),
        )?;
        self.programs.pass(
            g,
            b,
            Pass::Occlude,
            &[hdr, normal, diffuse, ao, depth],
            size,
        )
    }

    /// Resolve visible reflections before the atmosphere and temporal filter.
    pub fn reflections(
        &self,
        g: &mut Graph,
        hdr: ImageHandle,
        depth: ImageHandle,
        normal: ImageHandle,
        specular: ImageHandle,
    ) -> Result<ImageHandle, GraphError> {
        let Some(b) = self.params.filter(|_| self.s.ssr > 0.) else {
            return Ok(hdr);
        };
        let d = g.image_desc(hdr)?;
        let size = [d.width, d.height];
        let half = size.map(|x| x.div_ceil(2));
        let p = self.programs;
        let z2 = p.pass(g, b, Pass::ZPair, &[normal, depth], half)?;
        let z4 = p.pass(g, b, Pass::ZReduce, &[z2], size.map(|x| x.div_ceil(4)))?;
        let z8 = p.pass(g, b, Pass::ZReduce, &[z4], size.map(|x| x.div_ceil(8)))?;
        let hits = p.pass(g, b, Pass::Trace, &[hdr, normal, z2, z4, z8, depth], half)?;
        p.pass(
            g,
            b,
            Pass::Reflect,
            &[hdr, normal, specular, hits, depth],
            size,
        )
    }

    /// Meter the unblurred radiance before this stage. Keep UI and temporal
    /// history separate from effects that smear or brighten the image.
    pub fn optics(
        &self,
        g: &mut Graph,
        mut hdr: ImageHandle,
        depth: Option<ImageHandle>,
        velocity: Option<ImageHandle>,
    ) -> Result<ImageHandle, GraphError> {
        let s = self.s;
        if !s.blur() && s.max_coc_pixels == 0. && s.sun_flare == 0. {
            return Ok(hdr);
        }
        let depth =
            depth.ok_or_else(|| GraphError::invalid_input("lens effects require scene depth"))?;
        let b = self
            .params
            .ok_or_else(|| GraphError::invalid_input("camera optics not prepared"))?;
        let d = g.image_desc(hdr)?;
        let size = [d.width, d.height];
        let p = self.programs;
        if s.blur() {
            let mv = velocity
                .ok_or_else(|| GraphError::invalid_input("motion blur requires temporal motion"))?;
            hdr = p.pass(g, b, Pass::Blur, &[hdr, mv, depth], size)?;
        }
        if s.max_coc_pixels > 0. {
            let low = p.pass(
                g,
                b,
                Pass::Defocus,
                &[hdr, depth],
                size.map(|x| x.div_ceil(2)),
            )?;
            hdr = p.pass(g, b, Pass::Focus, &[hdr, low, depth], size)?;
        }
        if s.sun_flare > 0. {
            hdr = p.pass(g, b, Pass::Flare, &[hdr, depth], size)?;
        }
        Ok(hdr)
    }
    pub fn hdr(&self, g: &mut Graph, hdr: ImageHandle) -> Result<ImageHandle, GraphError> {
        let desc = g.image_desc(hdr)?;
        let size = [desc.width, desc.height];
        let Some(params) = self.params else {
            return Ok(hdr);
        };
        let progs = self.programs;
        if self.s.bloom == 0. {
            return if self.s.grade == ColorGrade::default() {
                Ok(hdr)
            } else {
                progs.pass(g, params, Pass::Grade, &[hdr], size)
            };
        }
        let mut pyramid = [hdr; 5];
        let mut image = hdr;
        for (i, level) in pyramid.iter_mut().enumerate().take(progs.levels) {
            image = progs.pass(
                g,
                params,
                if i == 0 { Pass::Extract } else { Pass::Down },
                &[image],
                size.map(|x| x.div_ceil(2 << i)),
            )?;
            *level = image;
        }
        for i in (1..progs.levels).rev() {
            image = progs.pass(
                g,
                params,
                Pass::Up,
                &[pyramid[i - 1], image],
                size.map(|x| x.div_ceil(1 << i)),
            )?;
        }
        progs.pass(g, params, Pass::Finish, &[hdr, image], size)
    }
}
