use crate::{BakeScene, SurfaceSample};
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
}
