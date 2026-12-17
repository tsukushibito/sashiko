use super::*;
use glam::Vec3;

/// Probe two independent coordinate streams. Sample the *same* texels across
/// every candidate, even when a dropped binding changes the sampler indices.
pub(super) struct Point {
    uv: [[f32; 2]; 2],
    pub texels: Vec<[f32; 4]>,
    original: Vec<Response>,
}

const GRID: usize = 8;

pub(super) fn valid_count(t: &MaterialTemplate, observations: usize) -> bool {
    let directions = directions().count();
    let points = if t.maps().is_empty() { 1 } else { GRID * GRID };
    observations.is_multiple_of(directions)
        && (directions..=points * directions).contains(&observations)
        && (t.coverage().mode == AlphaMode::Mask || observations == points * directions)
}

fn directions() -> impl Iterator<Item = Directions> {
    // Include mirror alignments (narrow GGX peaks), grazing, asymmetric
    // illumination and off-axis directions sensitive to both normal axes.
    [1.0_f32, 0.8, 0.5, 0.18].into_iter().flat_map(|z| {
        let x = (1. - z * z).sqrt();
        [
            [-x, 0., z],
            [-x, 0.15, z],
            [0., 0., 1.],
            [0.6, 0., 0.8],
            [0., -0.9, 0.436],
            [0.8, 0.6, 0.1],
            [-0.9, -0.3, 0.2],
        ]
        .map(|light| Directions {
            view: [x, 0., z],
            light,
        })
    })
}

pub(super) fn probe(
    template: &MaterialTemplate,
    mut sample: impl FnMut(usize, &MapBinding, [f32; 2]) -> Option<[f32; 4]>,
) -> Result<Option<Vec<Point>>> {
    let mut reference = template.reference();
    let instance = template.instantiate();
    let size = if template.maps().is_empty() { 1 } else { GRID };
    let mut points = Vec::with_capacity(size * size);
    for i in 0..size * size {
        // Stratify independently inside each cell. A regular center grid
        // would probe a single texel whenever UV scale is a multiple of GRID.
        let coords = |cell: usize, seed: usize| {
            let phase = seed as f32 + 0.5;
            [
                ((cell % size) as f32 + (phase * 0.754_877_7).fract()) / size as f32,
                ((cell / size) as f32 + (phase * 0.569_840_3).fract()) / size as f32,
            ]
        };
        let uv = [
            coords(i, i),
            coords((i * 37 + 11) % (size * size), i + size * size),
        ];
        let mut texels = Vec::with_capacity(template.maps().len());
        for (slot, m) in template.maps().iter().enumerate() {
            let t = m.texture.uv;
            let coords = t.apply(uv[usize::from(t.set)]);
            if !coords.into_iter().all(f32::is_finite) {
                return Ok(None);
            }
            let Some(pixel) = sample(slot, m, coords) else {
                return Ok(None);
            };
            if !pixel.into_iter().all(|v| (0.0..=1.0).contains(&v)) {
                return Ok(None);
            }
            texels.push(pixel);
        }
        let mut original = Vec::new();
        for d in directions() {
            let Some(response) =
                reference.evaluate_indexed(&instance, uv, d, |j, _, _| texels[j])?
            else {
                break;
            };
            original.push(response);
        }
        if !original.is_empty() {
            points.push(Point {
                uv,
                texels,
                original,
            });
        }
    }
    Ok(Some(points))
}

impl Point {
    pub fn projection(&self) -> Response {
        self.original[0]
    }
}

fn display(v: f32) -> f32 {
    let x = v / (1. + v);
    255. * if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    }
}

fn error(a: &Response, b: &Response) -> Result<f32> {
    // Compare direct, ambient diffuse and projected specular independently.
    // A bright emitter or strong key light must not hide an indirect mismatch.
    let signals = |r: &Response| {
        [
            Vec3::from(r.direct),
            Vec3::from(r.diffuse) * r.ao,
            Vec3::from(r.f0) * (1. - 0.5 * r.roughness),
        ]
    };
    let mut worst = 0_f32;
    for (x, y) in signals(a).into_iter().zip(signals(b)) {
        let diff = (x.map(display) - y.map(display)).abs();
        if !diff.is_finite() {
            return reject("nonfinite material LOD reference");
        }
        worst = worst.max(diff.max_element());
    }
    Ok(worst)
}

pub(super) fn compare(
    template: &MaterialTemplate,
    maps: &[usize],
    points: &[Point],
) -> Result<LodError> {
    let mut reference = template.reference();
    let instance = template.instantiate();
    let mut errors = Vec::new();
    for point in points {
        for (d, original) in directions().zip(&point.original) {
            let Some(response) =
                reference
                    .evaluate_indexed(&instance, point.uv, d, |j, _, _| point.texels[maps[j]])?
            else {
                return reject("distant material changed coverage");
            };
            errors.push(error(original, &response)?);
        }
    }
    errors.sort_unstable_by(f32::total_cmp);
    let n = errors.len();
    Ok(LodError {
        observations: n,
        p95: errors[(n * 95).div_ceil(100) - 1],
        max: errors[n - 1],
    })
}
