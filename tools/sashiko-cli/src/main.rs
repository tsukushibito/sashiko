//! Development entry point for Sashiko projects. Each controller remains a
//! separate process with its own protocol, lifetime and dependencies.
use clap::{Args, CommandFactory, Parser, Subcommand};
use serde_json::{Value, json};
use std::{env, ffi::OsString, path::PathBuf, process::ExitCode};

mod diagnostics;
mod process;
mod production;
mod project;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(
    name = "sashiko",
    about = "Discover and operate Sashiko projects",
    version
)]
struct Cli {
    /// Project directory or sashiko.toml. Defaults to the nearest ancestor.
    #[arg(long, global = true)]
    project: Option<PathBuf>,
    /// Print one JSON document on stdout. Progress goes to stderr.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// List operations and project recipes, or discover workspace examples.
    List {
        /// Discover verification projects across the workspace.
        #[arg(long)]
        verification: bool,
    },
    /// Check project files and local prerequisites without launching a game.
    Doctor,
    /// Open or validate a project-owned plant by stable catalog ID.
    Vegetation {
        #[arg(value_parser=["edit","validate"])]
        operation: String,
        /// Use the library in this landscape directory.
        #[arg(long)]
        data: Option<PathBuf>,
        id: String,
        #[arg(last = true)]
        args: Vec<OsString>,
    },
    /// Edit or check the project's terrain workspace.
    Terrain {
        #[arg(value_parser=["edit","validate"])]
        operation: String,
        /// Use a separate source, asset library and review workspace.
        #[arg(long)]
        data: Option<PathBuf>,
        #[arg(long)]
        assets: Option<PathBuf>,
        #[arg(long)]
        workspace: Option<PathBuf>,
        #[arg(last = true)]
        args: Vec<OsString>,
    },
    /// Prepare assets with the project's graph or custom preparer.
    Cook(CookArgs),
    /// Launch a release build. Place extra game arguments after --.
    Run(HostArgs),
    /// Connect to live NDJSON on stdio. With --json send one request (default hello).
    Inspect {
        #[command(flatten)]
        host: HostArgs,
        /// Single JSON inspector request, e.g. '{"op":"hello"}'.
        #[arg(long)]
        request: Option<String>,
    },
    /// QA controller. Try qa list, qa quick, qa run NAME, qa summary RUN or qa diff.
    #[command(
        trailing_var_arg = true,
        after_help = "Launch: doctor [NAME], quick, run [NAME], open [NAME], replay RUN\nRead: summary, issues, timeline, objects, inspect, analyze, compare, diff\nUse qa list to see the project's scenarios. Pass --assets DIR and --output DIR to record."
    )]
    Qa {
        #[arg(allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
    /// Frame profiler. Try profile list, profile run NAME or profile compare A B.
    #[command(
        trailing_var_arg = true,
        after_help = "Capture: doctor [NAME], run NAME --assets DIR --output DIR [--mode baseline|frame|tracy]\nRead: index, summary, slow, frame, timeline, overview, breakdown, compare, zones, callers\nUse profile list to see the project's presets."
    )]
    Profile {
        #[arg(allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
    /// Assemble the game's deliverable and verify the declared result.
    Package(PackageArgs),
}

#[derive(Args)]
struct HostArgs {
    #[arg(long)]
    assets: Option<PathBuf>,
    /// Already built executable implementing this project's host contract.
    #[arg(long)]
    exe: Option<PathBuf>,
    #[arg(last = true)]
    args: Vec<OsString>,
}

#[derive(Args)]
struct CookArgs {
    #[arg(long)]
    output: PathBuf,
    /// Override the default sashiko-assets.toml target.
    #[arg(long)]
    target: Option<String>,
    #[arg(long)]
    profile: Option<String>,
    /// Use only materialized files and a project-local cache, without Git.
    #[arg(long)]
    local: bool,
    #[arg(last = true)]
    args: Vec<OsString>,
}

#[derive(Args)]
struct PackageArgs {
    #[arg(long)]
    output: PathBuf,
    #[arg(long)]
    assets: Option<PathBuf>,
    #[arg(last = true)]
    args: Vec<OsString>,
}

fn catalog(selected: Option<&project::Project>, verification: bool) -> Result<Value> {
    let commands: Vec<_> = Cli::command()
        .get_subcommands()
        .map(|s| {
            json!({
                "name":s.get_name(),"about":s.get_about().map(|v|v.to_string())
            })
        })
        .collect();
    let projects = if let Some(p) = selected {
        vec![p.describe()]
    } else {
        let area = if verification {
            "verification"
        } else {
            "examples"
        };
        project::workspace_projects(&process::root(), area)?
    };
    Ok(json!({"version":1,"commands":commands,"projects":projects}))
}

fn execute(cli: Cli) -> Result<(Value, u8)> {
    let project = diagnostics::project_for(&cli.action, cli.project.as_deref())?;
    let p = || {
        project
            .as_ref()
            .ok_or("select --project DIR or run from a project directory. Try sashiko list")
    };
    use Action::*;
    let value = match cli.action {
        List { verification } => catalog(project.as_ref(), verification)?,
        Doctor => process::doctor(project.as_ref())?,
        Vegetation {
            operation,
            data,
            id,
            args,
        } => {
            let project = p()?;
            let folder = data.as_deref().unwrap_or(&project.root);
            if id.is_empty()
                || !id.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
                })
            {
                return Err("invalid vegetation id".into());
            }
            let features = if operation == "edit" {
                vec!["desktop".to_string()]
            } else {
                Vec::new()
            };
            let exe = process::tool("sashiko-vegetation-studio", "vegetation", &features)?;
            let mut cmd = std::process::Command::new(exe);
            cmd.arg("--library").arg(folder.join("assets")).args([
                operation.as_str(),
                "--preset",
                &id,
            ]);
            if operation == "edit" {
                cmd.arg("--out")
                    .arg(folder.join("assets/vegetation").join(&id));
            }
            process::logged(cmd.args(args), cli.json)?;
            json!({"id":id,"operation":operation})
        }
        Terrain {
            operation,
            data,
            assets,
            workspace,
            args,
        } => {
            let project = p()?;
            let run = operation == "edit";
            // The host creates a private case under the capture directory.
            // Never pass the project's mutable workspace to that workflow.
            let check = args.iter().enumerate().find_map(|(i, arg)| {
                if arg == "--studio-check" {
                    args.get(i + 1).map(PathBuf::from)
                } else {
                    arg.to_str()?
                        .strip_prefix("--studio-check=")
                        .map(PathBuf::from)
                }
            });
            if check.is_some() && (!run || workspace.is_some()) {
                return Err("--studio-check requires terrain edit without --workspace".into());
            }
            let features = if run {
                vec!["native".to_owned()]
            } else {
                vec![]
            };
            let exe = if check.is_some() {
                process::tool("terrain-lab", "terrain-lab", &features)?
            } else {
                process::tool("sashiko-terrain-editor", "terrain-editor", &features)?
            };
            let mut cmd = std::process::Command::new(exe);
            let root = data.as_deref().unwrap_or(&project.root);
            let source = root.join(if project.name == "terrain-lab" && data.is_none() {
                "ravine.json"
            } else {
                "terrain.json"
            });
            let folder = if let Some(ref out) = check {
                out.join("case")
            } else {
                let path = workspace.unwrap_or_else(|| root.join(".sashiko/terrain"));
                cmd.arg("--workspace").arg(&path);
                path
            };
            cmd.arg("--source").arg(&source);
            if run {
                if check.is_none() {
                    cmd.env(
                        "SASHIKO_VEGETATION",
                        process::tool(
                            "sashiko-vegetation-studio",
                            "vegetation",
                            &["desktop".into()],
                        )?,
                    );
                }
                cmd.env(
                    "SASHIKO_TERRAIN_LIBRARY",
                    process::root().join("tools/sashiko-asset-cook/python/terrain_library.py"),
                )
                .env("SASHIKO_TERRAIN_MATERIALS", root.join("assets"));
                let preview = assets.unwrap_or_else(|| root.join(".sashiko/assets"));
                let bare=check.is_some() && !args.iter().any(|a|a=="--bare-ground")
                    && serde_json::from_slice::<serde_json::Value>(&std::fs::read(&source)?)?["scene"]["plants"]
                        .as_array().is_none_or(Vec::is_empty);
                cmd.arg("--assets")
                    .arg(preview)
                    .args(bare.then_some("--bare-ground"))
                    .args(args);
            } else {
                cmd.args(["review", "validate"]);
            }
            process::logged(&mut cmd, cli.json)?;
            json!({"workspace":folder,"operation":operation})
        }
        Cook(opts) => production::cook(p()?, opts, cli.json)?,
        Package(opts) => production::package(p()?, opts, cli.json)?,
        Run(host) => {
            let p = p()?;
            let config = p.run.as_ref().ok_or_else(|| p.missing("run"))?;
            let mut cmd = process::host_command(p, config, host.exe, host.assets, host.args)?;
            process::logged(&mut cmd, cli.json)?;
            if cli.json {
                json!({"project":p.name,"executable":cmd.get_program().to_string_lossy()})
            } else {
                Value::Null
            }
        }
        Inspect { host, request } => {
            let p = p()?;
            let config = p.inspect.as_ref().ok_or_else(|| p.missing("inspect"))?;
            let mut cmd = process::host_command(p, config, host.exe, host.assets, host.args)?;
            if request.is_some() || cli.json {
                return process::request(
                    &mut cmd,
                    request.as_deref().unwrap_or(r#"{"op":"hello"}"#),
                );
            }
            process::logged(&mut cmd, false)?;
            Value::Null
        }
        Qa { args } => return diagnostics::qa(project.as_ref(), args, cli.json),
        Profile { args } => return diagnostics::profile(project.as_ref(), args, cli.json),
    };
    Ok((value, 0))
}

// Pass all controller arguments through verbatim except the two global CLI
// options. An explicit -- terminates global option processing.
fn globals(input: impl IntoIterator<Item = OsString>) -> (Vec<OsString>, bool) {
    let mut iter = input.into_iter();
    let mut prefix = Vec::from_iter(iter.next());
    let mut rest = Vec::new();
    let mut json = false;
    while let Some(arg) = iter.next() {
        if arg == "--" {
            rest.push(arg);
            rest.extend(iter);
            break;
        }
        if arg == "--json" {
            json = true;
            prefix.push(arg);
        } else if arg == "--project" {
            prefix.push(arg);
            prefix.extend(iter.next());
        } else if arg.to_string_lossy().starts_with("--project=") {
            prefix.push(arg);
        } else {
            rest.push(arg);
        }
    }
    prefix.extend(rest);
    (prefix, json)
}

fn main() -> ExitCode {
    let (args, json) = globals(env::args_os());
    let result = match Cli::try_parse_from(args) {
        Ok(cli) => execute(cli),
        Err(e) if !json => e.exit(),
        Err(e) if e.exit_code() == 0 => Ok((json!({"help":e.to_string()}), 0)),
        Err(e) => Err(e.into()),
    };
    let (mut value, status) = result.unwrap_or_else(|e| {
        (
            json!({"error":e.to_string(),
        "next":"Run cargo sashiko list or cargo sashiko <command> --help."}),
            1,
        )
    });
    if let Some(fields) = value.as_object_mut() {
        fields.entry("ok").or_insert(Value::Bool(status == 0));
    } else if json {
        value = json!({"ok":status==0,"items":value});
    }
    if json {
        println!("{value}");
    } else if let Some(error) = value.get("error").and_then(Value::as_str) {
        eprintln!("sashiko: {error}");
    } else if let Some(list) = value.get("projects").and_then(Value::as_array) {
        for p in list {
            let operations = p["operations"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>();
            println!(
                "{}  [{}]\n  {}",
                p["name"].as_str().unwrap(),
                operations.join(", "),
                p["root"].as_str().unwrap()
            );
        }
        println!("Use --project DIR, or enter the project directory. Try qa list or profile list.");
        println!("Use list --verification to find focused checks in the workspace.");
    } else if !value.is_null() {
        println!("{}", serde_json::to_string_pretty(&value).unwrap());
    }
    ExitCode::from(status)
}
