//! CPU reference for a single shading point and light direction.
use super::*;
use glam::Vec3;
use std::f32::consts::PI;

mod diffuse;
mod eon;
mod optics;

/// Directions are in a common tangent frame, pointing away from the interface.
#[derive(Clone, Copy, Debug)]
pub struct Directions {
    pub view: Rgb,
    pub light: Rgb,
}
impl Default for Directions {
    fn default() -> Self {
        Self {
            view: [0., 0., 1.],
            light: [0., 0., 1.],
        }
    }
}

/// The direct term includes the incident cosine, but not the incident radiance.
/// AO modulates indirect diffuse only. The other fields can feed a single-lobe
/// approximate offline receiver, without evaluating an environment here.
#[derive(Clone, Copy, Debug, Default)]
pub struct Response {
    pub direct: Rgb,
    pub diffuse: Rgb,
    pub f0: Rgb,
    pub roughness: f32,
    /// Substrate metal fraction for reduced metallic-roughness receivers.
    pub metallic: f32,
    pub normal: Rgb,
    pub emission_nits: Rgb,
    pub ao: f32,
    pub alpha: f32,
}

/// Reference scratch sized once for one material template.
pub struct Reference {
    template: MaterialTemplate,
    scratch: ProjectionScratch,
}

/// Reusable per-worker storage for indirect transport across templates.
#[derive(Default)]
pub struct ProjectionScratch {
    texels: Vec<[f32; 4]>,
    samples: Vec<optics::Sample>,
}

impl MaterialTemplate {
    pub fn reference(&self) -> Reference {
        Reference {
            template: self.clone(),
            scratch: ProjectionScratch {
                texels: vec![[0.; 4]; self.maps().len()],
                samples: vec![Default::default(); self.operations().len()],
            },
        }
    }
}

struct Reader<'a> {
    texels: &'a [[f32; 4]],
    values: &'a [f32],
}
impl Reader<'_> {
    fn number(&self, x: ValueRef) -> f32 {
        match x {
            ValueRef::Literal([v, ..]) => v,
            ValueRef::Uniform(i) => self.values[i],
        }
    }
    fn scalar(&self, x: Value) -> f32 {
        self.number(x.factor) * x.sample.map_or(1., |(i, c)| self.texels[i][c as usize])
    }
    fn color(&self, x: Value) -> Vec3 {
        let rgb = match x.factor {
            ValueRef::Literal(v) => Vec3::from(v),
            ValueRef::Uniform(i) => Vec3::from_slice(&self.values[i..]),
        };
        x.sample
            .map_or(rgb, |(i, _)| rgb * Vec3::from_slice(&self.texels[i]))
    }
    fn normal(&self, n: Option<Normal>) -> Vec3 {
        let Some(n) = n else { return Vec3::Z };
        decode_normal(self.texels[n.map], n.encoding, self.number(n.scale))
    }
}

pub(crate) fn decode_normal(texel: [f32; 4], encoding: NormalEncoding, scale: f32) -> Vec3 {
    let mut v = Vec3::from_slice(&texel) * 2. - Vec3::ONE;
    if encoding != NormalEncoding::Xyz {
        if encoding == NormalEncoding::XyDirectX {
            v.y = -v.y;
        }
        v.z = (1. - v.x * v.x - v.y * v.y).max(0.).sqrt();
    }
    Vec3::new(v.x * scale, v.y * scale, v.z).normalize_or(Vec3::Z)
}

impl Reference {
    /// The callback supplies decoded linear RGBA texels. Implementations
    /// choose their own mip level and filtering for the requested binding.
    pub fn evaluate(
        &mut self,
        instance: &MaterialInstance,
        uv: [[f32; 2]; 2],
        directions: Directions,
        mut sample: impl FnMut(&MapBinding, [f32; 2]) -> [f32; 4],
    ) -> Result<Option<Response>> {
        self.evaluate_indexed(instance, uv, directions, |_, binding, coords| {
            sample(binding, coords)
        })
    }
    pub(crate) fn evaluate_indexed(
        &mut self,
        instance: &MaterialInstance,
        uv: [[f32; 2]; 2],
        directions: Directions,
        sample: impl FnMut(usize, &MapBinding, [f32; 2]) -> [f32; 4],
    ) -> Result<Option<Response>> {
        if !self.template.same_program(instance.template()) {
            return reject("reference evaluator belongs to another template");
        }
        self.scratch.run::<true>(instance, uv, directions, sample)
    }
}

impl ProjectionScratch {
    /// Normal-incidence projection used for diffuse transport and probe fitting.
    /// Geometric normals belong to the ray intersection. Normal maps, the direct
    /// BRDF and lighting directions are absent from this calculation.
    pub fn project(
        &mut self,
        instance: &MaterialInstance,
        uv: [[f32; 2]; 2],
        sample: impl FnMut(usize, &MapBinding, [f32; 2]) -> [f32; 4],
    ) -> Result<Option<Response>> {
        self.run::<false>(instance, uv, Directions::default(), sample)
    }

    fn run<const DIRECT: bool>(
        &mut self,
        instance: &MaterialInstance,
        uv: [[f32; 2]; 2],
        directions: Directions,
        mut sample: impl FnMut(usize, &MapBinding, [f32; 2]) -> [f32; 4],
    ) -> Result<Option<Response>> {
        let template = instance.template();
        self.texels.resize(template.maps().len(), [0.; 4]);
        self.samples
            .resize(template.operations().len(), Default::default());
        let coverage = template.coverage();
        let mut read = |texels: &mut [[f32; 4]], start: usize, end: usize| -> Result<()> {
            for (i, (dst, binding)) in texels[start..end]
                .iter_mut()
                .zip(&template.maps()[start..end])
                .enumerate()
            {
                if !DIRECT && binding.kind == SampleKind::Normal {
                    continue;
                }
                let transform = binding.texture.uv;
                let coords = transform.apply(uv[usize::from(transform.set)]);
                if !coords.into_iter().all(f32::is_finite) {
                    return reject("nonfinite UV");
                }
                *dst = sample(i + start, binding, coords);
                if !dst.iter().copied().all(f32::is_finite) {
                    return reject("nonfinite texel");
                }
            }
            Ok(())
        };
        read(&mut self.texels, 0, coverage.maps)?;
        let input = Reader {
            texels: &self.texels,
            values: instance.values(),
        };
        let opacity = input.scalar(coverage.opacity).clamp(0., 1.);
        if (coverage.mode == AlphaMode::Mask && opacity < input.scalar(coverage.cutoff))
            || (coverage.mode == AlphaMode::Blend && opacity <= 0.)
        {
            return Ok(None);
        }
        read(&mut self.texels, coverage.maps, template.maps().len())?;
        let p = Reader {
            texels: &self.texels,
            values: instance.values(),
        };
        let light = optics::Light::new(directions)?;
        for (i, op) in template.operations().iter().enumerate() {
            self.samples[i] = match op {
                Operation::Surface(base) => optics::Sample::base::<DIRECT>(&p, base, &light),
                Operation::Blend { a, b, weight } => {
                    self.samples[*a].blend::<DIRECT>(self.samples[*b], p.scalar(*weight), &light)
                }
                Operation::Mix { a, b, weight } => {
                    self.samples[*a].mix(self.samples[*b], p.scalar(*weight))
                }
                Operation::Coat {
                    base,
                    weight,
                    roughness,
                    normal,
                } => self.samples[*base].coat::<DIRECT>(
                    p.scalar(*weight),
                    p.scalar(*roughness),
                    if DIRECT { p.normal(*normal) } else { Vec3::Z },
                    &light,
                ),
                Operation::Sheen {
                    base,
                    color,
                    roughness,
                } => self.samples[*base].sheen::<DIRECT>(
                    p.color(*color),
                    p.scalar(*roughness),
                    &light,
                ),
            };
        }
        let s = self.samples.last().expect("compiled root");
        Ok(Some(Response {
            direct: s.direct.to_array(),
            diffuse: s.diffuse.to_array(),
            f0: s.f0.to_array(),
            normal: s.normal.to_array(),
            roughness: s.roughness,
            metallic: s.metallic,
            ao: s.ao,
            emission_nits: s.emission.to_array(),
            alpha: if coverage.mode == AlphaMode::Blend {
                opacity
            } else {
                1.
            },
        }))
    }
}
