use crate::{control::Map, still};
use sashiko_renderer::{PipelineResult, core::runtime::RuntimeConfig};
use sashiko_renderer_watercolor::{WatercolorSettings, WatercolorView};
use std::path::PathBuf;

pub const USAGE: &str = r#"Watercolor Lab
  watercolor-lab <vulkan|d3d12> --capture FILE.png [--compare] [options]
  watercolor-lab <vulkan|d3d12> --window [--snapshots DIR] [options]
  watercolor-lab <vulkan|d3d12> --sequence DIR [--tour] [options]
  watercolor-lab <vulkan|d3d12> --measure FRAMES [--warmup FRAMES] [--samples FILE.csv] [options]
  watercolor-lab --write-control FILE.png
  --size WIDTHxHEIGHT    Render extent or initial window size (1920x1080)
  --time SECONDS         Pose time, initially zero
  --orbit YAW,TILT,R     Initial camera in radians and world units
  --control FILE.png     Linear RGBA8 petal map (default is the built-in study)
  --neutral              Use only material controls
  --no-fxaa              Disable output antialiasing for pixel probes
  --view NAME            painting, wash, controls, depth, bleed, edges, paper, shadows
  --set NAME=GAIN        Repeatable 0..2 effect gain
                         shadows, dilution, cangiante, turbulence, tremor,
                         bleeding, edge, distortion, granulation, roughness
  --sequence DIR         Save a four-second loop as 240 PNGs. --tour moves the camera
  --pbr                  Start in PBR (requires pbr-compare)
  --compare              Also save FILE-pbr.png with the same pose and camera
  --window               Drag to orbit, wheel to zoom, Space pauses, Tab switches,
                         arrows select/adjust an effect, Enter toggles it, D cycles
                         diagnostics, R resets, S saves to --snapshots, Esc closes"#;

pub const VIEWS: [(&str, WatercolorView); 8] = [
    ("painting", WatercolorView::Painting),
    ("wash", WatercolorView::Wash),
    ("controls", WatercolorView::Controls),
    ("depth", WatercolorView::Depth),
    ("bleed", WatercolorView::Bleed),
    ("edges", WatercolorView::Edges),
    ("paper", WatercolorView::Paper),
    ("shadows", WatercolorView::Shadows),
];

pub const EFFECTS: [&str; 10] = [
    "shadows",
    "dilution",
    "cangiante",
    "turbulence",
    "tremor",
    "bleeding",
    "edge",
    "distortion",
    "granulation",
    "roughness",
];
pub fn gain(settings: &mut WatercolorSettings, index: usize) -> &mut f32 {
    [
        &mut settings.shadows,
        &mut settings.dilution,
        &mut settings.cangiante,
        &mut settings.turbulence,
        &mut settings.tremor,
        &mut settings.bleeding,
        &mut settings.edge_darkening,
        &mut settings.distortion,
        &mut settings.granulation,
        &mut settings.roughness,
    ]
    .into_iter()
    .nth(index)
    .expect("effect index")
}

#[derive(Clone, Copy)]
pub struct State {
    pub orbit: [f32; 3],
    pub time: f32,
    pub settings: WatercolorSettings,
    pub pbr: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            orbit: still::ORBIT,
            time: 0.,
            settings: WatercolorSettings::default(),
            pbr: false,
        }
    }
}

pub struct Options {
    pub api: RuntimeConfig,
    pub size: [u32; 2],
    pub map: Option<Map>,
    pub state: State,
    pub compare: bool,
    pub mode: Mode,
    pub warmup: usize,
    pub samples: Option<PathBuf>,
    pub snapshots: Option<PathBuf>,
    pub smoke: bool,
    pub tour: bool,
    pub fxaa: bool,
}

pub enum Mode {
    Capture(PathBuf),
    Measure(usize),
    Sequence(PathBuf),
    Window,
}

fn frames(s: &str) -> PipelineResult<usize> {
    let n = s.parse::<usize>()?;
    if !(1..=1_000_000).contains(&n) {
        return Err("frame count must be in 1..=1000000".into());
    }
    Ok(n)
}

impl Options {
    pub fn parse(backend: &str, mut args: impl Iterator<Item = String>) -> PipelineResult<Self> {
        let api = match backend {
            #[cfg(feature = "vulkan")]
            "vulkan" => RuntimeConfig::Vulkan(Default::default()),
            #[cfg(all(windows, feature = "d3d12"))]
            "d3d12" => RuntimeConfig::D3D12(Default::default()),
            _ => return Err("select vulkan or d3d12 and enable its Cargo feature".into()),
        };
        let mut mode = None;
        let mut state = State::default();
        let mut size = [1920, 1080];
        let mut map = None;
        let mut neutral = false;
        let mut compare = false;
        let mut warmup = 120;
        let mut samples = None;
        let mut snapshots = None;
        let mut smoke = false;
        let mut tour = false;
        let mut fxaa = true;
        while let Some(flag) = args.next() {
            let mut value = || {
                args.next()
                    .ok_or_else(|| format!("missing value after {flag}"))
            };
            match flag.as_str() {
                "--size" => {
                    let s = value()?;
                    let (w, h) = s.split_once('x').ok_or("use --size WIDTHxHEIGHT")?;
                    size = [w.parse()?, h.parse()?];
                    if size.iter().any(|n| !(1..=8192).contains(n)) {
                        return Err("dimensions must be in 1..=8192".into());
                    }
                }
                "--time" => {
                    state.time = value()?.parse()?;
                    if !state.time.is_finite() {
                        return Err("time must be finite".into());
                    }
                    state.time = state.time.rem_euclid(4.);
                }
                "--orbit" => {
                    let s = value()?;
                    let mut words = s.split(',');
                    for v in &mut state.orbit {
                        *v = words.next().ok_or("use --orbit YAW,TILT,R")?.parse()?;
                    }
                    if words.next().is_some()
                        || !state.orbit[0].is_finite()
                        || !(-1.4..=1.4).contains(&state.orbit[1])
                        || !(2.0..=17.0).contains(&state.orbit[2])
                    {
                        return Err("use a finite yaw, tilt -1.4..1.4 and radius 2..17".into());
                    }
                }
                "--control" => map = Some(PathBuf::from(value()?)),
                "--neutral" => neutral = true,
                "--compare" => compare = true,
                "--pbr" => state.pbr = true,
                "--warmup" => warmup = frames(&value()?)?,
                "--samples" => samples = Some(PathBuf::from(value()?)),
                "--snapshots" => snapshots = Some(PathBuf::from(value()?)),
                "--smoke" => smoke = true,
                "--tour" => tour = true,
                "--no-fxaa" => fxaa = false,
                "--view" => {
                    let v = value()?;
                    state.settings.view = VIEWS
                        .into_iter()
                        .find(|pair| pair.0 == v)
                        .ok_or("unknown diagnostic")?
                        .1;
                }
                "--set" => {
                    let s = value()?;
                    let (name, amount) = s.split_once('=').ok_or("use --set NAME=GAIN")?;
                    let index = EFFECTS
                        .iter()
                        .position(|&n| n == name)
                        .ok_or("unknown effect")?;
                    let amount = amount.parse::<f32>()?;
                    if !(0.0..=2.0).contains(&amount) {
                        return Err("effect gain must be in 0..=2".into());
                    }
                    *gain(&mut state.settings, index) = amount;
                }
                "--capture" | "--measure" | "--window" | "--sequence" => {
                    if mode.is_some() {
                        return Err("select only one output mode".into());
                    }
                    mode = Some(match flag.as_str() {
                        "--capture" => Mode::Capture(PathBuf::from(value()?)),
                        "--sequence" => Mode::Sequence(PathBuf::from(value()?)),
                        "--measure" => Mode::Measure(frames(&value()?)?),
                        _ => Mode::Window,
                    });
                }
                _ => return Err(format!("unknown option: {flag}").into()),
            }
        }
        let mode = mode.ok_or("choose --capture, --window, --sequence or --measure")?;
        if (state.pbr || compare) && !cfg!(feature = "pbr-compare") {
            return Err("build with pbr-compare to select PBR".into());
        }
        if compare && (state.pbr || !matches!(mode, Mode::Capture(_))) {
            return Err("--compare requires a watercolor capture".into());
        }
        if (snapshots.is_some() || smoke) && !matches!(mode, Mode::Window) {
            return Err("--snapshots and --smoke require --window".into());
        }
        if tour && !matches!(mode, Mode::Sequence(_)) {
            return Err("--tour requires --sequence".into());
        }
        if samples.is_some() && !matches!(mode, Mode::Measure(_)) {
            return Err("--samples requires --measure".into());
        }
        let map = match (neutral, map) {
            (true, Some(_)) => return Err("choose --neutral or --control".into()),
            (true, None) => None,
            (false, Some(path)) => Some(Map::read(&path)?),
            (false, None) => Some(Map::petals()),
        };
        Ok(Self {
            api,
            size,
            map,
            state,
            compare,
            mode,
            warmup,
            samples,
            snapshots,
            smoke,
            tour,
            fxaa,
        })
    }
}
