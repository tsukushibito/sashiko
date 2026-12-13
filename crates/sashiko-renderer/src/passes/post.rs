//! Optional per-camera HDR processing. Reserve the largest requested configuration
//! at a preparation boundary. The same kernels can be used from a custom Graph.
#[allow(unsafe_code)]
mod kernel;
mod profile;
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
        profile.levels() <= self.levels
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
    pub fn reserve(&self, p: &mut Preparation, extent: [u32; 2]) -> Result<(), GraphError> {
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
pub struct PostProcessFrame<'a> {
    programs: &'a PostProcessPrograms,
    params: Option<BufferHandle>,
    s: PostProcessSettings,
}
impl PostProcessFrame<'_> {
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
