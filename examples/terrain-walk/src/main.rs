//! No source document, original textures or tools are needed to walk.
#[cfg(all(windows, feature = "native"))]
mod play;
use sashiko::landscape::{TerrainAsset, TerrainRuntime};
use std::path::PathBuf;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> Result<()> {
    let args = std::env::args().collect::<Vec<_>>();
    let value = |key: &str| args.windows(2).find(|a| a[0] == key).map(|a| a[1].as_str());
    let assets = value("--assets")
        .map(PathBuf::from)
        .unwrap_or(std::env::current_exe()?.with_file_name("assets"));
    let root = value("--terrain")
        .map(PathBuf::from)
        .unwrap_or_else(|| assets.join("terrain"));
    let asset = TerrainAsset::open(&root, 1_600_000)?;
    let ground = TerrainRuntime::new(&asset)?;
    let [a, b] = ground.detail.base().grid().bounds();
    let feet = ground.feet([(a[0] + b[0]) * 0.5 - 4.5, (a[1] + b[1]) * 0.5])?;
    println!(
        "terrain {} at {:?}, {} pools",
        asset.revision,
        feet,
        ground.pools.pools().len()
    );
    if args.iter().any(|v| v == "--check") {
        let store = sashiko::asset::ObjectStore::new(&root);
        for map in asset.maps.values() {
            store.load(map)?;
        }
        let mut water = ground.water(asset.document.to_bytes(), 30)?;
        for _ in 0..120 {
            water.step(sashiko::environment::water::RainFlux {
                rain_mm_h: 90.,
                evaporation_mm_h: 0.,
            })?;
        }
        println!(
            "ponds filled {}",
            water
                .ponds()
                .iter()
                .zip(ground.pools.pools())
                .filter(|(p, b)| p.level_m > b.bottom)
                .count()
        );
        return Ok(());
    }
    #[cfg(all(windows, feature = "native"))]
    return play::run(&assets, &root, &asset, ground, feet, &args);
    #[cfg(not(all(windows, feature = "native")))]
    Err("use --check or build for Windows with --features native".into())
}
