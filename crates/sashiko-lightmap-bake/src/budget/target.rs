//! Estimate chart dimensions in world units before assigning any page addresses.
mod pilot;
use super::{
    BudgetLightmap, SceneBaker,
    geometry::Island,
    packing::{Footprint, Size},
    search, subdivision, trace_page, uv_charts,
};
use crate::{Mesh, Result};
use glam::Vec3;
use std::time::{Duration, Instant};

const SCALES: [f32; 6] = [0.125, 0.25, 0.5, 1., 2., 4.];
// Power-of-two pages supported by the renderer, including its addressing header.
const LIMIT: Size = [1024, 2048];

#[derive(Default)]
pub struct SurfaceTargetReport {
    pub area_by_density: [f64; 6],
    pub unmet_area: f64,
    pub dimension_limited_area: f64,
    pub accepted_cuts: usize,
    pub measure_time: Duration,
    pub layout_time: Duration,
}

struct Assigned {
    chart: Island,
    size: Size,
}
#[derive(Default)]
struct Page {
    charts: Vec<Island>,
    origins: Vec<Size>,
    sizes: Vec<Size>,
    extent: Size,
}

/// The selected dimensions, source-triangle mappings and final page addresses.
pub struct SurfacePlan {
    pages: std::vec::IntoIter<Page>,
    pub report: SurfaceTargetReport,
    samples: u32,
}

impl SurfacePlan {
    /// Page extents and receiver mesh indices for the cook's byte accounting.
    pub fn layouts(&self) -> impl Iterator<Item = (Size, impl Iterator<Item = usize> + '_)> {
        self.pages
            .as_slice()
            .iter()
            .map(|p| (p.extent, p.charts.iter().map(|c| c.faces[0].mesh)))
    }
}

fn dimensions(chart: &Island, density: f32) -> (Size, bool) {
    let raw = chart.extent.as_dvec2()
        * (f64::from(chart.area) / f64::from(chart.projected_area)).sqrt()
        * f64::from(density);
    let reduction = ((LIMIT[0] - 4) as f64 / raw.x)
        .min((LIMIT[1] - 4) as f64 / raw.y)
        .min(1.);
    (
        (raw * reduction)
            .to_array()
            .map(|v| v.round().max(1.) as usize),
        reduction < 1.,
    )
}

// Pack height-sorted shelves across the entire scene. Only final extents are
// rounded to powers of two; a sparse last page need not pay for a full page.
fn pages(mut assigned: Vec<Assigned>) -> Vec<Page> {
    assigned.sort_by_cached_key(|c| {
        let [w, h] = Footprint::new(c.size).outer;
        std::cmp::Reverse((h, w))
    });
    let mut pages = vec![];
    let mut page = Page::default();
    let (mut x, mut y, mut height) = (0usize, 0usize, 0usize);
    for a in assigned {
        let footprint = Footprint::new(a.size);
        let [w, h] = footprint.outer;
        x = x.next_multiple_of(footprint.grid);
        if x + w > LIMIT[0] {
            y += height;
            x = 0;
            height = 0;
        }
        let mut top = y.next_multiple_of(footprint.grid);
        if top + h > LIMIT[1] {
            pages.push(std::mem::take(&mut page));
            x = 0;
            y = 0;
            top = 0;
            height = 0;
        }
        page.origins
            .push([x + footprint.guard, top + footprint.guard]);
        page.charts.push(a.chart);
        page.sizes.push(a.size);
        x += w;
        height = height.max(top + h - y);
        page.extent[0] = page.extent[0].max(x.next_power_of_two());
        page.extent[1] = page.extent[1].max((top + h).next_power_of_two());
    }
    if !page.charts.is_empty() {
        pages.push(page);
    }
    pages
}

impl SceneBaker<'_> {
    /// Select all receiver charts before global packing. Mesh indices in the
    /// resulting draw records refer to the supplied receiver array.
    pub fn plan_surface(
        &mut self,
        meshes: &[Mesh],
        normals: &[Vec<[[f32; 3]; 3]>],
        uvs: &[Vec<[[f32; 2]; 3]>],
        density: f32,
        target: f32,
        samples: u32,
    ) -> Result<SurfacePlan> {
        if !(1..=4096).contains(&samples)
            || !target.is_normal()
            || target <= 0.
            || !density.is_normal()
            || density <= 0.
            || !(density * 4.).is_finite()
            || meshes.len() != normals.len()
            || meshes.len() != uvs.len()
            || meshes
                .iter()
                .zip(normals)
                .zip(uvs)
                .any(|((m, n), u)| m.triangles.len() != n.len() || n.len() != u.len())
        {
            return Err("invalid surface error target or receiver attributes".into());
        }
        let start = Instant::now();
        let mut charts = uv_charts::build(meshes, uvs, true)?;
        for f in charts.iter_mut().flat_map(|c| &mut c.faces) {
            f.source_normals = normals[f.mesh][f.source].map(Vec3::from);
        }
        let mut report = SurfaceTargetReport::default();
        let pilot_start = Instant::now();
        let mut sample = |points: &[crate::SurfaceSample], paths, seed| {
            search::trace(&mut self.0, points, paths, seed)
        };
        let curves = pilot::measure(&charts, density, samples, &mut sample)?;
        let area = charts.iter().map(|c| f64::from(c.area)).sum::<f64>();
        let mean = curves
            .iter()
            .zip(&charts)
            .map(|(m, c)| m.mean * f64::from(c.area))
            .sum::<f64>()
            / area.max(f64::MIN_POSITIVE);
        let floor = 0.01 * mean;
        let mut assigned = Vec::with_capacity(charts.len());
        // Keep conforming cuts within each connected receiver mesh.
        let mut it = charts.into_iter().zip(curves).peekable();
        while let Some((first, _)) = it.peek() {
            let mesh = first.faces[0].mesh;
            let mut group = Vec::new();
            let mut measures = Vec::new();
            while it.peek().is_some_and(|(c, _)| c.faces[0].mesh == mesh) {
                let (c, m) = it.next().unwrap();
                group.push(c);
                measures.push(m);
            }
            let mut cuts: Vec<_> = group
                .iter()
                .zip(&measures)
                .map(|(c, m)| {
                    (c.faces.len() <= 16
                        && dimensions(c, density).0.iter().product::<usize>() >= 128
                        && m.level(target, floor) > 0)
                        .then_some(m.cut)
                        .flatten()
                })
                .collect();
            while cuts.iter().any(Option::is_some) {
                let Some(split) = subdivision::subdivide(&group, &cuts) else {
                    break;
                };
                let children = pilot::measure(&split.charts, density, samples, &mut sample)?;
                let sizes: Vec<_> = split
                    .charts
                    .iter()
                    .zip(&children)
                    .map(|(c, m)| dimensions(c, density * SCALES[m.level(target, floor)]).0)
                    .collect();
                let seams = search::seam_loss(&split, &sizes, &mut sample, samples.min(256))?;
                let mut rejected = false;
                for (i, range) in split.children.iter().enumerate() {
                    if cuts[i].is_none() {
                        continue;
                    }
                    let parent = &measures[i];
                    let level = parent.level(target, floor);
                    let parent_size = dimensions(&group[i], density * SCALES[level]).0;
                    let cost = range
                        .clone()
                        .map(|j| Footprint::new(sizes[j]).area())
                        .sum::<usize>();
                    let loss = seams[i]
                        + range
                            .clone()
                            .map(|j| {
                                let m = &children[j];
                                m.loss(m.level(target, floor)) * f64::from(split.charts[j].area)
                            })
                            .sum::<f64>();
                    if range.len() != 2
                        || cost > Footprint::new(parent_size).area()
                        || loss >= parent.loss(level) * f64::from(group[i].area)
                    {
                        cuts[i] = None;
                        rejected = true;
                    }
                }
                if !rejected {
                    report.accepted_cuts += cuts.iter().flatten().count();
                    group = split.charts;
                    measures = children;
                    break;
                }
            }
            for (c, m) in group.into_iter().zip(measures) {
                let level = m.level(target, floor);
                let area = f64::from(c.area);
                report.area_by_density[level] += area;
                if !m.meets(level, target, floor) {
                    report.unmet_area += area;
                }
                let (size, limited) = dimensions(&c, density * SCALES[level]);
                if limited {
                    report.dimension_limited_area += area;
                }
                assigned.push(Assigned { chart: c, size });
            }
        }
        report.measure_time = pilot_start.elapsed();
        let pages = pages(assigned);
        report.layout_time = start.elapsed() - report.measure_time;
        Ok(SurfacePlan {
            pages: pages.into_iter(),
            report,
            samples,
        })
    }
    pub fn bake_next_surface_page(
        &mut self,
        plan: &mut SurfacePlan,
    ) -> Result<Option<BudgetLightmap>> {
        plan.pages
            .next()
            .map(|p| {
                trace_page(
                    &p.charts,
                    p.extent,
                    p.sizes,
                    p.origins,
                    &mut self.0,
                    plan.samples,
                    true,
                    self.1,
                )
            })
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::geometry::charts;
    use glam::Vec2;

    fn square(offset: f32) -> Mesh {
        let [a, b, c, d] = [
            [offset, 0., 0.],
            [offset + 1., 0., 0.],
            [offset + 1., 1., 0.],
            [offset, 1., 0.],
        ];
        Mesh {
            triangles: vec![[a, b, c], [a, c, d]],
            emission: [0.; 3],
            diffuse: [1.; 3],
        }
    }
    #[test]
    fn held_out_density_responds_to_localized_light() {
        let charts = charts(&[square(0.), square(2.)]).unwrap();
        let mut light = |p: &[crate::SurfaceSample], _, _| {
            Ok(p.iter()
                .map(|s| {
                    let [x, y, _] = s.position;
                    let band = if x > 2. && y < 0.5 {
                        (20. * x).sin().powi(2) * (2. * std::f32::consts::PI * y).sin().powi(2)
                    } else {
                        0.
                    };
                    Vec3::splat(1. + band)
                })
                .collect())
        };
        let measures = pilot::measure(&charts, 32., 128, &mut light).unwrap();
        assert_eq!(measures[0].level(0.02, 0.01), 0);
        assert!(measures[1].level(0.02, 0.01) > 0);
        assert!(measures[1].cut.is_some());
    }
    #[test]
    fn separate_pages_keep_original_faces_and_aligned_guards() {
        let charts = charts(&[square(0.), square(2.), square(4.)]).unwrap();
        let split = subdivision::subdivide(
            &charts,
            &[Some(subdivision::Cut { axis: 0, at: 0.5 }), None, None],
        )
        .unwrap();
        let pages = pages(
            split
                .charts
                .into_iter()
                .map(|chart| Assigned {
                    chart,
                    size: [800, 900],
                })
                .collect(),
        );
        assert_eq!(pages.len(), 2);
        let mut areas = [[0.; 2]; 3];
        for p in pages {
            let mut occupied = vec![false; p.extent[0] * p.extent[1]];
            for ((chart, size), origin) in p.charts.iter().zip(p.sizes).zip(p.origins) {
                let f = Footprint::new(size);
                let [x, y] = origin.map(|v| v - f.guard);
                assert_eq!([x % f.grid, y % f.grid], [0, 0]);
                for row in y..y + f.outer[1] {
                    for col in x..x + f.outer[0] {
                        assert!(!std::mem::replace(
                            &mut occupied[row * p.extent[0] + col],
                            true
                        ));
                    }
                }
                for face in &chart.faces {
                    let [a, b, c] = face.bary.map(|v| Vec2::new(v.y, v.z));
                    areas[face.mesh][face.source] += (b - a).perp_dot(c - a);
                }
            }
        }
        assert_eq!(areas, [[1.; 2]; 3]);
    }

    #[test]
    #[ignore = "requires a Vulkan ray-query device"]
    fn dark_receivers_share_a_page_at_the_coarsest_density() {
        let meshes = [square(0.), square(2.)];
        let normals = vec![vec![[Vec3::Z.to_array(); 3]; 2]; 2];
        let uvs = vec![
            vec![
                [[0., 0.], [1., 0.], [1., 1.]],
                [[0., 0.], [1., 1.], [0., 1.]]
            ];
            2
        ];
        let mut baker = SceneBaker::diffuse(&meshes, [0.; 3], 32).unwrap();
        let mut plan = baker
            .plan_surface(&meshes, &normals, &uvs, 32., 0.02, 32)
            .unwrap();
        assert_eq!(plan.report.area_by_density, [2., 0., 0., 0., 0., 0.]);
        assert_eq!(plan.report.unmet_area, 0.);
        assert_eq!(plan.layouts().count(), 1);
        let page = baker.bake_next_surface_page(&mut plan).unwrap().unwrap();
        assert_eq!(page.faces.len(), 4);
        assert!(page.rgba16f.iter().all(|v| v[..3] == [0; 3]));
        assert!(baker.bake_next_surface_page(&mut plan).unwrap().is_none());
        baker.finish().unwrap();
    }
}
