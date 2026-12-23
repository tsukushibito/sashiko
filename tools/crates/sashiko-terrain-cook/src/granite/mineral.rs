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

// Retain a relief scale between individual crystals and the mesh cuts.
// The outer rind comes off in centimetre-thick flakes along a subset of
// joints. Only those lips cast a local cavity. Adjacent intact grains do
// not trace a network of equally deep lines.
const RELIEF_M: f32 = 0.068;

struct Flakes {
    height_m: f32,
    chip: f32,
    crack: f32,
}

fn flakes(seed: u64, u: f32, v: f32, warp: f32, lip: f32, thin: f32) -> Flakes {
    let w = u + 0.44 * warp + 0.0034 * lip + 0.0024 * thin;
    let h = v - 0.71 * warp - 0.0044 * lip + 0.0020 * thin;
    let (plate, rim) = grains(seed ^ 811, w, h, 8);
    let (scale, edge) = grains(seed ^ 823, h, w, 19);
    let face = noise(seed ^ 815, w, h, 7);
    let inner = noise(seed ^ 833, h, w, 33);
    let weather = smooth(0.19 + 1.05 * face - 0.36 * lip + 0.16 * thin);
    let bank = smooth(1. - rim * 5.5);
    let chip = smooth(1. - edge * 4.) * smooth(0.48 + 0.6 * inner - 0.47 * lip + 0.3 * bank);
    // A joint opens along part of a weathered plate. Carry the fracture
    // across the lip, but taper it out before it outlines the whole cell.
    // Use a different scale from the edge so nearby lines end independently.
    let stress = noise(seed ^ 899, w + 0.13 * warp, h + 0.006 * thin, 11);
    let split = smooth(0.32 + 0.91 * stress + 0.43 * inner - 0.21 * thin);
    let crack = smooth(1. - rim * 18.)
        * smooth(0.78 * weather + 0.47 * lip - 0.24 * thin + 0.24 * bank)
        * split;
    let bench = ((plate - 0.5) * (1. - bank) - 0.26 * bank) * (0.44 + 0.56 * split);
    let curl = (scale - 0.5) * smooth(edge * 6.) - 0.24 * chip;
    let flake = smooth(0.25 + 0.84 * lip + 0.64 * face - 0.21 * thin);
    let edge = noise(seed ^ 862, u + warp, v - 0.3 * warp, 13);
    let ledge = smooth((edge + 0.28 * face + 0.12 * inner + 0.07 * thin) / 0.28) - 0.5;
    let height_m = 0.018 * bench * weather
        + 0.007 * curl * (0.14 + 0.86 * flake)
        + 0.0037 * inner
        + 0.006 * ledge * (1. - weather)
        + 0.0041 * lip
        - 0.004 * crack;
    Flakes {
        height_m,
        chip: chip * weather,
        crack,
    }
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
    let fleck = 0.45 * f(8, 43) + 0.33 * f(9, 147) + 0.22 * f(10, 307);
    let sand = f(11, texel);
    let grain_flow = 0.6 * f(17, 23) + 0.31 * f(18, 71) + 0.09 * f(19, 203);
    let (mineral, boundary) = grains(
        seed ^ 12,
        u + 0.008 * grain_flow + 0.0004 * sand,
        v + 0.003 * fleck - 0.004 * grain_flow,
        887,
    );
    let (inclusion, rim) = grains(seed ^ 13, u + 0.002 * fleck, v - 0.013 * warp, 379);
    // Coarse feldspar twins and clusters of small dark flakes. Keep the
    // association at millimetre scale, independent of the broad colour bands.
    let cluster = smooth((0.36 + 0.22 * fleck - inclusion) * 4.);
    let mica = smooth(
        (0.132 + 0.13 * grain_flow + 0.265 * cluster - 0.065 * band - mineral + 0.12 * sand) * 12.,
    );
    let quartz = smooth((mineral - 0.53 + 0.19 * band) * 6.) * (1. - mica);
    let feldspar = smooth((inclusion - 0.71 + 0.085 * fleck) * 8.)
        * (1. - mica)
        * (0.48 + 0.52 * smooth(mineral * 2.));
    let vein = smooth(1. - (band + 0.33 * drift + 0.07 * fleck).abs() * 14.) * smooth(0.57 + drift);
    // Finite, branched joints. Following a noise contour alone produces
    // conspicuous closed rings when neighbouring walls use the same chart.
    let seam = noise(seed ^ 14, u + 0.4 * warp, v - 0.7 * warp, 4);
    let trace = |s: f32| (s - s.round()).abs();
    // A fracture dies in a fresh patch. Avoid a pair of orthogonal
    // sawtooths that cross at the same point on every repeat of a wall.
    let fault = (0.21 * seam + 0.06 * drift + 0.55 * warp + 0.014 * fleck).abs();
    // Joint banks at decimetre scale. Local offsets and interrupted
    // oxidised edges keep the metre and grain spectra continuous.
    let lip = noise(seed ^ 43, u - warp * 0.4, v + warp, 19);
    let plane = u + 0.041 * seam + 0.34 * warp + 0.005 * lip;
    let sheet = trace(3. * plane + 0.017 * grain_flow + 0.17 * band);
    let bench = trace(v + 0.136 * drift + 0.014 * lip + 0.006 * fleck);
    let open = smooth(0.38 + 0.88 * drift - 0.49 * band + 0.36 * lip);
    let wash = smooth(1. - 6. * sheet) * open * smooth(0.79 + 0.72 * lip);
    let scales = flakes(seed, u, v, warp, lip, fleck);
    let fracture = (smooth(1. - 115. * fault) * smooth(0.25 + band - 0.32 * fleck))
        .max(smooth(1. - 74. * sheet) * open)
        .max(scales.crack * 0.88)
        .max(smooth(1. - 193. * bench) * smooth(0.31 + 1.1 * drift - 0.31 * lip));
    let stain = smooth(0.06 + drift + 0.32 * fleck + 0.39 * smooth(1. - 5. * fault) + 0.56 * wash);
    let lichen = smooth(3.8 * (f(15, 8) + 0.62 * fleck + 0.28 * sand - 0.51));
    let loose = smooth(0.25 + 0.62 * f(16, 17) + 0.42 * fleck + fracture * 0.66 + 0.47 * wash);
    let weather = [
        stain,
        loose,
        lichen,
        (0.33 + 0.58 * fracture + 0.22 * loose - 0.17 * quartz).clamp(0., 1.),
    ];
    // Reflectance is independent of the surface orientation, sun and relief.
    let light =
        0.504 + 0.081 * drift + 0.082 * band + 0.093 * fleck + 0.068 * sand + 0.104 * quartz
            - 0.256 * mica
            + 0.134 * feldspar
            + 0.161 * vein
            - 0.182 * fracture
            - 0.117 * scales.chip
            + 0.046 * grain_flow
            - 0.085 * wash
            + 0.032 * lip;
    let color = [
        light + 0.047 * stain + 0.022 * feldspar - 0.011 * quartz,
        light - 0.008 * feldspar,
        light + 0.032 * quartz - 0.062 * stain - 0.033 * feldspar,
    ];
    let roughness = (0.71 + 0.11 * stain + 0.09 * loose - 0.21 * quartz - 0.15 * mica
        + 0.12 * fleck)
        .clamp(0.31, 0.97);
    let edge = smooth(1. - 5. * boundary) + 0.65 * smooth(1. - 8. * rim);
    let height = 0.5 + 0.17 * band + 0.14 * drift + 0.137 * fleck + 0.012 * sand + 0.013 * quartz
        - 0.014 * mica
        + 0.044 * vein
        - 0.185 * fracture
        - 0.09 * wash
        + 0.051 * lip
        - 0.018 * edge;
    Grain {
        color,
        roughness,
        height: (0.5 + (0.021 * (height - 0.5) + scales.height_m) / RELIEF_M).clamp(0., 1.),
        fracture: fracture * 0.7,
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
    let mut field = vec![[0.; 2]; n * n];
    let mut color = vec![0; 4 * n * n];
    let mut weather = vec![0; 4 * n * n];
    // The first stamp on a plain bed creates the whole library. Disjoint
    // stripes keep this work bounded and preserve the serial sample order
    // for the subsequent normal, reflectance and mip reductions.
    let fill = |start: usize, heights: &mut [[f32; 2]], rgb: &mut [u8], masks: &mut [u8]| {
        for (i, (h, (px, mask))) in heights
            .iter_mut()
            .zip(
                rgb.as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(masks.as_chunks_mut::<4>().0.iter_mut()),
            )
            .enumerate()
        {
            let (x, y) = (i % n, (start + i) / n);
            let g = sample(
                seed,
                (x as f32 + 0.5) / edge as f32,
                (y as f32 + 0.5) / edge as f32,
                edge as i32,
            );
            px[..3].copy_from_slice(&g.color.map(lane));
            px[3] = lane(g.roughness);
            mask.copy_from_slice(&g.weather.map(lane));
            *h = [g.height, g.fracture];
        }
    };
    let workers = if edge < 512 {
        1
    } else {
        std::thread::available_parallelism().map_or(1, |v| v.get().min(4))
    };
    let count = n.div_ceil(workers) * n;
    std::thread::scope(|scope| -> io::Result<()> {
        let mut stripes = field
            .chunks_mut(count)
            .zip(
                color
                    .chunks_mut(count * 4)
                    .zip(weather.chunks_mut(count * 4)),
            )
            .enumerate();
        let (_, (first, (rgb, masks))) = stripes.next().unwrap();
        let mut jobs = Vec::with_capacity(workers - 1);
        for (k, (h, (px, m))) in stripes {
            jobs.push(
                std::thread::Builder::new()
                    .name("granite-texture".into())
                    .spawn_scoped(scope, move || fill(k * count, h, px, m))?,
            );
        }
        fill(0, first, rgb, masks);
        for job in jobs {
            job.join()
                .map_err(|_| invalid("granite texture worker panicked"))?;
        }
        Ok(())
    })?;
    let mut relief = Vec::with_capacity(4 * n * n);
    let strength = RELIEF_M * edge as f32 / (2. * PERIOD_M);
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
        let visibility = 1. - (valley * (1.85 * RELIEF_M / 0.021) + 0.44 * fracture).min(0.72);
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
    separate_grain(&mut color, n);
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

fn reflectance() -> [f32; 256] {
    std::array::from_fn(|i| {
        let x = i as f32 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    })
}

fn srgb(linear: f32) -> u8 {
    lane(if linear <= 0.0031308 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1. / 2.4) - 0.055
    })
}

// A repeated albedo should carry crystal-scale variation. Staining at
// cliff scale belongs to the wider charts in the mineral shader. Compute
// a low pass at 8 cm and sample it periodically even at the tile border.
// Scale linear light to preserve dark mica and the colour of each fleck.
fn separate_grain(color: &mut [u8], n: usize) {
    const SIDE: usize = 32;
    let step = n / SIDE;
    let decode = reflectance();
    let encode: [u8; 4096] = std::array::from_fn(|i| srgb(i as f32 / 4095.));
    let mut low = [0.; SIDE * SIDE];
    for (i, px) in color.as_chunks::<4>().0.iter().enumerate() {
        let [r, g, b, _] = px.map(|k| decode[k as usize]);
        low[(i / n / step) * SIDE + i % n / step] += 0.213 * r + 0.715 * g + 0.072 * b;
    }
    let mean = low.iter().sum::<f32>() / low.len() as f32;
    let axis = |i: usize| {
        let t = (i as f32 + 0.5) / step as f32 - 0.5;
        let lo = (t.floor() as isize).rem_euclid(SIDE as isize) as usize;
        (lo, (lo + 1) % SIDE, t - t.floor())
    };
    for (i, px) in color.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, r, u) = axis(i % n);
        let (y, b, v) = axis(i / n);
        let row = |y| lerp(low[y * SIDE + x], low[y * SIDE + r], u);
        let light = lerp(row(y), row(b), v);
        let gain = lerp(1., (mean / light.max(0.0001)).clamp(0.48, 1.95), 0.94);
        for k in &mut px[..3] {
            let idx = (decode[*k as usize] * gain * 4095. + 0.5) as usize;
            *k = encode[idx.min(4095)];
        }
    }
}

// Filter reflectance in linear space. Normal XY, roughness and the mask
// channels are already linear. Z is reconstructed after texture filtering.
fn mip_chain(pixels: &mut Vec<u8>, mut n: usize, color: bool) {
    pixels.reserve(4 * (n * n - 1) / 3);
    let decode = reflectance();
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
                        srgb(linear)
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
    fn grain_keeps_local_contrast_and_rejects_chart_scale_bands() {
        let mut data = Vec::new();
        for i in 0..128 * 128 {
            let x = i % 128;
            let base = if x < 64 { 105 } else { 154 };
            let l = base + 28 * (x % 2) as u8;
            data.extend([l, l, l, 173u8]);
        }
        separate_grain(&mut data, 128);
        let at = |x: usize| i16::from(data[4 * x]);
        assert!((at(32) - at(96)).abs() < 9);
        assert!((at(33) - at(32)).abs() > 19);
        assert!(data.as_chunks::<4>().0.iter().all(|v| v[3] == 173));
        assert_eq!(at(0), at(128 * 127));
    }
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
