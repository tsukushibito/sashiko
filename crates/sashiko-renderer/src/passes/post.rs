//! Optional per-camera HDR processing. Reserve the largest requested configuration
//! at a preparation boundary. The same kernels can be used from a custom Graph.
#[allow(unsafe_code)]
mod kernel;
mod profile;
mod surface;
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
const SIZE: u64 = 16 * 16;
const PARAMS: &str = "camera post settings";

#[derive(Clone)]
pub struct PostProcessPrograms {
    kernels: Vec<(Pass, ManagedProgram)>,
    levels: usize,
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
}
impl PostProcessPrograms {
    pub fn import<E: From<sashiko_renderer_core::program::ShaderImportError>>(
        profile: &PostProcessProfile,
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        let levels = profile.levels();
        let mut kernels = Vec::new();
        let mut add = |pass: Pass| -> Result<(), E> {
            kernels.push((pass, pass.import(format, &read(pass.layout().0)?)?));
            Ok(())
        };
        if profile.base.gtao > 0. {
            add(Pass::Horizon)?;
            add(Pass::Occlude)?;
        }
        if profile.base.sharpen > 0. {
            add(Pass::Sharpen)?;
        }
        if levels > 0 {
            add(Pass::Extract)?;
            if levels > 1 {
                add(Pass::Down)?;
                add(Pass::Up)?;
            }
            add(Pass::Finish)?;
        }
        if profile.base.grade != ColorGrade::default()
            || profile.zones.iter().any(|z| z.grade.is_some())
        {
            add(Pass::Grade)?;
        }
        Ok(Self { kernels, levels })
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
        (profile.base.sharpen == 0. || self.kernel(Pass::Sharpen).is_ok())
            && (profile.base.gtao == 0. || self.surface_count() > 0)
            && profile.levels() <= self.levels
            && (self.kernel(Pass::Grade).is_ok()
                || (profile.base.grade == ColorGrade::default()
                    && profile.zones.iter().all(|v| v.grade.is_none())))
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
    pub(crate) fn surface_count(&self) -> usize {
        if self.kernel(Pass::Horizon).is_ok() {
            2
        } else {
            0
        }
    }
    pub fn reserve(
        &self,
        p: &mut Preparation,
        extent: [u32; 2],
        output: [u32; 2],
    ) -> Result<(), GraphError> {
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
        if self.kernel(Pass::Sharpen).is_ok() {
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
            self.reserve_pass(p, Pass::Horizon, extent.map(|v| v.div_ceil(2)))?;
            self.reserve_pass(p, Pass::Occlude, extent)?;
        }
        for i in 0..self.levels {
            let level = extent.map(|x| x.div_ceil(2 << i));
            self.reserve_pass(p, if i == 0 { Pass::Extract } else { Pass::Down }, level)?;
            if i + 1 < self.levels {
                self.reserve_pass(p, Pass::Up, level)?;
            }
        }
        for k in [Pass::Finish, Pass::Grade] {
            if self.kernel(k).is_ok() {
                self.reserve_pass(p, k, extent)?;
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
    ) -> Result<PostProcessFrame<'_>, GraphError> {
        let s = camera.0;
        let grade = s.grade;
        let mut rows = [[0.; 4]; 16];
        rows[0] = [s.bloom, s.threshold, s.knee, s.spread];
        rows[1] = [grade.saturation, grade.contrast, 0., 0.];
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
        if self.surface_count() > 0 {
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
        if self.s.sharpen > 0.
            && let Some(b) = self.params
        {
            return self
                .programs
                .pass(g, b, Pass::Sharpen, &[input], [d.width, d.height]);
        }
        Ok(input)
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
