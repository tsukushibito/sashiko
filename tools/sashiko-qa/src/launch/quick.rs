//! A single ordinary play session. Observe the actual visible scene without
//! writing full planes or changing how the host advances between ticks.
use super::{Config, Game, Host, launch_error, output};
use sashiko_qa::{Action, Request, Result, Scenario, samples, write_json};
use serde_json::{Value, json};
use std::{fs, path::Path, time::Instant};

const EXTENT: [u32; 2] = [640, 360];
const CHECKPOINTS: [u32; 5] = [16, 36, 56, 76, 100];

pub(super) fn scenario() -> Scenario {
    let key = |tick, key: &str, down: bool| Action::Input {
        tick,
        command: json!({"op":"input.key","key":key,"down":down}),
    };
    Scenario {
        extent: EXTENT,
        warmup: 8,
        frames: 92,
        save_events: false,
        around: 0,
        // No raw frames in this run. The budget applies to a subsequent
        // replay, with room for three detailed 1080p Valley frames.
        limit_mib: 576,
        actions: vec![
            key(1, "Enter", true),
            key(1, "Enter", false),
            key(17, "W", true),
            key(53, "W", false),
            key(57, "S", true),
            key(93, "S", false),
        ],
        ..Scenario::default()
    }
}

fn visible(game: &mut Game, prefix: &str) -> Result<Value> {
    let response = game.call(Some(&Request::Objects {
        prefix: prefix.into(),
        lod: None,
        offset: 0,
        limit: 1,
    }))?;
    Ok(json!({"count":response["total"], "largest":response["objects"][0]}))
}

fn checkpoints(game: &mut Game, root: &Path) -> Result<Vec<Value>> {
    let mut last = 0;
    let mut observations = Vec::new();
    for frame in CHECKPOINTS {
        let status = game.drive(Request::Step {
            ticks: frame - last,
        })?;
        let preview = game.call(Some(&Request::Preview {
            view: "color".into(),
            crop: None,
        }))?;
        if status["frame"] != frame || preview["frame"] != frame {
            return Err("unexpected preview frame".into());
        }
        let name = format!("view-{frame:06}.png");
        fs::rename(root.join("preview.png"), root.join(&name))?;
        observations.push(json!({
            "frame":frame,"image":name,
            "forest":visible(game,"forest/")?,
            "terrain":visible(game,"terrain/")?
        }));
        last = frame;
    }
    Ok(observations)
}

fn coverage(root: &Path, mut views: Vec<Value>) -> Result<Value> {
    let mut lod_peak = (0, 0);
    let mut lod_frames = 0;
    let mut positions = Vec::new();
    let mut checked = 0;
    for sample in samples(root)? {
        let s = sample?;
        checked += 1;
        if s.info.frame != checked || s.info.display != EXTENT {
            return Err("unexpected frame in quick check".into());
        }
        if s.info.frame > CHECKPOINTS[0] && s.metrics.lod_changes > 0 {
            lod_frames += 1;
            if s.metrics.lod_changes > lod_peak.1 {
                lod_peak = (s.info.frame, s.metrics.lod_changes);
            }
        }
        if let Some(view) = views.get_mut(positions.len())
            && view["frame"] == s.info.frame
        {
            let pos: [f64; 3] = serde_json::from_value(s.info.state["player"].clone())?;
            view["player"] = json!(pos);
            positions.push(pos);
        }
    }
    if positions.len() != CHECKPOINTS.len() || checked != *CHECKPOINTS.last().unwrap() {
        return Err("incomplete quick check".into());
    }
    let distance = |a: usize, b: usize| {
        (positions[a][0] - positions[b][0]).hypot(positions[a][2] - positions[b][2])
    };
    let out = distance(0, 2);
    let back = distance(0, 4);
    let mut missing = Vec::new();
    if out <= back {
        missing.push("walk_and_return");
    }
    if lod_frames == 0 {
        missing.push("lod_changes");
    }
    if !views.iter().any(|v| {
        ["forest", "terrain"]
            .iter()
            .all(|k| v[*k]["count"].as_u64().is_some_and(|n| n > 0))
    }) {
        missing.push("forest_and_terrain");
    }
    Ok(json!({
        "views":views, "outward_m":out, "return_offset_m":back,
        "frames_with_lod_changes":lod_frames,
        "lod_peak":(lod_frames>0).then(||json!({"frame":lod_peak.0,"pixels":lod_peak.1})),
        "unobserved":missing
    }))
}

pub fn quick(c: &Config) -> Result<Value> {
    let start = Instant::now();
    if !cfg!(windows) {
        return Err("launching the desktop QA host requires Windows".into());
    }
    let host = Host::resolve(c)?;
    let run = host.spec(scenario(), c.api.as_deref().unwrap_or("d3d12"))?;
    let root = output(c, &run.session, &host.assets)?;
    write_json(&root.join("run.json"), &run)?;
    let record = || -> Result<Value> {
        let mut game = Game::launch(&host, &root, &run)?;
        let views = checkpoints(&mut game, &root)?;
        game.close(&root)?;
        let mut observation = coverage(&root, views)?;
        observation["elapsed_ms"] = json!(start.elapsed().as_millis());
        write_json(&root.join("quick.json"), &observation)?;
        crate::report::summary(&root)
    };
    record().map_err(|e| launch_error(&root, e).into())
}
