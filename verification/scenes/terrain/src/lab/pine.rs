//! The same authored meadow feeds the camera views and standalone game.
use sashiko::terrain::{GrassPaint, GrassStroke, Meadow, Plant, ProbeSite, TreeGrove};
use sashiko_vegetation_cook::tree::pine::{Design, game};
use sashiko_world_cook::terrain::{
    BrushPath, Stamp, StampKind, TerrainDocument, TerrainEffect, TerrainSource, TerrainStroke,
};

const MODEL: &str = "akamatsu-field";

pub(crate) fn plant(doc: &mut TerrainDocument, enabled: bool) {
    let area = |points: Vec<[f32; 2]>, radius, core| BrushPath {
        points,
        radius,
        core,
        spline: false,
    };
    if let TerrainSource::Generated { landform: l } = &mut doc.recipe.source {
        l.datum = 0.;
        l.relief = 2.7;
        l.wavelength = 52.;
        l.detail = 0.22;
        l.grade = [0.012, 0.002];
        l.stamps = vec![
            Stamp {
                area: area(
                    vec![
                        [-101., -82.],
                        [-38., -67.],
                        [28., -105.],
                        [78., -86.],
                        [120., -92.],
                    ],
                    42.,
                    0.,
                ),
                kind: StampKind::Ridge { height: 9. },
            },
            Stamp {
                area: area(vec![[-8., -5.], [12., 4.]], 16., 0.44),
                kind: StampKind::Plateau { elevation: 0. },
            },
        ];
    }
    if let Some(rivers) = &mut doc.rivers {
        rivers.min_catchment_m2 = None;
    }
    for layer in &mut doc.layers {
        layer.strokes.clear();
    }
    doc.layers[2].strokes.push(TerrainStroke {
        id: 1,
        area: area(vec![[-38., 0.], [20., -38.], [94., -65.]], 80., 0.96),
        effect: TerrainEffect::GroundCover {
            style: Some(doc.palette[0].id.clone()),
            strength: 1.,
        },
    });
    // The game starts on the open approach. Its initial heading of
    // 0.15 radians leads directly to the trunk's walking collider.
    doc.scene.start = Some([-1.85, 12.4]);
    doc.scene.plants.clear();
    let pine = Design::meadow();
    doc.scene.grove = enabled.then(|| TreeGrove {
        asset: MODEL.to_owned(),
        stem: game::stem_profile(&pine).expect("valid meadow pine"),
    });
    doc.scene.rocks.clear();
    doc.scene.meadow = Some(Meadow {
        stands: ["susuki-summer", "turf", "cogon"].map(str::to_owned),
        seed: 42,
        patch_size_m: Some(6.5),
        strokes: vec![
            GrassStroke {
                path: vec![[0., 0.]],
                radius: 2.05,
                paint: GrassPaint::Density(Some(16)),
            },
            GrassStroke {
                path: vec![[0., 0.]],
                radius: 0.74,
                paint: GrassPaint::Exclude(true),
            },
        ],
    });
    doc.scene.probes = Some(ProbeSite {
        min: [-9., -2., -21.],
        max: [21., 10., 9.],
        counts: [10, 4, 10],
        updates: 80,
    });
    if !enabled {
        return;
    }
    let mut place = |x, z, scale, yaw| {
        doc.scene.plants.push(Plant {
            id: doc.scene.plants.len() as u64 + 1,
            asset: MODEL.to_owned(),
            xz: [x, z],
            scale,
            yaw,
            trunk: pine.diameter_cm * 0.005,
        })
    };
    place(0., 0., 1., 0.);
    // Leave a gap to the right of the specimen and a path through the wood.
    for (i, [x, z]) in [
        [-26., -15.],
        [-32., -9.],
        [16., -13.],
        [23., -17.],
        [11., -18.],
        [2., -39.],
        [-16., -36.],
        [-21., -27.],
        [16., -24.],
        [26., -24.],
        [35., -19.],
        [10., -29.],
        [21., -34.],
        [-14., -49.],
        [-8., -47.],
        [0., -52.],
        [11., -40.],
        [17., -45.],
        [32., -39.],
        [44., -31.],
        [55., -28.],
        [61., -36.],
        [78., -33.],
        [68., -31.],
        [27., -49.],
        [39., -51.],
        [47., -43.],
        [58., -48.],
    ]
    .into_iter()
    .enumerate()
    {
        place(
            x,
            z,
            0.48 + (i * 7 % 11) as f32 * 0.04,
            (i as f32 * 2.4) % std::f32::consts::TAU,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko::{asset::terrain::plant_files, terrain::TerrainLayout};

    #[test]
    fn walking_toward_the_leaning_bole_keeps_the_camera_out_of_the_bark() {
        use sashiko::math::Vec3;
        let mut doc = crate::lab::ravine();
        plant(&mut doc, true);
        let start = doc.scene.spawn(doc.recipe.grid);
        let cook = sashiko_world_cook::terrain::TerrainCook::new(doc).unwrap();
        let ground = crate::lab::prepare(&cook).unwrap();
        let mut feet = ground.feet(start).unwrap();
        let (sin, cos) = 0.15f32.sin_cos();
        let mut nearest = f32::INFINITY;
        for _ in 0..330 {
            feet = ground.walk(feet, Vec3::new(sin, 0., -cos) * 0.046);
            // Measured centre of the rendered trunk at standing eye height.
            nearest = nearest.min((feet.x() - 0.8).hypot(feet.z() + 0.065));
        }
        assert!(
            (0.43..1.6).contains(&nearest),
            "closest eye to bole axis {nearest} m"
        );
    }

    #[test]
    fn publishing_collects_the_tree_pair_without_an_unrelated_atlas() {
        let mut doc = crate::lab::ravine();
        let grid = doc.recipe.grid;
        plant(&mut doc, true);
        let mut layout: TerrainLayout =
            serde_json::from_slice(&serde_json::to_vec(&doc.scene).unwrap()).unwrap();
        layout.validate(grid).unwrap();
        let files = plant_files(&layout);
        assert!(files.contains("akamatsu-field.tree") && files.contains("akamatsu-field.bark"));
        assert!(!files.contains("bark.rgba") && files.contains("turf.grass"));
        let mut other = layout.plants[0].clone();
        other.asset = "cedar".into();
        other.id = 99;
        layout.plants.push(other);
        layout.validate(grid).unwrap();
        let files = plant_files(&layout);
        assert!(files.contains("bark.rgba") && files.contains("cedar.tree"));
        assert!(files.contains("akamatsu-field.bark") && !files.contains("cedar.bark"));
        plant(&mut doc, false);
        assert!(!plant_files(&doc.scene).contains("akamatsu-field.bark"));
    }

    #[test]
    fn collider_requires_a_finite_stem_ordered_from_the_ground() {
        let mut doc = crate::lab::ravine();
        plant(&mut doc, true);
        let layout = &mut doc.scene;
        let grid = doc.recipe.grid;
        layout.validate(grid).unwrap();
        for rings in [
            vec![],
            vec![[0., 0., 0., 0.3]],
            vec![[0., 0.1, 0., 0.3], [0., 1., 0., 0.2]],
            vec![[0., 0., 0., 0.3], [0., 1., 0., 0.2], [0., 0.5, 0., 0.2]],
            vec![[0., 0., 0., 0.3], [f32::NAN, 1., 0., 0.2]],
            vec![[0., 0., 0., 0.3], [0., 1., 0., 0.]],
        ] {
            layout.grove.as_mut().unwrap().stem = rings;
            assert_eq!(layout.validate(grid), Err("invalid grove stem profile"));
        }
    }

    #[test]
    fn grove_id_requires_a_bounded_set_of_actual_trees() {
        let mut doc = crate::lab::ravine();
        plant(&mut doc, true);
        let layout = &mut doc.scene;
        let grid = doc.recipe.grid;
        let mut tree = layout.plants[0].clone();
        layout.plants.clear();
        assert!(layout.validate(grid).is_err());
        for i in 1..=TerrainLayout::GROVE_CAPACITY as u64 {
            tree.id = i;
            layout.plants.push(tree.clone());
        }
        layout.validate(grid).unwrap();
        tree.id += 1;
        layout.plants.push(tree);
        assert!(layout.validate(grid).is_err());
        layout.plants.pop();
        layout.plants[0].trunk = 0.;
        assert!(layout.validate(grid).is_err());
    }
}
