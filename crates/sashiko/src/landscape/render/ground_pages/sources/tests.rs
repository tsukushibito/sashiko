use super::super::Lens;
use super::*;
use crate::terrain::{
    DetailLevel, GridSpec, GroundRelief, TerrainGrid, TerrainSample, TerrainSnapshot,
};
use std::fs;

fn fixture() -> Result<(TerrainDetail, Baked)> {
    let g = TerrainGrid::try_from(GridSpec {
        origin: [-32; 2],
        spacing_mm: 8000,
        tile_cells: 16,
        tiles: [4; 2],
    })?;
    let base = TerrainSnapshot::from_fn(g, 1, |[x, z]| TerrainSample::soil((x + z) as f32 * 0.01))?;
    let detail = TerrainDetail::sample(
        &base,
        50000,
        |ij| {
            if ij == [31, 32] {
                DetailLevel::Quarter
            } else {
                DetailLevel::Base
            }
        },
        |site| GroundRelief {
            elevation: site.world[0] * 0.01,
            compaction: 0.,
        },
    )?;
    let mut baked = Baked::new(g)?;
    for (i, p) in baked.habitat.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        p.copy_from_slice(&[(i % 256) as u8, (i / 256) as u8, 0, 255]);
    }
    Ok((detail, baked))
}

#[test]
fn resident_tiles_include_directory_corners_and_exclude_partial_replacements() {
    let mut resident = TileSet([0; DIRECTORY]);
    for k in [[63, 0], [0, 63], [63, 63]] {
        resident.insert(k);
    }
    resident.remove([63, 63]);
    assert!(!resident.contains([63, 63]));
    assert!(resident.contains([63, 0]));
    assert!(resident.contains([0, 63]));
    assert!(!resident.contains([0, 0]));
}

#[test]
fn large_chart_transfers_whole_rows_with_space_for_directory() {
    // At 0.5 m spacing, 2400 rows per slot still fit in the 128 MiB pool.
    let l = Layout {
        n: 6,
        cells: 128,
        small: 128,
        height: 2400,
    };
    let [w, h] = l.chart_size();
    assert!(w * h * 16 < 128 << 20);
    let row = (l.cells + 1) * 16;
    let mut left = l.height * row;
    let mut chunks = 0;
    while left != 0 {
        let masks = if chunks == 0 { 2 * l.mask_bytes() } else { 0 };
        let len = l.chart_chunk(chunks == 0, left);
        assert!(len > 0 && len.is_multiple_of(row));
        assert!(masks + len + 8 <= TRANSFER);
        let footprint = if chunks == 0 { 2 * 514 * 2304 } else { 0 };
        assert!(footprint + (len / row) * 2304 + 2 * 512 <= TRANSFER);
        left -= len;
        chunks += 1;
    }
    assert_eq!(chunks, 3);
}

#[test]
fn overview_averages_all_four_channels() {
    let input = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    assert_eq!(overview(&input, 2, 2), [6, 7, 8, 9]);
}

#[test]
fn tiled_sources_match_borders_and_chart_and_reject_corruption() -> Result<()> {
    let (detail, mut baked) = fixture()?;
    let dir = std::env::temp_dir().join(format!(
        "sashiko-ground-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&dir)?;
    let view = View::new(
        &detail,
        Lens::look([0., 2., 0.], [1., 0., 0.]),
        [1920, 1080],
        false,
    );
    let (mut sources, sites, chart) = Sources::prepare(&dir, &detail, &mut baked, view, None)?;
    let l = sources.layout;
    assert_eq!(l.n, 8);
    for i in 0..=16 {
        let mut v = view;
        v.uv = [i as f32 / 16.; 2];
        let center = (i / 2).min(7usize);
        let moving = l.window(v, true);
        let still = l.window(v, false);
        assert_eq!(moving.keys().count(), 9);
        assert_eq!(still.keys().count(), 16);
        assert!(moving.keys().all(|k| still.contains(k)));
        for n in center.saturating_sub(1)..=(center + 1).min(7) {
            assert!(moving.contains([n, n]));
        }
    }
    assert_eq!(baked.habitat.len(), (256usize / 4).pow(2) * 4);
    assert_eq!(sources.slots[0], Some([2, 2]));
    assert_eq!(sources.stats.resident, 16);
    assert!(sources.stats.site_bytes < 2 * 256 * 256 * 4);
    let [width, _] = l.size();
    let pixel = |x: usize, y: usize| {
        let i = 4 * (x + y * width);
        &sites[0].data[i..i + 4]
    };
    assert_eq!(pixel(0, 0), [63, 63, 0, 255]);
    for y in 0..l.pitch() {
        for x in 0..2 {
            assert_eq!(pixel(l.pitch() - 2 + x, y), pixel(l.pitch() + x, y));
        }
    }
    // UV tile [3,3] contains lattice origin [24,32] with a split cell.
    let expected = Chart::region(&detail, [24, 32], [8, 8])?;
    let slot = l.coord(5);
    for (j, row) in expected.data.as_chunks::<{ 9 * 16 }>().0.iter().enumerate() {
        let at = 16 * (slot[0] * 9 + (slot[1] * l.height + j) * l.chart_size()[0]);
        assert_eq!(&chart.data[at..at + row.len()], row);
    }
    let page = |i, mip| PageKey { xy: [i; 2], mip };
    assert!(sources.request(page(1025, 0)));
    assert!(!sources.request(page(1024, 0)));
    // Include all three missing neighbours of the resident corner.
    for k in [[1, 1], [2, 1], [1, 2]] {
        assert!(sources.missing.contains(k));
    }
    assert!(!sources.missing.contains([2, 2]));
    assert!(sources.request(page(0, 9)));
    assert!(sources.request(page(6, 8)));
    let mut far = view;
    far.uv = [1.; 2];
    assert!(!sources.poll(far, true)?);
    assert!(sources.reading);
    // Move back before consuming the response. It must not reserve a slot.
    let start = std::time::Instant::now();
    while sources.reading {
        assert!(!sources.poll(view, false)?);
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::yield_now();
    }
    assert_eq!(sources.stats.discarded, 1);
    assert_eq!(sources.stats.resident, 16);
    assert_eq!(sources.settled, Some(l.window(view, false)));
    sources.resident.remove(sources.slots[0].take().unwrap());
    assert!(!sources.request(page(6, 8)));

    // A stationary window need not be populated just to show the
    // overview. A turn can reveal missing input without changing tiles.
    sources.begin_requests();
    assert!(sources.request(page(0, MIP)));
    assert!(!sources.poll(far, false)?);
    assert!(!sources.reading);
    assert_eq!(sources.settled, Some(l.window(far, false)));

    sources.begin_requests();
    assert!(!sources.request(page(6 * 512 + 1, 0)));
    let start = std::time::Instant::now();
    while !sources.poll(far, false)? {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::yield_now();
    }
    // [7,7] is closer to the eye, but is not a dependency.
    assert_eq!(sources.job.as_ref().unwrap().key, [6, 6]);
    sources.begin_requests();
    assert!(!sources.poll(far, false)?);
    assert!(!sources.reading);
    assert_eq!(sources.stats.discarded, 2);
    assert_eq!(sources.stats.resident, 16);
    drop(sources);
    let (_, fresh) = fixture()?;
    let file = fs::read_dir(&dir)?.next().unwrap()?.path();
    let mut content = fs::read(&file)?;
    *content.last_mut().unwrap() ^= 1;
    fs::write(&file, &content)?;
    let mut archive = Archive::cook(&dir, &detail, &fresh, l)?;
    let mut job = Tile::new(l);
    job.key = [7; 2];
    assert_eq!(
        archive.read(&mut job).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    drop(archive);
    // A bad nonresident tile must not stop the worker or retry forever.
    let mut fresh = fresh;
    let (mut sources, _, _) = Sources::prepare(&dir, &detail, &mut fresh, view, None)?;
    let start = std::time::Instant::now();
    while !sources.poll(far, true)? {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::yield_now();
    }
    assert_eq!(sources.stats.failed, 1);
    assert!(sources.failed[63]);
    assert_ne!(sources.job.as_ref().unwrap().key, [7, 7]);
    assert_eq!(sources.stats.resident, 16);
    drop(sources);
    fs::remove_file(file)?;
    fs::remove_dir(dir)?;
    Ok(())
}
