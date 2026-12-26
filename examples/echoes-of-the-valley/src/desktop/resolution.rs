//! Optional budget for the GPU interval of a submitted scene graph.
//! Completions arrive asynchronously. Never use presentation or CPU time
//! to infer the cost of rendering pixels.
use super::{Result, shadows::ShadowOptions};
use sashiko_renderer_pbr::passes::froxel::{FroxelQuality, FroxelSettings, MAX_FOG_VOLUMES};
use sashiko_renderer_pbr::{
    RenderScale, WindowRenderer, core::profiling::GpuTiming, passes::temporal::TemporalQuality,
};

pub(super) fn froxel_quality(name: &str) -> Result<Option<FroxelQuality>> {
    Ok(match name {
        "off" => None,
        "performance" => Some(FroxelQuality::Performance),
        "balanced" => Some(FroxelQuality::Balanced),
        "high" => Some(FroxelQuality::High),
        _ => return Err("--froxel expects off, performance, balanced or high".into()),
    })
}

pub(super) fn parse_froxel(args: &[std::ffi::OsString]) -> Result<Option<FroxelSettings>> {
    let index = |s: &str| args.iter().position(|v| v == s);
    let arg = |i: usize| args.get(i + 1).and_then(|v| v.to_str());
    let history = index("--froxel-no-history").is_none();
    let pages = index("--froxel-pages");
    let value = match index("--froxel") {
        Some(i) => arg(i).ok_or("--froxel expects a preset")?,
        // Keep the pass opt-in for review, surface diagnostics and the
        // separate forest streaming benchmark.
        None if index("--review-session").is_some()
            || index("--ddgi-view").is_some()
            || super::is_forest_trial(index("--world").and_then(arg)) =>
        {
            "off"
        }
        None => "balanced",
    };
    let Some(quality) = froxel_quality(value)? else {
        if !history || pages.is_some() {
            return Err("enable --froxel to set its history or page budget".into());
        }
        return Ok(None);
    };
    let mut fog = FroxelSettings::new(quality).with_history(history);
    if let Some(i) = pages {
        let budget = arg(i)
            .and_then(|v| v.parse().ok())
            .ok_or("--froxel-pages expects a page count")?;
        fog = fog.with_capacity(MAX_FOG_VOLUMES, budget)?;
    }
    Ok(Some(fog))
}

pub(super) fn virtual_lod_bias(args: &[std::ffi::OsString]) -> Result<Option<i8>> {
    let enabled = args.iter().any(|a| a == "--vsm");
    let bias = args.iter().position(|a| a == "--vsm-lod-bias");
    match (enabled, bias) {
        (false, None) => Ok(None),
        (false, Some(_)) => Err("--vsm-lod-bias requires --vsm".into()),
        (true, None) => Ok(Some(0)),
        (true, Some(i)) => Ok(Some(
            args.get(i + 1)
                .and_then(|s| s.to_str()?.parse::<i8>().ok())
                .filter(|v| (-7..=7).contains(v))
                .ok_or("--vsm-lod-bias expects -7..7")?,
        )),
    }
}

#[derive(Default)]
pub(super) struct Settings {
    pub forest_tour: bool,
    pub material_lod: sashiko_renderer_pbr::model::MaterialLodMode,
    pub ddgi: super::scene::Lighting,
    pub ddgi_view: Option<sashiko_renderer_pbr::pbr::DdgiView>,
    pub scale: RenderScale,
    pub budget: Option<Budget>,
    pub quality: Option<TemporalQuality>,
    pub supersampled: bool,
    pub fxaa: bool,
    pub froxel: Option<FroxelSettings>,
    pub virtual_lod_bias: Option<i8>,
    pub shadows: ShadowOptions,
}

impl Settings {
    pub fn parse(args: &[std::ffi::OsString]) -> Result<Self> {
        let has = |s: &str| args.iter().any(|a| a == s);
        let arg = |s: &str| args.windows(2).find(|a| a[0] == s).map(|a| &a[1]);
        let render_scale = if has("--render-scale") {
            let percent = arg("--render-scale")
                .and_then(|v| v.to_str()?.parse::<u8>().ok())
                .ok_or("--render-scale expects 50..100")?;
            RenderScale::percent(percent)?
        } else {
            RenderScale::default()
        };
        let quality = if has("--temporal-quality") {
            Some(match arg("--temporal-quality").and_then(|v| v.to_str()) {
                Some("performance") => TemporalQuality::Performance,
                Some("balanced") => TemporalQuality::Balanced,
                Some("high") => TemporalQuality::High,
                _ => return Err("--temporal-quality expects performance, balanced or high".into()),
            })
        } else {
            None
        };
        let budget = if has("--target-gpu-ms") {
            let ms = arg("--target-gpu-ms")
                .and_then(|v| v.to_str()?.parse::<f64>().ok())
                .ok_or("--target-gpu-ms expects milliseconds")?;
            Some(Budget::new(ms, render_scale)?)
        } else {
            None
        };
        let supersampled = has("--supersampled-history");
        let fxaa = has("--fxaa");
        if fxaa && (quality.is_some() || supersampled) {
            return Err(
                "--fxaa conflicts with --temporal-quality and --supersampled-history".into(),
            );
        }
        let ddgi_view = if has("--ddgi-view") {
            use sashiko_renderer_pbr::pbr::DdgiView;
            if !has("--forest-tour") || has("--no-ddgi") {
                return Err("--ddgi-view requires --forest-tour with DDGI enabled".into());
            }
            Some(match arg("--ddgi-view").and_then(|s| s.to_str()) {
                Some("direct") => DdgiView::Direct,
                Some("indirect") => DdgiView::Indirect,
                Some("shaded") => DdgiView::Shaded,
                _ => return Err("--ddgi-view expects direct, indirect or shaded".into()),
            })
        } else {
            None
        };
        Ok(Self {
            forest_tour: has("--forest-tour"),
            material_lod: if has("--material-lod") {
                arg("--material-lod")
                    .and_then(|s| s.to_str())
                    .ok_or("missing --material-lod mode")?
                    .parse()?
            } else {
                Default::default()
            },
            ddgi_view,
            ddgi: super::scene::Lighting::parse(
                has("--ddgi") || ddgi_view.is_some() && !has("--ddgi-approx"),
                has("--ddgi-approx"),
                has("--no-ddgi"),
            )?,
            scale: render_scale,
            budget,
            quality,
            supersampled,
            fxaa,
            froxel: parse_froxel(args)?,
            virtual_lod_bias: virtual_lod_bias(args)?,
            shadows: ShadowOptions::parse(args)?,
        })
    }

    pub fn uses_fxaa(&self, low_post: bool) -> bool {
        self.fxaa || (low_post && self.quality.is_none() && !self.supersampled)
    }

    pub fn alternatives(&self) -> &[RenderScale] {
        self.budget.as_ref().map_or(&[], Budget::alternatives)
    }
}

pub(super) struct Budget {
    target_ms: f64,
    levels: Vec<RenderScale>,
    active: usize,
    skip: u8,
    samples: [f64; 8],
    count: usize,
    headroom: u8,
    changes: u64,
}

impl Budget {
    pub fn new(target_ms: f64, ceiling: RenderScale) -> Result<Self> {
        if !target_ms.is_finite() || target_ms <= 0. {
            return Err("--target-gpu-ms expects a positive GPU time in milliseconds".into());
        }
        let mut levels = Vec::with_capacity(4);
        for p in [50, 67, 83] {
            if p < ceiling.as_percent() {
                levels.push(RenderScale::percent(p)?);
            }
        }
        let active = levels.len();
        levels.push(ceiling);
        Ok(Self {
            target_ms,
            levels,
            active,
            skip: 16,
            samples: [0.; 8],
            count: 0,
            headroom: 0,
            changes: 0,
        })
    }

    pub fn alternatives(&self) -> &[RenderScale] {
        &self.levels[..self.levels.len() - 1]
    }

    pub fn report(&self) {
        println!(
            "GPU graph target {:.2} ms, {} scale changes, final render scale {}%",
            self.target_ms,
            self.changes,
            self.levels[self.active].as_percent()
        );
    }

    pub fn observe(&mut self, renderer: &mut WindowRenderer, timing: GpuTiming) -> Result<()> {
        if let Some(next) = self.update(timing) {
            renderer.set_render_scale(next)?;
        }
        Ok(())
    }

    fn update(&mut self, timing: GpuTiming) -> Option<RenderScale> {
        let GpuTiming::Available { elapsed, .. } = timing else {
            return None;
        };
        if self.skip > 0 {
            self.skip -= 1;
            return None;
        }
        self.samples[self.count] = elapsed.as_secs_f64() * 1000.;
        self.count += 1;
        if self.count != self.samples.len() {
            return None;
        }
        self.count = 0;
        self.samples.sort_unstable_by(f64::total_cmp);
        let cost = (self.samples[3] + self.samples[4]) * 0.5;
        let next = if cost > self.target_ms * 1.04 && self.active > 0 {
            self.active - 1
        } else {
            let higher = self.levels.get(self.active + 1)?;
            let ratio =
                f64::from(higher.as_percent()) / f64::from(self.levels[self.active].as_percent());
            // Even if all work scales with pixel count, keep a margin for
            // the higher tier. Require three stable windows before raising.
            if cost * ratio * ratio > self.target_ms * 0.94 {
                self.headroom = 0;
                return None;
            }
            self.headroom += 1;
            if self.headroom < 3 {
                return None;
            }
            self.active + 1
        };
        self.active = next;
        self.changes += 1;
        self.headroom = 0;
        self.skip = 8; // Discard outstanding timings from the previous tier.
        Some(self.levels[next])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Settings> {
        Settings::parse(&s.split_whitespace().map(Into::into).collect::<Vec<_>>())
    }

    #[test]
    fn forest_diagnostics_require_actual_ddgi() {
        use crate::desktop::scene::Lighting;
        use sashiko_renderer_pbr::pbr::DdgiView;
        assert_eq!(parse("").unwrap().ddgi, Lighting::Auto);
        let diag = parse("--forest-tour --ddgi-view indirect").unwrap();
        assert_eq!(diag.ddgi, Lighting::Directional);
        assert!(matches!(diag.ddgi_view, Some(DdgiView::Indirect)));
        assert_eq!(
            parse("--forest-tour --ddgi-view shaded --ddgi-approx")
                .unwrap()
                .ddgi,
            Lighting::Approximate
        );
        for bad in [
            "--ddgi-view direct",
            "--forest-tour --ddgi-view",
            "--forest-tour --ddgi-view sky",
            "--forest-tour --ddgi-view direct --no-ddgi",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn select_only_cooked_material_levels() {
        use sashiko_renderer_pbr::model::MaterialLodMode;
        assert_eq!(parse("").unwrap().material_lod, MaterialLodMode::Auto);
        for mode in [
            MaterialLodMode::Auto,
            MaterialLodMode::Full,
            MaterialLodMode::Distant,
        ] {
            assert_eq!(
                parse(&format!("--material-lod {}", mode.as_str()))
                    .unwrap()
                    .material_lod,
                mode
            );
        }
        assert!(parse("--material-lod").is_err());
        assert!(parse("--material-lod unknown").is_err());
    }

    #[test]
    fn play_uses_shadowed_fog_without_requiring_virtual_shadows() {
        for args in ["", "--forest-tour", "--no-ddgi", "--world gpu"] {
            let settings = parse(args).unwrap();
            assert_eq!(settings.virtual_lod_bias, None);
            let fog = settings.froxel.unwrap();
            assert_eq!(fog.quality(), FroxelQuality::Balanced);
            assert!(fog.history_enabled());
        }
        for args in [
            "--review-session scene.json",
            "--forest-tour --ddgi-view indirect",
            "--tour --world forest",
            "--tour --world forest-faults",
        ] {
            assert!(parse(args).unwrap().froxel.is_none(), "{args}");
        }
        assert_eq!(
            parse("--review-session scene.json --froxel high")
                .unwrap()
                .froxel
                .unwrap()
                .quality(),
            FroxelQuality::High
        );
        assert!(parse("--froxel off").unwrap().froxel.is_none());
        assert!(
            parse("--froxel balanced --fxaa --froxel-no-history")
                .unwrap()
                .froxel
                .is_some()
        );
        assert_eq!(parse("--froxel high").unwrap().virtual_lod_bias, None);
        assert_eq!(parse("--vsm").unwrap().virtual_lod_bias, Some(0));
        assert_eq!(
            parse("--vsm --vsm-lod-bias 2 --froxel performance --froxel-pages 0")
                .unwrap()
                .virtual_lod_bias,
            Some(2)
        );
        for bad in [
            "--froxel",
            "--froxel x",
            "--froxel-pages",
            "--froxel off --froxel-no-history",
            "--froxel high --froxel-pages 962",
            "--vsm-lod-bias 1",
            "--vsm --vsm-lod-bias",
            "--vsm --vsm-lod-bias 8",
            "--vsm --vsm-lod-bias -8",
            "--vsm --vsm-lod-bias 1.5",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn explicit_temporal_settings_take_priority_over_the_low_post_preset() {
        assert!(parse("").unwrap().uses_fxaa(true));
        assert!(!parse("").unwrap().uses_fxaa(false));
        assert!(parse("--fxaa").unwrap().uses_fxaa(false));
        assert!(!parse("--temporal-quality high").unwrap().uses_fxaa(true));
        assert!(!parse("--supersampled-history").unwrap().uses_fxaa(true));
        let s = parse("--render-scale 67 --temporal-quality balanced --target-gpu-ms 8").unwrap();
        assert_eq!(s.scale.as_percent(), 67);
        assert_eq!(s.quality, Some(TemporalQuality::Balanced));
        assert_eq!(s.alternatives(), &[RenderScale::percent(50).unwrap()]);
        for invalid in [
            "--fxaa --supersampled-history",
            "--fxaa --temporal-quality high",
            "--render-scale 101",
            "--render-scale",
            "--target-gpu-ms NaN",
            "--temporal-quality unknown",
        ] {
            assert!(parse(invalid).is_err(), "{invalid}");
        }
    }

    fn ms(value: u64) -> GpuTiming {
        GpuTiming::Available {
            ticks: [0, 0],
            elapsed: std::time::Duration::from_millis(value),
            timestamp_period_ns: 1.,
            valid_bits: 64,
        }
    }

    #[test]
    fn respects_ceiling_floor_and_rejects_outliers() {
        let cap = RenderScale::percent(75).unwrap();
        let mut b = Budget::new(10., cap).unwrap();
        for _ in 0..16 {
            assert!(b.update(ms(50)).is_none());
        }
        for t in [8, 8, 8, 50, 8, 8, 8, 8] {
            assert!(b.update(ms(t)).is_none());
        }
        for _ in 0..48 {
            b.update(GpuTiming::NotReady);
            b.update(ms(12));
        }
        assert_eq!(b.changes, 2);
        assert_eq!(b.levels[b.active].as_percent(), 50);
        for _ in 0..64 {
            b.update(ms(8));
        }
        assert_eq!(b.changes, 2);
        for _ in 0..96 {
            b.update(ms(4));
        }
        assert_eq!(b.changes, 4);
        assert_eq!(b.levels[b.active], cap);
        assert!(Budget::new(f64::NAN, cap).is_err());
        assert!(Budget::new(0., cap).is_err());
    }
}
