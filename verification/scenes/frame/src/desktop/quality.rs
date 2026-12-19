use super::support::present;
use super::*;
use crate::scene::ROUTES;
use sashiko_qa_core::Part;
use serde_json::json;

impl Stage {
    pub(super) fn observation(&self, n: u32) -> (Vec<Part>, serde_json::Value) {
        let parts = self
            .objects
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let object = if self.lab.is_some() {
                    super::outdoor::LABELS[i]
                } else if i == 0 {
                    "receiver"
                } else {
                    "panel"
                };
                Part {
                    token: i as u32 + 1,
                    object: object.into(),
                    source: if self.lab.is_some() {
                        "outdoor".into()
                    } else {
                        "quad".into()
                    },
                    part: object.into(),
                    lod: (i != 0 && self.scene == Scene::Lod).then(|| (i - 1) as u8),
                    coverage: o.transform.capture_coverage(),
                    casts_shadow: o.casts_shadow,
                    morph: None,
                }
            })
            .collect();
        let signal = self.scene.sample(n);

        let state = if let Some(lab) = &self.lab {
            lab.observation()
        } else {
            json!({"offset": signal.offset, "cut":signal.cut, "fine":signal.fine, "sun_x":signal.sun})
        };
        (parts, state)
    }
}

/// Quality capture uses both auxiliary AO planes. The normal reflection
/// recipe needs a third one, so measure its displayed result independently.
pub(super) fn rain_captures(
    output: &Path,
    assets: &Path,
    backend: RuntimeConfig,
    scene: Scene,
    options: &super::Options,
) -> Result<()> {
    std::fs::create_dir(output)?;
    let (mut host, mut renderer, mut stage) =
        super::open(assets, backend, scene, [1280, 720], false, options)?;
    let srgb = std::array::from_fn::<_, 256, _>(|i| {
        let x = i as f32 / 255.;
        let y = if x <= 0.0031308 {
            x * 12.92
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        };
        (255. * y).round() as u8
    });
    let frames = if options.rain_indirect {
        3 * super::outdoor::LIGHT_HOLD
    } else {
        super::outdoor::RAIN_FRAMES
    };
    for n in 1..=frames {
        stage.update(&mut renderer, n, false)?;
        let save = if options.rain_indirect {
            n.is_multiple_of(16)
        } else {
            matches!(
                n,
                17 | 33 | 65 | 66 | 90 | 113 | 135 | 161 | 173 | 205 | 225 | 241
            )
        };
        present(
            &mut host,
            &mut renderer,
            &mut stage,
            n,
            save.then_some(CapturePlane::DisplayColor),
            |_, capture| {
                let [w, h] = capture.extent;
                let file = std::fs::File::create(output.join(format!("{n:03}.png")))?;
                let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
                encoder.set_color(png::ColorType::Rgb);
                let rgb: Vec<_> = capture
                    .bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| p[..3].iter().map(|&x| srgb[x as usize]))
                    .collect();
                encoder.write_header()?.write_image_data(&rgb)?;
                Ok(())
            },
        )?;
        // Make the previous exposure measurement available at every step,
        // including those without PNG output. Timing runs never take this path.
        if !renderer.wait_idle(WAIT)? {
            return Err("display capture did not retire".into());
        }
    }
    stage.finish(renderer)
}

pub(super) fn run(root: &Path, assets: &Path, backend: RuntimeConfig) -> Result<()> {
    let run = sashiko_qa_core::run_spec(root).map_err(|e| e.to_string())?;
    if run.scenario.game != "frame-scene"
        || run.api != backend.shader_format().asset_directory()
        || run.technique.is_some()
        || run.occlusion.is_some()
        || run.material_lod.is_some()
    {
        return Err("expected the frame-scene default rendering settings and matching API".into());
    }
    let scene: Scene = run.scenario.route.parse()?;
    let mut backend = backend;
    if let RuntimeConfig::Vulkan(config) = &mut backend {
        config.window_ray_query = scene.probes();
    }
    let (host, renderer, stage) = super::open(
        assets,
        backend,
        scene,
        run.scenario.extent,
        true,
        &Default::default(),
    )?;

    let settings = json!({"tick_hz":60,"shadow_size":if stage.lab.is_some(){512}else{64}});
    super::support::serve(root, run, ROUTES, settings, host, renderer, stage)
}
