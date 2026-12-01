use super::*;
use sashiko_lighting_bake::{SurfaceBake, SurfaceSample};
#[derive(Clone, Copy)]
struct Vertex {
    local: Vec3,
    world: Vec3,
    normal: Vec3,
}

impl Vertex {
    fn midpoint(self, other: Self) -> Self {
        Self {
            local: self.local.midpoint(other.local),
            world: self.world.midpoint(other.world),
            normal: self.normal.midpoint(other.normal),
        }
    }
}

pub(super) struct Site {
    centre: Vertex,
    corners: [Vertex; 3],
    pub(super) tier: usize,
    pub(super) detailed: bool,
    pub(super) face: usize,
}

impl Site {
    pub(super) fn local(&self) -> Vec3 {
        self.centre.local
    }

    fn samples(&self, step: f32, side: f32) -> [SurfaceSample; 4] {
        let centre = self.centre;
        let diameter = (0..3)
            .map(|i| {
                self.corners[i]
                    .world
                    .distance(self.corners[(i + 1) % 3].world)
            })
            .fold(0., f32::max);
        let t = (step / diameter).min(1.);
        let sample = |p: Vec3, n: Vec3| SurfaceSample {
            position: p.to_array(),
            normal: (n.try_normalize().unwrap_or(centre.normal.normalize()) * side).to_array(),
        };
        let [a, b, c] = self.corners.map(|v| {
            sample(
                centre.world.lerp(v.world, t),
                centre.normal.lerp(v.normal, t),
            )
        });
        [a, b, c, sample(centre.world, centre.normal)]
    }
}

pub(super) fn sites(
    mesh: &MeshBlob,
    transform: Transform,
    max_density: f32,
    detailed: bool,
    out: &mut Vec<Site>,
) -> Result<bool, Error> {
    // A single extreme receiver must not exhaust memory before page partitioning.
    // If this workspace fills, keep the full target for that receiver.
    const MAX_SITES: usize = 128 * 1024 * 1024 / size_of::<Site>();
    // Sample each face and stratify large faces. The footprint being tested is
    // one coarse texel wide; independent footprints are at most 8 coarse texels apart.
    let spacing = 32. / max_density;
    let mut stack = Vec::new();
    for (face_id, face) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let tri = face.map(|i| {
            let v = mesh.vertices[i as usize];
            Vertex {
                local: v.position.into(),
                world: transform.transform_point(v.position).into(),
                normal: Vec3::from(transform.transform_normal(v.normal)).normalize_or_zero(),
            }
        });
        if tri.iter().any(|v| !v.world.is_finite()) {
            return Err("non-finite adaptive receiver transform".into());
        }
        let [a, b, c] = tri.map(|v| v.world);
        let Some(mut geometric) = (b - a).cross(c - a).try_normalize() else {
            continue;
        };
        if transform.mirrored() {
            geometric = -geometric;
        }
        stack.push(tri);
        while let Some(v) = stack.pop() {
            let edges = [
                v[1].world - v[0].world,
                v[2].world - v[1].world,
                v[0].world - v[2].world,
            ];
            let i = (0..3)
                .max_by(|&a, &b| {
                    edges[a]
                        .length_squared()
                        .total_cmp(&edges[b].length_squared())
                })
                .unwrap();
            let j = (i + 1) % 3;
            let k = (i + 2) % 3;
            let mid = v[i].midpoint(v[j]);
            if edges[i].length() > spacing && mid.world != v[i].world && mid.world != v[j].world {
                stack.extend([[v[i], mid, v[k]], [mid, v[j], v[k]]]);
                continue;
            }
            let normal = (v[0].normal + v[1].normal + v[2].normal) / 3.;
            if out.len() == MAX_SITES {
                return Ok(false);
            }
            out.push(Site {
                centre: Vertex {
                    local: (v[0].local + v[1].local + v[2].local) / 3.,
                    world: (v[0].world + v[1].world + v[2].world) / 3.,
                    normal: if normal.length_squared() > 1e-12 {
                        normal
                    } else {
                        geometric
                    },
                },
                corners: v,
                tier: 0,
                detailed,
                face: face_id,
            });
        }
    }
    Ok(true)
}

#[derive(Clone, Copy, PartialEq)]
enum Decision {
    Coarse,
    Check,
    Refine,
}

fn decision(values: &[[[f32; 4]; 1]; 4], confirmed: bool) -> Result<Decision, Error> {
    let [a, b, c, centre] = values.map(|[v]| v);
    if [a, b, c, centre].iter().flatten().any(|v| !v.is_finite()) {
        return Err("non-finite adaptive surface sample".into());
    }
    // Resolve each direction before spatial interpolation. Two corner votes
    // qualify even when the centre lies near the edge of an occluded region.
    let differences = [a, b, c].map(|v| v[3] as u32 ^ centre[3] as u32);
    if differences.iter().map(|m| m.count_ones()).sum::<u32>() >= 2 {
        return Ok(Decision::Refine);
    }
    for i in 0..3 {
        let prediction = (a[i] + b[i] + c[i]) / 3.;
        let tolerance = 0.001 + 0.04 * prediction.max(centre[i]);
        if (prediction - centre[i]).abs() > tolerance {
            return Ok(if confirmed {
                Decision::Refine
            } else {
                Decision::Check
            });
        }
    }
    Ok(Decision::Coarse)
}

pub(super) fn evaluate(
    sites: &mut [Site],
    back: bool,
    density: f32,
    fast: &mut SurfaceBake<'_, 1>,
    confirm: &mut SurfaceBake<'_, 1>,
    report: &mut Report,
) -> Result<(), Error> {
    for tier in 0..2 {
        let step = (4 >> tier) as f32 / density;
        for chunk in sites.chunks_mut(2048) {
            let mut jobs = Vec::new();
            let mut owners = Vec::new();
            for (index, site) in chunk.iter().enumerate().filter(|(_, s)| s.tier == tier) {
                for &side in if back { &[1., -1.][..] } else { &[1.][..] } {
                    jobs.extend(site.samples(step, side));
                    owners.push(index);
                }
            }
            if jobs.is_empty() {
                continue;
            }
            let values = fast.sample_points(&jobs)?;
            report.pilot_points += jobs.len() as u64;
            let mut uncertain = Vec::new();
            for (i, response) in values.as_chunks::<4>().0.iter().enumerate() {
                match decision(response, false)? {
                    Decision::Refine => chunk[owners[i]].tier = tier + 1,
                    Decision::Check => uncertain.push(i),
                    Decision::Coarse => (),
                }
            }
            uncertain.retain(|&i| chunk[owners[i]].tier == tier);
            if !uncertain.is_empty() {
                let retry: Vec<_> = uncertain
                    .iter()
                    .flat_map(|&i| jobs[4 * i..4 * i + 4].iter().copied())
                    .collect();
                report.additional_points += retry.len() as u64;
                for (i, response) in uncertain
                    .into_iter()
                    .zip(confirm.sample_points(&retry)?.as_chunks::<4>().0)
                {
                    if decision(response, true)? == Decision::Refine {
                        chunk[owners[i]].tier = tier + 1;
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_survives_equal_rgb_and_equal_popcount() -> Result<(), Error> {
        let mut samples = [[[2., 1., 3., 8.]]; 4];
        samples[3][0][3] = 16.;
        assert!(decision(&samples, false)? == Decision::Refine);
        samples[3][0][3] = 8.;
        samples[0][0][3] = 9.;
        assert!(decision(&samples, false)? == Decision::Coarse);
        samples[1][0][3] = 9.;
        assert!(decision(&samples, false)? == Decision::Refine);
        samples[0][0][3] = 8.;
        samples[1][0][3] = 8.;
        samples[0][0][1] = 0.;
        samples[2][0][1] = 2.;
        assert!(decision(&samples, false)? == Decision::Coarse);
        samples[3][0][1] = 1.05;
        assert!(decision(&samples, false)? == Decision::Check);
        assert!(decision(&samples, true)? == Decision::Refine);
        Ok(())
    }
}
