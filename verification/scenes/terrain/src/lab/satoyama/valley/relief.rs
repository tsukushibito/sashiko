use super::*;

/// Keep the same world origin and 64 m sector boundaries. A 1.6 m solve
/// leaves room in the face budget for both shores and the road network.
pub(super) fn basin(doc: &mut TerrainDocument) -> Result<()> {
    doc.recipe.grid = GridSpec {
        origin: [-320, -240],
        spacing_mm: 1600,
        tile_cells: 128,
        tiles: [5, 5],
    }
    .try_into()?;
    let TerrainSource::Generated { landform: l } = &mut doc.recipe.source else {
        return Err("valley needs a generated landscape".into());
    };
    let mut ridge = |points: &[[f32; 2]], r, height| {
        l.stamps.push(Stamp {
            area: path(points, r, 0.011),
            kind: StampKind::Ridge { height },
        })
    };
    // On each side, successively lower granite spurs point into the
    // bends. Ride above the drainage divides and leave a saddle at the
    // downstream outlet. These stamps add, including at adjacent tips.
    ridge(
        &[
            [-487., -348.],
            [-427., -151.],
            [-460., 38.],
            [-402., 200.],
            [-486., 225.],
        ],
        166.,
        39.,
    );
    ridge(&[[-452., 135.], [-320., 224.], [-290., 278.]], 133., 26.);
    ridge(
        &[
            [-385., -209.],
            [-268., -149.],
            [-231., -55.],
            [-236., 107.],
            [-264., 209.],
        ],
        126.,
        29.,
    );
    ridge(
        &[[-359., 174.], [-266., 153.], [-187., 90.], [-130., 52.]],
        101.,
        18.,
    );
    ridge(&[[-332., 241.], [-249., 254.], [-241., 315.]], 99., 22.);
    ridge(
        &[
            [-474., 449.],
            [-376., 466.],
            [-315., 511.],
            [-199., 488.],
            [-110., 521.],
        ],
        120.,
        32.,
    );
    ridge(&[[-505., 613.], [-434., 576.], [-346., 625.]], 127., 34.);
    ridge(
        &[
            [-402., 613.],
            [-250., 574.],
            [-144., 627.],
            [-33., 597.],
            [116., 555.],
            [283., 614.],
            [439., 531.],
        ],
        145.,
        45.,
    );
    ridge(
        &[
            [-252., 632.],
            [-165., 537.],
            [-31., 490.],
            [124., 402.],
            [212., 273.],
            [258., 104.],
        ],
        130.,
        29.,
    );
    ridge(
        &[
            [-161., 564.],
            [-46., 582.],
            [98., 498.],
            [238., 515.],
            [367., 414.],
            [501., 423.],
        ],
        134.,
        23.,
    );
    ridge(
        &[
            [504., -360.],
            [430., -215.],
            [471., -73.],
            [407., 85.],
            [345., 238.],
            [474., 397.],
        ],
        164.,
        42.,
    );
    ridge(
        &[[297., -341.], [329., -234.], [415., -198.], [462., -151.]],
        108.,
        10.,
    );
    ridge(
        &[
            [394., -61.],
            [284., 26.],
            [244., 140.],
            [290., 255.],
            [310., 379.],
        ],
        136.,
        22.,
    );
    ridge(&[[281., -157.], [212., -141.], [184., -112.]], 72., 12.);
    ridge(
        &[[181., 44.], [148., 139.], [179., 235.], [80., 329.]],
        91.,
        23.,
    );
    ridge(&[[270., 38.], [201., 67.], [152., 82.]], 69., 7.);
    ridge(&[[97., 166.], [58., 234.], [103., 310.]], 77., 17.);
    ridge(&[[-17., 286.], [-6., 399.], [-94., 468.]], 112., 22.);
    ridge(&[[-199., 356.], [-150., 363.], [-118., 370.]], 65., 14.);
    for (x, z, r, h) in [
        (-304., 221., 87., 14.),
        (-300., 316., 92., 23.),
        (-387., 108., 95., 19.),
        (-412., 256., 78., 16.),
        (-408., 532., 123., 22.),
        (149., 179., 98., 14.),
        (229., 292., 97., 24.),
        (323., 36., 100., 21.),
        (30., 407., 89., 17.),
        (162., 509., 122., 24.),
        (-191., 569., 116., 18.),
        (-72., 569., 97., 19.),
        (52., 575., 130., 21.),
        (-429., 542., 94., 23.),
        (-441., 204., 113., 21.),
    ] {
        ridge(&[[x, z], [x + r * 0.35, z - r * 0.19]], r, h);
    }

    // Broad shelves first. Each successive, narrower swath follows the
    // grade of its river reach and leaves room for the rocky channel.
    let grade = l.grade;
    let mut shelf = |area: BrushPath, datum: f32| {
        // Regional grade is applied after stamps. Match the absolute
        // level at the centre of each shelf to the road and river profiles.
        let sum = area
            .points
            .iter()
            .map(|[x, z]| grade[0] * x + grade[1] * z)
            .sum::<f32>();
        let elevation = datum - sum / area.points.len() as f32;
        l.stamps.push(Stamp {
            area,
            kind: StampKind::Plateau { elevation },
        });
    };
    shelf(
        path(&[[10., 74.], [-12., 87.], [-51., 126.]], 63., 0.41),
        0.16,
    );
    shelf(
        path(&[[-33., 140.], [-83., 207.], [-100., 326.]], 103., 0.45),
        -0.91,
    );
    shelf(
        path(&[[-109., 136.], [-132., 197.], [-158., 302.]], 88., 0.20),
        3.98,
    );
    shelf(
        path(
            &[[-56., 93.], [-78., 140.], [-109., 198.], [-134., 297.]],
            45.,
            0.48,
        ),
        1.9,
    );
    shelf(line(&CHANNEL[33..], 110., 0.04), 0.5);
    shelf(line(&CHANNEL[..9], 94., 0.03), 18.);
    for (i, segment) in CHANNEL.windows(2).enumerate() {
        let r = match i {
            0..=8 => 41.,
            9..=13 => 29.,
            14..=23 => 21.,
            24..=31 => 32.,
            _ => 41.,
        };
        shelf(
            line(segment, r, 0.27),
            segment[0][2] * 0.46 + segment[1][2] * 0.54 + 1.42,
        );
    }
    for &(track, _) in TRACKS {
        if track == WEST {
            continue;
        }
        for seg in track.windows(2) {
            shelf(line(seg, 16.0, 0.34), (seg[0][2] + seg[1][2]) * 0.5);
        }
    }
    // Both bridge abutments are at the same datum.
    shelf(path(&[[54., 0.], [78., 0.]], 6.8, 0.6), 0.18);
    for &[x, z, y, _] in FARMS {
        shelf(BrushPath::circle([x, z], 19.8), y);
    }
    let mut fields = TerrainLayer::new(6, "段畑と屋敷地");
    for (row, r, style, strength) in [
        (
            vec![[64., -17.], [96., -23.], [137., -35.], [210., -64.]],
            34.,
            0,
            0.95,
        ),
        (
            vec![[93., -12.], [90., 43.], [55., 101.], [21., 210.]],
            49.,
            1,
            0.72,
        ),
        (
            vec![[6., 34.], [-22., 68.], [-84., 223.], [-107., 329.]],
            82.,
            0,
            0.87,
        ),
        (
            vec![[-76., 182.], [-147., 264.], [-151., 348.]],
            79.,
            3,
            0.51,
        ),
        (
            vec![[-295., 246.], [-190., 424.], [-289., 581.]],
            296.,
            3,
            0.71,
        ),
        (
            vec![[167., -32.], [210., 163.], [154., 415.]],
            185.,
            3,
            0.63,
        ),
    ] {
        stroke(
            &mut fields,
            path(&row, r, 0.56),
            TerrainEffect::GroundCover {
                style: Some(doc.palette[style].id.clone()),
                strength,
            },
        );
    }
    for (i, [x, z, a, b, r, y]) in [
        [-25., 102., -10., 84., 8.4, 0.3],
        [-29., 124., -42., 136., 7.2, 0.08],
        [-56., 149., -26., 143., 7.8, 0.17],
        [-19., 157., -58., 165., 7.4, -0.29],
        [-72., 174., -40., 178., 6.3, -0.80],
        [-66., 186., -86., 183., 7.1, 0.11],
        [-73., 197., -89., 197., 6.1, 0.47],
        [-71., 213., -95., 211., 7.3, 0.12],
        [-76., 228., -92., 225., 7.4, -0.22],
        [-72., 244., -97., 242., 7.1, -0.42],
        [-75., 257., -108., 256., 6.9, 0.32],
        [-85., 273., -103., 271., 6.7, 0.68],
        [-94., 290., -130., 289., 8.4, 1.23],
        [-90., 307., -126., 307., 8.1, 0.61],
        [-108., 326., -128., 324., 7.3, 0.25],
        [-159., 344., -112., 342., 8.2, -0.91],
        [-102., 145., -79., 122., 8.8, 3.4],
        [-112., 158., -134., 174., 7.3, 4.55],
        [-142., 189., -170., 201., 6.3, 5.2],
        [-178., 225., -181., 260., 8.8, 6.5],
    ]
    .into_iter()
    .enumerate()
    {
        let row = [[x, z], [a, b]];
        shelf(path(&row, r * 1.9, 0.47), y);
        stroke(
            &mut fields,
            path(&row, r * 1.19, 0.72),
            TerrainEffect::Flatten { elevation: y },
        );
        stroke(
            &mut fields,
            path(&row, r, 0.77),
            TerrainEffect::Paint {
                material: [0, 44, 197, 14],
            },
        );
        stroke(
            &mut fields,
            path(&row, r, 0.78),
            TerrainEffect::GroundCover {
                style: Some(doc.palette[[1, 0, 1, 3, 1][i % 5]].id.clone()),
                strength: 1.,
            },
        );
        // Raised lip along the downstream edge with a short return up
        // the side. Leave a way in from the lane, even on the narrow rows.
        let n = (a - x).hypot(b - z).copysign(a - x);
        let (u, v) = (-(b - z) / n, (a - x) / n);
        let edge = |x, z, w| [x + u * w, z + v * w];
        let lip = BrushPath {
            points: vec![
                edge(x, z, -r * 0.41),
                edge(x, z, r * 0.82),
                edge(a, b, r * 0.86),
            ],
            radius: 2.14,
            core: 0.21,
            spline: false,
        };
        stroke(
            &mut fields,
            lip.clone(),
            TerrainEffect::Raise { metres: 0.39 },
        );
        stroke(
            &mut fields,
            lip,
            TerrainEffect::GroundCover {
                style: Some(doc.palette[3].id.clone()),
                strength: 1.,
            },
        );
    }
    for &[x, z, y, _] in FARMS {
        stroke(
            &mut fields,
            path(&[[x, z]], 14., 0.68),
            TerrainEffect::Flatten { elevation: y },
        );
        stroke(
            &mut fields,
            path(&[[x, z]], 10., 0.58),
            TerrainEffect::Paint {
                material: [0, 180, 0, 75],
            },
        );
    }
    doc.layers.push(fields);
    Ok(())
}

pub(super) fn boulders(
    doc: &mut TerrainDocument,
    surface: &TerrainSnapshot,
    stream: &GrassStroke,
) -> Result<()> {
    let rocks = doc
        .bedrock
        .as_mut()
        .and_then(|s| s.rocks.as_mut())
        .ok_or("missing rock field")?;
    // The meadow sees the scarp. On the opposite side of the divide,
    // reveal the backs of the same two joints below the summit pines.
    for (j, [x, z]) in SUMMITS.into_iter().enumerate() {
        for (i, [u, v, w, h, d]) in [
            [-15., -12., 12., 9., 9.],
            [-9., -15., 10., 12., 12.],
            [0., -14., 13., 17., 11.],
            [8., -12., 9., 15., 9.],
            [14., -9., 12., 10., 11.],
            [-4., -21., 11., 9., 9.],
            [3., -22., 8., 11., 11.],
            [11., -18., 10., 8., 8.],
        ]
        .into_iter()
        .enumerate()
        {
            let [a, b] = [x + u + 2. * j as f32, z + v - 0.21 * u];
            let y = surface.height([a, b]).ok_or("missing shoulder")?;
            rocks.pins.push(RockPin {
                id: 1 + rocks.pins.len() as u64,
                kind: RockKind::Wall,
                prototype: ((5 * i + j * 4) % 12) as u16,
                pose: RockPose {
                    center: Vec3::new(a, y + 0.05, b),
                    size: Vec3::new(w, h * 0.82, d),
                    yaw: 2.01 + 0.13 * (i % 3) as f32,
                    tilt: -0.68 + 0.12 * j as f32,
                },
            });
        }
    }
    let mut state = 57341_u32;
    let mut draw = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 8) as f32 / 16777216.
    };
    for pair in stream.path.windows(2) {
        let [[x, z], [a, b]] = [pair[0], pair[1]];
        if !(-119.0..182.).contains(&z) || z.abs() < 6. || draw() < if z > 0. { 0.71 } else { 0.34 }
        {
            continue;
        }
        let length = (a - x).hypot(b - z);
        let (dx, dz) = ((a - x) / length, (b - z) / length);
        let side = if draw() < 0.5 { -1. } else { 1. };
        let off = if draw() < 0.14 {
            1.5 * draw()
        } else {
            3.4 + draw() * 2.6
        };
        for i in 0..=(draw() * 4.) as usize {
            let along = draw() * 3.8;
            let across = (off + 1.7 * draw() - 0.85) * side;
            let p = [x + dx * along - dz * across, z + dz * along + dx * across];
            let y = surface.height(p).ok_or("boulder outside the riverbed")?;
            let w = if i == 0 {
                1.15 + 2.33 * draw()
            } else {
                0.37 + 1.07 * draw()
            };
            let h = w * (0.58 + 0.26 * draw());
            rocks.pins.push(RockPin {
                id: 1 + rocks.pins.len() as u64,
                kind: RockKind::Block,
                prototype: (draw() * 12.) as u16,
                pose: RockPose {
                    center: Vec3::new(p[0], y + 0.03 * h, p[1]),
                    size: Vec3::new(w, h, w * (0.72 + draw() * 0.55)),
                    yaw: draw() * std::f32::consts::TAU,
                    tilt: draw() * 0.93 - 0.41,
                },
            });
        }
    }
    Ok(())
}
