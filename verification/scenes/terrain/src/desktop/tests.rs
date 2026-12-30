use super::Args;
use clap::Parser;

#[test]
fn stream_qa_keeps_the_bed_and_banks_separate_from_water_and_plants() {
    use super::{capture::part_name, geometry::*};
    assert_eq!(part_name(0), "tile-00");
    assert_eq!(part_name(OBJECTS - 4), "distant-rock");
    assert_eq!(part_name(OBJECTS - 1), "cedar-crowns");
    for (slot, name) in [
        (OUTCROP, "bedrock"),
        (STRUCTURES, "structures"),
        (SURROUND, "surround"),
        (STREAM_BED, "stream-bed"),
        (TRAIL_DEBRIS, "trail-debris"),
    ] {
        assert_eq!(part_name(slot), name);
        assert!(!WATER_TOKENS.contains(&(slot as u32 + 1)));
    }
}

#[test]
fn pine_options_keep_the_comparison_on_one_plot() {
    let parse = |args: &[&str]| {
        Args::try_parse_from(["terrain-lab"].into_iter().chain(args.iter().copied()))
    };
    assert!(parse(&["--pine-mode", "normal"]).is_err());
    assert!(parse(&["--pine-check"]).is_err());
    assert!(parse(&["--pine", "whole", "--pine-check"]).is_ok());
    assert!(parse(&["--pine", "whole", "--pine-check", "--shots", "shots"]).is_err());
    assert!(parse(&["--pine", "roots", "--camera", "1"]).is_err());
    let doc = |mode: &str| {
        parse(&["--pine", "approach", "--pine-mode", mode])
            .unwrap()
            .options
            .document()
    };
    let mut stand = doc("detail");
    assert_eq!(stand.scene.plants.len(), 29);
    assert_eq!(stand, doc("normal"));
    stand.scene.plants.clear();
    stand.scene.grove = None;
    assert_eq!(stand, doc("off"));
}

#[test]
fn scheduled_presentation_needs_a_capped_foreground_run() {
    let parse = |args: &[&str]| {
        Args::try_parse_from(
            ["terrain-lab", "--present-offset-us", "8000"]
                .into_iter()
                .chain(args.iter().copied()),
        )
    };
    assert!(parse(&["--frames", "661"]).is_err());
    assert!(parse(&["--max-fps", "60", "--shots", "out"]).is_err());
    parse(&["--max-fps", "60", "--frames", "661"]).unwrap();
}

#[test]
fn water_channels_allow_the_same_camera_on_both_sides_of_the_bridge() {
    for view in ["bridge", "deck", "stream-gallery"] {
        let opts = Args::try_parse_from([
            "terrain-lab",
            "--satoyama",
            view,
            "--water-view",
            "reflection",
        ])
        .unwrap()
        .options;
        assert!(matches!(
            opts.water_view,
            Some(super::WaterChannel::Reflection)
        ));
        assert!(!opts.bare_ground);
    }
    assert!(Args::try_parse_from(["terrain-lab", "--water-view", "reflection"]).is_err());
}

#[test]
fn shadow_presets_are_a_scene_choice_and_allow_independent_level_overrides() {
    use super::ShadowQuality::{Lightweight, Standard};
    let parse = |args: &[&str]| {
        Args::try_parse_from(["terrain-lab"].into_iter().chain(args.iter().copied()))
            .map(|a| a.options)
    };
    for (args, expected) in [
        (&[][..], Some(Standard)),
        (&["--satoyama", "stream"], Some(Lightweight)),
        (&["--shadow-quality", "lightweight"], Some(Lightweight)),
        (
            &[
                "--bare-ground",
                "--survey",
                "quarry",
                "--shadows",
                "off",
                "--shadow-quality",
                "standard",
            ],
            None,
        ),
    ] {
        assert_eq!(parse(args).unwrap().shadow_budget(), expected);
    }
    let opts = parse(&[
        "--satoyama",
        "bridge",
        "--shadow-quality",
        "standard",
        "--virtual-lod-bias",
        "-2",
        "--local-light",
    ])
    .unwrap();
    assert_eq!(opts.shadow_budget(), Some(Standard));
    assert_eq!(opts.virtual_lod_bias, Some(-2));
    assert!(opts.local_light);
    for bias in ["-8", "8"] {
        assert!(parse(&["--virtual-lod-bias", bias]).is_err());
    }
}

#[test]
fn satoyama_can_revisit_a_lighting_setup_without_recording() {
    for view in [
        "shallows",
        "stream-run",
        "stream-gallery",
        "mountain-gallery",
        "granite-pass",
    ] {
        let mut args = vec![
            "terrain-lab",
            "--satoyama",
            view,
            "--sun-minute",
            "845",
            "--cloud-cover",
            "17",
            "--rain-mm-h",
            "0",
        ];
        if view.ends_with("-gallery") {
            args.extend(["--shots", "capture"]);
        }
        let opts = Args::try_parse_from(args).unwrap().options;
        assert_eq!(opts.sun_minute, Some(845));
        assert_eq!(opts.cloud_cover, Some(17));
        assert_eq!(opts.rain_mm_h, Some(0));
        let camera = opts.satoyama.unwrap();
        assert!(camera.valley());
        assert_eq!(opts.shots.is_some(), camera.gallery_len().is_some());
        assert!(!opts.dry);
    }
    for invalid in [["--cloud-cover", "101"], ["--sun-minute", "1440"]] {
        assert!(
            Args::try_parse_from(
                ["terrain-lab", "--satoyama", "bridge"]
                    .into_iter()
                    .chain(invalid)
            )
            .is_err()
        );
    }
}

#[test]
fn grass_lighting_shots_keep_cloud_cover_separate_from_rain() {
    let parse = |args: &[&str]| {
        Args::try_parse_from(["terrain-lab"].into_iter().chain(args.iter().copied()))
    };
    let args = parse(&[
        "--shots",
        "out",
        "--camera",
        "18",
        "--dry",
        "--sky-exposure",
        "--cloud-cover",
        "92",
        "--sun-minute",
        "945",
    ])
    .unwrap();
    assert_eq!(args.options.cloud_cover, Some(92));
    assert_eq!(args.options.sun_minute, Some(945));
    assert_eq!(args.options.rain_mm_h, None);
    assert!(args.options.sky_exposure);
    assert!(parse(&["--sky-exposure"]).is_err());
    let noon = crate::lab::instant_at(23, 171, Some(720));
    let morning = crate::lab::instant(23, 171);
    assert_eq!(noon.solar, 12 * 3600 * sashiko::environment::SECOND);
    assert_eq!((noon.weather, noon.wind), (morning.weather, morning.wind));
    assert!(parse(&["--shots", "out", "--cloud-cover", "92"]).is_err());
    assert!(parse(&["--shots", "out", "--dry", "--cloud-cover", "101"]).is_err());
    assert!(parse(&["--shots", "out", "--sun-minute", "1440"]).is_err());
    assert!(parse(&["--sun-minute", "945"]).is_err());
}

#[test]
fn ravine_dolly_registers_with_fixed_views_and_holds_in_steady_rain() {
    use super::camera::Survey;
    for (tick, reference) in [
        (1, Survey::Valley),
        (241, Survey::EastWall),
        (600, Survey::EastWall),
    ] {
        let eye = Survey::RavinePass.lens(tick);
        let still = reference.lens(1);
        assert_eq!(eye.eye, still.eye);
        assert!((eye.yaw - still.yaw).abs() < 1e-5 && (eye.pitch - still.pitch).abs() < 1e-5);
    }
    for output in [["--frames", "661"], ["--shots", "out"]] {
        let args = Args::try_parse_from(
            [
                "terrain-lab",
                "--survey",
                "ravine-pass",
                "--bare-ground",
                "--rain-mm-h",
                "24",
            ]
            .into_iter()
            .chain(output),
        )
        .unwrap();
        assert!(matches!(args.options.survey, Some(Survey::RavinePass)));
    }
}

#[test]
fn hybrid_needs_a_rate_and_settling_needs_a_route_capture() {
    let parse = |args: &[&str]| {
        Args::try_parse_from(["terrain-lab"].into_iter().chain(args.iter().copied()))
    };
    assert!(parse(&["--shots", "out", "--ground-hybrid"]).is_err());
    assert!(parse(&["--shots", "out", "--ground-hybrid", "--ground-vt", "0"]).is_err());
    assert!(parse(&["--shots", "out", "--settle-at", "210"]).is_err());
    assert!(parse(&["--grass-route", "--settle-at", "210"]).is_err());
    assert!(parse(&["--shots", "out", "--grass-route", "--settle-at", "0"]).is_err());
    let args = parse(&[
        "--shots",
        "out",
        "--grass-route",
        "--all-frames",
        "--settle-at",
        "210",
        "--ground-hybrid",
        "--ground-vt",
        "480",
    ])
    .unwrap();
    assert_eq!(args.options.ground_vt, Some(480));
    assert!(args.options.ground_hybrid);
    assert!(args.options.all_frames);
    assert_eq!(args.options.settle_at, Some(210));
}

#[test]
fn wide_routes_share_fixed_weather_with_shots_and_profiles() {
    use super::WideRoute;

    let parse = |args: &[&str]| {
        Args::try_parse_from(
            ["terrain-lab", "--grass-route", "--wide-route"]
                .into_iter()
                .chain(args.iter().copied()),
        )
    };
    let sweep = parse(&["--frames", "241"]).unwrap();
    assert_eq!(sweep.options.wide_route, Some(WideRoute::Sweep));
    let drive = parse(&["drive", "--frames", "601", "--rain-mm-h", "24"]).unwrap();
    assert_eq!(drive.options.wide_route, Some(WideRoute::Drive));
    let jump = parse(&[
        "jump",
        "--shots",
        "out",
        "--settle-at",
        "121",
        "--rain-mm-h",
        "24",
    ])
    .unwrap();
    assert_eq!(jump.options.wide_route, Some(WideRoute::Jump));
    assert!(parse(&["unknown"]).is_err());
    assert!(
        parse(&[
            "walk",
            "--frames",
            "100",
            "--rain-mm-h",
            "24",
            "--rain-hz",
            "30"
        ])
        .is_err()
    );
}

#[test]
fn split_requires_a_vulkan_frame_profile() {
    let parse = |args: &[&str]| {
        Args::try_parse_from(
            [
                "terrain-lab",
                "--frames",
                "121",
                "--vulkan-split-pass",
                "scene_opaque",
            ]
            .into_iter()
            .chain(args.iter().copied()),
        )
    };
    assert!(parse(&["--vulkan", "--frame-profile", "out"]).is_ok());
    assert!(parse(&["--frame-profile", "out"]).is_err());
    assert!(parse(&["--vulkan", "--frame-intervals", "out"]).is_err());
}

#[test]
fn frame_profiles_use_the_requested_window_size_and_keep_their_1080p_default() {
    let extent = |args: &[&str]| {
        Args::try_parse_from(["terrain-lab"].into_iter().chain(args.iter().copied()))
            .unwrap()
            .options
            .extent()
    };
    assert_eq!(extent(&[]).unwrap(), [1280, 720]);
    assert_eq!(extent(&["--shots", "out"]).unwrap(), [1280, 720]);
    assert_eq!(extent(&["--frames", "301"]).unwrap(), [1920, 1080]);
    assert_eq!(
        extent(&["--frames", "301", "--width", "1280"]).unwrap(),
        [1280, 720]
    );
    assert_eq!(
        extent(&["--width", "1600", "--shots", "out"]).unwrap(),
        [1600, 900]
    );
    assert!(extent(&["--width", "1000", "--frames", "301"]).is_err());
}

#[test]
fn silvergrass_selects_the_primary_only_and_preserves_authored_placement() {
    let parse = |args: &[&str]| {
        Args::try_parse_from(["terrain-lab"].into_iter().chain(args.iter().copied()))
    };
    assert!(parse(&["--susuki", "winter"]).is_err());
    for flag in ["--bare-ground", "--without-grass", "--terrain-only"] {
        assert!(parse(&["--susuki", "summer", flag]).is_err());
    }
    let mut doc = parse(&["--susuki", "summer"]).unwrap().options.document();
    let meadow = doc.scene.meadow.as_mut().unwrap();
    assert_eq!(meadow.stands, ["susuki-summer", "turf", "cogon"]);
    assert_eq!(meadow.patch_size_m, Some(6.5));
    meadow.patch_size_m = Some(15.);
    meadow.seed = 73;
    meadow.stands[2] = "plumes".into();
    let mut options = parse(&["--susuki", "autumn"]).unwrap().options;
    options.initial = Some(doc.clone());
    doc.scene.meadow.as_mut().unwrap().stands[0] = "susuki-autumn".into();
    assert_eq!(options.document(), doc);
    let variants = super::studio::plant_ids(&doc.scene);
    for id in ["susuki-summer", "susuki-autumn", "turf", "plumes"] {
        assert!(variants.contains(id));
    }
    super::studio::set_stand(&mut doc.scene, 0, "mixed-grass".into());
    assert_eq!(doc.scene.meadow.as_ref().unwrap().patch_size_m, None);
    assert!(!super::studio::plant_ids(&doc.scene).contains("susuki-summer"));
}
