use crate::{Mesh, Result};
use glam::{Vec2, Vec3};

/// Rectangular allocation excluding the one-texel gutter. Triangle UVs follow
/// the source mesh's triangle and corner order and address the complete page.
pub struct Chart {
    pub mesh: usize,
    pub first_triangle: usize,
    pub origin: [usize; 2],
    pub size: [usize; 2],
    pub uv: Vec<[[f32; 2]; 3]>,
    normal: Vec3,
    tangent: Vec3,
    bitangent: Vec3,
    anchor: Vec3,
    min: Vec2,
    extent: Vec2,
    local: Vec<[Vec2; 3]>,
}

pub struct Layout {
    pub size: [usize; 2],
    pub charts: Vec<Chart>,
}

fn normal(t: [Vec3; 3]) -> Result<Vec3> {
    (t[1] - t[0])
        .cross(t[2] - t[0])
        .try_normalize()
        .ok_or_else(|| "degenerate or nonfinite triangle".into())
}

fn shares_edge(a: [Vec3; 3], b: [Vec3; 3]) -> bool {
    (0..3).any(|i| (0..3).any(|j| a[i] == b[(j + 1) % 3] && a[(i + 1) % 3] == b[j]))
}

impl Chart {
    fn new(mesh: usize, first: usize, input: &[[[f32; 3]; 3]], density: u32) -> Result<Self> {
        let vertices = input[0].map(Vec3::from);
        let n = normal(vertices)?;
        let axis = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
        let tangent = (axis - n * n.dot(axis)).normalize();
        let bitangent = n.cross(tangent);
        let anchor = vertices[0];
        let project = |p: Vec3| Vec2::new((p - anchor).dot(tangent), (p - anchor).dot(bitangent));
        let mut local = vec![vertices.map(project)];
        if let Some(next) = input.get(1) {
            let other = next.map(Vec3::from);
            if shares_edge(vertices, other) && normal(other)?.dot(n) >= 1.0 - 1e-6 {
                local.push(other.map(project));
            }
        }
        let min = local
            .iter()
            .flatten()
            .copied()
            .fold(Vec2::INFINITY, Vec2::min);
        let max = local
            .iter()
            .flatten()
            .copied()
            .fold(Vec2::NEG_INFINITY, Vec2::max);
        let extent = max - min;
        let pixels = (extent * density as f32).ceil().max(Vec2::ONE);
        if !extent.is_finite() || extent.min_element() <= 0. || pixels.max_element() > 4094. {
            return Err("invalid chart bounds or chart exceeds M1 page limit".into());
        }
        Ok(Self {
            mesh,
            first_triangle: first,
            origin: [0; 2],
            size: pixels.to_array().map(|v| v as usize),
            uv: vec![],
            normal: n,
            tangent,
            bitangent,
            anchor,
            min,
            extent,
            local,
        })
    }

    /// Nearest point on the chart for a texel outside its triangles. This also
    /// extends sloping triangle edges into the unused part of their rectangle.
    pub(crate) fn receiver(&self, x: usize, y: usize) -> sashiko_lighting_bake::SurfaceSample {
        let uv = Vec2::new(
            (x as f32 + 0.5) / self.size[0] as f32,
            (y as f32 + 0.5) / self.size[1] as f32,
        );
        let p = self.min + uv * self.extent;
        let mut closest = p;
        let mut distance = f32::INFINITY;
        for tri in &self.local {
            let edges = [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])];
            if edges.iter().all(|&(a, b)| (b - a).perp_dot(p - a) >= 0.) {
                closest = p;
                break;
            }
            for (a, b) in edges {
                let e = b - a;
                let q = a + e * (e.dot(p - a) / e.length_squared()).clamp(0., 1.);
                if p.distance_squared(q) < distance {
                    distance = p.distance_squared(q);
                    closest = q;
                }
            }
        }
        sashiko_lighting_bake::SurfaceSample {
            position: (self.anchor + self.tangent * closest.x + self.bitangent * closest.y)
                .to_array(),
            normal: self.normal.to_array(),
        }
    }
}

impl Layout {
    pub fn new(meshes: &[Mesh], density: u32) -> Result<Self> {
        if density == 0 {
            return Err("zero texel density".into());
        }
        let mut charts = Vec::new();
        for (mesh, source) in meshes.iter().enumerate() {
            let mut first = 0;
            while first < source.triangles.len() {
                let chart = Chart::new(mesh, first, &source.triangles[first..], density)?;
                first += chart.local.len();
                charts.push(chart);
            }
        }
        if charts.is_empty() {
            return Err("empty lightmap scene".into());
        }
        charts.sort_by_key(|c| std::cmp::Reverse(c.size[1]));
        let area: u64 = charts
            .iter()
            .map(|c| ((c.size[0] + 2) * (c.size[1] + 2)) as u64)
            .sum();
        if area > 4096 * 4096 {
            return Err("scene exceeds M1 single page limit".into());
        }
        let mut width = (area.isqrt() as usize)
            .max(charts.iter().map(|c| c.size[0] + 2).max().unwrap())
            .next_power_of_two();
        let height = loop {
            let (mut x, mut y, mut row) = (0, 0, 0);
            for chart in &mut charts {
                let [w, h] = chart.size;
                if x + w + 2 > width {
                    y += row;
                    x = 0;
                    row = 0;
                }
                chart.origin = [x + 1, y + 1];
                x += w + 2;
                row = row.max(h + 2);
            }
            if y + row <= 4096 {
                break (y + row).next_power_of_two();
            }
            if width == 4096 {
                return Err("charts do not fit M1 page".into());
            }
            width *= 2;
        };
        let page = Vec2::new(width as f32, height as f32);
        for chart in &mut charts {
            let origin = Vec2::from_array(chart.origin.map(|v| v as f32));
            let size = Vec2::from_array(chart.size.map(|v| v as f32));
            chart.uv = chart
                .local
                .iter()
                .map(|t| {
                    t.map(|p| ((origin + (p - chart.min) / chart.extent * size) / page).to_array())
                })
                .collect();
        }
        Ok(Self {
            size: [width, height],
            charts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotated_pair_shares_a_chart_and_reconstructs_its_centre() {
        let a = [0., 0., 0.];
        let b = [1., 1., 0.];
        let c = [1., 1., 2.];
        let d = [0., 0., 2.];
        let mesh = Mesh {
            triangles: vec![[a, b, c], [a, c, d]],
            diffuse: [1.; 3],
            emission: [0.; 3],
        };
        let layout = Layout::new(&[mesh], 1).unwrap();
        assert_eq!(layout.charts.len(), 1);
        let chart = &layout.charts[0];
        assert_eq!(chart.uv[0][0], chart.uv[1][0]);
        assert_eq!(chart.uv[0][2], chart.uv[1][1]);
        let p = |x, y| Vec3::from(chart.receiver(x, y).position);
        let centre = (p(0, 0) + p(chart.size[0] - 1, chart.size[1] - 1)) * 0.5;
        assert!(centre.distance(Vec3::new(0.5, 0.5, 1.)) < 1e-5);
    }
}
