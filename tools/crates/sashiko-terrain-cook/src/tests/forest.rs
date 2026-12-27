use super::*;
use planting::{ForestLayer, ForestSite, PlantBrush, Stock, distance};
use sashiko_terrain::Plant;

fn layer() -> ForestLayer {
    ForestLayer {
        seed: u64::MAX,
        bounds: [[-7., -7.], [7., 7.]],
        spacing: 0.62,
        clearance: 0.5,
    }
}
const MIX: [Stock; 2] = [
    Stock {
        material: "oak",
        variants: &["oak-0", "oak-1"],
        trunk: 0.19,
    },
    Stock {
        material: "shrub",
        variants: &["shrub"],
        trunk: 0.,
    },
];
fn filter(p: ForestSite) -> Option<(usize, f32)> {
    (p.xz[0].abs() > 0.8).then(|| {
        (
            usize::from(p.patch(617, 1.5) > 0.1),
            0.65 + 0.5 * p.variation(7),
        )
    })
}
#[test]
fn habitat_priorities_material_reuse_and_brush_removal() {
    let mut doc = document();
    doc.scene.plants.push(Plant {
        id: 1,
        asset: "manual".into(),
        xz: [-4., 0.],
        yaw: 0.,
        trunk: 0.16,
        scale: 1.,
    });
    let original = doc.clone();
    let surface = doc.recipe.generate().unwrap();
    let add = |d: &mut TerrainDocument| {
        layer()
            .scatter(&mut d.scene, &surface, &MIX, filter)
            .unwrap()
    };
    assert!(add(&mut doc) > 100);
    let mut other = original.clone();
    add(&mut other);
    assert_eq!(other, doc);
    assert_eq!(add(&mut other), 0);
    assert_eq!(other, doc);
    assert_eq!(doc.scene.woodland.len(), 3);
    assert_eq!(&doc.scene.woodland["oak-1"], "oak");
    assert_eq!(doc.scene.plants[0], original.scene.plants[0]);
    for (i, p) in doc.scene.plants.iter().enumerate() {
        assert!(p.xz[0].abs() > 0.8);
        assert!(
            doc.scene.plants[..i]
                .iter()
                .all(|q| distance(p.xz, q.xz) >= layer().clearance)
        );
    }
    let cook = TerrainCook::new(doc).unwrap();
    let erased = PlantBrush::default()
        .stamp(&cook, &[[0., 0.]], 12., false, true)
        .unwrap();
    assert!(erased.scene.plants.is_empty() && erased.scene.woodland.is_empty());
}
#[test]
fn bad_stock_recipe_or_scale_never_partially_plants_a_layer() {
    let mut doc = document();
    let surface = doc.recipe.generate().unwrap();
    layer()
        .scatter(&mut doc.scene, &surface, &MIX, filter)
        .unwrap();
    let saved = doc.scene.clone();
    let stocks = [Stock {
        material: "holly",
        variants: &["oak-0"],
        trunk: 0.25,
    }];
    assert!(
        layer()
            .scatter(&mut doc.scene, &surface, &stocks, |_| Some((0, 1.)))
            .is_err()
    );
    let next = ForestLayer {
        seed: 42,
        clearance: 0.,
        ..layer()
    };
    assert!(
        next.scatter(&mut doc.scene, &surface, &MIX, |s| Some((
            0,
            if s.xz[1] > 4. { f32::NAN } else { 1. }
        )))
        .is_err()
    );
    assert!(
        next.scatter(&mut doc.scene, &surface, &MIX, |_| Some((2, 1.)))
            .is_err()
    );
    assert_eq!(saved, doc.scene);
}
#[test]
fn trees_reach_for_a_gap_and_retain_authored_stems() {
    use planting::{CrownSet, fit_crowns};
    let doc = document();
    let surface = doc.recipe.generate().unwrap();
    let stock = Stock {
        material: "oak",
        variants: &["o", "edge", "inner"],
        trunk: 0.21,
    };
    let families = [CrownSet {
        stock: &stock,
        height_m: 9.,
        spread_m: 6.,
    }];
    let mut scene = doc.scene;
    let tree = |id, xz| Plant {
        id,
        xz,
        asset: "o".into(),
        yaw: 1.,
        trunk: stock.trunk,
        scale: 1.,
    };
    scene.woodland.insert("o".into(), "oak".into());
    scene.plants = vec![tree(1, [-3., 0.]), tree(2, [0., 0.]), tree(3, [7., 7.])];
    let authored = scene.plants[0].clone();
    assert_eq!(
        fit_crowns(&mut scene, &surface, 1, &families).unwrap(),
        [1, 1, 0]
    );
    assert_eq!(scene.plants[0], authored);
    assert!(scene.plants[1].yaw.abs() <= 0.22);
    assert_eq!(scene.plants[1].asset, "edge");
    // Evenly distributed neighbours self-prune the central crown.
    scene
        .plants
        .extend([tree(4, [3., 0.]), tree(5, [0., -3.]), tree(6, [0., 3.])]);
    let mut copy = scene.clone();
    copy.plants.reverse();
    let counts = fit_crowns(&mut scene, &surface, 0, &families).unwrap();
    fit_crowns(&mut copy, &surface, 0, &families).unwrap();
    copy.plants.reverse();
    assert_eq!(copy, scene);
    assert_eq!(scene.plants[1].asset, "inner");
    assert!(counts[2] > 0);
    fit_crowns(&mut scene, &surface, 0, &families).unwrap();
    assert_eq!(copy, scene);
    let bad = [CrownSet {
        stock: &MIX[0],
        height_m: 9.,
        spread_m: 6.,
    }];
    assert!(fit_crowns(&mut scene, &surface, 0, &bad).is_err());
    assert_eq!(copy, scene);
}

#[test]
fn light_and_moisture_depend_on_the_site() {
    use sashiko_math::Vec3;
    let mut scene = document().scene;
    let surface = document().recipe.generate().unwrap();
    let mut checked = false;
    layer()
        .scatter(&mut scene, &surface, &MIX, |mut p| {
            assert!(p.light(Vec3::Y) > p.light(Vec3::X));
            p.surface.permeability = 0.;
            let wet = p.moisture();
            p.surface.permeability = 1.;
            assert!(p.moisture() < wet);
            checked = true;
            None
        })
        .unwrap();
    assert!(checked);
}
