use super::{Layout, Mesh, Result};
use glam::Vec3;
use sashiko_lighting_bake::OpaqueSurfaceKernel;

const SHADER: &[u8] = include_bytes!("../shaders/diffuse.comp.spv");

pub struct Lightmap {
    pub layout: Layout,
    /// Row-major linear RGB E/pi for each atlas texel. Row zero is V=0.
    pub direct: Vec<[f32; 3]>,
    pub indirect: Vec<[f32; 3]>,
    pub device: String,
    pub driver: String,
}

pub(crate) fn kernel(meshes: &[Mesh], sky: [f32; 3], samples: u32) -> Result<OpaqueSurfaceKernel> {
    if !(1..=4096).contains(&samples) || sky.iter().any(|&x| !x.is_finite() || x < 0.) {
        return Err("invalid fixed path count or sky radiance".into());
    }
    let mut triangles = Vec::new();
    let mut records = Vec::new();
    let mut power = 0f64;
    for mesh in meshes {
        if mesh.diffuse.iter().any(|x| !(0.0..=1.0).contains(x))
            || mesh.emission.iter().any(|x| !x.is_finite() || *x < 0.)
        {
            return Err("invalid diffuse material".into());
        }
        let luminance = Vec3::from(mesh.emission).dot(Vec3::new(0.2126, 0.7152, 0.0722));
        for &triangle in &mesh.triangles {
            let [a, b, c] = triangle.map(Vec3::from);
            let area = (b - a).cross(c - a).length() * 0.5;
            if !area.is_normal() {
                return Err("invalid world-space triangle area".into());
            }
            power += f64::from(luminance) * f64::from(area);
            records.push((area, power, mesh.diffuse, mesh.emission));
            triangles.push(triangle);
        }
    }
    let count = u32::try_from(triangles.len())?;
    let mut data = Vec::new();
    data.extend(sky.into_iter().chain([0.]).flat_map(f32::to_le_bytes));
    data.extend(
        [count, samples, 0, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes),
    );
    let mut previous = 0.;
    for (triangle, (area, cumulative, albedo, emission)) in triangles.iter().zip(records) {
        let cdf = if power > 0. {
            (cumulative / power) as f32
        } else {
            0.
        };
        let probability = cdf - previous;
        if emission.iter().any(|&v| v > 0.) && probability <= 0. {
            return Err("emitter probability below FP32 precision".into());
        }
        previous = cdf;
        for (v, w) in
            triangle
                .iter()
                .copied()
                .chain([albedo, emission])
                .zip([area, cdf, probability, 0., 0.])
        {
            data.extend(v.into_iter().chain([w]).flat_map(f32::to_le_bytes));
        }
    }
    // SAFETY: The checked-in kernel has three std430 buffers and one TLAS.
    // Its CDF search is bounded by count, primitive IDs index the same triangle
    // order as the BLAS, and each 64-lane group writes one 32-byte result.
    unsafe { OpaqueSurfaceKernel::new(&triangles, data, SHADER) }
}

/// Evaluate exact world-space receivers independently of UV rasterization.
/// Each pair contains direct and indirect linear E/pi, respectively.
pub fn sample_points(
    meshes: &[Mesh],
    sky: [f32; 3],
    samples: u32,
    points: &[crate::SurfaceSample],
) -> Result<Vec<[[f32; 3]; 2]>> {
    let points = points
        .iter()
        .map(|p| {
            if !Vec3::from(p.position).is_finite() {
                return Err("nonfinite receiver position".into());
            }
            let n = Vec3::from(p.normal)
                .try_normalize()
                .ok_or("invalid receiver normal")?;
            Ok(crate::SurfaceSample {
                position: p.position,
                normal: n.to_array(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let mut kernel = kernel(meshes, sky, samples)?;
    let output = kernel.sample(&points)?;
    kernel.finish()?;
    Ok(output
        .into_iter()
        .map(|v| v.map(|[r, g, b, _]| [r, g, b]))
        .collect())
}

/// Generate a uniform-density UV atlas and trace fixed path counts per texel.
/// Receiver albedo is excluded from both signals; later hits use their material.
pub fn bake_uniform(
    meshes: &[Mesh],
    sky: [f32; 3],
    samples: u32,
    density: u32,
) -> Result<Lightmap> {
    let layout = Layout::new(meshes, density)?;
    let mut kernel = kernel(meshes, sky, samples)?;
    let device = kernel.execution().device.clone();
    let driver = kernel.execution().driver.clone();
    let [width, height] = layout.size;
    let mut direct = vec![[0.; 3]; width * height];
    let mut indirect = direct.clone();
    for chart in &layout.charts {
        let [w, h] = chart.size;
        let [x, y] = chart.origin;
        for start in (0..w * h).step_by(256) {
            let points: Vec<_> = (start..(start + 256).min(w * h))
                .map(|i| chart.receiver(i % w, i / w))
                .collect();
            for (i, [d, b]) in (start..).zip(kernel.sample(&points)?) {
                let dst = (y + i / w) * width + x + i % w;
                if d.iter().chain(&b).any(|v| !v.is_finite()) {
                    return Err("nonfinite lightmap result".into());
                }
                direct[dst] = [d[0], d[1], d[2]];
                indirect[dst] = [b[0], b[1], b[2]];
            }
        }
        for page in [&mut direct, &mut indirect] {
            for row in y..y + h {
                page[row * width + x - 1] = page[row * width + x];
                page[row * width + x + w] = page[row * width + x + w - 1];
            }
            for (source, target) in [(y, y - 1), (y + h - 1, y + h)] {
                let start = source * width + x - 1;
                page.copy_within(start..start + w + 2, target * width + x - 1);
            }
        }
    }
    kernel.finish()?;
    Ok(Lightmap {
        layout,
        direct,
        indirect,
        device,
        driver,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Vulkan ray-query device"]
    fn analytic_sky_excludes_receiver_albedo() {
        let mesh = Mesh {
            triangles: vec![[[0., 0., 0.], [0., 0., 1.], [1., 0., 0.]]],
            diffuse: [0.1, 0.5, 0.9],
            emission: [0.; 3],
        };
        let sky = [0.25, 0.5, 1.];
        let result = bake_uniform(&[mesh], sky, 65, 2).unwrap();
        let [x, y] = result.layout.charts[0].origin;
        let i = y * result.layout.size[0] + x;
        assert_eq!(result.direct[i], sky);
        assert_eq!(result.indirect[i], [0.; 3]);
    }
}
