use super::*;

pub(super) struct Light {
    v: Vec3,
    l: Vec3,
    h: Vec3,
}

impl Light {
    pub fn new(d: Directions) -> Result<Self> {
        let Some(v) = Vec3::from(d.view).try_normalize() else {
            return reject("invalid view direction");
        };
        let Some(l) = Vec3::from(d.light).try_normalize() else {
            return reject("invalid light direction");
        };
        Ok(Self {
            v,
            l,
            h: (v + l).normalize_or(Vec3::Z),
        })
    }
    fn geometry(&self, n: Vec3) -> [f32; 4] {
        [
            self.l.dot(n),
            self.v.dot(n),
            self.h.dot(n),
            self.v.dot(self.h),
        ]
        .map(|x| x.clamp(0., 1.))
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Sample {
    pub direct: Vec3,
    pub diffuse: Vec3,
    pub f0: Vec3,
    pub normal: Vec3,
    pub roughness: f32,
    pub metallic: f32,
    pub emission: Vec3,
    pub ao: f32,
    f90: Vec3,
    diffuse_model: DiffuseModel,
    diffuse_roughness: f32,
}

fn ggx(nl: f32, nv: f32, nh: f32, roughness: f32) -> f32 {
    let a2 = roughness.powi(4).max(1e-6);
    let d = nh * nh * (a2 - 1.) + 1.;
    let distribution = a2 / (PI * d * d).max(1e-12);
    let smith = |x: f32| (x * x * (1. - a2) + a2).sqrt();
    distribution * 0.5 / (nv * smith(nl) + nl * smith(nv)).max(1e-6)
}
fn fresnel(mu: f32) -> f32 {
    0.04 + 0.96 * (1. - mu).powi(5)
}
fn lerp(a: f32, b: f32, w: f32) -> f32 {
    a + (b - a) * w
}

impl Sample {
    /// A circular opening with half-angle theta passes sin²(theta) of
    /// cosine-weighted light. Soften the horizon for filtered apertures.
    pub fn micro_visibility(mut self, [r, g, _, a]: [f32; 4], light: &Light) -> Self {
        let x = r * 2. - 1.;
        let y = g * 2. - 1.;
        let axis = Vec3::new(x, y, (1. - x * x - y * y).max(0.).sqrt()).normalize();
        let open = a.clamp(0., 1.);
        let horizon = (1. - open).sqrt();
        let t = ((axis.dot(light.l) - horizon + 0.16) / 0.32).clamp(0., 1.);
        let lit = t * t * (3. - 2. * t) * (open * 4.).min(1.);
        self.direct *= 1. - (1. - lit) * (2. * (1. - open)).min(1.);
        self.ao *= 0.25 + 0.75 * open;
        self
    }

    pub fn base<const DIRECT: bool>(p: &Reader<'_>, b: &Substrate, l: &Light) -> Self {
        let mut albedo = p.color(b.base_color);
        let mut normal = if DIRECT { p.normal(b.normal) } else { Vec3::Z };
        let weight = p.scalar(b.detail_weight);
        if let Some(detail) = b.detail_color {
            albedo *= Vec3::ONE.lerp(p.color(detail), weight);
        }
        if DIRECT && b.detail_normal.is_some() {
            let d = Vec3::Z.lerp(p.normal(b.detail_normal), weight);
            // Whiteout blending preserves the base when detail is flat.
            normal = Vec3::new(normal.x + d.x, normal.y + d.y, normal.z * d.z).normalize_or(normal);
        }
        let metal = p.scalar(b.metallic);
        let ior = p.scalar(b.ior);
        let spec = p.scalar(b.specular);
        let dielectric =
            (p.color(b.specular_color) * ((ior - 1.) / (ior + 1.)).powi(2)).min(Vec3::ONE) * spec;
        let roughness = p.scalar(b.roughness);
        let mut out = Self {
            diffuse: albedo * (1. - metal),
            metallic: metal,
            f0: dielectric.lerp(albedo, metal),
            f90: Vec3::splat(lerp(spec, 1., metal)),
            roughness,
            diffuse_model: b.diffuse_model,
            diffuse_roughness: b.diffuse_roughness.map_or(roughness, |x| p.scalar(x)),
            normal,
            ao: lerp(1., p.scalar(b.ao), p.scalar(b.ao_strength)),
            emission: p.color(b.emission_nits),
            ..Default::default()
        };
        if DIRECT {
            out.illuminate(l);
        }
        out
    }
    fn illuminate(&mut self, l: &Light) {
        let [nl, nv, nh, vh] = l.geometry(self.normal);
        let f = self.f0.lerp(self.f90, (1. - vh).powi(5));
        let diffuse = diffuse::response(
            self.diffuse_model,
            self.diffuse_roughness,
            self,
            [nl, nv, nh, vh],
            f,
        );
        self.direct = nl * (diffuse / PI + f * ggx(nl, nv, nh, self.roughness));
    }
    pub fn mix(self, b: Self, w: f32) -> Self {
        Self {
            direct: self.direct.lerp(b.direct, w),
            diffuse: self.diffuse.lerp(b.diffuse, w),
            metallic: lerp(self.metallic, b.metallic, w),
            f0: self.f0.lerp(b.f0, w),
            f90: self.f90.lerp(b.f90, w),
            normal: self.normal.lerp(b.normal, w).normalize_or(Vec3::Z),
            roughness: lerp(self.roughness, b.roughness, w),
            diffuse_model: self.diffuse_model,
            diffuse_roughness: lerp(self.diffuse_roughness, b.diffuse_roughness, w),
            emission: self.emission.lerp(b.emission, w),
            ao: lerp(self.ao, b.ao, w),
        }
    }
    pub fn blend<const DIRECT: bool>(self, b: Self, w: f32, l: &Light) -> Self {
        let mut out = self.mix(b, w);
        if DIRECT {
            out.illuminate(l);
        }
        out
    }
    pub fn coat<const DIRECT: bool>(mut self, w: f32, r: f32, n: Vec3, l: &Light) -> Self {
        let [nl, nv, nh, vh] = l.geometry(n);
        if DIRECT {
            let attenuation = lerp(1., (1. - fresnel(nl)) * (1. - fresnel(nv)), w);
            self.direct =
                self.direct * attenuation + Vec3::splat(nl * w * fresnel(vh) * ggx(nl, nv, nh, r));
        }
        self.emission *= 1. - w * fresnel(nv);
        // Normal-incidence energy and roughness moment for probe projection.
        let top = w * 0.04;
        let bottom = lerp(1., 0.96 * 0.96, w);
        let old = self.f0.max_element() * bottom;
        if top + old > 0. {
            self.roughness = lerp(self.roughness.powi(2), r * r, top / (top + old)).sqrt()
        }
        self.f0 = (self.f0 * bottom + Vec3::splat(top)).min(Vec3::ONE);
        self.diffuse *= bottom;
        self
    }
    pub fn sheen<const DIRECT: bool>(mut self, color: Vec3, r: f32, l: &Light) -> Self {
        let strength = color.max_element();
        if DIRECT {
            let [nl, nv, nh, _] = l.geometry(self.normal);
            let inv = 1. / (r * r).max(0.001);
            let distribution = (2. + inv) * (1. - nh * nh).max(0.).powf(0.5 * inv) / (2. * PI);
            let visibility = 0.25 / (nl + nv - nl * nv).max(1e-6);
            // Conservative grazing attenuation shared by both directions.
            let attenuation = 1. - strength * (0.25 + 0.75 * (1. - nl.min(nv)).powi(2));
            self.direct = self.direct * attenuation + color * (nl * distribution * visibility);
        }
        self.diffuse *= 1. - 0.25 * strength;
        self.f0 = self.f0.lerp(color, 0.04 * strength);
        self.roughness = lerp(self.roughness, r, 0.25 * strength);
        self
    }
}
