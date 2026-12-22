use super::Args;
use clap::Parser;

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
