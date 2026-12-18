//! Captured color and picking must be reproducible after a streaming excursion,
//! including on either side of a region boundary. No production world is mutated.
#![cfg(all(windows, feature = "review"))]
use sashiko_world_review_core::{
    Frame, Mark, Mode, Note, RenderRequest, Shot, Subject, Tool, Viewpoint, storage,
};
use std::{error::Error, fs, path::PathBuf, process::Command};

fn sequence() -> [Shot; 12] {
    let a = Viewpoint {
        eye: [48., 10.3, 206.],
        yaw: 0.045,
        pitch: -0.29,
        fov_y: 55.,
        extent: [960, 540],
        tick: 240,
        terrain_only: false,
        layer: Default::default(),
        overhead: false,
    };
    let b = Viewpoint {
        eye: [51., 13., 166.],
        yaw: 3.1,
        pitch: -0.34,
        ..a
    };
    let far = Viewpoint {
        eye: [-204., 53., -190.],
        yaw: 3.2,
        pitch: -0.55,
        ..a
    };
    let c = Viewpoint {
        eye: [62., 9., 189.],
        yaw: -1.63,
        pitch: -0.39,
        ..a
    };
    let poses = [
        a,
        a,
        b,
        b,
        Viewpoint {
            terrain_only: true,
            ..a
        },
        far,
        a,
        c,
        c,
        a,
        a,
        a,
    ];
    std::array::from_fn(|i| Shot {
        viewpoint: poses[i],
        after: matches!(i, 1 | 2 | 7 | 10),
    })
}

fn picking(f: &Frame) {
    let pick = |x, y, mode| {
        f.select(
            &Note {
                strokes: vec![Mark {
                    tool: Tool::Pin,
                    points: vec![[x, y]],
                    radius: 1,
                }],
                mode,
                ..Note::default()
            },
            &["tree", "bush"],
        )
        .unwrap()
        .target
    };
    for (x, y, key) in [(368, 284, "rock-01"), (576, 206, "tree-01")] {
        let target = pick(x, y, Mode::Auto);
        let Subject::Manual { placement } = target.subject else {
            panic!("missing manual placement at {x},{y}");
        };
        assert_eq!(placement.id, key);
        if key == "tree-01" {
            assert!(target.uncertain);
        }
    }
    // This fixture has no biome catalog. The foreground once occupied by
    // procedural cover must be terrain, and distant scenery stays read-only.
    assert!(matches!(
        pick(808, 375, Mode::Auto).subject,
        Subject::Terrain { .. }
    ));
    assert!(matches!(
        pick(459, 110, Mode::Auto).subject,
        Subject::Image { reason } if reason == "read_only_or_distant"
    ));
    assert!(matches!(
        pick(595, 360, Mode::Auto).subject,
        Subject::Terrain { .. }
    ));
    let Subject::Terrain { center, .. } = pick(576, 206, Mode::Terrain).subject else {
        panic!("missing ground correction");
    };
    assert!(
        center[2] < 185.,
        "expected terrain behind the tree, got {center:?}"
    );
}

#[test]
#[ignore = "Windows GPU, validation layers, SASHIKO_REVIEW_ASSETS and fresh SASHIKO_REVIEW_OUTPUT"]
fn restored_cameras_and_editable_subjects() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(
        std::env::var_os("SASHIKO_REVIEW_OUTPUT").ok_or("SASHIKO_REVIEW_OUTPUT required")?,
    );
    let assets =
        std::env::var_os("SASHIKO_REVIEW_ASSETS").ok_or("SASHIKO_REVIEW_ASSETS required")?;
    fs::create_dir(&root)?;
    let root = root.canonicalize()?;
    let project = echoes_of_the_valley::review::checkout();
    let empty = root.join("empty");
    fs::create_dir(&empty)?;
    storage::write(&empty.join("world.json"), &project.grid)?;
    let ops = serde_json::from_str::<Vec<_>>(
        r#"[
        {"op":"add","item":{"id":"rock-01","kind":"boulder","x":46,"z":190,"scale":3,"turn":1}},
        {"op":"add","item":{"id":"tree-01","kind":"tree","x":53,"z":185,"scale":4,"turn":0}},
        {"op":"add","item":{"id":"bush-01","kind":"bush","x":43,"z":195,"scale":3,"turn":0}}
    ]"#,
    )?;
    let base = project.compile(&empty, &root.join("base"), &ops)?;
    let changes = serde_json::from_str::<Vec<_>>(
        r#"[
        {"op":"sculpt","stroke":{"center":[50,190],"radius":11,"strength":3,"brush":"lower"}},
        {"op":"move","id":"rock-01","x":56,"z":189}
    ]"#,
    )?;
    let candidate =
        project.compile(&root.join("base/source"), &root.join("candidate"), &changes)?;
    for backend in ["d3d12", "vulkan"] {
        let shots = sequence();
        let request = RenderRequest {
            base: root.join("base/world"),
            candidate: Some(root.join("candidate/world")),
            output: root.join(backend),
            viewpoint: shots[0].viewpoint,
            shots: shots.into(),
        };
        let path = root.join(format!("{backend}.json"));
        storage::write(&path, &request)?;
        let mut command = Command::new(env!("CARGO_BIN_EXE_echoes-of-the-valley"));
        command
            .arg("--assets")
            .arg(&assets)
            .arg("--review-session")
            .arg(&path);
        if backend == "vulkan" {
            command.arg("--vulkan");
        }
        assert!(command.status()?.success());
        let mut hashes = Vec::new();
        for (n, shot) in shots.iter().enumerate() {
            let expected = if shot.after {
                candidate.revision
            } else {
                base.revision
            };
            let frame = Frame::open(&request.output.join(format!("{n:04}")), expected)?;
            assert_eq!(frame.info.viewpoint, shot.viewpoint);
            assert_eq!(frame.info.after, shot.after);
            assert_eq!(frame.info.backend, backend);
            if n == 0 {
                picking(&frame);
            }
            if shot.viewpoint.terrain_only {
                assert!(frame.visible().next().is_none());
            }
            hashes.push(frame.hashes);
        }
        for (a, b) in [(0, 6), (0, 9), (0, 11), (1, 10)] {
            for name in ["color.png", "selection.bin"] {
                assert_eq!(hashes[a][name], hashes[b][name], "{backend} {a} {b} {name}");
            }
        }
        for (a, b) in [(0, 1), (2, 3), (0, 4), (7, 8)] {
            assert_ne!(
                hashes[a]["color.png"], hashes[b]["color.png"],
                "{backend} {a} {b}"
            );
        }
    }
    Ok(())
}
