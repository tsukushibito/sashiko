//! Offline ground truth at area-stratified receivers disjoint from layout fitting.
use crate::{
    BakeError, BakeScene, Lighting, ReflectionReceiver, ReflectionReference, SurfaceSample, Vec3,
    dot,
};

pub struct ProbeReference {
    pub receiver: ReflectionReceiver,
    pub diffuse: Vec3,
    pub specular: ReflectionReference,
}

impl BakeScene {
    pub fn probe_references(
        &self,
        light: Lighting,
        count: usize,
        samples: u32,
    ) -> Result<Vec<ProbeReference>, BakeError> {
        let span = self
            .bvh
            .0
            .first()
            .map_or(1., |b| (0..3).map(|a| b.hi[a] - b.lo[a]).fold(0., f32::max));
        let rays = self.area_receiver_rays((span / 40.).max(0.5), count, 17713)?;
        self.probe_references_along_rays(light, rays, samples)
    }

    /// Independent GGX and diffuse integrals on the first front-facing hit of each ray.
    pub fn probe_references_along_rays(
        &self,
        light: Lighting,
        rays: impl IntoIterator<Item = (Vec3, Vec3)>,
        samples: u32,
    ) -> Result<Vec<ProbeReference>, BakeError> {
        let receivers: Vec<_> = rays
            .into_iter()
            .filter_map(|(eye, dir)| {
                let (h, f0, roughness) = self.trace_reflection_surface(eye, dir)?;
                let view = dir.map(|x| -x);
                (!h.backface && dot(h.normal, view) > 0.).then(|| ReflectionReceiver {
                    position: std::array::from_fn(|a| eye[a] + dir[a] * h.distance),
                    geometric_normal: h.normal,
                    shading_normal: h.normal,
                    view,
                    f0,
                    roughness,
                })
            })
            .collect();
        let surfaces: Vec<_> = receivers
            .iter()
            .map(|r| SurfaceSample {
                position: r.position,
                normal: r.geometric_normal,
            })
            .collect();
        let diffuse = self.bake_irradiance(&surfaces, light, samples)?;
        let mut specular: Vec<_> = (0..receivers.len()).map(|_| None).collect();
        crate::reflections::parallel_fill(&mut specular, 8, |i| {
            Some(self.reflection_reference(&receivers[i], light, samples))
        });
        receivers
            .into_iter()
            .zip(diffuse)
            .zip(specular)
            .map(|((receiver, diffuse), result)| {
                Ok(ProbeReference {
                    receiver,
                    diffuse,
                    specular: result.unwrap()?,
                })
            })
            .collect()
    }
}
