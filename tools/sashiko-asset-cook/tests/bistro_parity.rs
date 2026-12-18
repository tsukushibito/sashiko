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
    let t = bytes.material()?;
    let [sashiko_material::Operation::Surface(surface)] = t.operations() else {
        panic!("expected one substrate")
    };
    let base = surface.base_color.sample.unwrap().0;
    let normal = surface.normal.unwrap().map;
    let emission = surface.emission_nits.sample.unwrap().0;
    let slot = |i: usize| &primitive.images[i];
    // Source-level RGBA bytes from the comparison fixture, in UV row order.
    let color = store.load(slot(base)).unwrap();
    let normal = store.load(slot(normal)).unwrap();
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
    assert_eq!(slot(base), slot(emission));
    let coverage = t.coverage();
    assert_eq!(coverage.mode, sashiko_material::AlphaMode::Mask);
    let factor = |v: sashiko_material::Value, c: usize| -> f32 {
        match v.factor {
            sashiko_material::ValueRef::Uniform(i) => t.defaults()[i + c],
            sashiko_material::ValueRef::Literal(value) => value[c],
        }
    };
    assert_eq!(factor(coverage.cutoff, 0), 0.5);
    assert!(coverage.double_sided);
    assert_eq!(
        std::array::from_fn(|c| factor(surface.emission_nits, c)),
        [1.; 3]
    );
    assert_ne!(
        t.maps()[base].texture.sampler,
        t.maps()[emission].texture.sampler
    );
    Ok(())
}
