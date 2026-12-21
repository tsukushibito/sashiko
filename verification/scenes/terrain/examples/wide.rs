//! Two controls for a growing world. Scan real 50 cm samples a tile at a
//! time, then emit single-window GPU fixtures with a fixed mesh budget.
use sashiko::{
    asset::vt::{AtlasLayout, PageLayout},
    terrain::{GridSpec, TerrainSample},
};
use sashiko_world_cook::terrain::{
    Geology, Landform, RiverSettings, TerrainDocument, TerrainRecipe, TerrainSource,
};
use std::{error::Error, fs, path::PathBuf};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const CELLS: usize = 128;
const EDGE: usize = CELLS + 1;
const TILE_METRES: usize = CELLS / 2;

fn terrain(metres: usize) -> Result<TerrainRecipe> {
    Ok(TerrainRecipe {
        grid: GridSpec {
            origin: [-256; 2],
            spacing_mm: (metres * 1000 / 512) as u32,
            tile_cells: CELLS as u16,
            tiles: [4; 2],
        }
        .try_into()?,
        seed: 426781,
        source: TerrainSource::Generated {
            landform: Landform {
                geology: Geology::Granite,
                datum: 0.,
                grade: [0., -0.01],
                relief: 6.,
                wavelength: 80.,
                detail: 0.15,
                stamps: Vec::new(),
            },
        },
        erosion: Default::default(),
    })
}

// One extra sample outside each edge supplies the centred differences in
// geology::classify. No erosion, drainage, strokes or detail in this check.
fn scan(metres: usize) -> Result<usize> {
    let n = metres / TILE_METRES;
    let mut recipe = terrain(256)?;
    let reference = recipe.generate()?;
    let mut north = vec![[TerrainSample::soil(0.); EDGE]; n];
    let mut west = north[0];
    let mut compared = 0;
    for z in 0..n {
        for (x, row) in north.iter_mut().enumerate() {
            recipe.grid = GridSpec {
                origin: [x, z].map(|i| (i * CELLS) as i32 - metres as i32 - 1),
                spacing_mm: 500,
                tile_cells: (CELLS + 2) as u16,
                tiles: [1; 2],
            }
            .try_into()?;
            let tile = recipe.generate()?;
            // Inside the 256 m control the complete input to the local
            // classifier must match. Its outer boundary has no neighbours.
            let first = n / 2 - 2;
            let control = first..first + 4;
            if control.contains(&x) && control.contains(&z) {
                for j in 0..CELLS {
                    for i in 0..CELLS {
                        let at = [(x - first) * CELLS + i, (z - first) * CELLS + j];
                        if !at.contains(&0) && tile.vertex([i + 1, j + 1]) != reference.vertex(at) {
                            return Err(format!("central sample mismatch at {at:?}").into());
                        }
                    }
                }
            }
            for k in 0..EDGE {
                if x > 0 {
                    if west[k] != tile.vertex([1, k + 1]) {
                        return Err(format!("west seam at {x},{z} sample {k}").into());
                    }
                    compared += 1;
                }
                if z > 0 {
                    if row[k] != tile.vertex([k + 1, 1]) {
                        return Err(format!("north seam at {x},{z} sample {k}").into());
                    }
                    compared += 1;
                }
                west[k] = tile.vertex([EDGE, k + 1]);
                row[k] = tile.vertex([k + 1, EDGE]);
            }
        }
    }
    Ok(compared)
}

fn control(metres: usize) -> Result<TerrainDocument> {
    let mut doc = TerrainDocument::new(terrain(metres)?);
    // Rain and GI require drainage. Keep the same 128² catchment grid
    // without cutting channels through a different set of samples.
    doc.rivers = Some(RiverSettings {
        stride: 4,
        min_catchment_m2: None,
        width_m: doc.recipe.grid.spacing(),
        depth_m: 0.085,
        speed_m_s: 0.55,
    });
    doc.validate()?;
    Ok(doc)
}

fn main() -> Result<()> {
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("expected a new output directory")?,
    );
    fs::create_dir(&out)?;
    // Keep 50 cm spacing while exceeding the 24-slot input pool. Retain
    // the four-by-four mesh grouping; source tiles are independent of it.
    let mut dense = control(256)?;
    dense.recipe.grid = GridSpec {
        origin: [-384; 2],
        tile_cells: 192,
        ..dense.recipe.grid.spec()
    }
    .try_into()?;
    dense.validate()?;
    fs::write(out.join("384.json"), serde_json::to_vec_pretty(&dense)?)?;
    for metres in [256, 1024, 2048, 4096] {
        let doc = control(metres)?;
        let layout = PageLayout::new([(metres * 960 / 120) as u32; 2], 128, 4, 4)?;
        let seams = scan(metres)?;
        let cells = (2 * metres) as u64;
        println!(
            "{}",
            serde_json::json!({
                "metres": metres,
                "gpu_spacing_mm": doc.recipe.grid.spec().spacing_mm,
                "pages_per_axis": layout.tiles()[0],
                "root_mip": layout.root().mip,
                "page_payload_bytes": layout.bytes() * 512,
                "atlas_bytes": AtlasLayout::new(layout, 512)?.bytes(),
                "tiles_50cm": (metres / TILE_METRES).pow(2),
                "shared_samples_checked": seams,
                "faces_50cm": 2 * cells * cells,
                "weights_and_details_bytes_50cm": 2 * 4 * (4 * cells).pow(2),
                "min_chart_bytes_50cm": 16 * (cells + 1).pow(2),
            })
        );
        fs::write(
            out.join(format!("{metres}.json")),
            serde_json::to_vec_pretty(&doc)?,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_internal_edge_includes_both_endpoints() -> Result<()> {
        assert_eq!(scan(256)?, 2 * 4 * 3 * 129);
        Ok(())
    }

    #[test]
    fn controls_keep_cell_count_and_world_centre() -> Result<()> {
        for metres in [256, 1024, 2048, 4096] {
            let doc = control(metres)?;
            assert!(doc.rivers.is_some());
            let grid = doc.recipe.grid;
            let half = metres as f32 / 2.;
            assert_eq!(grid.dimensions(), [513; 2]);
            assert_eq!(grid.bounds(), [[-half; 2], [half; 2]]);
        }
        Ok(())
    }
}
