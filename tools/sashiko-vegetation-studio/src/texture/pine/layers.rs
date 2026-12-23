//! Broken sheets of older outer bark. Bake these once in the same
//! repeating UV space as the bark grain. The heights are in relief-map units.
use super::noise;

pub(super) struct Layers {
    pub age: f32,
    pub height: f32,
    pub recess: f32,
    pub edge: f32,
}

fn step(d: f32) -> f32 {
    let f = (0.5 + d * 7.).clamp(0., 1.);
    f * f * (3. - 2. * f)
}

/// A wandering split follows the grain. Offset each successive fracture
/// independently so a rim can narrow, disappear, or run into the next one.
pub(super) fn sample(uv: [f32; 2], fibre: f32, grain_color: f32) -> Layers {
    let drift = noise(uv, 9, 4);
    let split = noise(uv, 36, 13);
    let tear = noise(uv, 98, 49);
    let p = [
        uv[0] + 0.014 * drift + 0.0036 * split + 0.00097 * tear,
        uv[1] + 0.012 * split + 0.0035 * tear,
    ];
    let patch = noise(p, 37, 11);
    let chip = noise(p, 76, 24);
    let fray = noise(p, 151, 46);
    let cut = 0.61 * patch + 0.27 * chip + 0.12 * fray + 0.038 * fibre - 0.13 * grain_color;
    // An older sheet cannot extend past the one it rests on.
    let inner = cut + 0.18 + 0.17 * split;
    let middle = (cut - 0.088 + 0.14 * chip).min(inner);
    let outer = (cut - 0.35 + 0.19 * noise(p, 55, 17)).min(middle);
    let cuts = [inner, middle, outer];
    let [a, b, c] = cuts.map(step);
    // These narrow bands straddle the fracture. They modulate the
    // pigment and occlusion. The normals supply directional shading.
    let mut recess: f32 = 0.;
    let mut edge: f32 = 0.;
    for (d, coverage) in cuts.into_iter().zip([a, b, c]) {
        recess = recess.max(step(d + 0.095) - coverage);
        edge = edge.max(coverage - step(d - 0.064));
    }
    Layers {
        age: 0.245 * a + 0.37 * b + 0.385 * c,
        height: 0.16 * a + 0.18 * b + 0.21 * c + 0.058 * edge,
        recess,
        edge,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn torn_layers_wrap_across_both_axes() {
        for y in 0..128 {
            for x in 0..128 {
                let uv = [x as f32 / 128., y as f32 / 128.];
                let a = sample(uv, 0., 0.);
                assert!((0.0..=1.).contains(&a.age));
                assert!(a.height.is_finite());
                for uv in [[uv[0] - 1., uv[1]], [uv[0], uv[1] + 1.]] {
                    let b = sample(uv, 0., 0.);
                    for delta in [
                        a.height - b.height,
                        a.edge - b.edge,
                        a.recess - b.recess,
                        a.age - b.age,
                    ] {
                        assert!(delta.abs() < 0.001);
                    }
                }
            }
        }
    }
}
