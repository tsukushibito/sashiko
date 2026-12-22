//! Check a published play window independently of the graphics driver.
use sashiko::{
    landscape::{CollisionStream, TerrainAtlas, TerrainRuntime},
    math::Vec3,
    terrain::TerrainSnapshot,
};
use sashiko_world_cook::terrain::TerrainDocument;
use serde_json::json;
use std::{
    error::Error,
    fs::File,
    path::PathBuf,
    time::{Duration, Instant},
};

type Check<T> = Result<T, Box<dyn Error>>;

fn settle(ground: &mut TerrainRuntime, reader: &mut CollisionStream, xz: [f32; 2]) -> Check<()> {
    let start = Instant::now();
    loop {
        reader.advance(ground, xz)?;
        if reader.stats().complete {
            return Ok(());
        }
        if reader.stats().reads.failed != 0 || start.elapsed() > Duration::from_secs(60) {
            return Err("local collision neighbourhood did not settle".into());
        }
        std::thread::yield_now();
    }
}

fn main() -> Check<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let source: TerrainDocument =
        serde_json::from_reader(File::open(args.next().ok_or("source")?)?)?;
    let atlas = TerrainAtlas::open(&args.next().ok_or("atlas")?)?;
    let layout = atlas.index().layout();
    let mut ground = TerrainRuntime::from_atlas(atlas.clone(), &source.scene, &source.palette)?;
    let start = [16.5, -40.];
    let eye = Vec3::new(start[0], 0., start[1]);
    assert!(!ground.collision_ready(eye, 1.));
    let mut old = ground.open_collision(start)?;
    let mut reader = ground.open_collision(start)?;
    assert!(old.advance(&mut ground, start).is_err());
    drop(old);
    assert!(ground.collision_ready(eye, 2.));
    let before = ground.feet(start)?;
    let [lo, hi] = layout.grid().bounds();
    let a = lo.map(|v| v + 12.);
    let b = hi.map(|v| v - 12.);
    settle(&mut ground, &mut reader, a)?;
    let prior = ground.feet(a)?;
    reader.advance(&mut ground, b)?;
    assert!(!ground.collision_ready(prior, 1.));
    assert_eq!(ground.walk(prior, Vec3::Z * 0.1), prior);
    let mut samples = 0;
    let mut rock_hits = 0;
    let mut peak_bytes = 0;
    for xz in [
        a,
        b,
        [-0.001, 0.],
        [0., 0.],
        [0.001, 0.],
        [64., -64.],
        start,
    ] {
        settle(&mut ground, &mut reader, xz)?;
        assert!(ground.collision_ready(Vec3::new(xz[0], 0., xz[1]), 2.));
        let id = layout.sector(xz).unwrap();
        let tile = atlas.read(id)?;
        let grid = layout.window(id, [1; 2])?;
        let bed = TerrainSnapshot::from_tiles(grid, 1, vec![tile.tile().clone()])?;
        let [min, _] = grid.bounds();
        for i in 0..16 {
            for j in 0..16 {
                let p = [min[0] + 4. * i as f32 + 0.27, min[1] + 4. * j as f32 + 0.33];
                let y = bed.height(p).unwrap();
                assert_eq!(ground.bed_height(p), Some(y));
                let contact = ground
                    .ray(Vec3::new(p[0], y + 96., p[1]), -Vec3::Y * 99.)
                    .ok_or("missing collider")?;
                assert!(contact.y() >= y - 0.001);
                if contact.y() > y + 0.002 {
                    rock_hits += 1;
                }
                samples += 1;
            }
        }
        peak_bytes = peak_bytes.max(reader.stats().resident_bytes);
    }
    assert!(rock_hits > 0);
    assert!((ground.feet(start)? - before).length() < 0.001);
    let mut shelf = None;
    if layout.side() == 4 {
        let y = ground.bed_height(start).unwrap();
        let lower = Vec3::new(start[0], y + 1.49, start[1]);
        let bottom = ground.feet_below(lower, 3.).ok_or("lower path")?;
        let roof = ground.ray(lower, Vec3::Y * 12.).ok_or("ceiling")?;
        let top = ground.feet(start)?;
        let upper = top + Vec3::Y * 1.5;
        let up = ground.camera_position(lower, upper, 0.12);
        let down = ground.camera_position(upper, lower, 0.12);
        assert!(ground.sheltered(lower));
        assert!((bottom.y() - y).abs() < 0.03 && roof.y() > y + 1.9 && top.y() > roof.y() + 1.);
        assert!(up.y() < roof.y() - 0.1 && down.y() > top.y() + 0.09);
        for from in [bottom, top] {
            let mut feet = from;
            for _ in 0..20 {
                feet = ground.walk(feet, Vec3::Z * 0.04);
            }
            assert!(feet.z() - from.z() > 0.5);
        }
        shelf =
            Some(json!({"ground":y,"ceiling":roof.y(),"top":top.y(),"camera":[up.y(),down.y()]}));
    }
    let stats = reader.stats().reads;
    let report = json!({"samples":samples,"rock_hits":rock_hits,"shelf":shelf,"bytes_read":stats.bytes,
        "max_resident_sectors_bytes":peak_bytes,"discarded":stats.discarded,"failed":stats.failed,
        "published":stats.published,"metres":layout.side()*64});
    serde_json::to_writer_pretty(File::create(args.next().ok_or("report")?)?, &report)?;
    println!("{report}");
    Ok(())
}
