//! Child protocols. Keep build progress and script logs separate from the
//! caller's JSON or inspector stream. Never reconstruct a shell command.
use crate::{Result, project::Project};
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsString,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

// Cargo can reuse a binary from a sibling worktree with a shared target.
pub fn root() -> PathBuf {
    let dir = env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.ends_with("tools/sashiko-cli"))
        .unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    dir.ancestors().nth(2).unwrap().to_owned()
}

fn cargo() -> OsString {
    env::var_os("CARGO").unwrap_or_else(|| "cargo".into())
}

fn python() -> OsString {
    env::var_os("PYTHON").unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into())
}

pub fn script(path: impl AsRef<Path>) -> Command {
    let mut cmd = Command::new(python());
    cmd.arg("-B").arg(path.as_ref());
    cmd
}

pub fn doctor(project: Option<&Project>) -> Result<Value> {
    let probe = |program: OsString| -> Option<String> {
        let result = Command::new(program).arg("--version").output().ok()?;
        result
            .status
            .success()
            .then(|| String::from_utf8_lossy(&result.stdout).trim().to_owned())
    };
    let rust = probe(cargo()).ok_or("Cargo not found, install the workspace Rust toolchain")?;
    let py = probe(python());
    let needs_python =
        project.is_some_and(|p| p.cook.is_some() || p.package.is_some() || p.profile.is_some());
    if needs_python && py.is_none() {
        return Err("Python is required for this project. Set PYTHON to its interpreter.".into());
    }
    let next = match project {
        None => "Run cargo sashiko list and select a project with --project DIR.",
        Some(p) if p.qa.is_some() => "Check prepared assets with qa doctor --assets DIR.",
        Some(p) if p.profile.is_some() => "Choose a preset with profile list.",
        Some(_) => "See project.operations for available commands.",
    };
    Ok(
        json!({"project":project.map(Project::describe),"cargo":rust,"python":py,
        "platform":env::consts::OS,"architecture":env::consts::ARCH,"source":root(),
        "qa_desktop":cfg!(windows),"profile_capture":cfg!(windows),
        "next":next}),
    )
}

pub fn game(p: &Project, features: &[String]) -> Result<PathBuf> {
    build(&p.root, &p.name, p.bin(), features)
}

pub fn tool(package: &str, binary: &str, features: &[String]) -> Result<PathBuf> {
    build(&root(), package, binary, features)
}

fn build(dir: &Path, package: &str, binary: &str, features: &[String]) -> Result<PathBuf> {
    let mut cmd = Command::new(cargo());
    cmd.current_dir(dir).args([
        "build",
        "--release",
        "--locked",
        "--message-format=json-render-diagnostics",
        "--package",
        package,
        "--bin",
        binary,
    ]);
    if !features.is_empty() {
        cmd.arg("--features").arg(features.join(","));
    }
    let result = cmd.output()?;
    std::io::stderr().write_all(&result.stderr)?;
    if !result.status.success() {
        return Err(format!(
            "Cargo build failed for {package}/{binary} ({})",
            result.status
        )
        .into());
    }
    let mut exe = None;
    for line in result.stdout.lines() {
        let item: Value = serde_json::from_str(&line?)?;
        if item["reason"] == "compiler-artifact"
            && item["target"]["name"] == binary
            && let Some(path) = item["executable"].as_str()
        {
            exe = Some(PathBuf::from(path));
        }
    }
    exe.filter(|p| p.is_file())
        .ok_or_else(|| format!("no executable reported by Cargo for {binary}").into())
}

/// Copy standard output as it arrives, so a long-running game or preparer does
/// not buffer all its logs in memory. Diagnostics always go to standard error.
pub fn logged(cmd: &mut Command, json: bool) -> Result<()> {
    let status = if json {
        let mut child = cmd.stdout(Stdio::piped()).spawn()?;
        std::io::copy(&mut child.stdout.take().unwrap(), &mut std::io::stderr())?;
        child.wait()?
    } else {
        cmd.status()?
    };
    if !status.success() {
        return Err(format!("{} failed ({status})", cmd.get_program().to_string_lossy()).into());
    }
    Ok(())
}

/// QA, including its verdict exit codes, and the profiler already speak JSON.
pub fn reply(cmd: &mut Command) -> Result<(Value, u8)> {
    let result = cmd.output()?;
    let status = result
        .status
        .code()
        .and_then(|v| u8::try_from(v).ok())
        .unwrap_or(1);
    let text = String::from_utf8_lossy(&result.stderr);
    if !result.stderr.is_empty() {
        eprint!("{text}");
    }
    if let Ok(value) = serde_json::from_slice::<Value>(&result.stdout) {
        return Ok((value, status));
    }
    if !result.status.success() {
        if let Ok(error) = serde_json::from_slice::<Value>(&result.stderr) {
            return Ok((error, status));
        }
        return Err(format!("{}: {}", cmd.get_program().to_string_lossy(), text.trim()).into());
    }
    Err("child did not return a JSON document".into())
}

pub fn host_command(
    p: &Project,
    host: &crate::project::Host,
    exe: Option<PathBuf>,
    assets: Option<PathBuf>,
    extra: Vec<OsString>,
) -> Result<Command> {
    let mut args = Vec::new();
    let mut bound = false;
    for arg in &host.args {
        if arg == "{assets}" {
            let path = assets
                .as_ref()
                .ok_or("this operation requires --assets DIR")?;
            if !path.is_dir() {
                return Err(format!("missing assets: {}", path.display()).into());
            }
            args.push(std::path::absolute(path)?.into_os_string());
            bound = true;
        } else {
            args.push(arg.into());
        }
    }
    if assets.is_some() && !bound {
        return Err("this host does not declare an {assets} argument".into());
    }
    let target = match exe {
        Some(path) => std::path::absolute(path)?,
        None => game(p, &host.features)?,
    };
    let mut cmd = Command::new(target);
    cmd.current_dir(&p.root).args(args).args(extra);
    Ok(cmd)
}

struct Session(Child);
impl Drop for Session {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// For a single query close stdin and wait for the corresponding id. The
/// ordinary inspect operation inherits the caller's live NDJSON pipes.
pub fn request(cmd: &mut Command, input: &str) -> Result<(Value, u8)> {
    let mut request: Value = serde_json::from_str(input)?;
    if !request["op"].is_string() {
        return Err("expected an inspector object with an op".into());
    }
    if request.get("id").is_none() {
        request["id"] = json!("1");
    }
    if !request["id"].is_string() {
        return Err("expected a string request id".into());
    }
    let mut child = Session(cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?);
    let mut stdin = child.0.stdin.take().unwrap();
    let out = child.0.stdout.take().unwrap();
    let expected = request["id"].clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let query = || -> Result<Value> {
            writeln!(stdin, "{request}")?;
            drop(stdin);
            for line in BufReader::new(out.take(8 << 20)).lines() {
                let reply: Value = serde_json::from_str(&line?)?;
                if reply["id"] == expected {
                    return Ok(reply);
                }
            }
            Err("inspector closed without replying to this id".into())
        };
        let _ = tx.send(query().map_err(|e| e.to_string()));
    });
    let value = rx.recv_timeout(Duration::from_secs(60))??;
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.0.try_wait()? {
            if !status.success() {
                return Err(format!("inspector exited with {status}").into());
            }
            break;
        }
        if Instant::now() >= until {
            return Err("inspector did not close after EOF".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let code = u8::from(value["ok"] != true);
    Ok((value, code))
}
