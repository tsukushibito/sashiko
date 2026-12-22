use super::*;
use sashiko_asset::terrain::atlas::{Arrival, AtlasWindow, TerrainAtlas};
use sashiko_terrain::{TerrainSample, TerrainTile};
use std::sync::Arc;

fn source(_: TileId, grid: TerrainGrid) -> Result<SectorSource> {
    let tile = TerrainTile::sample(grid, [0, 0], |p| {
        let [x, z] = grid.world(p);
        TerrainSample::soil((x + z) * 0.125)
    })
    .map_err(invalid)?;
    Ok(SectorSource::bed(Arc::new(tile)))
}

#[test]
fn publication_is_bounded_repeatable_and_atomic_on_bad_seams_or_interruption() -> Result<()> {
    let root = std::env::temp_dir().join(format!("sashiko-atlas-{}", crate::storage::unique()));
    let layout = AtlasLayout::new([-2, -2], 4).unwrap();
    let publish_bed = |base| publish(&root, base, layout, None, source);
    let built = publish_bed(None)?;
    assert_eq!(built.written, 9); // Seven distinct pages, overview and pond floor.
    let base = Some(built.revision);
    assert!(publish_bed(None).is_err());
    let again = publish_bed(base)?;
    assert_eq!(again.written, 0);
    assert_eq!(built.revision, again.revision);
    for axis in 0..2 {
        let bad = publish(&root, base, layout, None, |id, g| {
            let mut p = source(id, g)?;
            if id == [1, 1] {
                let mut samples = p.ground.samples().to_vec();
                samples[[129, 1][axis]].elevation += 1.;
                p.ground = Arc::new(TerrainTile::new(g, samples).unwrap());
            }
            Ok(p)
        });
        assert!(bad.unwrap_err().to_string().contains("seam mismatch"));
        assert_eq!(AtlasIndex::open(&root)?.revision(), built.revision);
    }
    let stopped = publish(&root, base, layout, None, |id, g| {
        if id == [3, 3] {
            Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"))
        } else {
            source(id, g)
        }
    });
    assert_eq!(stopped.unwrap_err().kind(), io::ErrorKind::Interrupted);
    let atlas = TerrainAtlas::open(&root)?;
    for (floor, point) in atlas
        .pond_floor()
        .iter()
        .zip(atlas.overview().tiles()[0].samples())
    {
        assert_eq!(*floor, point.elevation, "a plane needs no adjustment");
    }
    assert_eq!(atlas.index().revision(), built.revision);
    let mut window = AtlasWindow::new(atlas.clone(), [-127.; 2], 3)?;
    while let Some(t) = window.request() {
        assert_eq!(
            window.complete(t, atlas.read(t.id())?).0,
            Arrival::Published
        );
    }
    assert_eq!(window.snapshot()?.height([-112., -114.]), Some(-28.25));
    let last = atlas.index().pages().last().unwrap();
    let path = root.join("objects").join(last.hash.to_string());
    let mut b = fs::read(&path)?;
    b[20] ^= 1;
    fs::write(&path, &b)?;
    assert!(window.move_to([128., 128.]));
    let t = window.request().unwrap();
    assert!(atlas.read(t.id()).is_err());
    assert!(window.fail(t));
    assert_eq!(window.vertex(t.id(), [128, 128]), Some(32.));
    assert!(publish_bed(base).is_err());
    b[20] ^= 1;
    fs::write(path, b)?;
    assert!(window.retry(t.id()));
    let t = window.request().unwrap();
    assert_eq!(
        window.complete(t, atlas.read(t.id())?).0,
        Arrival::Published
    );
    fs::remove_dir_all(root)?;
    Ok(())
}
