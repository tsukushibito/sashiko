use super::*;
use sashiko_terrain::{GridSpec, TerrainSample};
use sashiko_world_cook::terrain::*;

#[test]
fn delta_full_and_rollback_publish_only_verified_terrain() -> Result<()> {
    let root = std::env::temp_dir().join(format!("sashiko-pages-{}", crate::storage::unique()));
    fs::create_dir(&root)?;
    let a = root.join("live");
    let b = root.join("copy");
    let initial = root.join("initial");
    let delta = root.join("delta");
    let mut doc = TerrainDocument::new(TerrainRecipe {
        grid: GridSpec {
            origin: [-64, -64],
            spacing_mm: 500,
            tile_cells: 32,
            tiles: [4, 4],
        }
        .try_into()
        .unwrap(),
        seed: 52,
        erosion: Erosion::default(),
        source: TerrainSource::Uniform {
            sample: TerrainSample::soil(1.),
        },
    });
    doc.layers.push(TerrainLayer::new(1, "ground"));
    let cook = TerrainCook::new(doc)?;
    let build = TerrainBuild::new(&cook, None)?;
    let first = publish(&a, &build, None)?;
    assert_eq!(first.written, 17); // one shared base plus sixteen world-space meshes
    export(&a, &initial, None, first.revision)?;
    import(&b, &initial)?;
    let old = TerrainIndex::open(&b)?.snapshot(&ObjectStore::new(&b), 1)?;
    let update = cook.apply(&[TerrainOperation::Draw {
        layer: 1,
        stroke: TerrainStroke {
            id: 1,
            area: BrushPath::circle([7., 5.], 1.),
            effect: TerrainEffect::Raise { metres: 1.6 },
        },
    }])?;
    let next = TerrainBuild::new(&update.cooked, Some(&build))?;
    assert_eq!(next.encoded_count(), 1);
    assert_eq!(
        next.index(),
        TerrainBuild::new(&update.cooked, None)?.index()
    );
    let second = publish(&a, &next, Some(first.revision))?;
    assert!(publish(&a, &build, Some(first.revision)).is_err());
    let diff = export(&a, &delta, Some(first.revision), second.revision)?;
    assert_eq!(diff.written, 2);
    assert_eq!(
        diff.bytes,
        33 * 33 * 32 + next.index().resources().detail[10].size
    );
    let file = delta
        .join("objects")
        .join(next.index().pages()[10].hash.to_string());
    let mut bytes = fs::read(&file)?;
    bytes[12] ^= 1;
    fs::write(&file, &bytes)?;
    assert!(import(&b, &delta).is_err());
    assert_eq!(TerrainIndex::open(&b)?.revision(), first.revision);
    bytes[12] ^= 1;
    fs::write(&file, &bytes)?;
    import(&b, &delta)?;
    assert!(import(&b, &delta).is_err());
    let fresh = TerrainIndex::open(&b)?.snapshot(&ObjectStore::new(&b), 2)?;
    assert_eq!(fresh.tiles(), update.cooked.surface().tiles());
    assert_eq!(old.height([7., 5.]), Some(1.));
    rollback(&b, second.revision, first.revision)?;
    assert_eq!(TerrainIndex::open(&b)?, *build.index());
    assert_eq!(fresh.height([7., 5.]), Some(2.6));
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn moving_one_outcrop_only_publishes_its_owner_and_preserves_the_shared_library() -> Result<()> {
    use sashiko_terrain::{RockKind, RockPose};
    use sashiko_world_cook::terrain::granite::{RockPin, RockRecipe};
    let root = std::env::temp_dir().join(format!("sashiko-strata-{}", crate::storage::unique()));
    let mut doc = TerrainDocument::new(TerrainRecipe {
        grid: GridSpec {
            origin: [-32, -32],
            spacing_mm: 500,
            tile_cells: 32,
            tiles: [2, 2],
        }
        .try_into()
        .unwrap(),
        seed: 52,
        erosion: Erosion::default(),
        source: TerrainSource::Uniform {
            sample: Geology::Granite.sample(0.),
        },
    });
    let grid = doc.recipe.grid;
    let pin = |id, x| RockPin {
        id,
        prototype: 1,
        kind: RockKind::Block,
        pose: RockPose {
            center: [x, 0., 1.].into(),
            size: [2., 2., 2.].into(),
            yaw: 0.,
            tilt: 0.,
        },
    };
    doc.bedrock.get_or_insert_default().rocks = Some(RockRecipe {
        pins: vec![pin(7, 0.), pin(2, -9.)],
        ..Default::default()
    });
    let cook = TerrainCook::new(doc.clone())?;
    let build = TerrainBuild::new(&cook, None)?;
    let first = publish(&root, &build, None)?;
    let index = TerrainIndex::open(&root)?;
    let store = ObjectStore::new(&root);
    let loaded = index.load_asset(&store, 100_000)?;
    let reference = cook.rocks().unwrap();
    let rocks = loaded.rocks.unwrap();
    assert_eq!(loaded.bedrock.as_ref(), cook.bedrock());
    assert_eq!(rocks.instances, reference.instances);
    assert_eq!(rocks.library.material, reference.library.material);
    assert_eq!(rocks.library.prototypes, reference.library.prototypes);
    let forms = index.resources().formations.as_ref().unwrap();
    let catalog = forms.rocks.as_ref().unwrap();
    assert_eq!(catalog.group(&store, grid, [1, 1])?[0].id, 7);
    assert!(catalog.group(&store, grid, [1, 2]).is_err());
    let mut wrong = catalog.clone();
    wrong.placements.swap(2, 3);
    assert!(wrong.group(&store, grid, [1, 1]).is_err());
    doc.bedrock.as_mut().unwrap().rocks.as_mut().unwrap().pins[0] = pin(7, 1.5);
    let moved = cook.update(doc)?.cooked;
    let next = TerrainBuild::new(&moved, Some(&build))?;
    let second = publish(&root, &next, Some(first.revision))?;
    assert_eq!(second.written, 1);
    let revised = next.index().resources().formations.as_ref().unwrap();
    assert_eq!(forms.sites, revised.sites);
    let newer = revised.rocks.as_ref().unwrap();
    assert_eq!(catalog.maps, newer.maps);
    assert_eq!(catalog.prototypes, newer.prototypes);
    assert_eq!(second.bytes, newer.placements[3].size);
    assert_eq!(newer.group(&store, grid, [1, 1])?[0].pose, pin(7, 1.5).pose);
    let p = &newer.prototypes[1];
    let path = root.join("objects").join(p.lods[0].hash.to_string());
    fs::write(&path, b"bad")?;
    assert!(p.load(&store).is_err());
    assert!(sashiko_asset::terrain::formations::PrototypePages::mesh(&store, &p.lods[2]).is_ok());
    assert!(publish(&root, &build, Some(second.revision)).is_err());
    assert_eq!(TerrainIndex::open(&root)?.revision(), second.revision);
    fs::remove_dir_all(root)?;
    Ok(())
}
