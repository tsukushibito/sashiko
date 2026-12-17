//! One session, sampled at project-selected checkpoints. Retain previews only.
use super::{Config, Game, Host, launch_error, output};
use sashiko_qa::{Request, Result, Scenario, samples, write_json};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, time::Instant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub scenario: Scenario,
    checkpoints: Vec<u32>,
    #[serde(default)]
    visible: BTreeMap<String, String>,
    #[serde(default)]
    require_lod: bool,
    movement: Option<Movement>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Movement {
    /// Host state field containing the world position [x, y, z] in metres.
    position: String,
    turn: u32,
}

impl Plan {
    pub(super) fn parse(source: &str) -> Result<Self> {
        let plan: Self = toml::from_str(source)?;
        let s = &plan.scenario;
        s.validate()?;
        if s.save_events || !s.save.is_empty() {
            return Err("quick checks must disable save_events and save no raw frames".into());
        }
        let points = &plan.checkpoints;
        if points.first().is_none_or(|&n| n == 0)
            || points.last() != Some(&s.end())
            || points.windows(2).any(|w| w[0] >= w[1])
        {
            return Err("checkpoints must increase from a positive frame to the last frame".into());
        }
        if let Some(m) = &plan.movement
            && (m.position.is_empty()
                || m.turn <= points[0]
                || m.turn >= s.end()
                || !points.contains(&m.turn))
        {
            return Err(
                "movement needs a position field and an intermediate turn checkpoint".into(),
            );
        }
        if plan.visible.iter().any(|(key, prefix)| {
            key.is_empty()
                || prefix.is_empty()
                || matches!(key.as_str(), "frame" | "image" | "player")
        }) {
            return Err("expected named, non-empty visibility prefixes".into());
        }
        Ok(plan)
    }

    fn checkpoints(&self, game: &mut Game, root: &Path) -> Result<Vec<Value>> {
        let mut last = 0;
        let mut observations = Vec::new();
        for &frame in &self.checkpoints {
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
            let mut view = json!({"frame":frame,"image":name});
            for (id, prefix) in &self.visible {
                let response = game.call(Some(&Request::Objects {
                    prefix: prefix.clone(),
                    lod: None,
                    offset: 0,
                    limit: 1,
                }))?;
                view[id] = json!({"count":response["total"], "largest":response["objects"][0]});
            }
            observations.push(view);
            last = frame;
        }
        Ok(observations)
    }

    fn coverage(&self, root: &Path, mut views: Vec<Value>) -> Result<Value> {
        let mut lod_peak = (0, 0);
        let mut lod_frames = 0;
        let mut positions = Vec::new();
        let mut next = 0;
        let mut checked = 0;
        for sample in samples(root)? {
            let s = sample?;
            checked += 1;
            if s.info.frame != checked || s.info.display != self.scenario.extent {
                return Err("unexpected frame in quick check".into());
            }
            if s.info.frame > self.checkpoints[0] && s.metrics.lod_changes > 0 {
                lod_frames += 1;
                if s.metrics.lod_changes > lod_peak.1 {
                    lod_peak = (s.info.frame, s.metrics.lod_changes);
                }
            }
            if let Some(view) = views.get_mut(next)
                && view["frame"] == s.info.frame
            {
                if let Some(m) = &self.movement {
                    let pos: [f64; 3] = serde_json::from_value(s.info.state[&m.position].clone())?;
                    view["player"] = json!(pos);
                    positions.push(pos);
                }
                next += 1;
            }
        }
        if next != self.checkpoints.len() || checked != self.scenario.end() {
            return Err("incomplete quick check".into());
        }
        let mut missing = Vec::new();
        let mut result = json!({
            "frames_with_lod_changes":lod_frames,
            "lod_peak":(lod_frames>0).then(||json!({"frame":lod_peak.0,"pixels":lod_peak.1})),
        });
        if let Some(m) = &self.movement {
            let distance = |p: &[f64; 3]| (positions[0][0] - p[0]).hypot(positions[0][2] - p[2]);
            let out = distance(&positions[self.checkpoints.binary_search(&m.turn).unwrap()]);
            let back = distance(positions.last().unwrap());
            result["outward_m"] = json!(out);
            result["return_offset_m"] = json!(back);
            if out <= back {
                missing.push("walk_and_return".to_owned());
            }
        }
        if self.require_lod && lod_frames == 0 {
            missing.push("lod_changes".to_owned());
        }
        if !views.iter().any(|v| {
            self.visible
                .keys()
                .all(|k| v[k]["count"].as_u64().is_some_and(|n| n > 0))
        }) {
            missing.push(
                self.visible
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("_and_"),
            );
        }
        result["views"] = json!(views);
        result["unobserved"] = json!(missing);
        Ok(result)
    }
}

pub fn quick(c: &Config, path: &Path) -> Result<Value> {
    let start = Instant::now();
    let plan = Plan::parse(&fs::read_to_string(path)?)?;
    if !cfg!(windows) {
        return Err("launching the desktop QA host requires Windows".into());
    }
    let host = Host::resolve(c)?;
    let run = host.spec(
        plan.scenario.clone(),
        c.api.as_deref().unwrap_or("d3d12"),
        c.technique.as_deref(),
    )?;
    let root = output(c, &run.session, &host.assets)?;
    write_json(&root.join("run.json"), &run)?;
    let record = || -> Result<Value> {
        let mut game = Game::launch(&host, &root, &run)?;
        let views = plan.checkpoints(&mut game, &root)?;
        game.close(&root)?;
        let mut observation = plan.coverage(&root, views)?;
        observation["elapsed_ms"] = json!(start.elapsed().as_millis());
        write_json(&root.join("quick.json"), &observation)?;
        crate::report::summary(&root)
    };
    record().map_err(|e| launch_error(&root, e).into())
}
