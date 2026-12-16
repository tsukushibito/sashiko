//! Capture, replay and fixed-workload measurement options.
use super::{Shot, Variant, capture};
use sashiko_renderer::{
    PipelineResult,
    core::runtime::RuntimeConfig,
    pbr::{LocalLight, PointLight},
    techniques::Technique,
};
use std::path::PathBuf;

pub(super) enum Mode {
    Batch,
    Preview,
    Replay(Shot),
    Benchmark,
}

const USAGE: &str = "character-rendering-lab --assets DIR --output DIR
    [--api vulkan|d3d12] [--technique forward|forward-plus|deferred]
    [--width 1920] [--shot PREFIX] [--variant pbr|skin|extended]
    [--lamp] [--no-shadows] [--mask]
    [--preview | --bench [--warmup 120] [--frames 600] [--repeats 3]]
character-rendering-lab --assets DIR --output DIR --replay FILE.json";

pub(super) struct Options {
    pub package: PathBuf,
    pub output: PathBuf,
    pub technique: Technique,
    pub api: String,
    pub filter: String,
    pub variant: Variant,
    pub extent: [u32; 2],
    pub mode: Mode,
    pub frames: usize,
    pub warmup: usize,
    pub repeats: usize,
    pub lights: Vec<LocalLight>,
    pub shadows: bool,
    pub blended: bool,
}

impl Options {
    fn light() -> PipelineResult<LocalLight> {
        Ok(LocalLight::Point(PointLight::from_candela(
            [-0.16, 0.14, 0.22],
            0.62,
            [0.76, 0.88, 1.0],
            0.08,
        )?))
    }

    pub fn benchmark(&self) -> bool {
        matches!(self.mode, Mode::Benchmark)
    }

    pub fn technique_name(&self) -> &'static str {
        match self.technique {
            Technique::Forward => "forward",
            Technique::ForwardPlus => "forward-plus",
            Technique::Deferred => "deferred",
        }
    }

    fn technique_from(name: &str) -> PipelineResult<Technique> {
        Ok(match name {
            "forward" => Technique::Forward,
            "forward-plus" => Technique::ForwardPlus,
            "deferred" => Technique::Deferred,
            _ => return Err("expected forward, forward-plus or deferred".into()),
        })
    }

    fn size(width: u32) -> PipelineResult<[u32; 2]> {
        if !(160..=3840).contains(&width) || !width.is_multiple_of(16) {
            return Err("expected width 160..3840 divisible by 16".into());
        }
        Ok([width, width * 9 / 16])
    }

    pub fn parse() -> PipelineResult<Option<Self>> {
        let mut args = std::env::args().skip(1).peekable();
        if args.peek().is_some_and(|s| s == "--help" || s == "-h") {
            println!("{USAGE}");
            return Ok(None);
        }
        Self::parse_from(args).map(Some)
    }

    fn parse_from(mut values: impl Iterator<Item = String>) -> PipelineResult<Self> {
        let mut assets = None;
        let mut output = None;
        let mut technique = Technique::Forward;
        let mut api = String::from("vulkan");
        let mut filter = String::new();
        let mut extent = [1920, 1080];
        let mut preview = false;
        let mut replay = None;
        let mut custom = false;
        let mut bench = false;
        let mut frames = 600;
        let mut warmup = 120;
        let mut repeats = 3;
        let mut shadows = true;
        let mut blended = true;
        let mut lights = Vec::new();
        let mut variant = Variant::Extended;
        while let Some(key) = values.next() {
            custom |= !matches!(key.as_str(), "--assets" | "--output" | "--replay");
            match key.as_str() {
                "--preview" => {
                    preview = true;
                    continue;
                }
                "--bench" => {
                    bench = true;
                    continue;
                }
                "--no-shadows" => {
                    shadows = false;
                    continue;
                }
                "--mask" => {
                    blended = false;
                    continue;
                }
                "--lamp" => {
                    if !lights.is_empty() {
                        return Err("only one studio lamp is available".into());
                    }
                    lights.push(Self::light()?);
                    continue;
                }
                _ => {}
            }
            let value = values.next().ok_or("expected flag value")?;
            match key.as_str() {
                "--assets" => assets = Some(PathBuf::from(value)),
                "--replay" => replay = Some(PathBuf::from(value)),
                "--frames" => frames = value.parse()?,
                "--warmup" => warmup = value.parse()?,
                "--repeats" => repeats = value.parse()?,
                "--output" => output = Some(PathBuf::from(value)),
                "--technique" => technique = Self::technique_from(&value)?,
                "--api" => api = value,
                "--variant" => {
                    variant = match value.as_str() {
                        "pbr" => Variant::Pbr,
                        "skin" => Variant::Skin,
                        "extended" => Variant::Extended,
                        _ => return Err("expected pbr, skin or extended".into()),
                    }
                }
                "--shot" => filter = value,
                "--width" => extent = Self::size(value.parse()?)?,
                _ => return Err(format!("unknown option: {key}").into()),
            }
        }
        if (preview && bench)
            || !(1..=100000).contains(&frames)
            || !(1..=100).contains(&repeats)
            || warmup > 100000
        {
            return Err("invalid measurement parameters or conflicting modes".into());
        }
        let mode = if let Some(path) = replay {
            if custom {
                return Err("use --replay with --assets and --output only".into());
            }
            let capture: capture::Recipe = serde_json::from_reader(std::fs::File::open(path)?)?;
            api = capture.api;
            technique = Self::technique_from(&capture.technique)?;
            extent = Self::size(capture.extent[0])?;
            if extent != capture.extent {
                return Err("unsupported aspect ratio".into());
            }
            shadows = capture.shadows;
            if capture.lamp {
                lights.push(Self::light()?);
            }
            Mode::Replay(capture.shot)
        } else if bench {
            Mode::Benchmark
        } else if preview {
            Mode::Preview
        } else {
            Mode::Batch
        };
        Ok(Self {
            package: assets.ok_or("--assets required")?,
            mode,
            frames,
            warmup,
            repeats,
            lights,
            shadows,
            blended,
            output: output.ok_or("--output required")?,
            technique,
            api,
            filter,
            variant,
            extent,
        })
    }

    pub fn backend(&self) -> PipelineResult<RuntimeConfig> {
        let strict = cfg!(feature = "development-validation");
        match self.api.as_str() {
            "vulkan" => {
                use sashiko_renderer::core::{runtime::VulkanConfig, vulkan::ValidationMode};
                Ok(RuntimeConfig::Vulkan(VulkanConfig {
                    validation: if strict {
                        ValidationMode::Required
                    } else {
                        ValidationMode::Disabled
                    },
                    ..Default::default()
                }))
            }
            #[cfg(all(windows, feature = "d3d12"))]
            "d3d12" => {
                use sashiko_renderer::core::{d3d12::D3D12ValidationMode, runtime::D3D12Config};
                Ok(RuntimeConfig::D3D12(D3D12Config {
                    validation: if strict {
                        D3D12ValidationMode::Required
                    } else {
                        D3D12ValidationMode::Disabled
                    },
                    ..Default::default()
                }))
            }
            _ => Err("select an enabled backend (vulkan or d3d12)".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(args: &str) -> PipelineResult<Options> {
        let required = "--assets inputs --output captures";
        Options::parse_from(
            required
                .split_whitespace()
                .chain(args.split_whitespace())
                .map(String::from),
        )
    }

    #[test]
    fn accepts_explicit_captures_and_rejects_conflicting_modes() -> PipelineResult<()> {
        let opts = parse("--width 960 --shot ira-eye --mask --lamp --variant skin")?;
        assert_eq!(opts.extent, [960, 540]);
        assert!(!opts.blended);
        assert_eq!(opts.variant, Variant::Skin);
        assert_eq!(opts.lights.len(), 1);
        assert!(parse("--bench")?.benchmark());
        for invalid in [
            "--width 167",
            "--bench --preview",
            "--frames 0",
            "--lamp --lamp",
            "--variant missing",
            "--replay example.json --bench",
        ] {
            assert!(parse(invalid).is_err(), "{invalid}");
        }
        Ok(())
    }
}
