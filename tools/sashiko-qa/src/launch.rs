//! The executable and data directory come from the invoking user. A scenario
//! or replay cannot select an executable, arbitrary arguments or an output path.
use super::{Config, ScenarioArgs, pipe, report};
#[cfg(test)]
mod tests;
use sashiko_qa::{
    Action, Request, Result, Run, Scenario, VIEWS, digest, read_json, run_spec, write_json,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const PRESETS: [(&str, &str); 5] = [
    ("valley", "play"),
    ("valley-walk", "play"),
    ("valley-forest", "forest"),
    ("valley-lod", "lod"),
    ("valley-terrain", "terrain"),
];

pub fn list() -> Value {
    json!({"presets":PRESETS.map(|(name,route)|json!({"name":name,"route":route})),
        "defaults":Scenario::default(),"views":VIEWS,"actions":["input","camera","track"],
        "backends":["d3d12","vulkan"],"history_reasons":sashiko_qa::TAA_FLAGS,
        "metrics":sashiko_qa::Metrics::default(),"coordinates":"top-left scene pixel","version":1})
}

fn scenario(a: ScenarioArgs) -> Result<Scenario> {
    let preset = a.preset.as_deref().unwrap_or("valley");
    let mut s: Scenario = if let Some(p) = &a.scenario {
        toml::from_str(&fs::read_to_string(p)?)?
    } else {
        let route = PRESETS
            .iter()
            .find(|&&(name, _)| name == preset)
            .ok_or("unknown preset")?
            .1;
        Scenario {
            route: route.into(),
            ..Scenario::default()
        }
    };
    if let Some(v) = a.warmup {
        s.warmup = v
    }
    if let Some(v) = a.frames {
        s.frames = v
    }
    if let Some(v) = a.limit_mib {
        s.limit_mib = v
    }
    if a.only {
        s.save_events = false;
    }
    if !a.save.is_empty() {
        s.save = a.save;
    }
    s.validate()?;
    if s.save.is_empty() && a.scenario.is_none() {
        s.save.push([s.warmup + 1, (s.warmup + 3).min(s.end())]);
    }
    if let Some(path) = a.tape {
        if s.route != "play" || !s.actions.is_empty() {
            return Err("use --tape with an empty play scenario".into());
        }
        let tape: Value = read_json(&path)?;
        s.actions.push(Action::Input {
            tick: 1,
            command: json!({"op":"input.replay","tape":tape}),
        })
    } else if a.scenario.is_none() {
        for down in [true, false] {
            s.actions.push(Action::Input {
                tick: 1,
                command: json!({"op":"input.key","key":"Enter","down":down}),
            });
        }
        if preset == "valley-walk" {
            s.actions.push(Action::Input {
                tick: s.warmup + 1,
                command: json!({"op":"input.key","key":"W","down":true}),
            });
        }
    }
    s.validate()?;
    Ok(s)
}

fn git(args: &[&str]) -> Option<String> {
    let r = Command::new("git").args(args).output().ok()?;
    r.status
        .success()
        .then(|| String::from_utf8_lossy(&r.stdout).trim().to_string())
}

fn output(c: &Config, id: &str, assets: &Path) -> Result<PathBuf> {
    let path = if let Some(p) = &c.output {
        std::path::absolute(p)?
    } else {
        let issue = c
            .issue
            .clone()
            .or_else(|| env::var("SASHIKO_QA_ISSUE").ok())
            .ok_or("set --output <new directory> or --issue <beads-id>")?;
        if issue.is_empty()
            || issue.starts_with('.')
            || issue.ends_with('.')
            || !issue
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        {
            return Err("invalid issue id".into());
        }
        let common = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .ok_or("outside a checkout, set --output")?;
        Path::new(&common)
            .parent()
            .ok_or("missing checkout")?
            .join("task-runs")
            .join(issue)
            .join(format!("qa-{id}"))
    };
    // Resolve an existing ancestor so a junction cannot silently place a
    // run inside the game data being fingerprinted.
    let parent = path.parent().ok_or("expected a new directory")?;
    let base = parent
        .ancestors()
        .find(|p| p.is_dir())
        .ok_or("missing output root")?;
    if fs::canonicalize(base)?.starts_with(fs::canonicalize(assets)?) {
        return Err("keep QA output outside the game assets".into());
    }
    fs::create_dir_all(parent)?;
    fs::create_dir(&path).map_err(|e| format!("create {}: {e}", path.display()))?;
    Ok(path)
}

fn fingerprint(root: &Path, skip: Option<&str>, require_files: bool) -> Result<String> {
    fn collect(
        root: &Path,
        p: &Path,
        skip: Option<&str>,
        out: &mut Vec<(String, String)>,
    ) -> Result<()> {
        for entry in fs::read_dir(p)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            let path = entry.path();
            let relative = path
                .strip_prefix(root)?
                .to_str()
                .ok_or("non-Unicode asset path")?
                .replace('\\', "/");
            if Some(relative.as_str()) == skip {
                continue;
            }
            if ty.is_file() {
                out.push((relative, digest(File::open(path)?)?));
            } else if ty.is_dir() {
                collect(root, &path, skip, out)?;
            } else {
                return Err(format!("not a regular asset: {relative}").into());
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    collect(root, root, skip, &mut files)?;
    if require_files && files.is_empty() {
        return Err(format!("no files under {}", root.display()).into());
    }
    files.sort_unstable();
    digest(serde_json::to_vec(&files)?.as_slice())
}

struct Host {
    exe: PathBuf,
    assets: PathBuf,
}
impl Host {
    fn resolve(c: &Config) -> Result<Self> {
        let exe = c
            .exe
            .clone()
            .unwrap_or(env::current_exe()?.with_file_name("echoes-of-the-valley.exe"));
        let assets = c
            .assets
            .clone()
            .or_else(|| env::var_os("SASHIKO_VALLEY_ASSETS").map(PathBuf::from))
            .ok_or("set --assets or SASHIKO_VALLEY_ASSETS")?;
        if !exe.is_file() {
            return Err(format!("build a visual-qa host or set --exe ({})", exe.display()).into());
        }
        Ok(Self {
            exe: std::path::absolute(exe)?,
            assets: std::path::absolute(assets)?,
        })
    }
    fn spec(&self, scenario: Scenario, api: &str) -> Result<Run> {
        let rev = git(&["rev-parse", "HEAD"]).unwrap_or_else(|| "unknown".to_owned());
        let dirty = git(&["status", "--short"]).map(|s| !s.is_empty());
        // A host with embedded content still fingerprints a deliberately
        // empty tree. A missing directory is always an error.
        let valley = scenario.game == "valley";
        Ok(Run {
            scenario,
            api: api.into(),
            session: pipe::id()?,
            build: rev,
            assets_sha256: fingerprint(&self.assets, Some("shaders"), valley)?,
            shaders_sha256: fingerprint(&self.assets.join("shaders").join(api), None, valley)?,
            executable_sha256: digest(File::open(&self.exe)?)?,
            machine: json!({"os":env::consts::OS,"arch":env::consts::ARCH,"checkout_dirty":dirty}),
        })
    }
}

pub fn doctor(c: &Config, scenario: Option<&Path>) -> Result<Value> {
    let spec = match scenario {
        Some(path) => toml::from_str::<Scenario>(&fs::read_to_string(path)?)?,
        None => Scenario::default(),
    };
    spec.validate()?;
    let host = Host::resolve(c)?;
    let run = host.spec(spec, c.api.as_deref().unwrap_or("d3d12"))?;
    Ok(
        json!({"game":run.scenario.game,"route":run.scenario.route,"exe":host.exe,"assets":host.assets,"build":run.build,"api":run.api,
        "executable_sha256":run.executable_sha256,"assets_sha256":run.assets_sha256,
        "shaders_sha256":run.shaders_sha256,"machine":run.machine,"interactive":cfg!(windows)}),
    )
}

pub fn replay(
    c: &Config,
    run: &Path,
    range: Option<(u32, u32)>,
    limit_mib: Option<u32>,
) -> Result<Value> {
    let previous = run_spec(run)?;
    let s: Scenario = read_json(&run.join("replay.json"))?;
    let summary: sashiko_qa::Summary = read_json(&run.join("summary.json"))?;
    let mut interval = if let Some((from, frames)) = range {
        s.interval(from, frames)?
    } else {
        let first = *summary.missing.iter().min().ok_or("no missing frames")?;
        let last = *summary.missing.iter().max().unwrap();
        if first == 0 || last > summary.checked {
            return Err("invalid list of missing frames".into());
        }
        let mut missing = s.interval(first, last - (first - 1))?;
        missing.save = summary.missing.iter().map(|&n| [n, n]).collect();
        missing
    };
    if interval.end() > summary.checked {
        return Err("requested interval was not recorded".into());
    }
    if let Some(limit) = limit_mib {
        interval.limit_mib = limit;
    }
    interval.validate()?;
    execute(c, interval, false, Some(&previous))
}

pub fn start(c: &Config, args: ScenarioArgs, live: bool) -> Result<Value> {
    execute(c, scenario(args)?, live, None)
}

// A host may fail during initialization, before it can send a protocol
// reply. Keep the actionable error in the CLI response even then, without
// copying the entire stderr stream into an agent's context.
fn launch_error(root: &Path, error: impl std::fmt::Display) -> String {
    let reason = (|| {
        let mut file = File::open(root.join("host.log")).ok()?;
        let end = file.metadata().ok()?.len();
        file.seek(SeekFrom::Start(end.saturating_sub(4096))).ok()?;
        let mut tail = String::new();
        file.take(4096).read_to_string(&mut tail).ok()?;
        tail.lines()
            .rev()
            .find_map(|line| line.strip_prefix("Error: "))
            .map(|line| line.chars().take(512).collect::<String>())
    })();
    let hint = reason.map_or_else(String::new, |s| format!(" ({s})"));
    format!("{}: {error}{hint} (see host.log)", root.display())
}

fn execute(c: &Config, s: Scenario, live: bool, previous: Option<&Run>) -> Result<Value> {
    if !cfg!(windows) {
        return Err("launching the desktop QA host requires Windows".into());
    }
    if !live && s.save.iter().any(|&[_, b]| b > s.end()) {
        return Err("save interval exceeds run duration".into());
    }
    let host = Host::resolve(c)?;
    let api = c
        .api
        .as_deref()
        .or_else(|| previous.map(|r| r.api.as_str()))
        .unwrap_or("d3d12");
    if !matches!(api, "vulkan" | "d3d12") {
        return Err("invalid backend".into());
    }
    let run = host.spec(s, api)?;
    let root = output(c, &run.session, &host.assets)?;
    write_json(&root.join("run.json"), &run)?;
    let start = || -> Result<Value> {
        if live {
            let mut cmd = Command::new(env::current_exe()?);
            cmd.arg("serve")
                .arg(&root)
                .arg("--exe")
                .arg(&host.exe)
                .arg("--assets")
                .arg(&host.assets)
                .arg("--session")
                .arg(&run.session)
                .stdin(Stdio::null())
                .stdout(File::create_new(root.join("broker.json"))?)
                .stderr(File::create_new(root.join("broker.log"))?);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                // A PowerShell pipeline waits for every copy of its write
                // handle. Do not let the long-lived broker keep one alive
                // after this short-lived "open" client has returned.
                use std::os::windows::io::AsRawHandle;
                use windows_sys::Win32::{
                    Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation},
                    Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
                };
                for h in [
                    std::io::stdout().as_raw_handle(),
                    std::io::stderr().as_raw_handle(),
                    std::io::stdin().as_raw_handle(),
                ] {
                    // SAFETY: This client owns its standard streams through
                    // spawn. No handle is closed or transferred by this call.
                    if unsafe {
                        GetFileType(h) == FILE_TYPE_PIPE
                            && SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0) == 0
                    } {
                        return Err(std::io::Error::last_os_error().into());
                    }
                }
                cmd.creation_flags(0x08000000);
            }
            let mut broker = cmd.spawn()?;
            let start = Instant::now();
            loop {
                if let Ok(mut status) = pipe::client(&run.session, &Request::Status) {
                    status["session"] = json!(run.session);
                    status["run"] = json!(root);
                    return Ok(status);
                }
                if let Some(code) = broker.try_wait()? {
                    return Err(format!("broker exited ({code}), see broker.json").into());
                }
                if start.elapsed() > Duration::from_secs(600) {
                    return Err(
                        format!("startup timeout, check status --session {}", run.session).into(),
                    );
                }
            }
        }
        let mut game = Game::launch(&host, &root, &run)?;
        game.drive(Request::Step {
            ticks: run.scenario.end(),
        })?;
        game.close(&root)
    };
    let mut answer = start().map_err(|e| launch_error(&root, e))?;
    if let Some(p) = previous {
        answer["same_build"] = json!(p.executable_sha256 == run.executable_sha256);
        answer["same_data"] =
            json!(p.assets_sha256 == run.assets_sha256 && p.shaders_sha256 == run.shaders_sha256);
    }
    Ok(answer)
}

pub fn serve(c: &Config, root: &Path, id: &str) -> Result<Value> {
    let spec = run_spec(root)?;
    if id != spec.session {
        return Err("session mismatch".into());
    }
    let mut game = Game::launch(&Host::resolve(c)?, root, &spec)?;
    game.drive(Request::Step {
        ticks: spec.scenario.warmup + 1,
    })?;
    let game = RefCell::new(game);
    let result = pipe::serve(
        id.into(),
        |req| {
            let mut game = game.borrow_mut();
            if matches!(req, Request::Close) {
                game.close(root)
            } else {
                game.drive(req)
            }
        },
        || matches!(game.borrow_mut().child.try_wait(), Ok(None)),
    );
    if let Err(e) = result {
        let _ = game.borrow_mut().close(root);
        return Err(e);
    }
    report::summary(root)
}

struct Game {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
    serial: u64,
}
impl Drop for Game {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Game {
    fn launch(host: &Host, root: &Path, run: &Run) -> Result<Self> {
        let mut cmd = Command::new(&host.exe);
        cmd.arg("--inspect-stdio")
            .arg("--mute")
            .arg("--visual-qa")
            .arg(root)
            .arg("--assets")
            .arg(&host.assets);
        if run.api == "vulkan" {
            cmd.arg("--vulkan");
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(File::create_new(root.join("host.log"))?)
            .spawn()?;
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (send, lines) = mpsc::sync_channel(4);
        let mut game = Self {
            child,
            stdin,
            lines,
            serial: 0,
        };
        thread::Builder::new()
            .name("qa replies".into())
            .spawn(move || {
                let mut r = BufReader::new(stdout);
                loop {
                    let mut line = String::new();
                    if !matches!(r.by_ref().take(65536).read_line(&mut line), Ok(1..))
                        || !line.ends_with('\n')
                        || send.send(line).is_err()
                    {
                        break;
                    }
                }
            })?;
        let hello = game.call(None)?;
        if hello["quality"]["version"] != 1 || hello["quality"]["game"] != run.scenario.game {
            return Err("expected a matching visual-qa host, version 1".into());
        }
        write_json(&root.join("capabilities.json"), &hello["quality"])?;
        Ok(game)
    }
    fn call(&mut self, cmd: Option<&Request>) -> Result<Value> {
        self.serial += 1;
        let id = self.serial.to_string();
        let request = match cmd {
            None => json!({"id":id,"op":"hello"}),
            Some(c) => json!({"id":id,"op":"quality","request":c}),
        };
        writeln!(self.stdin, "{request}")?;
        self.stdin.flush()?;
        let line = self.lines.recv_timeout(Duration::from_secs(
            if cmd.is_none() || matches!(cmd, Some(Request::Status)) {
                330
            } else {
                60
            },
        ))?;
        let mut reply: Value = serde_json::from_str(&line)?;
        if reply["id"] != id || reply["ok"] != true {
            return Err(format!("inspector: {}", reply["error"]).into());
        }
        Ok(reply["result"].take())
    }
    fn drive(&mut self, req: Request) -> Result<Value> {
        let mut status = self.call(Some(&req))?;
        if matches!(
            req,
            Request::Step { .. }
                | Request::Pause
                | Request::Capture { .. }
                | Request::Recapture { .. }
        ) {
            let mut progress = Instant::now();
            while status["paused"] != true {
                if progress.elapsed() > Duration::from_secs(330) {
                    return Err("frame progress timeout".into());
                }
                thread::sleep(Duration::from_millis(40));
                let next = self.call(Some(&Request::Status))?;
                if next["frame"] != status["frame"] {
                    progress = Instant::now();
                }
                status = next;
            }
        }
        Ok(status)
    }
    fn close(&mut self, root: &Path) -> Result<Value> {
        let response = self.call(Some(&Request::Close))?;
        let root = response["run"]
            .as_str()
            .map(Path::new)
            .filter(|p| p.starts_with(root))
            .unwrap_or(root);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(330) {
            if let Some(exit) = self.child.try_wait()? {
                if !exit.success() {
                    return Err(format!("host exited {exit}").into());
                }
                let mut v = report::summary(root)?;
                v["closed"] = json!(true);
                return Ok(v);
            }
            thread::sleep(Duration::from_millis(30));
        }
        Err("host did not finish writing evidence".into())
    }
}
