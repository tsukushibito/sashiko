//! Internal bridge for repository Python tasks. No global installation.
use anyhow::{Context, Result};
use sashiko_wgsl::{Profile, translate, validate};
use std::{fs, path::Path};

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [mode, input, output, rest @ ..] = args.as_slice() else {
        anyhow::bail!("expected mode, SPIR-V, WGSL")
    };
    let input = Path::new(input);
    let bytes = fs::read(input)?;
    let profile = match mode.to_str() {
        Some("validate") => {
            return validate(&bytes, &fs::read_to_string(output)?)
                .with_context(|| input.display().to_string());
        }
        Some("standard") => Profile::standard(
            input
                .file_stem()
                .and_then(|s| s.to_str())
                .context("bad input path")?,
        ),
        Some("ddgi") => Profile::Ddgi,
        _ => anyhow::bail!("unknown translation profile"),
    };
    let [validator, work] = rest else {
        anyhow::bail!("missing spirv-val and scratch directory")
    };
    let source = translate(&bytes, profile, Path::new(validator), Path::new(work))
        .with_context(|| input.display().to_string())?;
    fs::write(output, source)?;
    Ok(())
}
