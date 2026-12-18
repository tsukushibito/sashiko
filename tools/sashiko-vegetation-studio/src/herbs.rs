use crate::{
    Result, export,
    raster::Panel,
    texture::{self, herb::HerbMaps},
};
use sashiko_vegetation_cook::Recipe;
use sashiko_vegetation_cook::{
    Vec3,
    cooked::{self, herb as catalog},
    herb::{self, HerbAsset, HerbDesign, HerbKind, build_asset, grow},
};
use std::{fs, path::Path};

pub fn generate(d: &HerbDesign, out: &Path, compare: bool) -> Result<()> {
    let asset = build_asset(&grow(d)?)?;
    let maps = HerbMaps::bake(&[&asset]);
    if compare {
        let path = out.join(format!("{}-{}.png", d.herb.name(), d.seed));
        sheet(&path, &asset, &maps)?;
    } else {
        export::herb_gltf(out, d, &asset, &maps)?;
    }
    println!(
        "{} seed {} height {:.3} m, triangles {:?}",
        d.herb.name(),
        d.seed,
        asset.height,
        asset.lods.each_ref().map(|m| m.indices.len() / 3)
    );
    Ok(())
}

fn sheet(path: &Path, a: &HerbAsset, maps: &HerbMaps) -> Result<()> {
    const SIDE: usize = 512;
    let mut pixels = vec![[227, 231, 221, 255]; 6 * SIDE * SIDE];
    for (i, m) in a.lods.iter().enumerate() {
        for (row, elevation) in [0.18f32, 0.88].into_iter().enumerate() {
            let mut frame = Panel {
                pixels: &mut pixels,
                depth: vec![f32::NEG_INFINITY; SIDE * SIDE],
                offset: row * SIDE * SIDE * 3 + i * SIDE,
                width: SIDE * 3,
                side: SIDE,
                shaded: true,
            };
            let front = Vec3::new(
                0.53 * elevation.cos(),
                elevation.sin(),
                0.848 * elevation.cos(),
            );
            let right = Vec3::Y.cross(front).normalize_or_zero();
            let up = front.cross(right);
            let center = Vec3::Y * (a.height * 0.5);
            let span = a.lods[0]
                .vertices
                .iter()
                .map(|v| (v.position - center).length())
                .fold(0f32, f32::max);
            for tri in m.indices.as_chunks::<3>().0 {
                let v = tri.map(|i| m.vertices[i as usize]);
                frame.draw(
                    v,
                    v.map(|v| {
                        let p = (v.position - center) * (0.46 * SIDE as f32 / span);
                        Vec3::new(256. + p.dot(right), 256. - p.dot(up), p.dot(front))
                    }),
                    &maps.color,
                );
            }
        }
    }
    texture::save_png(path, SIDE * 3, SIDE * 2, pixels.as_flattened())
}

/// Prepare all bounded variants before writing anything. A bad override must
/// not replace models in an otherwise usable valley.
pub struct Valley {
    catalog: catalog::Catalog,
    models: Vec<HerbAsset>,
}

impl Valley {
    pub fn prepare<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Result<Self> {
        let mut edits = [const { None }; HerbKind::ALL.len()];
        for path in paths {
            let crate::Document::Herb(d) = crate::document::read_file(path)? else {
                return Err(format!("expected an herb design in {}", path.display()).into());
            };
            let kind = d.herb;
            if edits[kind as usize].replace(d).is_some() {
                return Err(format!("duplicate herb design for {}", kind.name()).into());
            }
        }
        let mut prototypes = Vec::with_capacity(catalog::COUNT);
        let mut models = Vec::with_capacity(catalog::COUNT);
        for (kind, edit) in HerbKind::ALL.into_iter().zip(edits) {
            let mut d = match edit {
                Some(design) => design,
                None => kind.design()?,
            };
            d.patch = catalog::uses_patch(kind);
            for (variant, seed) in cooked::SEEDS.into_iter().enumerate() {
                d.seed = seed;
                let asset = build_asset(&grow(&d)?)?;
                prototypes.push(sashiko_vegetation_cook::herb::catalog_entry(
                    &asset, variant,
                )?);
                models.push(asset);
            }
        }
        let catalog = catalog::Catalog {
            version: herb::GENERATOR_VERSION,
            prototypes,
        };
        Ok(Self { catalog, models })
    }

    pub fn write(&self, out: &Path) -> Result<()> {
        for (entry, asset) in self.catalog.prototypes.iter().zip(&self.models) {
            for (i, mesh) in asset.lods.iter().chain(&asset.shadow).enumerate() {
                export::valley_mesh(&out.join(format!("{}-{i}.mesh", entry.key)), mesh, 1.)?;
            }
        }
        // One reference tuft per species is enough for the distant atlas.
        for (names, flowers) in [(catalog::UNDERSTORY, false), (catalog::WILDFLOWERS, true)] {
            let models = self
                .models
                .iter()
                .step_by(cooked::VARIANTS)
                .filter(|a| a.kind().is_flower() == flowers)
                .collect::<Vec<_>>();
            HerbMaps::bake(&models).save(out, names)?;
        }
        fs::write(
            out.join("herbs.json"),
            serde_json::to_vec_pretty(&self.catalog)?,
        )?;
        Ok(())
    }
}
