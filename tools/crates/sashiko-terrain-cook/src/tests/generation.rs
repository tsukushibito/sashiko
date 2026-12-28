use super::*;
use heightmap::*;

#[test]
fn drainage_regenerates_on_edit_and_explicit_banks_are_dry() {
    let mut doc = TerrainDocument::new(ravine(16, 4));
    doc.rivers = Some(RiverSettings {
        stride: 2,
        min_catchment_m2: Some(25.),
        width_m: 2.4,
        depth_m: 0.32,
        speed_m_s: 1.,
    });
    doc.layers.push(TerrainLayer::new(1, "channel"));
    let c = TerrainCook::new(doc).unwrap();
    let hydro = c.hydrology().unwrap();
    assert!(hydro.cells().iter().any(|s| s.river_depth > 0.1));
    assert!(
        c.surface()
            .tiles()
            .iter()
            .flat_map(|t| t.samples())
            .any(|s| s.flow != [0.; 2])
    );
    let u = c
        .apply(&[draw(
            1,
            1,
            [0., 0.],
            2.,
            TerrainEffect::Raise { metres: 6. },
        )])
        .unwrap();
    assert!(!u.changes.drainage.is_empty());
    assert_ne!(hydro.cells(), u.cooked.hydrology().unwrap().cells());
    check_full(&u.cooked);
    let back = u.cooked.update(c.document().clone()).unwrap();
    assert_eq!(back.cooked.surface().tiles(), c.surface().tiles());
    assert_eq!(back.cooked.hydrology().unwrap().cells(), hydro.cells());
    let line = Draw {
        layer: 1,
        stroke: TerrainStroke {
            id: 2,
            area: BrushPath {
                points: vec![[0., -7.], [0., 7.]],
                radius: 2.,
                core: 0.1,
                spline: false,
            },
            effect: TerrainEffect::River {
                levels: vec![1.5, 1.5],
                depth: 0.25.into(),
                speed: 0.6.into(),
            },
        },
    };
    let flat = TerrainCook::new(document())
        .unwrap()
        .apply(&[line])
        .unwrap()
        .cooked;
    for i in 0..=4 {
        let p = flat.surface().query([i as f32 * 0.5, 0.]).unwrap();
        assert_eq!(p.river_depth, (1.5 - p.elevation).max(0.));
        if p.elevation >= 1.5 {
            assert_eq!(p.flow, [0.; 2]);
        }
    }
}

fn ravine(cells: u16, tiles: u16) -> TerrainRecipe {
    let n = i32::from(cells) * i32::from(tiles);
    let g = GridSpec {
        origin: [-n / 2; 2],
        spacing_mm: 500,
        tile_cells: cells,
        tiles: [tiles; 2],
    }
    .try_into()
    .unwrap();
    let h = n as f32 / 4.;
    let channel = BrushPath {
        points: vec![[-h * 0.2, -h], [0., 0.], [h * 0.1, h]],
        radius: 0.4 * h,
        core: 0.1,
        spline: true,
    };
    let landform = Landform {
        geology: Geology::Granite,
        datum: 8.,
        grade: [0., -0.06],
        relief: 9.,
        wavelength: 30.,
        detail: 0.21,
        stamps: vec![
            Stamp {
                area: BrushPath::circle([h * 0.5, 0.], h * 0.5),
                kind: StampKind::Ridge { height: 4. },
            },
            Stamp {
                area: BrushPath::circle([-h * 0.6, 0.], h * 0.5),
                kind: StampKind::Cliff { height: 2. },
            },
            Stamp {
                area: BrushPath::circle([0., h * 0.7], h * 0.3),
                kind: StampKind::Plateau { elevation: 7. },
            },
            Stamp {
                area: channel.clone(),
                kind: StampKind::Valley {
                    floor: 1.,
                    roughness: 0.06,
                },
            },
            Stamp {
                area: channel,
                kind: StampKind::Deposit {
                    geology: Geology::Alluvium,
                },
            },
        ],
    };
    TerrainRecipe {
        grid: g,
        seed: 904108,
        source: TerrainSource::Generated { landform },
        erosion: Erosion {
            steps: 12,
            ..Default::default()
        },
    }
}

#[test]
fn generated_ravine_is_seeded_and_independent_of_partition() {
    let recipe = ravine(16, 4);
    let a = recipe.generate().unwrap();
    let b = ravine(32, 2).generate().unwrap();
    assert_eq!(raw_f32(&a), raw_f32(&b));
    for z in 0..=64 {
        for x in 0..=64 {
            assert_eq!(a.vertex([x, z]), b.vertex([x, z]));
        }
    }
    let mut other = recipe.clone();
    other.seed += 1;
    assert_ne!(raw_f32(&a), raw_f32(&other.generate().unwrap()));
    assert!(a.height([0., 0.]).unwrap() < a.height([-11., 0.]).unwrap() - 4.);
    assert!(a.query([0., 0.]).unwrap().permeability > a.query([10., 0.]).unwrap().permeability);
    other.erosion.steps = 0;
    for g in [Geology::Sandstone, Geology::Alluvium] {
        if let TerrainSource::Generated { landform } = &mut other.source {
            landform.geology = g;
        }
        assert_eq!(
            other.generate().unwrap().vertex([0, 0]).hardness,
            g.sample(0.).hardness
        );
    }
}

#[test]
fn mass_and_edit_cost() {
    let recipe = if cfg!(debug_assertions) {
        ravine(16, 4)
    } else {
        ravine(128, 4)
    };
    let start = std::time::Instant::now();
    let (eroded, report) = recipe.generate_with_report().unwrap();
    let elapsed = start.elapsed();
    let mut original = recipe.clone();
    original.erosion.steps = 0;
    let baseline = original.generate().unwrap();
    assert!(report.eroded_m3 > 0. && report.slumped_m3 > 0. && report.weathered_m3 > 0.);
    assert!((report.eroded_m3 - report.deposited_m3).abs() < 1e-6);
    assert!(report.residual_m3.abs() < 1e-6);
    assert!(report.stored_drift_m3.abs() < 0.001);
    let mut raised = 0;
    let mut lowered = 0;
    let [w, d] = recipe.grid.dimensions();
    for j in 0..d {
        for i in 0..w {
            let dh = eroded.vertex([i, j]).elevation - baseline.vertex([i, j]).elevation;
            raised += u32::from(dh > 0.001);
            lowered += u32::from(dh < -0.001);
        }
    }
    assert!(raised > 0 && lowered > 0);
    let mut doc = TerrainDocument::new(recipe);
    doc.layers.push(TerrainLayer::new(1, "test"));
    let cook = TerrainCook::new(doc).unwrap();
    assert_eq!(cook.surface().tiles(), eroded.tiles());
    let start = std::time::Instant::now();
    let edit = cook
        .apply(&[draw(1, 1, [0.; 2], 2., TerrainEffect::Smooth)])
        .unwrap();
    println!(
        "{w} by {d}: generator {elapsed:?} smooth {:?} tiles={} raised={raised} lowered={lowered} {report:?}",
        start.elapsed(),
        edit.recomputed.len()
    );
    assert_eq!(edit.recomputed.len(), 4);
}

#[test]
fn raster_roundtrips_preserve_only_the_intended_precision() {
    let mut recipe = ravine(16, 4);
    let a = recipe.generate().unwrap();
    recipe.erosion.steps = 0;
    let g = recipe.grid;
    let raw = raw_f32(&a);
    recipe.source = read_f32(g, &raw, Geology::Granite).unwrap();
    assert_eq!(raw_f32(&recipe.generate().unwrap()), raw);
    assert!(read_f32(g, &raw[4..], Geology::Granite).is_err());
    let mut nan = raw.clone();
    nan[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(read_f32(g, &nan, Geology::Granite).is_err());
    let range = [-4., 36.];
    let png = png16(&a, range).unwrap();
    recipe.source = read_png16(g, &png, range, Geology::Granite).unwrap();
    let b = recipe.generate().unwrap();
    let err = a
        .tiles()
        .iter()
        .zip(b.tiles())
        .flat_map(|(a, b)| a.samples().iter().zip(b.samples()))
        .map(|(a, b)| (a.elevation - b.elevation).abs())
        .fold(0f32, f32::max);
    println!("PNG16 max abs error {err:.9} m");
    assert!(err <= 20. / 65535. + 0.000002);
    assert!(png16(&a, [0., 1.]).is_err());
    assert!(read_png16(g, &png[..png.len() / 2], range, Geology::Granite).is_err());
    assert!(read_png16(ravine(8, 2).grid, &png, range, Geology::Granite).is_err());
}
