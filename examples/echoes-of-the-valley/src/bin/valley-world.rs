//! GPU-free project adapter used by prepare and the review CLI.
use echoes_of_the_valley::valley::world::{self, LIMITS};
use sashiko::{asset::world::Layers, authoring::world::Operation};
use serde_json::json;
use std::{error::Error, io, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let source = args.next().ok_or("expected source directory")?;
    let output = args.next().ok_or("expected new output directory")?;
    if args.next().is_some() {
        return Err("expected SOURCE OUTPUT and a JSON operation list on stdin".into());
    }
    let operations: Vec<Operation> = serde_json::from_reader(io::stdin().lock())?;
    let grid = world::grid();
    let base = Layers::source(&source, &grid, LIMITS)?;
    let layers = world::edit(&base, &operations)?;
    std::fs::create_dir(&output)?;
    let (text, binary) = (output.join("source"), output.join("world"));
    let revision = layers.clone().cook(&grid, LIMITS, &binary, Some(&text))?;
    let (loaded, layout) = world::open(&binary)?;
    if loaded != revision || Layers::source(&text, &grid, LIMITS)? != layers {
        return Err("world round trip mismatch".into());
    }
    let positions: Vec<_> = layout
        .items()
        .iter()
        .map(|&item| {
            let p = layout.position(item);
            [p.x(), p.y(), p.z()]
        })
        .collect();
    println!(
        "{}",
        json!({"revision":revision,"grid":grid,"samples":layers.terrain.len(),
                         "placements":layers.placements, "positions":positions})
    );
    Ok(())
}
