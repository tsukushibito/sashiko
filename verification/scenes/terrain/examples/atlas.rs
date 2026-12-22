//! Reproducible sector bake, live transfer and crack checks. No graphics API
//! is used here. Pauses to settle a window do not count as render samples.
use sashiko::{
    asset::terrain::atlas::{Arrival, AtlasStream, AtlasWindow, TerrainAtlas},
    terrain::{
        TileId,
        atlas::{AtlasLayout, DETAIL_CELLS},
    },
};
use sashiko_world_cook::{
    terrain::{TerrainCook, TerrainDocument, TerrainSource},
    terrain_pages::atlas::{AtlasRocks, GeneratedSectors, SectorSource},
};
use sashiko_world_review_core::terrain_store::{Publication, atlas::publish};
use serde_json::json;
use std::{
    error::Error,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

type Check<T> = Result<T, Box<dyn Error>>;

fn bake(path: &Path, layout: AtlasLayout, mut doc: TerrainDocument) -> Check<(Publication, usize)> {
    if layout.side() == 4 {
        if doc.recipe.grid != layout.window([0; 2], [4; 2])? {
            return Err("expected the 256 m pilot".into());
        }
        let cook = TerrainCook::new(doc)?;
        let shared = cook.rocks().map(|r| AtlasRocks {
            library: r.library.clone(),
            mineral_surface: r.mineral_surface,
        });
        return Ok((
            publish(path, None, layout, shared.as_ref(), |id, _| {
                SectorSource::from_cook(&cook, id, id)
            })?,
            cook.rocks().map_or(0, |f| f.instances.len()),
        ));
    }
    // The broad test is an uninterrupted procedural domain. Do not tile a
    // closed 256 m river or grade roads independently across region borders.
    let TerrainSource::Generated { landform } = &mut doc.recipe.source else {
        return Err("generated terrain expected".into());
    };
    landform.stamps.clear();
    landform.grade = [0.003, -0.004];
    landform.wavelength = 106.;
    landform.relief = 18.;
    doc.layers.clear();
    doc.rivers = None;
    doc.scene = Default::default();
    doc.recipe.erosion.steps = 0;
    let rocks = doc
        .bedrock
        .as_mut()
        .and_then(|s| s.rocks.as_mut())
        .ok_or("missing regional rules")?;
    rocks.pins.clear();
    if rocks.rules.is_empty() {
        return Err("expected a scatter rule".into());
    }
    let mut source = GeneratedSectors::new(layout, doc.clone())?;
    let shared = source.shared().ok_or("no shared library")?;
    let reference = if layout.side() == 6 {
        doc.recipe.grid = layout.window([0; 2], [6; 2])?;
        Some(TerrainCook::new(doc)?)
    } else {
        None
    };
    let mut total = 0;
    let published = publish(path, None, layout, Some(&shared), |id, grid| {
        let page = source.read(id, grid)?;
        total += page.rocks.len();
        if let Some(whole) = &reference {
            let r = SectorSource::from_cook(whole, id, id)?;
            assert_eq!(page.ground, r.ground);
            assert_eq!(page.sites, r.sites);
            assert_eq!(page.rocks, r.rocks);
        }
        if id[0] + 1 == layout.side() {
            println!("row {}/{}  {} placements", id[1] + 1, layout.side(), total);
        }
        Ok(page)
    })?;
    Ok((published, total))
}

fn seams(view: &AtlasWindow, id: TileId) -> u64 {
    let mut checked = 0;
    for axis in 0..2 {
        let mut next = id;
        next[axis] += 1;
        if next[axis] >= view.atlas().index().layout().side() {
            continue;
        }
        for i in 0..=DETAIL_CELLS {
            let mut a = [i; 2];
            a[axis] = DETAIL_CELLS;
            let mut b = [i; 2];
            b[axis] = 0;
            let lhs = view.vertex(id, a).unwrap();
            let rhs = view.vertex(next, b).unwrap();
            assert_eq!(lhs.to_bits(), rhs.to_bits());
            checked += 1;
        }
    }
    checked
}

fn exercise(path: &Path, width: u16, trace: &mut File) -> Check<serde_json::Value> {
    let start = Instant::now();
    let atlas = TerrainAtlas::open(path)?;
    let open = start.elapsed();
    let shared = atlas.library()?.ok_or("missing shared prototypes")?;
    let setup = start.elapsed();
    let layout = atlas.index().layout();
    let [lo, hi] = layout.grid().bounds();
    let mut stream = AtlasStream::new(atlas.clone(), lo, width, 3)?;
    stream.poll()?;
    // Force in-flight replies from the first corner to become stale.
    assert!(stream.move_to(hi));
    let mut samples = Vec::new();
    let mut count = 0;
    let mut bytes = 0;
    let mut peak = 0;
    let mut places = 0;
    let mut seen = std::collections::BTreeSet::new();
    let mut edges = 0;
    let n = layout.side();
    let mut route = vec![hi, lo];
    // A diagonal traverse, a rapid reverse, then a long edge traversal.
    let k = u32::from(n) * 4;
    for i in 0..=k {
        let d = 16. * i as f32;
        route.push([lo[0] + d, lo[1] + d]);
    }
    for i in (0..=k).rev() {
        route.push([lo[0] + 16. * i as f32, hi[1] - 48.]);
    }
    route.extend([[hi[0], lo[1]], lo, hi, [0.; 2]]);
    let tour = Instant::now();
    for point in route {
        assert!(stream.move_to(point));
        let before = stream.window().stats();
        let tick = Instant::now();
        let pivot = layout.sector(point).unwrap();
        assert!(stream.window().vertex(pivot, [37, 59]).is_some());
        let mut changed = Vec::new();
        loop {
            if let Some(event) = stream.poll()? {
                bytes += event.transferred;
                if event.status == Arrival::Invalid {
                    return Err(format!("invalid atlas reply {event:?}").into());
                }
                if event.status == Arrival::Published {
                    let page = stream.window().get(event.id).unwrap();
                    seen.insert(event.id);
                    places += page.rocks().len();
                    changed.push(event.id);
                    count += 1;
                }
            } else if stream.window().ready() && stream.pending() == 0 {
                break;
            } else {
                std::thread::yield_now();
            }
            if tick.elapsed() > Duration::from_secs(30) {
                return Err("atlas stalled".into());
            }
        }
        let elapsed = tick.elapsed().as_secs_f64() * 1000.;
        let view = stream.window();
        let stats = view.stats();
        let capacity = view.resident_bytes();
        peak = peak.max(capacity);
        assert!(view.ready() && capacity <= 128 << 20);
        if !changed.is_empty() {
            samples.push(elapsed);
            for blend in [85; 3] {
                stream.advance(blend);
                for &id in &changed {
                    edges += seams(stream.window(), id);
                }
            }
        }
        writeln!(
            trace,
            "{},{},{},{},{},{},{elapsed:.4}",
            point[0],
            point[1],
            stats.published - before.published,
            stats.bytes - before.bytes,
            capacity,
            stats.discarded
        )?;
    }
    let view = stream.window();
    let resident = view.snapshot()?;
    let geology = view.geology()?.ok_or("missing strata")?;
    let rocks = view.rocks(&shared)?;
    assert_eq!(resident.grid(), geology.grid());
    if layout.side() > width {
        assert!(view.stats().discarded >= 3);
    }
    samples.sort_by(f64::total_cmp);
    let time = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
    Ok(json!({
        "width":width,"catalog_ms":open.as_secs_f64()*1000.,
        "with_library_ms":setup.as_secs_f64()*1000.,"elapsed_s":tour.elapsed().as_secs_f64(),
        "near_slots":width*width,"resident_max":peak,"handoff_max":view.stats().peak_bytes,
        "requests":view.stats().requested,"published":count,"discarded":view.stats().discarded,
        "failed":view.stats().failed,"placements_read":places,"final_placements":rocks.instances.len(),
        "transferred":bytes,"distinct":seen.len(),"seam_pairs":edges,"settled_windows":samples.len(),
        "settle_p50_ms":time(50),"settle_p95_ms":time(95),"settle_max_ms":time(100),
    }))
}

fn main() -> Check<()> {
    let mut args = std::env::args_os().skip(1);
    let src = PathBuf::from(args.next().ok_or("expected source file")?);
    let root = PathBuf::from(args.next().ok_or("expected output directory")?);
    let size = args
        .next()
        .ok_or("expected size in metres")?
        .to_string_lossy()
        .parse::<u16>()?;
    if ![256, 384, 1024, 4096].contains(&size) {
        return Err("expected 256, 384, 1024 or 4096".into());
    }
    let n = size / 64;
    let layout = AtlasLayout::new([-i32::from(n) / 2; 2], n)?;
    let path = root.join(format!("tiles-{size}"));
    fs::create_dir_all(&path)?;
    let doc = serde_json::from_reader(File::open(src)?)?;
    let start = Instant::now();
    let (publication, total) = bake(&path, layout, doc)?;
    let cook_s = start.elapsed().as_secs_f64();
    let atlas = TerrainAtlas::open(&path)?;
    let catalog = atlas.index();
    assert_eq!(catalog.revision(), publication.revision);
    let mut far_rocks = 0;
    for row in 0..n {
        for rocks in atlas.distant_row(row)? {
            far_rocks += rocks.len();
        }
    }
    assert!(far_rocks > 0 && far_rocks <= usize::from(n).pow(2) * 16);
    let mut routes = Vec::new();
    for width in [4, 6] {
        if width > n {
            continue;
        }
        let mut trace = File::create(root.join(format!("travel-{size}-{width}.csv")))?;
        writeln!(
            trace,
            "x,z,published,source_bytes,resident_bytes,discarded,settle_ms"
        )?;
        routes.push(exercise(&path, width, &mut trace)?);
    }
    let summary = json!({"metres":size,"side":n,"sectors":n*n,"total_placements":total,"cook_s":cook_s,
        "distant":far_rocks,"written":publication.written,"bytes":publication.bytes,"revision":publication.revision,
        "objects":catalog.objects().count(),"overview_samples":layout.overview().sample_count(),
        "max_bed":catalog.pages().iter().map(|p|p.size).max(),"routes":routes});
    serde_json::to_writer_pretty(
        File::create(root.join(format!("atlas-{size}.json")))?,
        &summary,
    )?;
    println!("{summary}");
    Ok(())
}
