use super::*;
use std::{error::Error, path::Path};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn load(s: PostProcessSettings) -> Result<PostProcessPrograms> {
    let format = ShaderFormat::SpirV;
    let p = PostProcessProfile::new(s, vec![])?;
    PostProcessPrograms::import(&p, format, |name| -> Result<_> {
        Ok(std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("standard-shaders/vulkan")
                .join(format!("{name}.spv")),
        )?)
    })
}

#[test]
#[ignore = "requires cargo xtask shaders cook"]
fn cooked_shader_independent_reservations_and_reload() -> Result<()> {
    let base = PostProcessSettings::default();
    let off = PostProcessPrograms::import(
        &PostProcessProfile::new(base, vec![])?,
        ShaderFormat::SpirV,
        |_| -> Result<Vec<u8>> { panic!("disabled effects requested a shader") },
    )?;
    assert_eq!(off.surface_count(), 0);
    assert!(!off.depth_required());
    let ao = PostProcessSettings { gtao: 0.7, ..base };
    let reflect = PostProcessSettings { ssr: 0.6, ..base };
    let a = load(ao)?;
    let b = load(reflect)?;
    assert_eq!(a.surface_count(), 2);
    assert_eq!(b.surface_count(), 3);
    assert!(!a.supports(&PostProcessProfile::new(reflect, vec![])?));
    assert!(!b.supports(&PostProcessProfile::new(ao, vec![])?));
    assert!(a.supports(&PostProcessProfile::new(base, vec![])?));
    for (program, dispatches) in [(&off, 0), (&a, 2), (&b, 5)] {
        let mut p = Preparation::new(std::num::NonZeroUsize::MIN);
        program.reserve(
            &mut p,
            PostProcessExtents {
                raster: [129, 65],
                resolved: [257, 129],
                output: [257, 129],
            },
        )?;
        assert_eq!(p.graph_requirements().compute_dispatches, dispatches);
    }
    Ok(())
}
