use crate::{BakeScene, SurfaceSample};
use std::error::Error;
impl BakeScene {
    /// World-space sky visibility in the 24 directions used by the receiver shader.
    /// The surface normal must be unit length and face the receiving side.
    pub fn surface_sky_mask(&self, job: SurfaceSample) -> u32 {
        let origin = crate::transport::offset(job.position, job.normal);
        let mut mask = 0;
        for bit in 0..24 {
            let d = [
                if bit & 4 == 0 { 1. } else { -1. },
                if bit & 2 == 0 { 0.5 } else { -0.5 },
                if bit & 1 == 0 { 0.5 } else { -0.5 },
            ];
            let [x, y, z] = d.map(|v| v * 0.816_496_6);
            let ray = match bit / 8 {
                0 => [x, y, z],
                1 => [z, x, y],
                _ => [y, z, x],
            };
            if crate::dot(ray, job.normal) > 0. && self.trace(origin, ray, f32::INFINITY).is_none()
            {
                mask |= 1 << bit;
            }
        }
        mask
    }

    pub(crate) fn integrate_surface<const N: usize>(
        &self,
        jobs: &[SurfaceSample],
        lights: [crate::Lighting; N],
        rays: u32,
    ) -> Result<Vec<[[f32; 4]; N]>, Box<dyn Error>> {
        let mut output = vec![[[0.; 4]; N]; jobs.len()];
        for (i, light) in lights.into_iter().enumerate() {
            for (texel, rgb) in output
                .iter_mut()
                .zip(self.bake_irradiance(jobs, light, rays)?)
            {
                texel[i][..3].copy_from_slice(&rgb);
            }
        }
        for (job, keys) in jobs.iter().zip(&mut output) {
            let mask = self.surface_sky_mask(*job);
            for rgba in keys {
                rgba[3] = mask as f32;
            }
        }
        Ok(output)
    }
}

#[derive(Default, Clone, Copy)]
pub struct DispatchTiming {
    pub gpu: std::time::Duration,
    pub wait: std::time::Duration,
    pub transfer: std::time::Duration,
    pub missing_gpu: bool,
    /// Extra counters for the synchronous Vulkan ray-query executor.
    #[cfg(feature = "vulkan")]
    pub ray_query: RayQueryTiming,
}
#[cfg(feature = "vulkan")]
#[derive(Default, Clone, Copy)]
pub struct RayQueryTiming {
    pub dispatches: u64,
    pub receivers: u64,
    pub upload: std::time::Duration,
    pub readback: std::time::Duration,
    pub record_submit: std::time::Duration,
    /// Host-observed time from fence return to the next queue submission in this period.
    pub between_submits: std::time::Duration,
}
pub(crate) enum SurfaceTransport<'a, const N: usize> {
    Cpu(&'a BakeScene, [crate::Lighting; N], u32),
    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    Compute(Box<crate::gpu::Transport<N>>),
    #[cfg(feature = "vulkan")]
    RayQuery(Box<crate::ray_query::Transport<N>>),
}
impl<'a, const N: usize> SurfaceTransport<'a, N> {
    pub fn new(
        scene: &'a BakeScene,
        lights: [crate::Lighting; N],
        backend: crate::BakeBackend,
        rays: u32,
    ) -> Result<Self, Box<dyn Error>> {
        use crate::BakeBackend;
        #[cfg(feature = "vulkan")]
        if matches!(
            backend,
            BakeBackend::Vulkan | BakeBackend::Auto | BakeBackend::VulkanRayQuery
        ) {
            match crate::ray_query::Transport::prepare(scene, lights, rays) {
                Ok(Some(hw)) => return Ok(Self::RayQuery(Box::new(hw))),
                Ok(None) if backend == BakeBackend::VulkanRayQuery => {
                    return Err("Vulkan ray queries unavailable".into());
                }
                Err(e) if backend == BakeBackend::Auto => {
                    eprintln!("Ray query initialization: {e}")
                }
                Err(e) => return Err(e),
                Ok(None) => {}
            }
        }
        #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
        if let Some(gpu) = crate::gpu::Transport::prepare(backend, scene, lights, rays, None)? {
            return Ok(Self::Compute(Box::new(gpu)));
        }
        if !matches!(backend, BakeBackend::Auto | BakeBackend::Cpu) {
            return Err("requested GPU backend unavailable".into());
        }
        Ok(Self::Cpu(scene, lights, rays))
    }
    pub fn trace(
        &mut self,
        jobs: &[SurfaceSample],
        values: &mut Vec<[[f32; 4]; N]>,
    ) -> Result<(), Box<dyn Error>> {
        match self {
            Self::Cpu(scene, lights, rays) => {
                values.extend(scene.integrate_surface(jobs, *lights, *rays)?)
            }
            #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
            Self::Compute(gpu) => {
                values.extend(gpu.trace(jobs, 0.)?.as_chunks::<N>().0.iter().copied())
            }
            #[cfg(feature = "vulkan")]
            Self::RayQuery(hw) => hw.trace(jobs, values)?,
        }
        Ok(())
    }
    pub fn enable_timing(&mut self) -> Result<(), Box<dyn Error>> {
        match self {
            Self::Cpu(..) => Ok(()),
            #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
            Self::Compute(g) => g.enable_timing(),
            #[cfg(feature = "vulkan")]
            Self::RayQuery(g) => g.enable_timing(),
        }
    }
    pub fn take_timing(&mut self) -> DispatchTiming {
        match self {
            Self::Cpu(..) => DispatchTiming {
                missing_gpu: true,
                ..Default::default()
            },
            #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
            Self::Compute(g) => g.take_timing(),
            #[cfg(feature = "vulkan")]
            Self::RayQuery(g) => g.take_timing(),
        }
    }
    pub fn finish(self) -> Result<(), Box<dyn Error>> {
        match self {
            Self::Cpu(..) => Ok(()),
            #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
            Self::Compute(gpu) => gpu.finish(),
            #[cfg(feature = "vulkan")]
            Self::RayQuery(hw) => hw.finish(),
        }
    }
}

impl BakeScene {
    /// Evaluate specified world-space receivers with the production surface transport.
    pub fn sample_surface_irradiance(
        &self,
        points: &[SurfaceSample],
        light: crate::Lighting,
        settings: crate::ProbeSettings,
    ) -> Result<Vec<crate::Vec3>, Box<dyn Error>> {
        let mut bake =
            self.prepare_surface_bake([light], settings.backend, settings.rays_per_probe)?;
        let output = bake.sample_points(points)?;
        bake.finish()?;
        Ok(output.into_iter().map(|[[r, g, b, _]]| [r, g, b]).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn check_wall(backend: crate::BakeBackend) -> Result<(), Box<dyn Error>> {
        let vertices = [
            [1., -20., -20.],
            [1., 20., -20.],
            [1., 20., 20.],
            [1., -20., 20.],
        ];
        let walls = [[0, 1, 2], [0, 2, 3]].map(|face| crate::Triangle {
            positions: face.map(|i| vertices[i]),
            uv: [[0.; 2]; 3],
            material: 0,
        });
        let scene =
            BakeScene::new(walls.to_vec(), vec![crate::Material::default()], vec![]).unwrap();
        let jobs = [SurfaceSample {
            position: [0.; 3],
            normal: [0., 1., 0.],
        }];
        let mut bake =
            scene.prepare_surface_bake(crate::Lighting::uniform_sky([1.; 3]), backend, 4)?;
        let result = bake.sample_points(&jobs)?;
        bake.finish()?;
        let mask = result[0][0][3] as u32;
        // Low eight bits are the +X and -X cube faces in that order.
        assert_eq!(mask & 255, 0b0011_0000);
        Ok(())
    }

    #[test]
    fn wall_blocks_only_its_side_of_the_receiver_hemisphere() -> Result<(), Box<dyn Error>> {
        check_wall(crate::BakeBackend::Cpu)
    }

    #[cfg(feature = "vulkan")]
    #[test]
    #[ignore = "requires Vulkan compute and hardware ray queries"]
    fn vulkan_surface_sky_visibility() -> Result<(), Box<dyn Error>> {
        check_wall(crate::BakeBackend::VulkanSoftware)?;
        check_wall(crate::BakeBackend::VulkanRayQuery)
    }

    #[cfg(all(windows, feature = "d3d12"))]
    #[test]
    #[ignore = "requires a D3D12 GPU"]
    fn d3d12_surface_sky_visibility() -> Result<(), Box<dyn Error>> {
        check_wall(crate::BakeBackend::D3D12)
    }
}
