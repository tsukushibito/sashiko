use super::*;
use assess::Point;
use glam::Vec3;

struct Fit<'a> {
    full: &'a MaterialTemplate,
    points: &'a [Point],
}

impl Fit<'_> {
    fn slot(&self, map: &Texture, kind: SampleKind) -> Option<usize> {
        self.full
            .maps()
            .iter()
            .position(|m| m.texture == *map && m.kind == kind)
    }

    fn weights(&self, scalar: &Scalar) -> impl Iterator<Item = f32> + '_ {
        let scale = scalar.factor().value();
        let map = match scalar {
            Scalar::Map {
                texture, channel, ..
            } => self
                .slot(texture, SampleKind::Linear)
                .map(|i| (i, *channel)),
            _ => None,
        };
        self.points
            .iter()
            .map(move |p| scale * map.map_or(1., |(i, c)| p.texels[i][c as usize]))
    }

    fn variance(&self, normal: &NormalMap, weight: &Scalar) -> f32 {
        let Some(slot) = self.slot(&normal.texture, SampleKind::Normal) else {
            return 0.;
        };
        let scale = normal.scale.value();
        self.points
            .iter()
            .zip(self.weights(weight))
            .map(|(p, w)| {
                let n = crate::reference::decode_normal(p.texels[slot], normal.encoding, scale);
                n.truncate().length_squared() * w * w
            })
            .sum::<f32>()
            / self.points.len() as f32
    }

    fn fold_detail(&self, mat: &mut Material, drop_base_normal: bool) {
        let mut variance = 0.;
        if let Some(detail) = mat.detail_normal.take() {
            variance += self.variance(&detail, &mat.detail_weight);
        }
        if drop_base_normal && let Some(n) = mat.normal.take() {
            variance += self.variance(&n, &Scalar::fixed(1.));
        }
        // Add unresolved tangent-plane variance to the squared GGX width.
        // Preserve spatial roughness when it is itself a texture.
        if variance > 0. && mat.roughness.map().is_none() {
            let r = mat.roughness.factor().value();
            mat.roughness = (r.powi(4) + variance).min(1.).sqrt().sqrt().into();
        }
        // Multiplication cannot change a fixed zero. Turning it into a
        // uniform would also revive its eliminated texture binding.
        if let Some(detail) = mat.detail_color.take()
            && !mat.base_color.is_fixed_zero()
        {
            let color = Vec3::from(detail.factor().value());
            let map = detail.map().and_then(|t| self.slot(t, SampleKind::Srgb));
            let mean = self
                .points
                .iter()
                .zip(self.weights(&mat.detail_weight))
                .map(|(p, w)| {
                    let texel = map.map_or(Vec3::ONE, |i| Vec3::from_slice(&p.texels[i]));
                    Vec3::ONE.lerp(color * texel, w)
                })
                .sum::<Vec3>()
                / self.points.len() as f32;
            let base = mean * Vec3::from(mat.base_color.factor().value());
            let factor = Factor::Value(base.clamp(Vec3::ZERO, Vec3::ONE).to_array());
            match &mut mat.base_color {
                Color::Factor(f) | Color::Map { factor: f, .. } => *f = factor,
            }
        }
    }

    fn reduce(&self, source: &MaterialGraph, drop_base_normal: bool) -> MaterialGraph {
        let mut graph = source.clone();
        for node in &mut graph.nodes {
            match node {
                Node::Surface { material } => self.fold_detail(material, drop_base_normal),
                Node::Layer {
                    layer: Layer::Coat(c),
                    ..
                } if drop_base_normal => {
                    c.normal = None;
                }
                _ => {}
            }
        }
        graph
    }
}

/// Approximate a constant composite by the normal-incidence projection shared
/// with indirect transport. The directional comparison is still mandatory.
fn project(graph: &MaterialGraph, s: Response) -> MaterialGraph {
    let metal = s.metallic.clamp(0., 1.);
    let f0 = Vec3::from(s.f0);
    let albedo = if metal < 1. {
        (Vec3::from(s.diffuse) / (1. - metal)).clamp(Vec3::ZERO, Vec3::ONE)
    } else {
        f0
    };
    let mut single = Material::dielectric()
        .base_color(albedo.to_array())
        .metallic(metal)
        .roughness(s.roughness);
    if metal < 1. {
        let tint = ((f0 - metal * albedo) / (1. - metal)).clamp(Vec3::ZERO, Vec3::ONE);
        let peak = tint.max_element().clamp(0.04, 0.9999);
        if peak > 0.04 + f32::EPSILON {
            single.ior = ((1. + peak.sqrt()) / (1. - peak.sqrt())).into();
        }
        if !tint.abs_diff_eq(Vec3::splat(peak), f32::EPSILON) {
            single.specular_color = (tint / peak).min(Vec3::ONE).to_array().into();
        }
    }
    single.ao = Scalar::fixed(s.ao);
    let mut reduced = MaterialGraph::from(single);
    reduced.coverage.clone_from(&graph.coverage);
    reduced
}

pub(super) fn choose(
    graph: &MaterialGraph,
    full: &MaterialTemplate,
    mut report: LodReport,
    sample: impl FnMut(usize, &MapBinding, [f32; 2]) -> Option<[f32; 4]>,
) -> Result<Assessment> {
    use LodDecision::*;
    if report.full.operations == 1 && report.full.normals == 0 {
        return Ok(Assessment {
            report,
            automatic: None,
        });
    }
    let Some(points) = assess::probe(full, sample)? else {
        report.decision = MissingSamples;
        return Ok(Assessment {
            report,
            automatic: None,
        });
    };
    if points.is_empty() {
        report.decision = NoCoverage;
        return Ok(Assessment {
            report,
            automatic: None,
        });
    }

    // Bounded alternatives, cheapest first. Failure of a more aggressive fit
    // does not prevent just removing fine detail.
    let fit = Fit {
        full,
        points: &points,
    };
    let mut variants = Vec::new();
    if full.operations().len() > 1 && full.maps().is_empty() {
        variants.push(project(graph, points[0].projection()));
    }
    let stripped = fit.reduce(graph, true);
    let mut substrate = stripped.clone();
    while let Node::Layer { base, .. } = substrate.nodes[substrate.output.0] {
        substrate.output = base;
    }
    if substrate.output != graph.output {
        variants.push(substrate);
    }
    variants.push(stripped);
    if report.full.normals > 0 {
        variants.push(fit.reduce(graph, false));
    }
    variants.dedup();
    for candidate in variants {
        if check_lod_pair(graph, &candidate).is_err() {
            continue;
        }
        // A projection is speculative. A numerically invalid fit must not
        // invalidate the original material or suppress a safer alternative.
        let Ok(t) = candidate.compile() else { continue };
        let cost = LodCost::of(&t);
        if !cost.improves(report.full) {
            continue;
        }
        let Ok(slots) = distant_map_indices(full, &t) else {
            continue;
        };
        let Ok(error) = assess::compare(&t, &slots, &points) else {
            if report.error.is_none() {
                report.decision = MissingSamples;
            }
            continue;
        };
        if error.within_budget() {
            report.decision = Automatic;
            report.candidate = Some(cost);
            report.error = Some(error);
            return Ok(Assessment {
                report,
                automatic: Some(candidate),
            });
        }
        if report.error.is_none_or(|e| error.max < e.max) {
            report.decision = ErrorLimit;
            report.candidate = Some(cost);
            report.error = Some(error);
        }
    }
    Ok(Assessment {
        report,
        automatic: None,
    })
}
