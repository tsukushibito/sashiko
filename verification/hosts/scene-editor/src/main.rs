use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        let [op, catalog, model, clip, sample, rate] = args.as_slice() else {
            return Err("expected clip CATALOG MODEL CLIP SAMPLE RATE".into());
        };
        if op != "clip" {
            return Err(format!("unknown command {op}").into());
        }
        let mesh = sashiko::authoring::clip_pose(
            catalog.as_ref(),
            model,
            clip,
            sample.parse()?,
            rate.parse()?,
        )?;
        return Ok(serde_json::to_writer(std::io::stdout().lock(), &mesh)?);
    }
    #[derive(serde::Deserialize)]
    struct Bench {
        half_extent: [f32; 2],
    }
    let mut types = sashiko::scene::Registry::<()>::default();
    types.register("Bench", &["half_extent"], |bench: &Bench| {
        if bench.half_extent.iter().all(|x| x.is_finite() && *x > 0.) {
            Ok(())
        } else {
            Err("bench extents must be positive".into())
        }
    })?;
    sashiko::authoring::serve_once(&types, |_| Ok(()))
}
