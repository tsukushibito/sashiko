//! Estimate chart dimensions in world units before assigning any page addresses.
mod layout;
mod pilot;
use super::{
    BudgetLightmap, SceneBaker,
    geometry::Island,
    packing::{Footprint, Size},
    search, subdivision, trace_page, uv_charts,
};
use crate::SurfaceSample;
use crate::{Mesh, Result};
use glam::Vec3;
pub use layout::SurfacePacking;
use std::time::{Duration, Instant};

const SCALES: [f32; 6] = [0.125, 0.25, 0.5, 1., 2., 4.];
// Power-of-two pages supported by the renderer, including its addressing header.
const LIMIT: Size = [1024, 2048];

/// Offline chart reconstruction criteria. A zero contrast weight disables the pair test.
#[derive(Clone, Copy, Default)]
pub struct SurfaceCriteria {
    pub direct: bool,
    pub contrast_weight: f32,
    pub extra_sites: ExtraSites,
    pub seed_offset: u32,
    /// Measure the chosen dimensions at a separate set of sites after selection.
    pub audit: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum ExtraSites {
    #[default]
    None,
    Uniform,
    NormalVariation,
}

type LightingSampler<'a> = dyn FnMut(&[SurfaceSample], u32, u32) -> Result<Vec<[Vec3; 2]>> + 'a;

#[derive(Default)]
pub struct SurfaceTargetReport {
    pub area_by_density: [f64; 6],
    pub unmet_area: f64,
    pub audit_unmet_area: Option<f64>,
    pub dimension_limited_area: f64,
    pub accepted_cuts: usize,
    pub rotated_charts: usize,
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
    rotated: Vec<bool>,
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

fn pages(assigned: Vec<Assigned>, policy: &SurfacePacking<'_>) -> Result<Vec<Page>> {
    let sizes = assigned.iter().map(|a| a.size).collect::<Vec<_>>();
    let owners = assigned
        .iter()
        .map(|a| policy.mesh_placements[a.chart.faces[0].mesh])
        .collect::<Vec<_>>();
    let layout = layout::choose(&sizes, &owners, policy)?;
    let mut assigned = assigned.into_iter().map(Some).collect::<Vec<_>>();
    Ok(layout
        .into_iter()
        .map(|sheet| {
            let mut page = Page {
                extent: sheet.extent,
                ..Default::default()
            };
            for slot in sheet.slots {
                let a = assigned[slot.chart].take().unwrap();
                page.charts.push(a.chart);
                page.origins.push(slot.origin);
                page.sizes.push(a.size);
                page.rotated.push(slot.rotated);
            }
            page
        })
        .collect())
}

impl SceneBaker<'_> {
    /// Select all receiver charts before global packing. Mesh indices in the
    /// resulting draw records refer to the supplied receiver array.
    #[allow(clippy::too_many_arguments)]
    pub fn plan_surface(
        &mut self,
        meshes: &[Mesh],
        normals: &[Vec<[[f32; 3]; 3]>],
        uvs: &[Vec<[[f32; 2]; 3]>],
        density: f32,
        target: f32,
        samples: u32,
        criteria: SurfaceCriteria,
        packing: SurfacePacking<'_>,
    ) -> Result<SurfacePlan> {
        if !criteria.contrast_weight.is_finite()
            || criteria.contrast_weight < 0.
            || !(1..=4096).contains(&samples)
            || !target.is_normal()
            || target <= 0.
            || !density.is_normal()
            || density <= 0.
            || !(density * 4.).is_finite()
            || meshes.len() != packing.mesh_placements.len()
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
        let mut sample = |points: &[SurfaceSample], paths, seed| {
            let mut values = Vec::with_capacity(points.len());
            for chunk in points.chunks(super::RECEIVER_BATCH) {
                for pair in self.0.sample_with_parameters(chunk, [paths, seed])? {
                    let rgb = pair.map(|p| Vec3::new(p[0], p[1], p[2]));
                    if rgb.iter().any(|v| !v.is_finite()) {
                        return Err("nonfinite pilot lighting".into());
                    }
                    values.push([rgb[1], rgb[0]]);
                }
            }
            Ok(values)
        };
        let curves = pilot::measure(&charts, density, samples, criteria, &mut sample)?;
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
                let children =
                    pilot::measure(&split.charts, density, samples, criteria, &mut sample)?;
                let sizes: Vec<_> = split
                    .charts
                    .iter()
                    .zip(&children)
                    .map(|(c, m)| dimensions(c, density * SCALES[m.level(target, floor)]).0)
                    .collect();
                let mut seams = vec![0.; group.len()];
                for component in 0..=usize::from(criteria.direct) {
                    let mut channel = |p: &[SurfaceSample], paths, seed: u32| {
                        Ok(sample(p, paths, seed.wrapping_add(criteria.seed_offset))?
                            .iter()
                            .map(|rgb| rgb[component])
                            .collect())
                    };
                    let losses = search::seam_loss(&split, &sizes, &mut channel, samples.min(256))?;
                    for (total, loss) in seams.iter_mut().zip(losses) {
                        *total = f64::max(*total, loss);
                    }
                }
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
            let audit = if criteria.audit {
                let independent = SurfaceCriteria {
                    extra_sites: ExtraSites::None,
                    seed_offset: criteria.seed_offset.wrapping_add(3079),
                    ..criteria
                };
                Some(pilot::measure(
                    &group,
                    density,
                    samples,
                    independent,
                    &mut sample,
                )?)
            } else {
                None
            };
            for (i, (c, m)) in group.into_iter().zip(measures).enumerate() {
                let level = m.level(target, floor);
                let area = f64::from(c.area);
                if let Some(check) = &audit {
                    let unmet = report.audit_unmet_area.get_or_insert(0.);
                    if !check[i].meets(level, target, floor) {
                        *unmet += area;
                    }
                }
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
        let pages = pages(assigned, &packing)?;
        report.rotated_charts = pages
            .iter()
            .flat_map(|p| &p.rotated)
            .filter(|&&r| r)
            .count();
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
        let Some(p) = plan.pages.as_slice().first() else {
            return Ok(None);
        };
        let page = trace_page(
            &p.charts,
            p.extent,
            &p.sizes,
            &p.origins,
            Some(&p.rotated),
            &mut self.0,
            plan.samples,
            true,
            self.1,
        )?;
        plan.pages.next();
        Ok(Some(page))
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
                    [Vec3::splat(1. + band), Vec3::ZERO]
                })
                .collect())
        };
        let measures =
            pilot::measure(&charts, 32., 128, SurfaceCriteria::default(), &mut light).unwrap();
        assert_eq!(measures[0].level(0.02, 0.01), 0);
        assert!(measures[1].level(0.02, 0.01) > 0);
        assert!(measures[1].cut.is_some());
    }
    #[test]
    fn combined_criteria_distinguish_flat_ramps_colored_bands_and_direct_edges() {
        let mesh = charts(&[square(0.)]).unwrap();
        let level = |criteria, signal: fn(f32, f32) -> [Vec3; 2]| {
            let mut sampler = |points: &[SurfaceSample], _, _| {
                Ok(points
                    .iter()
                    .map(|p| signal(p.position[0], p.position[1]))
                    .collect())
            };
            pilot::measure(&mesh, 32., 128, criteria, &mut sampler).unwrap()[0].level(0.1, 0.01)
        };
        let combined = SurfaceCriteria {
            direct: true,
            contrast_weight: 4.,
            ..Default::default()
        };
        assert_eq!(level(combined, |_, _| [Vec3::ONE; 2]), 0);
        assert_eq!(level(combined, |x, _| [Vec3::splat(1. + 0.05 * x); 2]), 0);
        let stripes = |x: f32, _: f32| {
            let t = if (x * 20.).fract() < 0.35 { 0.3 } else { -0.3 };
            [Vec3::new(1. + t, 1. - t, 1.), Vec3::ONE]
        };
        assert!(level(combined, stripes) > 0);
        let edge = |x: f32, _: f32| [Vec3::ONE, Vec3::splat(if x < 0.48 { 0. } else { 2. })];
        assert_eq!(level(SurfaceCriteria::default(), edge), 0);
        assert!(level(combined, edge) > 0);
        let narrow = |x: f32, _: f32| {
            [
                Vec3::splat(if (0.45..0.55).contains(&x) { 2. } else { 1. }),
                Vec3::ONE,
            ]
        };
        assert!(level(combined, narrow) > 0);
    }

    fn test_policy(ids: &[usize]) -> SurfacePacking<'_> {
        SurfacePacking {
            mesh_placements: ids,
            max_raw_bytes: None,
            page_bytes: &|[w, h], _| Ok(((w * h) as u64, (w * h * 16) as u64)),
        }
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
            &test_policy(&[0, 1, 2]),
        )
        .unwrap();
        assert_eq!(pages.len(), 2);
        let mut areas = [[0.; 2]; 3];
        for p in pages {
            let mut occupied = vec![false; p.extent[0] * p.extent[1]];
            for (((chart, mut size), origin), rotated) in
                p.charts.iter().zip(p.sizes).zip(p.origins).zip(p.rotated)
            {
                if rotated {
                    size.swap(0, 1);
                }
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
            .plan_surface(
                &meshes,
                &normals,
                &uvs,
                32.,
                0.02,
                32,
                SurfaceCriteria::default(),
                test_policy(&[0, 1]),
            )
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
