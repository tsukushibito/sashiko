//! Launch-time choices are made here. The dedicated tools own the capture
//! protocols, analysis, validation and exit codes.
use crate::{
    Result,
    process::{game, logged, reply, root, script, tool},
    project::Project,
};
use serde_json::{Value, json};
use std::{
    ffi::{OsStr, OsString},
    path::Path,
    process::Command,
};

type Response = Result<(Value, u8)>;

fn option<'a>(args: &'a [OsString], key: &str) -> Result<Option<&'a OsStr>> {
    let mut found = None;
    for (i, arg) in args.iter().enumerate() {
        let value = if arg == key {
            Some(
                args.get(i + 1)
                    .ok_or_else(|| format!("missing value for {key}"))?
                    .as_os_str(),
            )
        } else {
            arg.to_str()
                .and_then(|v| v.strip_prefix(key))
                .and_then(|s| s.strip_prefix('='))
                .map(OsStr::new)
        };
        if let Some(value) = value
            && (value.is_empty() || found.replace(value).is_some())
        {
            return Err(format!("supply exactly one value for {key}").into());
        }
    }
    Ok(found)
}

fn operation(args: &[OsString]) -> &str {
    args.first().and_then(|s| s.to_str()).unwrap_or("list")
}

fn name(args: &mut Vec<OsString>) -> Option<String> {
    let id = args.get(1)?.to_str()?;
    if id.starts_with('-') {
        return None;
    }
    let id = id.to_string();
    args.remove(1);
    Some(id)
}

fn required(p: Option<&Project>) -> Result<&Project> {
    p.ok_or("choose a project with --project DIR or enter its directory".into())
}

fn usage(text: &str, json: bool) -> Response {
    if json {
        return Ok((json!({"help":text}), 0));
    }
    println!("{text}");
    Ok((Value::Null, 0))
}

fn help(cmd: &mut Command, json: bool) -> Response {
    let output = cmd.output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    let text = String::from_utf8(output.stdout)?;
    usage(text.trim_end(), json)
}

pub fn qa(p: Option<&Project>, mut args: Vec<OsString>, json: bool) -> Response {
    if args.is_empty() {
        args.push("list".into());
    }
    let op = operation(&args).to_owned();
    if args.iter().any(|v| v == "--help" || v == "-h")
        && matches!(op.as_str(), "run" | "open" | "quick" | "doctor")
    {
        return usage("cargo sashiko --project DIR qa doctor [NAME] --assets DIR [--api d3d12|vulkan]
cargo sashiko --project DIR qa quick --assets DIR --output NEW_DIR [--technique forward-plus|visibility-buffer]
cargo sashiko --project DIR qa run|open [NAME] --assets DIR --output NEW_DIR [--warmup N] [--frames N] [--save A,B] [--only] [--limit-mib N]
Use qa list for scenarios. Supply --scenario FILE instead of a name, --issue ID instead of --output, or --exe FILE to use a trusted host.",json);
    }
    if op == "diff" {
        let mut cmd = script(root().join("tools/sashiko-qa/visual_diff.py"));
        cmd.arg("compare").args(&args[1..]);
        if args.iter().any(|a| a == "--help") {
            return help(&mut cmd, json);
        }
        logged(&mut cmd, json)?;
        return Ok((json!({"passed":true}), 0));
    }
    let mut cmd = Command::new(tool("sashiko-qa-cli", "sashiko-qa", &[])?);
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return help(cmd.args(args), json);
    }
    if op == "list" && args.len() == 1 {
        let (mut value, code) = reply(cmd.arg("list"))?;
        value["project"] = json!(p.and_then(|p| p.qa.as_ref()));
        return Ok((value, code));
    }
    if matches!(op.as_str(), "quick" | "doctor" | "run" | "open" | "replay") {
        let p = required(p)?;
        let qa = p.qa.as_ref().ok_or_else(|| p.missing("qa"))?;
        if option(&args, "--session")?.is_some() {
            return Err("choose a live session or a launch operation".into());
        }
        if op != "replay" {
            let id = name(&mut args);
            let custom = option(&args, "--scenario")?.is_some();
            if id.is_some() && (custom || op == "quick") {
                return Err("choose one named scenario or --scenario FILE".into());
            }
            if !custom {
                let path = if op == "quick" {
                    qa.quick
                        .as_ref()
                        .ok_or("no qa.quick plan for this project")?
                } else if id.is_none() && option(&args, "--tape")?.is_some() {
                    qa.tape
                        .as_ref()
                        .ok_or("no qa.tape scenario for this project")?
                } else {
                    let key = id.as_ref().unwrap_or(&qa.default);
                    if op == "open" && id.is_none() && !args.iter().any(|a| a == "--only") {
                        args.push("--only".into());
                    }
                    qa.scenarios
                        .get(key)
                        .ok_or_else(|| format!("unknown scenario {key}, see qa list"))?
                };
                args.push("--scenario".into());
                args.push(p.file(path)?.into_os_string());
            }
        }
        if qa.embedded && !args.iter().any(|a| a == "--embedded") {
            cmd.arg("--embedded");
        }
        if option(&args, "--exe")?.is_none() {
            cmd.arg("--exe").arg(game(p, &qa.features)?);
        }
    }
    reply(cmd.args(args))
}

pub fn profile(p: Option<&Project>, mut args: Vec<OsString>, json: bool) -> Response {
    let op = operation(&args).to_owned();
    if op == "list" && args.len() <= 1 {
        return Ok((
            json!({"project":p.and_then(|p|p.profile.as_ref()),
            "offline":["index","summary","frame","slow","zones","callers","timeline","overview","breakdown","compare"]}),
            0,
        ));
    }
    if args.iter().any(|v| v == "--help" || v == "-h")
        && matches!(op.as_str(), "run" | "doctor" | "list")
    {
        return usage("cargo sashiko --project DIR profile list
cargo sashiko --project DIR profile doctor [NAME] [--assets DIR]
cargo sashiko --project DIR profile run NAME --assets DIR --output NEW_DIR [--mode baseline|frame|tracy] [--api d3d12|vulkan] [--frames N] [--warmup N] [--repeat N] [--cpu POLICY] [--render-threads auto|N] [--present-mode fifo|immediate|mailbox | --no-vsync] [--max-fps N] [--memory] [--timeout SECONDS] [--exe FILE]
Use --issue ID instead of --output for repository work. See profile list for project presets and offline commands.",json);
    }
    let mut cmd = script(root().join("tools/sashiko-profile/frames.py"));
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return help(cmd.args(args), json);
    }
    if op == "run" || op == "doctor" {
        let id = name(&mut args);
        if op == "run" || id.is_some() {
            let p = required(p)?;
            let config = p.profile.as_ref().ok_or_else(|| p.missing("profile"))?;
            let id = id.ok_or("choose a named preset with profile run NAME, see profile list")?;
            let preset = config
                .presets
                .get(&id)
                .ok_or_else(|| format!("unknown preset {id}, see profile list"))?;
            for key in ["--recipe", "--preset", "--cwd", "--build", "--snapshot"] {
                if args
                    .iter()
                    .any(|v| v == key || v.to_string_lossy().starts_with(&format!("{key}=")))
                {
                    return Err(format!("{key} is supplied by the project").into());
                }
            }
            args.push("--recipe".into());
            args.push(p.file(preset)?.into_os_string());
            if op == "run" {
                let mode = option(&args, "--mode")?
                    .unwrap_or(OsStr::new("frame"))
                    .to_str()
                    .ok_or("expected a mode name")?;
                let mut features = config
                    .modes
                    .get(mode)
                    .ok_or_else(|| format!("unsupported profile mode {mode}"))?
                    .clone();
                if args.iter().any(|a| a == "--memory") {
                    if mode == "tracy" {
                        return Err("use a separate memory run".into());
                    }
                    features.push(config.memory.clone().ok_or("no memory profiling feature")?);
                }
                if option(&args, "--exe")?.is_none() {
                    args.extend([
                        "--exe".into(),
                        game(p, &features)?.into_os_string(),
                        "--snapshot".into(),
                        "--build".into(),
                        features.join(",").into(),
                    ]);
                }
                args.extend([
                    "--cwd".into(),
                    p.root.as_os_str().to_owned(),
                    "--preset".into(),
                    id.into(),
                ]);
            }
        }
    }
    reply(cmd.args(args))
}

pub fn project_for(action: &crate::Action, selected: Option<&Path>) -> Result<Option<Project>> {
    if matches!(action, crate::Action::List { verification: true }) {
        if selected.is_some() {
            return Err("list --verification cannot be combined with --project".into());
        }
        return Ok(None);
    }
    if selected.is_none() {
        match action {
            crate::Action::Qa { args }
                if !matches!(
                    operation(args),
                    "list" | "doctor" | "open" | "run" | "quick" | "replay"
                ) =>
            {
                return Ok(None);
            }
            crate::Action::Profile { args }
                if !matches!(operation(args), "list" | "doctor" | "run") =>
            {
                return Ok(None);
            }
            _ => {}
        }
    }
    Project::discover(selected)
}
