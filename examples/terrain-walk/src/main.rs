//! No source document, original textures or tools are needed to walk.
#[cfg(all(windows, feature = "native"))]
mod play;
#[cfg(test)]
mod tests;
use sashiko::landscape::{TerrainAsset, TerrainRuntime};
use sashiko::terrain::CameraSite;
use std::path::PathBuf;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn start_camera(args: &[String], sites: &[CameraSite]) -> Result<Option<CameraSite>> {
    let Some(position) = args.iter().position(|s| s == "--start-camera") else {
        return Ok(None);
    };
    let index = args
        .get(position + 1)
        .ok_or("missing zero-based index after --start-camera")?
        .parse::<usize>()?;
    let site = sites.get(index).ok_or("no such camera in the terrain")?;
    Ok(Some(*site))
}

fn main() -> Result<()> {
    let args = std::env::args().collect::<Vec<_>>();
    let value = |key: &str| args.windows(2).find(|a| a[0] == key).map(|a| a[1].as_str());
    let assets = value("--assets")
        .map(PathBuf::from)
        .unwrap_or(std::env::current_exe()?.with_file_name("assets"));
    let root = value("--terrain")
        .map(PathBuf::from)
        .unwrap_or_else(|| assets.join("terrain"));
    #[cfg(all(windows, feature = "native"))]
    if !args
        .iter()
        .any(|v| matches!(v.as_str(), "--check" | "--frames"))
    {
        use sashiko::window::{LoadingScreen, Startup, StartupOptions};
        let startup = Startup::begin(
            "Sashiko • Terrain Walk   |   WASD   Shift Run   Drag   R Rain   N Night",
            [1920, 1080],
            StartupOptions {
                intro: !args.iter().any(|v| v == "--no-splash"),
                sound: !args.iter().any(|v| v == "--mute"),
                skippable: true,
                loading: LoadingScreen {
                    title: "Terrain Walk",
                    background: 0x0d211e,
                    accent: 0xb5d8aa,
                },
            },
        )?;
        return startup.run(|| launch(args, root, assets, Some(&startup)));
    }
    launch(
        args,
        root,
        #[cfg(all(windows, feature = "native"))]
        assets,
        #[cfg(all(windows, feature = "native"))]
        None,
    )
}

fn launch(
    args: Vec<String>,
    root: PathBuf,
    #[cfg(all(windows, feature = "native"))] assets: PathBuf,
    #[cfg(all(windows, feature = "native"))] startup: Option<&sashiko::window::Startup>,
) -> Result<()> {
    #[cfg(all(windows, feature = "native"))]
    if let Some(s) = startup {
        s.stage("地形を読み込んでいます")?;
    }
    let asset = TerrainAsset::open(&root, 1_600_000)?;
    let ground = TerrainRuntime::new(&asset)?;
    let camera = start_camera(&args, &ground.scene.cameras)?;
    let xz = camera.map_or_else(
        || ground.scene.spawn(ground.detail.base().grid()),
        |c| [c.eye[0], c.eye[2]],
    );
    let feet = ground.feet(xz)?;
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
        if asset
            .vegetation
            .keys()
            .ne(sashiko::asset::terrain::plant_files(&asset.scene).iter())
        {
            return Err("incomplete vegetation catalog".into());
        }
        for (name, entry) in &asset.vegetation {
            let data = store.load(entry)?;
            if let Some(id) = name.strip_suffix(".tree")
                && let Some(bank) = asset.scene.woodland.get(id)
            {
                let tree = sashiko::vegetation::model::CookedTree::decode(&data)?;
                let maps = asset
                    .vegetation
                    .get(&format!("{bank}.foliage"))
                    .ok_or("missing forest materials")?;
                sashiko::vegetation::cooked::woodland::check(&tree, &store.load(maps)?)?;
                println!("{id} • {:.2} m, {bank} materials", tree.canopy.height());
            }
            if let Some(id) = name.strip_suffix(".bark") {
                let tree = asset
                    .vegetation
                    .get(&format!("{id}.tree"))
                    .ok_or("missing trunk for bark data")?;
                let detail = sashiko::vegetation::model::relief::TreeDetail::decode(
                    &data,
                    tree.hash.to_bytes(),
                )?;
                println!("{id} • {} bark clusters", detail.bark.meshlet_count());
            }
            if let Some(id) = name.strip_suffix(".grass") {
                let stand = sashiko::vegetation::grass::package::Prototype::read(&data)?;
                for (i, hash) in stand.images.iter().enumerate() {
                    let map = asset
                        .vegetation
                        .get(&format!("{id}.{i}.gmap"))
                        .ok_or("missing grass texture")?;
                    if map.hash.to_bytes() != *hash
                        || map.size != sashiko::vegetation::grass::package::MAP_BYTES as u64
                    {
                        return Err("mismatched grass texture".into());
                    }
                }
                println!(
                    "{} • {} m, thresholds {:?}",
                    name, stand.profile.side, stand.profile.ends
                );
            }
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
    return play::run(&assets, &root, &asset, ground, feet, camera, &args, startup);
    #[cfg(not(all(windows, feature = "native")))]
    Err("use --check or build for Windows with --features native".into())
}
