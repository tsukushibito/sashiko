use super::*;
use crate::{Cli, Command as Operation};
use clap::{CommandFactory, Parser};
#[test]
fn scenarios_and_frame_intervals_use_one_absolute_clock() {
    Cli::command().debug_assert();
    assert!(Cli::try_parse_from(["qa", "replay", "dir", "--missing"]).is_ok());
    assert!(Cli::try_parse_from(["qa", "replay", "dir"]).is_err());
    assert!(Cli::try_parse_from(["qa", "replay", "dir", "--from", "4"]).is_err());
    assert!(Cli::try_parse_from(["qa", "replay", "dir", "--from", "4", "--frames", "3"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "qa",
            "replay",
            "dir",
            "--from",
            "4",
            "--frames",
            "3",
            "--missing"
        ])
        .is_err()
    );
    let s: Scenario = toml::from_str(include_str!(
        "../../../../examples/echoes-of-the-valley/qa/step.toml"
    ))
    .unwrap();
    s.validate().unwrap();
    assert_eq!(s.end(), 10);
    let cli = Cli::try_parse_from([
        "qa", "run", "--warmup", "5", "--frames", "2", "--save", "6,6", "--save", "7,7",
    ])
    .unwrap();
    let Operation::Run(args) = cli.command else {
        panic!()
    };
    let s = scenario(args).unwrap();
    assert_eq!(s.route, "play");
    assert_eq!(s.end(), 7);
    assert_eq!(s.save, [[6, 6], [7, 7]]);
    assert_eq!(s.actions[0].tick(), 1);
    assert!(Cli::try_parse_from(["qa", "quick", "--api", "vulkan"]).is_ok());
    let quick = quick::scenario();
    quick.validate().unwrap();
    assert!(quick.save.is_empty() && !quick.save_events);
    assert_eq!(quick.end(), 100);
    assert_eq!(
        quick.actions.iter().map(Action::tick).collect::<Vec<_>>(),
        [1, 1, 17, 53, 57, 93]
    );
    let replay = Cli::try_parse_from([
        "qa",
        "replay",
        "dir",
        "--from",
        "53",
        "--frames",
        "3",
        "--extent",
        "1920,1080",
    ])
    .unwrap();
    assert!(matches!(
        replay.command,
        Operation::Replay {
            extent: Some([1920, 1080]),
            ..
        }
    ));
    assert!(Cli::try_parse_from(["qa", "pick", "--pixel", "12,14,18"]).is_err());
    assert!(Cli::try_parse_from(["qa", "run", "valley", "--scenario", "other.toml"]).is_err());
}

#[test]
fn session_selection_cannot_launch_or_inspect_an_unrelated_run() {
    for cmd in [
        vec!["run"],
        vec!["quick"],
        vec!["open"],
        vec!["objects", "dir", "--frame", "3"],
        vec!["summary", "dir"],
    ] {
        let cli =
            Cli::try_parse_from(["qa", "--session", "paused"].into_iter().chain(cmd)).unwrap();
        let message = crate::perform(cli).unwrap_err().to_string();
        assert!(message.contains("choose one target"), "{message}");
    }
    assert!(Cli::try_parse_from(["qa", "camera", "--reset", "--cut"]).is_err());
}

#[test]
fn run_is_never_created_inside_game_data() -> Result<()> {
    let root = std::env::temp_dir().join(format!("qa-test-{}", pipe::id()?));
    let assets = root.join("game");
    std::fs::create_dir(&root)?;
    std::fs::create_dir(&assets)?;
    let mut cli = Cli::try_parse_from(["qa", "run"])?;
    cli.config.output = Some(assets.join("hidden").join("out"));
    assert!(output(&cli.config, "test", &assets).is_err());
    assert!(!assets.join("hidden").exists());
    cli.config.output = Some(root.join("ok"));
    assert_eq!(output(&cli.config, "test", &assets)?, root.join("ok"));
    assert!(output(&cli.config, "test", &assets).is_err());
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn doctor_checks_the_selected_games_content_without_launching_it() -> Result<()> {
    let root = std::env::temp_dir().join(format!("qa-test-{}", pipe::id()?));
    let assets = root.join("game");
    let shaders = assets.join("shaders/vulkan");
    let toml = root.join("other.toml");
    std::fs::create_dir(&root)?;
    std::fs::write(&toml, "game = 'fixture'\nroute = 'pan'")?;
    let cli = Cli::try_parse_from([
        "qa",
        "doctor",
        "--api",
        "vulkan",
        "--exe",
        toml.to_str().unwrap(),
        "--assets",
        assets.to_str().unwrap(),
        "--scenario",
        toml.to_str().unwrap(),
    ])?;
    assert!(doctor(&cli.config, Some(&toml)).is_err());
    std::fs::create_dir_all(&shaders)?;
    let embedded = crate::perform(cli)?;
    assert_eq!(embedded["game"], "fixture");
    assert_eq!(embedded["route"], "pan");
    assert_eq!(embedded["shaders_sha256"], digest(&b"[]"[..])?);
    let mut valley = Cli::try_parse_from(["qa", "doctor", "--api", "vulkan"])?;
    valley.config.assets = Some(assets.clone());
    valley.config.exe = Some(toml);
    assert!(doctor(&valley.config, None).is_err());
    std::fs::write(assets.join("texture"), b"x")?;
    assert!(doctor(&valley.config, None).is_err());
    std::fs::write(shaders.join("external"), b"y")?;
    assert_ne!(
        doctor(&valley.config, None)?["shaders_sha256"],
        embedded["shaders_sha256"]
    );
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn executable_and_output_cannot_be_injected_by_scenarios() {
    let s: Scenario = toml::from_str(
        r#"
        game = "fixture"
        route = "walk"
        frames = 10
        [[actions]]
        kind = "input"
        tick = 3
        command = { op = "input.key", key = "W", down = true }
    "#,
    )
    .unwrap();
    s.validate().unwrap();
    for key in [
        "exe", "output", "assets", "user", "save_dir", "argv", "session",
    ] {
        assert!(toml::from_str::<Scenario>(&format!("{key} = 'arbitrary'")).is_err())
    }
}
