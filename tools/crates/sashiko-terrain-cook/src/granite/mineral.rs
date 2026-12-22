use super::*;

// Every octave wraps in integer cells, including the neighbours used for
// normals. The same chart can be sampled in all three projection planes.
fn noise(key: u64, u: f32, v: f32, n: i32) -> f32 {
    let x = u * n as f32;
    let y = v * n as f32;
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (a, b) = (smooth(x - i as f32), smooth(y - j as f32));
    let at = |di: i32, dj: i32| unit(cell(key, (i + di).rem_euclid(n), (j + dj).rem_euclid(n), 0));
    lerp(lerp(at(0, 0), at(1, 0), a), lerp(at(0, 1), at(1, 1), a), b) * 2. - 1.
}

// The nearest two mineral nuclei give grain identity and distance to the
// boundary. Irregularly deformed grains remain well defined across the seam.
fn grains(key: u64, u: f32, v: f32, n: i32) -> (f32, f32) {
    let x = u * n as f32;
    let y = v * n as f32;
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (mut first, mut next, mut color) = (8., 8., 0.);
    for b in j - 1..=j + 1 {
        for a in i - 1..=i + 1 {
            let k = cell(key, a.rem_euclid(n), b.rem_euclid(n), 3);
            let dx = a as f32 + 0.08 + 0.84 * unit(k) - x;
            let dy = b as f32 + 0.08 + 0.84 * unit(k ^ 13) - y;
            let dist = dx * dx + dy * dy;
            if dist < first {
                next = first;
                first = dist;
                color = unit(k ^ 129);
            } else if dist < next {
                next = dist;
            }
        }
    }
    (color, next.sqrt() - first.sqrt())
}

struct Grain {
    color: [f32; 3],
    roughness: f32,
    height: f32,
    fracture: f32,
    weather: [f32; 4],
}

fn sample(seed: u64, u: f32, v: f32, texel: i32) -> Grain {
    let f = |k, n| noise(seed ^ k, u, v, n);
    let drift = 0.52 * f(1, 3) + 0.31 * f(2, 7) + 0.17 * f(3, 17);
    let warp = f(4, 5) * 0.034 + f(5, 13) * 0.012 + f(6, 48) * 0.003;
    let band = noise(seed ^ 7, u + warp, v + warp * 0.7, 6);
    let fleck = 0.5 * f(8, 37) + 0.3 * f(9, 111) + 0.2 * f(10, 229);
    let sand = f(11, texel);
    let grain_flow = 0.6 * f(17, 23) + 0.31 * f(18, 71) + 0.09 * f(19, 203);
    let (mineral, boundary) = grains(
        seed ^ 12,
        u + 0.008 * grain_flow + 0.0004 * sand,
        v + 0.003 * fleck - 0.004 * grain_flow,
        529,
    );
    let (inclusion, rim) = grains(seed ^ 13, u + 0.002 * fleck, v - 0.013 * warp, 127);
    let quartz = smooth((mineral - 0.50 + 0.15 * band) * 5.);
    let mica = smooth((0.17 + 0.13 * grain_flow - 0.09 * band - mineral) * 9.);
    let feldspar = smooth((inclusion - 0.79) * 10.) * (1. - mica);
    let vein = smooth(1. - (band + 0.33 * drift + 0.07 * fleck).abs() * 14.) * smooth(0.57 + drift);
    // Finite, branched joints. Following a noise contour alone produces
    // conspicuous closed rings when neighbouring walls use the same chart.
    let seam = noise(seed ^ 14, u + 0.4 * warp, v - 0.7 * warp, 4);
    let trace = |s: f32| (s - s.round()).abs();
    let fault = trace(u + 2. * v + 0.064 * seam + 0.32 * warp + 0.011 * fleck);
    let fork = trace(2. * u - v + 0.048 * seam - 0.28 * warp + 0.009 * grain_flow);
    let fracture = (smooth(1. - 112. * fault) * smooth(0.43 + band - 0.32 * fleck))
        .max(smooth(1. - 161. * fork) * smooth(0.21 + drift + 0.5 * band));
    let stain = smooth(0.05 + drift + 0.28 * fleck + 0.4 * smooth(1. - 5. * fault));
    let lichen = smooth(3. * (f(15, 8) + 0.62 * fleck + 0.28 * sand - 0.63));
    let loose = smooth(0.32 + 0.54 * f(16, 17) + 0.32 * fleck + fracture * 0.44);
    let weather = [
        stain,
        loose,
        lichen,
        (0.33 + 0.58 * fracture + 0.22 * loose - 0.17 * quartz).clamp(0., 1.),
    ];
    // Reflectance is independent of the surface orientation, sun and relief.
    let light = 0.47 + 0.113 * drift + 0.079 * band + 0.078 * fleck + 0.063 * sand + 0.081 * quartz
        - 0.192 * mica
        + 0.079 * feldspar
        + 0.161 * vein
        - 0.106 * fracture;
    let color = [
        light + 0.053 * stain + 0.023 * feldspar,
        light - 0.008 * feldspar,
        light + 0.016 * quartz - 0.066 * stain - 0.049 * feldspar,
    ];
    let roughness = (0.71 + 0.11 * stain + 0.09 * loose - 0.21 * quartz - 0.15 * mica
        + 0.12 * fleck)
        .clamp(0.31, 0.97);
    let edge = smooth(1. - 5. * boundary) + 0.65 * smooth(1. - 8. * rim);
    let height = 0.5 + 0.17 * band + 0.14 * drift + 0.137 * fleck + 0.012 * sand + 0.013 * quartz
        - 0.014 * mica
        + 0.044 * vein
        - 0.24 * fracture
        - 0.018 * edge;
    Grain {
        color,
        roughness,
        height: height.clamp(0., 1.),
        fracture,
        weather,
    }
}

fn lane(x: f32) -> u8 {
    (x.clamp(0., 1.) * 255.).round() as u8
}

pub fn material(seed: u64, edge: u32) -> io::Result<RockMaterial> {
    if !edge.is_power_of_two() || !(64..=2048).contains(&edge) {
        return Err(invalid("invalid granite resolution"));
    }
    let n = edge as usize;
    let mut field = Vec::with_capacity(n * n);
    let mut color = Vec::with_capacity(4 * n * n);
    let mut weather = Vec::with_capacity(4 * n * n);
    for y in 0..n {
        for x in 0..n {
            let g = sample(
                seed,
                (x as f32 + 0.5) / edge as f32,
                (y as f32 + 0.5) / edge as f32,
                edge as i32,
            );
            color.extend(g.color.map(lane));
            color.push(lane(g.roughness));
            weather.extend(g.weather.map(lane));
            field.push([g.height, g.fracture]);
        }
    }
    let mut relief = Vec::with_capacity(4 * n * n);
    let strength = 0.021 * edge as f32 / (2. * PERIOD_M);
    for (k, &[height, fracture]) in field.iter().enumerate() {
        let (x, y) = (k % n, k / n);
        let at = |a: usize, b: usize| field[(b % n) * n + (a % n)][0];
        let [l, r, d, u] = [
            at(x + n - 1, y),
            at(x + 1, y),
            at(x, y + n - 1),
            at(x, y + 1),
        ];
        let normal = Vec3::new((l - r) * strength, (d - u) * strength, 1.).normalize_or_zero();
        let valley = (0.25 * (l + r + d + u) - height).max(0.);
        let visibility = 1. - (valley * 1.85 + 0.44 * fracture).min(0.72);
        relief.extend(
            [
                normal.x() * 0.5 + 0.5,
                normal.y() * 0.5 + 0.5,
                height,
                visibility,
            ]
            .map(lane),
        );
    }
    drop(field);
    mip_chain(&mut color, n, true);
    mip_chain(&mut relief, n, false);
    mip_chain(&mut weather, n, false);
    let result = RockMaterial {
        edge,
        period_m: PERIOD_M,
        color,
        relief,
        weather,
    };
    result.validate().map_err(invalid)?;
    Ok(result)
}

// Filter reflectance in linear space. Normal XY, roughness and the mask
// channels are already linear. Z is reconstructed after texture filtering.
fn mip_chain(pixels: &mut Vec<u8>, mut n: usize, color: bool) {
    pixels.reserve(4 * (n * n - 1) / 3);
    let decode: [f32; 256] = std::array::from_fn(|i| {
        let x = i as f32 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    });
    while n > 1 {
        let start = pixels.len() - n * n * 4;
        for y in (0..n).step_by(2) {
            for x in (0..n).step_by(2) {
                for c in 0..4 {
                    let k = start + 4 * (y * n + x) + c;
                    let quad = [
                        pixels[k],
                        pixels[k + 4],
                        pixels[k + 4 * n],
                        pixels[k + 4 * (n + 1)],
                    ];
                    let value = if color && c < 3 {
                        let linear = 0.25 * quad.map(|b| decode[b as usize]).iter().sum::<f32>();
                        lane(if linear <= 0.0031308 {
                            linear * 12.92
                        } else {
                            1.055 * linear.powf(1. / 2.4) - 0.055
                        })
                    } else {
                        ((quad.map(u16::from).iter().sum::<u16>() + 2) / 4) as u8
                    };
                    pixels.push(value);
                }
            }
        }
        n /= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn final_texel_keeps_linear_light_and_independent_roughness() {
        let mut chart = [0, 0, 0, 0, 255, 255, 255, 255].repeat(2);
        mip_chain(&mut chart, 2, true);
        assert_eq!(&chart[16..], &[188, 188, 188, 128]);
    }
    #[test]
    fn periodic_boundaries_share_minerals_and_elevation() {
        for i in 0..73 {
            let t = (i as f32 + 0.5) / 73.;
            for (u, v) in [(t, 0.), (0., t)] {
                let a = sample(51, u, v, 1024);
                let b = sample(
                    51,
                    if u == 0. { 1. } else { u },
                    if v == 0. { 1. } else { v },
                    1024,
                );
                assert!((a.height - b.height).abs() < 0.0001);
                assert_eq!(a.color.map(lane), b.color.map(lane));
            }
        }
    }
}
