//! Exposed joint sets, debris fans and alluvium of the upper valley.
//! Settle each fragment on the finished bed, including the path relief.
use super::*;
use sashiko::terrain::TerrainDetail;
use sashiko_world_cook::terrain::granite::RIVER_STONES;

struct Field<'a> {
    bed: &'a TerrainDetail,
    pins: &'a mut Vec<RockPin>,
    clear: Vec<GrassStroke>,
}

impl Field<'_> {
    fn place(
        &mut self,
        [x, z]: [f32; 2],
        size: [f32; 3],
        yaw: f32,
        tilt: f32,
        kind: RockKind,
        prototype: u16,
    ) -> Result<()> {
        let [w, h, d] = size;
        if kind != RockKind::Scree {
            for lane in &mut self.clear {
                lane.radius = 0.85 + 0.5 * w.hypot(h.hypot(d));
                if lane.touches([x, z]) {
                    return Ok(());
                }
            }
        }
        let y = self.bed.height([x, z]).ok_or("outcrop outside valley")?;
        self.pins.push(RockPin {
            id: 1 + self.pins.len() as u64,
            kind,
            prototype,
            pose: RockPose {
                center: Vec3::new(x, y - 0.06 * h, z),
                size: Vec3::from(size),
                yaw,
                tilt,
            },
        });
        Ok(())
    }

    // Granite ribs emerge in staggered courses on the uphill side of
    // the track. Smaller plates break off along the same joints.
    fn ledges(&mut self) -> Result<()> {
        let mut seed = Seed(10537);
        for [x, z, w, h, yaw] in [
            [132., -2., 4.9, 3.4, 0.48],
            [146., -6.4, 5.4, 4.8, -0.08],
            [151., -6., 6.4, 3.7, -0.17],
            [157., -5., 4.5, 5.4, -0.12],
            [165., -7., 4.3, 3.1, 0.35],
            [177., -16., 3.2, 3.7, 0.39],
            [198., -19., 5.7, 5.3, 0.31],
            [204., -21., 6.7, 5.8, 0.39],
            [223., -33., 5.2, 3.8, 0.42],
            [264., -42., 7.4, 6.3, 0.59],
            [278., -50., 4.8, 5.7, 0.63],
            [308., -71., 8.1, 6.8, 0.14],
            // The broken toe of the west cliff and two bands sweeping
            // down from the east tor past the switchbacks.
            [61., -153., 8.6, 7.4, -0.72],
            [75., -152., 7.2, 5.2, -0.58],
            [87., -160., 6.9, 7.9, -0.65],
            [99., -182., 5.3, 5.8, -0.47],
            [113., -186., 5.5, 4.3, -0.5],
            [133., -183., 7.6, 6.6, -0.48],
            [142., -187., 6.2, 5.7, -0.69],
            [146., -205., 7.2, 8.8, -0.54],
            [152., -210., 6.3, 7.3, -0.53],
            [157., -221., 5.9, 6.1, -0.35],
            [119., -230., 5.5, 6.7, -0.34],
            [96., -206., 4.4, 3.6, -0.52],
            [201., -140., 5.2, 5.1, -1.1],
            [225., -130., 4.4, 5.4, -0.92],
            [228., -116., 3.9, 4.6, -1.24],
            [333., -174., 5.8, 6.2, -1.32],
            [343., -165., 5.5, 6.3, -1.06],
            [351., -203., 7.1, 6.1, -1.57],
        ] {
            for i in 0..5 {
                let k = if i == 0 {
                    1.
                } else {
                    0.29 + seed.draw() * 0.52
                };
                let dx = if i == 0 { 0. } else { seed.offset(w * 0.9) };
                let dz = if i == 0 { 0. } else { seed.offset(w * 0.39) };
                let (s, c) = f32::sin_cos(yaw);
                self.place(
                    [x + c * dx + s * dz, z - s * dx + c * dz],
                    [w * k, h * k, w * k * (0.5 + seed.draw() * 0.36)],
                    yaw + seed.offset(0.16),
                    -0.48 + seed.offset(0.29),
                    RockKind::Wall,
                    (seed.draw() * 12.) as u16,
                )?;
            }
        }
        Ok(())
    }

    fn fragment(&mut self, rng: &mut Seed, p: [f32; 2], w: f32, rounded: bool) -> Result<()> {
        let k = if rounded { 0.53 } else { 0.36 };
        let prototype = if rounded {
            RIVER_STONES.start + (rng.draw() * RIVER_STONES.len() as f32) as usize
        } else {
            (rng.draw() * 12.) as usize
        };
        self.place(
            p,
            [
                w,
                w * (k + rng.draw() * 0.32),
                w * (0.61 + rng.draw() * 0.46),
            ],
            rng.offset(std::f32::consts::PI),
            rng.offset(0.53),
            if w < 0.42 {
                RockKind::Scree
            } else {
                RockKind::Block
            },
            prototype as u16,
        )
    }

    // Fine debris fans out downslope. The eroded side gullies feed the
    // same fans that can be seen looking upstream from the water.
    fn talus(&mut self) -> Result<()> {
        let mut rng = Seed(31573);
        for (start, end, span) in drainage::WASHES.iter().map(|p| (p[2], p[3], 3.2)).chain([
            ([68., -157.], [55., -135.], 6.1),
            ([82., -158.], [95., -139.], 7.2),
            ([146., -199.], [164., -179.], 6.9),
            ([138., -191.], [150., -170.], 5.4),
            ([157., -216.], [174., -201.], 4.8),
            ([112., -193.], [102., -181.], 2.2),
            ([55., -159.], [48., -146.], 2.7),
            ([40., -152.], [37., -147.], 2.6),
            ([157., -203.], [168., -195.], 3.4),
            ([178., -208.], [173., -197.], 3.7),
            ([165., -189.], [163., -184.], 1.9),
        ]) {
            for _ in 0..32 {
                let t = rng.draw();
                let [x, z] = std::array::from_fn(|i| {
                    start[i] + (end[i] - start[i]) * t + rng.offset(span * (0.23 + t))
                });
                let w = 0.15 + rng.draw().powi(2) * (2.52 - 1.7 * t);
                self.fragment(&mut rng, [x, z], w, false)?;
            }
        }
        Ok(())
    }

    // Weathered joints dip into the hill. The detached plates rotate
    // forward onto the actual fall line. Accumulate smaller, less aligned
    // fragments at its foot, without spilling onto a neighbouring bend.
    fn scarps(&mut self) -> Result<()> {
        let mut rng = Seed(30713);
        for slip in slips::scars() {
            let [x, z] = slip.head;
            let [dx, dz] = [slip.toe[0] - x, slip.toe[1] - z];
            let yaw = dx.atan2(dz);
            let at = |p| self.bed.height(p).ok_or("missing slide elevation");
            let drop = at(slip.head)? - at(slip.toe)?;
            if drop <= 0. {
                return Err(format!("uphill debris run at {:?}", slip.head).into());
            }
            let slope = drop.atan2(dx.hypot(dz));
            let radius = slip.radius;
            let relief = drop.sqrt().min(4.);
            let seam = rng.offset(0.46);
            for j in 0..(3 + (rng.draw() * 4.) as usize) {
                let t = rng.draw() * 0.53;
                let offset = if j == 0 {
                    0.
                } else {
                    rng.offset(radius * 1.23)
                };
                let w = radius * (1. - 0.64 * t) * (0.66 + 0.98 * rng.draw());
                self.place(
                    slip.at(t, offset),
                    [w, relief * (0.59 + rng.draw()), 0.94 * w],
                    yaw + seam + rng.offset(0.19),
                    -0.24 + rng.offset(0.35),
                    RockKind::Wall,
                    (12. * rng.draw()) as u16,
                )?;
            }
            let slabs = 5 + (3. * relief) as u32;
            for _ in 0..slabs {
                let t = 0.33 + 0.57 * rng.draw();
                let p = slip.at(t, rng.offset(radius * t));
                let w = (0.64 + 1.07 * rng.draw()) * (1.18 - 0.66 * t) * radius;
                self.place(
                    p,
                    [
                        w,
                        w * (0.23 + 0.42 * rng.draw()),
                        w * (0.53 + 0.39 * rng.draw()),
                    ],
                    yaw + seam * (1. - t) + rng.offset(0.41),
                    slope * 0.71 + rng.offset(0.29),
                    RockKind::Block,
                    (rng.draw() * 12.) as u16,
                )?;
            }
            for _ in 0..(7 + (4. * radius) as u32) {
                let t = 0.46 + 0.60 * rng.draw();
                let offset = rng.offset(radius * (0.08 + 0.86 * t));
                let size = (0.28 + 0.51 * rng.draw()) * (1.4 - 0.75 * t);
                for i in 0..5 {
                    let p = slip.at(t + rng.offset(0.044), offset + rng.offset(0.49));
                    if self.clear.iter_mut().any(|lane| {
                        lane.radius = 1.16;
                        lane.touches(p)
                    }) {
                        continue;
                    }
                    let w = if i == 0 {
                        size
                    } else {
                        0.067 + size * rng.draw().powi(2) * 0.59
                    };
                    self.fragment(&mut rng, p, w, false)?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn dress(valley: &Valley, doc: &mut TerrainDocument, bed: &TerrainDetail) -> Result<()> {
    let rocks = doc
        .bedrock
        .as_mut()
        .and_then(|b| b.rocks.as_mut())
        .ok_or("missing upland granite")?;
    let mut field = Field {
        bed,
        pins: &mut rocks.pins,
        clear: valley
            .lanes
            .iter()
            .chain([&valley.trail])
            .cloned()
            .collect(),
    };
    field.ledges()?;
    field.talus()?;
    let mut rng = Seed(339101);
    // Alternating shallow bars and scoured banks, with larger obstructions
    // where the side valleys narrow. Follow the same splines as the flow.
    for fork in &valley.forks {
        for pair in fork.path.windows(2) {
            let [[x, z], [a, b]] = [pair[0], pair[1]];
            let (u, v) = (a - x, b - z);
            let length = u.hypot(v);
            let side = if rng.draw() < 0.5 { -1. } else { 1. };
            let offset = side * (1.35 + rng.draw() * 1.62);
            for i in 0..3 {
                let w = if i == 0 {
                    0.43 + rng.draw().powi(2) * 1.84
                } else {
                    0.08 + rng.draw() * 0.44
                };
                let d = (offset + rng.offset(0.94)) / length;
                let t = rng.draw();
                field.fragment(&mut rng, [x + u * t - v * d, z + v * t + u * d], w, true)?;
            }
        }
    }
    // Scatter little piles along the safer outer edge, leaving a clear
    // margin on the inside of the walking line and at both bridgeheads.
    let forest = &valley.lanes[FOREST_LANE];
    for (lane, radius) in [(&valley.trail, 0.96), (forest, 2.26)] {
        for pair in lane.path.windows(2) {
            let [[x, z], [a, b]] = [pair[0], pair[1]];
            let length = (a - x).hypot(b - z);
            let [cx, _, cz] = climb::CROSSING;
            if (x - cx).hypot(z - cz) < 11. || rng.draw() > 0.53 {
                continue;
            }
            let sign = if rng.draw() < 0.5 { 1. } else { -1. };
            for i in 0..4 {
                let t = rng.draw();
                let w = if i == 0 {
                    0.22 + rng.draw().powi(2) * 1.14
                } else {
                    0.059 + 0.25 * rng.draw().powi(2)
                };
                let d = sign * (radius + 0.6 * w + rng.offset(0.57)) / length;
                field.fragment(
                    &mut rng,
                    [x + (a - x) * t - (b - z) * d, z + (b - z) * t + (a - x) * d],
                    w,
                    false,
                )?;
            }
        }
    }
    // Sheets of granite step across the steep water in alternating spurs.
    // Low stones and shingle run out from their toes into the current.
    for [x, z, w] in [
        [335.3, -164., 1.18],
        [338.7, -166.6, 1.47],
        [340.4, -170., 2.32],
        [338.2, -172.5, 1.57],
        [336.2, -174.7, 2.2],
        [335., -180., 2.6],
        [220.6, -122.9, 1.15],
        [218.2, -124., 1.34],
        [218.8, -128.4, 1.71],
        [215.1, -128.4, 1.54],
        [213.5, -133., 2.28],
        [220.9, -85.4, 1.56],
        [218.4, -78.5, 2.43],
        [220.7, -77.6, 1.42],
        [211., -80.6, 1.85],
        [175., -63.6, 1.1],
        [182.45, -55.6, 1.09],
        [185.6, -65.4, 1.77],
    ] {
        field.fragment(&mut rng, [x, z], w, true)?;
        for _ in 0..14 {
            let p = [x + rng.offset(w), z + rng.draw() * 1.4 * w];
            let width = 0.11 + 0.61 * rng.draw().powi(2);
            field.fragment(&mut rng, p, width, true)?;
        }
    }
    // Small angular chips migrate from the bare bank onto the logging
    // road. The two wheel lines carry less gravel than the centre.
    for segment in forest.path.windows(2) {
        let [[x, z], [a, b]] = [segment[0], segment[1]];
        if !(122.0..=201.0).contains(&x) && !(264.0..=307.0).contains(&x) {
            continue;
        }
        let length = (a - x).hypot(b - z);
        let offset = if rng.draw() < 0.3 {
            0.
        } else {
            rng.offset(0.45) + 1.68
        };
        for _ in 0..9 {
            let t = rng.draw();
            let k = (offset + rng.offset(0.4)) / length;
            let p = [x + (a - x) * t - k * (b - z), z + (b - z) * t + k * (a - x)];
            let w = 0.06 + 0.092 * rng.draw().powi(2);
            field.fragment(&mut rng, p, w, false)?;
        }
    }
    field.scarps()
}
