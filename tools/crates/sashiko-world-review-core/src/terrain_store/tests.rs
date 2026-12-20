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
