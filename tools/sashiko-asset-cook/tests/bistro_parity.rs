use sashiko_asset::{AssetId, Generation, ObjectStore};
#[path = "support/project.rs"]
mod project;

#[test]
fn cooked_material_preserves_bistro_maps_and_sampler_settings() -> project::Result {
    let fixture = project::Project::new()?;
    fixture.report()?;
    let dist = fixture.0.join("dist");
    let generation = Generation::open(&dist).unwrap();
    let id: AssetId = "00000000000000000000000000000005".parse().unwrap();
    let primitive = &generation.equipment(&id).unwrap().primitives[0];
    let store = ObjectStore::new(&dist);
    let bytes = store.load(&primitive.material).unwrap();
    let stock = sashiko_renderer::material::StandardProjection::new(bytes.material()?).unwrap();
    let slot = |i: Option<usize>| &primitive.images[i.unwrap()];
    // Source-level RGBA bytes from the comparison fixture, in UV row order.
    let color = store.load(slot(stock.slots.base_color)).unwrap();
    let normal = store.load(slot(stock.slots.normal)).unwrap();
    let color = color.image().unwrap();
    let normal = normal.image().unwrap();
    assert_eq!(color.format, sashiko_asset::ImageBlobFormat::Rgba8Srgb);
    assert_eq!(normal.format, sashiko_asset::ImageBlobFormat::Rgba8);
    assert_eq!(
        color.pixels[..16],
        [
            255, 0, 0, 0, 0, 255, 0, 255, 0, 0, 255, 255, 128, 128, 128, 255
        ]
    );
    assert_eq!(
        normal.pixels[..16],
        [
            255, 128, 128, 255, 128, 255, 128, 255, 128, 128, 255, 255, 128, 128, 255, 255
        ]
    );
    assert_eq!(slot(stock.slots.base_color), slot(stock.slots.emissive));
    let factors = stock.params.factors;
    assert_eq!(
        factors.alpha_mode,
        sashiko_renderer::material::AlphaMode::Mask
    );
    assert_eq!(factors.alpha_cutoff, 0.5);
    assert!(factors.double_sided);
    assert_eq!(factors.emissive_nits, [1.0; 3]);
    assert_ne!(
        stock.params.samplers.base_color,
        stock.params.samplers.emissive
    );
    Ok(())
}
