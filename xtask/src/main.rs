//! Repository-only tasks. The same programs can run directly on minimal CI checkouts.
use serde_json::json;
use std::{
    env,
    ffi::OsString,
    path::PathBuf,
    process::{Command, ExitCode},
};

type Step = &'static [&'static str];

struct Task {
    name: &'static str,
    about: &'static str,
    steps: &'static [Step],
}

const fn task(name: &'static str, about: &'static str, steps: &'static [Step]) -> Task {
    Task { name, about, steps }
}

const FMT: Step = &["cargo", "fmt", "--all", "--", "--check"];
const DEPENDENCIES: Step = &["python", "-B", "xtask/check_dependencies.py"];
const MANIFEST: Step = &["python", "-B", "xtask/shaders/verify_pipeline_manifest.py"];
const PHYSICS: Step = &[
    "python",
    "-B",
    "xtask/shaders/build_physics.py",
    "--check-package",
];
const BOOK: Step = &["mdbook", "build", "docs"];
const HTML: Step = &["python", "-B", "xtask/docs/check_html.py", "build/docs"];
const TASKS: &[Task] = &[
    task(
        "check",
        "Format, dependencies, shader inventories and CPU workspace",
        &[
            FMT,
            DEPENDENCIES,
            &[
                "python",
                "-B",
                "xtask/shaders/verify_pipeline_manifest.py",
                "--sources-only",
            ],
            PHYSICS,
            &[
                "cargo",
                "check",
                "--locked",
                "--workspace",
                "--all-targets",
                "--no-default-features",
            ],
        ],
    ),
    task(
        "check deps",
        "Verify engine and game dependency boundaries",
        &[DEPENDENCIES],
    ),
    task("check fmt", "Check workspace formatting", &[FMT]),
    task(
        "check lint",
        "Check the CPU workspace with Clippy",
        &[&[
            "cargo",
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--no-default-features",
            "--",
            "-D",
            "warnings",
        ]],
    ),
    task(
        "check ci",
        "Test CI selection, dependency rules and task cleanup",
        &[
            &["python", "-B", "-m", "unittest", "discover", "-s", "ci"],
            &["python", "-B", "-m", "unittest", "discover", "-s", "xtask"],
            &[
                "python",
                "-B",
                "-m",
                "unittest",
                "discover",
                "-s",
                "xtask/task",
            ],
        ],
    ),
    task(
        "test",
        "Run Cargo tests with forwarded options, e.g. -p sashiko-math",
        &[&["cargo", "test", "--locked"]],
    ),
    task(
        "bench",
        "Run Cargo benchmarks with forwarded options",
        &[&["cargo", "bench", "--locked"]],
    ),
    task(
        "verify webgpu",
        "Exercise real browser WebGPU or DDGI via Playwright",
        &[&["python", "-B", "xtask/verify/webgpu.py"]],
    ),
    task(
        "verify watercolor-webgpu",
        "Build, serve or check Watercolor Lab in a browser",
        &[&["python", "-B", "verification/scenes/watercolor/web.py"]],
    ),
    task(
        "verify m4-buffer",
        "D3D12 buffer graph acceptance (-OutputDirectory DIR)",
        &[&["pwsh", "-NoProfile", "-File", "xtask/verify/m4-buffer.ps1"]],
    ),
    task(
        "verify m4-preparation",
        "D3D12 preparation acceptance (-OutputDirectory DIR)",
        &[&[
            "pwsh",
            "-NoProfile",
            "-File",
            "xtask/verify/m4-preparation.ps1",
        ]],
    ),
    task(
        "shaders verify",
        "Check sources, embedded shaders and locally cooked native files without a compiler",
        &[
            MANIFEST,
            PHYSICS,
            &[
                "python",
                "-B",
                "-m",
                "unittest",
                "discover",
                "-s",
                "xtask/shaders",
            ],
        ],
    ),
    task(
        "shaders abi",
        "Verify the managed shader ABI",
        &[&[
            "pwsh",
            "-NoProfile",
            "-File",
            "xtask/shaders/core/test-managed-abi.ps1",
        ]],
    ),
    task(
        "shaders spirv",
        "Validate SPIR-V files (-Path FILE)",
        &[&[
            "pwsh",
            "-NoProfile",
            "-File",
            "xtask/shaders/validate-spirv.ps1",
        ]],
    ),
    task(
        "shaders core",
        "Rebuild core DXIL and SPIR-V or pass -Verify",
        &[&[
            "pwsh",
            "-NoProfile",
            "-File",
            "xtask/shaders/core/regenerate-dxil.ps1",
        ]],
    ),
    task(
        "shaders cook",
        "Cook reviewed sample shaders for the checkout without changing the approved hashes",
        &[&["python", "-B", "xtask/shaders/cook_samples.py"]],
    ),
    task(
        "shaders materials",
        "Cook reviewed procedural PBR materials or pass --verify",
        &[&["python", "-B", "xtask/shaders/materials.py"]],
    ),
    task(
        "shaders watercolor",
        "Cook or verify the independent watercolor stages",
        &[&["python", "-B", "xtask/shaders/cook_watercolor.py"]],
    ),
    task(
        "shaders standard",
        "Rebuild standard shaders or pass --verify",
        &[&["python", "-B", "xtask/shaders/regenerate_standard.py"]],
    ),
    task(
        "shaders bake",
        "Rebuild lighting shaders or pass -Verify",
        &[&[
            "pwsh",
            "-NoProfile",
            "-File",
            "xtask/shaders/regenerate_bake.ps1",
        ]],
    ),
    task(
        "shaders ddgi",
        "Build DDGI kernels and check the reviewed inventory",
        &[&["python", "-B", "xtask/shaders/build_ddgi.py"]],
    ),
    task(
        "shaders physics",
        "Generate or check physics kernels",
        &[&["python", "-B", "xtask/shaders/build_physics.py"]],
    ),
    task(
        "shaders webgpu",
        "Translate shaders or pass --validate-packaged",
        &[&["python", "-B", "xtask/shaders/webgpu.py"]],
    ),
    task(
        "bindings verify",
        "Compare generated Windows bindings byte by byte",
        &[&[
            "pwsh",
            "-NoProfile",
            "-File",
            "xtask/d3d12-bindings/regenerate.ps1",
            "-Verify",
        ]],
    ),
    task(
        "bindings generate",
        "Replace the generated Windows bindings",
        &[&[
            "pwsh",
            "-NoProfile",
            "-File",
            "xtask/d3d12-bindings/regenerate.ps1",
        ]],
    ),
    task("docs build", "Build the mdBook site", &[BOOK]),
    task(
        "docs check",
        "Build the book and check links and images",
        &[BOOK, HTML],
    ),
    task(
        "docs browser",
        "Check the bundled Mermaid version and render diagrams",
        &[
            &[
                "npm",
                "run",
                "bundle",
                "--prefix",
                "xtask/docs",
                "--",
                "--check",
            ],
            &["npm", "run", "check", "--prefix", "xtask/docs"],
        ],
    ),
    task(
        "task outputs",
        "Inspect BEADS-ID outputs, --apply after closure",
        &[&["python", "-B", "xtask/task/task_outputs.py"]],
    ),
    task(
        "task job",
        "Run a job or notify its originating thread",
        &[&["python", "-B", "xtask/task/thread_completion.py"]],
    ),
];

fn program(name: &str) -> OsString {
    match name {
        "python" => env::var_os("PYTHON")
            .unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into()),
        "npm" if cfg!(windows) => "npm.cmd".into(),
        "cargo" => env::var_os("CARGO").unwrap_or_else(|| "cargo".into()),
        _ => name.into(),
    }
}

fn doctor(machine: bool) {
    let mut checks = Vec::new();
    for (name, purpose) in [
        ("cargo", "Rust builds"),
        ("git", "checkout and worktrees"),
        ("python", "verification and asset utilities"),
        ("pwsh", "Windows validation"),
        ("mdbook", "HTML documentation"),
        ("mdbook-mermaid", "documentation diagrams"),
        ("npm", "Mermaid bundle checks"),
        ("bd", "task output cleanup"),
    ] {
        let result = Command::new(program(name)).arg("--version").output();
        let version = result.ok().filter(|r| r.status.success()).map(|r| {
            String::from_utf8_lossy(&r.stdout)
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned()
        });
        if !machine {
            println!(
                "{name:<18} {:<30} {purpose}",
                version.as_deref().unwrap_or("unavailable")
            );
        }
        checks.push(json!({"name": name, "purpose": purpose, "version": version}));
    }
    if machine {
        println!("{}", json!({"tools": checks}));
    }
}

fn list(prefix: &str, machine: bool) {
    let rows = TASKS.iter().filter(|t| t.name.starts_with(prefix));
    if machine {
        let commands = rows
            .map(|t| json!({"command": t.name, "description": t.about, "steps": t.steps}))
            .collect::<Vec<_>>();
        println!("{}", json!({"commands": commands}));
    } else {
        println!(
            "cargo xtask <task> [options]\n  list [--json]          List tasks and their commands\n  doctor [--json]        Check installed utilities"
        );
        for t in rows {
            println!("  {:<23}{}", t.name, t.about);
        }
    }
}

// A shared target may reuse a binary built by another worktree.
fn checkout(manifest: Option<OsString>) -> PathBuf {
    let dir = manifest
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.ends_with("xtask"))
        .unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    dir.parent().unwrap().to_owned()
}

fn run(args: &[OsString]) -> Result<(), String> {
    let first = args.first().and_then(|a| a.to_str()).unwrap_or_default();
    let second = args.get(1).and_then(|a| a.to_str()).unwrap_or_default();
    if matches!(first, "" | "-h" | "--help" | "list" | "doctor") {
        if args.len() > 2 || !matches!(second, "" | "--json" | "--help" | "-h") {
            return Err("expected list or doctor with optional --json".into());
        }
        if first == "doctor" && !matches!(second, "--help" | "-h") {
            doctor(second == "--json");
        } else {
            list("", second == "--json");
        }
        return Ok(());
    }
    let group = format!("{first} ");
    if matches!(second, "" | "-h" | "--help")
        && TASKS.iter().any(|t| t.name.starts_with(&group))
        && (!second.is_empty() || !TASKS.iter().any(|t| t.name == first))
    {
        list(first, false);
        return Ok(());
    }
    let (task, count) = TASKS
        .iter()
        .find(|t| t.name.strip_prefix(&group) == Some(second))
        .map(|t| (t, 2))
        .or_else(|| TASKS.iter().find(|t| t.name == first).map(|t| (t, 1)))
        .ok_or_else(|| format!("unknown task {first} {second}. Try cargo xtask list"))?;
    let extra = &args[count..];
    if extra.first().is_some_and(|a| a == "--help" || a == "-h") {
        list(task.name, false);
        for step in task.steps {
            println!("  {}", step.join(" "));
        }
        return Ok(());
    }
    if task.steps.len() > 1 && !extra.is_empty() {
        return Err(format!("{} takes no extra arguments", task.name));
    }
    let root = checkout(env::var_os("CARGO_MANIFEST_DIR"));
    for step in task.steps {
        let status = Command::new(program(step[0]))
            .args(&step[1..])
            .args(extra)
            .current_dir(&root)
            .status()
            .map_err(|e| format!("could not start {} ({e}). Try cargo xtask doctor", step[0]))?;
        if !status.success() {
            return Err(format!("{} failed ({status})", step.join(" ")));
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(&env::args_os().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_target_uses_the_invoking_checkout() {
        let other = env::temp_dir().join("another Sashiko checkout");
        assert_eq!(checkout(Some(other.join("xtask").into())), other);
        // An unrelated Cargo process may also start the executable directly.
        assert_eq!(checkout(Some(other.join("game").into())), checkout(None));
    }
}
