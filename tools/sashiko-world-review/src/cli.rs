//! UTF-8 JSON handoff for local tools. The same Review methods back the GUI.
use crate::{
    Decision, Mode, Note, Project, Proposal, RenderRequest, Result, Review, Scope, Viewpoint,
    invalid, storage,
};
use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Clone, Debug)]
pub struct GuiOptions {
    pub assets: Option<PathBuf>,
    pub inbox: Option<PathBuf>,
    pub review: Option<PathBuf>,
    pub backend: String,
    pub froxel: Option<String>,
    pub capture_ui: Option<PathBuf>,
}

/// Only the desktop adapter needs to initialize a renderer.
pub trait Display {
    fn gui(&self, _project: &Project, _options: GuiOptions) -> Result<()> {
        Err(invalid("Windows と review 機能付きのビルドが必要です。"))
    }
    fn render(&self, _assets: &Path, _backend: &str, _request: RenderRequest) -> Result<()> {
        Err(invalid("Windows と review 機能付きのビルドが必要です。"))
    }
}

fn parser(name: &'static str) -> Command {
    let option = |n: &'static str| Arg::new(n).long(n);
    let path = |n: &'static str| option(n).value_parser(value_parser!(PathBuf));
    let backend = || {
        option("backend")
            .value_parser(["d3d12", "vulkan"])
            .default_value("d3d12")
    };
    let command = |name: &'static str, help: &'static str| {
        Command::new(name).about(help).arg(
            Arg::new("review")
                .required(true)
                .value_parser(value_parser!(PathBuf)),
        )
    };
    let change = |name, help| {
        command(name, help).arg(
            option("revision")
                .required(true)
                .value_parser(value_parser!(u64)),
        )
    };
    let inspect = |name, help| {
        change(name, help).arg(
            option("scope")
                .value_parser(["base", "candidate", "preview"])
                .default_value("base"),
        )
    };
    let live = || option("live").action(ArgAction::SetTrue);
    Command::new(name)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .about("Sashiko ワールドレビュー")
        .subcommand(
            Command::new("gui")
                .about("ワールドレビューを開く")
                .arg(path("assets"))
                .arg(path("inbox"))
                .arg(path("review"))
                .arg(
                    option("froxel")
                        .value_parser(["off", "performance", "balanced", "high"])
                        .help("体積霧の品質を指定（既定は off）"),
                )
                .arg(path("capture-ui").help("画面全体を PNG で保存して終了"))
                .arg(backend()),
        )
        .subcommand(
            Command::new("prepare")
                .about("制作原本から起動用ワールドをクック")
                .arg(path("assets").required(true)),
        )
        .subcommand(
            Command::new("create")
                .about("基準版と指示ボックスを作成")
                .arg(path("assets").required(true))
                .arg(path("inbox"))
                .arg(option("title").required(true)),
        )
        .subcommand(
            inspect("survey", "座標や範囲の地形・植生・道路・水深を照会")
                .arg(path("query").required(true)),
        )
        .subcommand(
            inspect("profile", "折れ線や道路・川の縦断面と横断面を比較")
                .arg(path("query").required(true)),
        )
        .subcommand(inspect("check", "勾配・水深・切土盛土・区画の検査結果"))
        .subcommand(command("show", "指示・候補・採否と版を参照"))
        .subcommand(command("prompt", "Codex への依頼文を取得"))
        .subcommand(
            change("capture", "視点を撮影する")
                .arg(
                    option("overview")
                        .action(ArgAction::SetTrue)
                        .conflicts_with("live"),
                )
                .arg(backend())
                .arg(live())
                .arg(path("viewpoint").conflicts_with("frame"))
                .arg(option("frame")),
        )
        .subcommand(
            change("annotate", "画像上の指示を保存する")
                .arg(option("frame").required(true))
                .arg(option("text").required(true))
                .arg(path("strokes").required(true))
                .arg(
                    option("mode")
                        .value_parser(["auto", "image", "manual", "terrain", "generated"])
                        .default_value("auto"),
                )
                .arg(option("placement"))
                .arg(option("replace")),
        )
        .subcommand(
            change("propose", "基準版から操作列を検証して登録")
                .arg(option("id").required(true))
                .arg(option("summary").required(true))
                .arg(path("ops").required(true))
                .arg(option("requires").action(ArgAction::Append))
                .arg(option("reason")),
        )
        .subcommand(
            change("decide", "指示ごとに採否を保存する")
                .args(["accept", "reject", "pending"].map(|s| option(s).action(ArgAction::Append)))
                .arg(
                    option("rework")
                        .num_args(2)
                        .action(ArgAction::Append)
                        .value_names(["ID", "FEEDBACK"]),
                ),
        )
        .subcommand(change("preview", "採用分だけを再構成する"))
        .subcommand(
            change("compare", "保存視点の静止画または3Dで変更前後を比較する")
                .arg(
                    option("scope")
                        .value_parser(["candidate", "preview"])
                        .default_value("candidate"),
                )
                .arg(option("frame"))
                .arg(live()),
        )
        .subcommand(
            change("finalize", "確認済みの採用分を確定、または中断から復旧")
                .arg(option("token").required(true)),
        )
}

fn input<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let mut bytes = Vec::new();
    if path == Path::new("-") {
        io::stdin().read_to_end(&mut bytes)?;
    } else {
        bytes = fs::read(path)?;
    }
    Ok(serde_json::from_slice(
        bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes),
    )?)
}

fn arg<'a>(a: &'a ArgMatches, n: &str) -> Option<&'a str> {
    a.get_one::<String>(n).map(String::as_str)
}
fn values(a: &ArgMatches, n: &str) -> Vec<String> {
    a.get_many::<String>(n)
        .into_iter()
        .flatten()
        .cloned()
        .collect()
}

fn run(project: &Project, host: &impl Display, action: &str, a: &ArgMatches) -> Result<Value> {
    let path = |n: &str| a.get_one::<PathBuf>(n).cloned();
    let string = |n: &str| arg(a, n).unwrap_or_default().to_owned();
    if action == "prepare" {
        return Ok(json!({"revision":project.prepare(&path("assets").unwrap())?}));
    }
    if action == "gui" {
        host.gui(
            project,
            GuiOptions {
                assets: path("assets"),
                inbox: path("inbox"),
                review: path("review"),
                backend: string("backend"),
                froxel: arg(a, "froxel").map(str::to_owned),
                capture_ui: path("capture-ui"),
            },
        )?;
        return Ok(Value::Null);
    }
    let mut r = if action == "create" {
        let assets = path("assets").unwrap();
        let inbox = path("inbox").map_or_else(|| Review::inbox(&assets), Ok)?;
        Review::create(project, &assets, &inbox, &string("title"))?
    } else {
        Review::open(project, &path("review").unwrap())?
    };
    if action == "show" {
        let mut out = serde_json::to_value(&r.data)?;
        out["path"] = json!(r.path());
        out["directory"] = json!(r.folder);
        out["base_source"] = json!(r.folder.join("base/source"));
        out["kinds"] = json!(project.kinds);
        out["routes"] = json!(r.route_source(r.data.base)?);
        for (name, version) in [
            ("candidate", &r.data.candidate),
            ("preview", &r.data.preview),
        ] {
            if let Some(v) = version {
                out[name]["directory"] = json!(r.version(v.revision));
                out[name]["routes"] = json!(r.route_source(v.revision)?);
            }
        }
        if r.data.published.is_none()
            && let Err(e) = r.check(r.data.revision)
        {
            out["warning"] = json!(e.to_string());
        }
        return Ok(out);
    }
    if action == "prompt" {
        return Ok(json!({"prompt":r.prompt(&std::env::current_exe()?)}));
    }
    let mut extra = json!({});
    let rev = if action == "create" {
        1
    } else {
        *a.get_one::<u64>("revision").unwrap()
    };
    if r.data.revision != rev && action != "finalize" {
        return Err(invalid(format!(
            "stale review r{rev}, reload r{}",
            r.data.revision
        )));
    }
    match action {
        "create" => {}
        "survey" | "profile" | "check" => {
            let revision = match arg(a, "scope") {
                Some("candidate") => r.chosen(Scope::Candidate)?.revision,
                Some("preview") => r.chosen(Scope::Preview)?.revision,
                _ => r.data.base,
            };
            return Ok(match action {
                "survey" => json!(r.survey(revision, input(&path("query").unwrap())?)?),
                "profile" => json!(r.profile(revision, &input(&path("query").unwrap())?)?),
                _ => {
                    let base = r.layers(r.data.base)?;
                    let selected = (revision != r.data.base)
                        .then(|| r.layers(revision))
                        .transpose()?;
                    let layers = selected.as_ref().unwrap_or(&base);
                    let result = crate::survey::Earthworks::compare(project, &base, layers)?;
                    json!({"revision":revision,"samples":layers.terrain.len(),"capacity":project.limits.samples,
                        "earthworks":result})
                }
            });
        }
        "capture" => {
            r.check(rev)?;
            let backend = string("backend");
            let mut pose: Viewpoint = if let Some(p) = path("viewpoint") {
                input(&p)?
            } else if let Some(key) = arg(a, "frame") {
                r.frame(key)?.info.viewpoint
            } else {
                project.viewpoint
            };
            let stage = r.render_stage()?;
            let output = stage.path().join("shots");
            let live = a.get_flag("live");
            pose.overhead = (pose.overhead || a.get_flag("overview")) && !live;
            if pose.overhead {
                if pose.layer == crate::ReviewLayer::Surface {
                    pose.layer = crate::ReviewLayer::Biomes;
                }
                r.overview(pose, &backend, None, &output)?;
            } else {
                host.render(
                    &r.data.assets,
                    &backend,
                    r.request(pose, None, live, output.clone())?,
                )?;
            }
            let mut shots: Vec<_> = fs::read_dir(output)?
                .map(|e| e.map(|v| v.path()))
                .collect::<Result<_>>()?;
            shots.sort();
            if !live && shots.len() != 1 {
                return Err(invalid("incomplete capture"));
            }
            for path in &shots {
                let m: crate::Metadata = storage::read(&path.join("frame.json"))?;
                if m.backend != backend || !live && m.viewpoint != pose {
                    return Err(invalid("unexpected capture viewpoint"));
                }
            }
            if !shots.is_empty() {
                extra["last_frame"] = json!(r.capture(rev, &shots)?);
            }
        }
        "annotate" => {
            let note = Note {
                frame: string("frame"),
                text: string("text"),
                strokes: input(&path("strokes").unwrap())?,
                mode: serde_json::from_value::<Mode>(json!(string("mode")))?,
                placement: arg(a, "placement").map(str::to_owned),
            };
            extra["instruction"] = json!(r.annotate(rev, note, arg(a, "replace"))?);
        }
        "propose" => r.propose(
            rev,
            &string("id"),
            Proposal {
                summary: string("summary"),
                operations: input(&path("ops").unwrap())?,
                requires: values(a, "requires"),
                reason: string("reason"),
            },
        )?,
        "decide" => {
            let mut changes = Vec::new();
            for (n, d) in [
                ("accept", Decision::Accepted),
                ("reject", Decision::Rejected),
                ("pending", Decision::Pending),
            ] {
                changes.extend(values(a, n).into_iter().map(|k| (k, d, String::new())));
            }
            for pair in values(a, "rework").as_chunks::<2>().0 {
                changes.push((pair[0].clone(), Decision::Rework, pair[1].clone()));
            }
            r.decide(rev, &changes)?;
        }
        "preview" => r.preview(rev)?,
        "compare" => {
            let scope = if arg(a, "scope") == Some("preview") {
                Scope::Preview
            } else {
                Scope::Candidate
            };
            let keys = match arg(a, "frame") {
                Some(k) => vec![k.into()],
                None => r.comparison_frames(scope)?,
            };
            let mut pairs = json!({});
            let live = a.get_flag("live");
            let mut groups = std::collections::BTreeMap::<_, Vec<_>>::new();
            for key in keys {
                if !live && let Some(pair) = r.comparison(&key, scope)? {
                    pairs[&key] = json!(pair.folder);
                    continue;
                }
                let mut f = r.frame(&key)?.info;
                if f.viewpoint.overhead && !live {
                    pairs[&key] = json!(r.compare_overview(&key, scope)?.folder);
                    continue;
                }
                f.viewpoint.overhead = false;
                groups
                    .entry((f.backend, f.viewpoint.extent, f.viewpoint.layer))
                    .or_default()
                    .push((key, f.viewpoint));
                if live {
                    break;
                }
            }
            for (index, ((backend, _, _), items)) in groups.into_iter().enumerate() {
                if index != 0 {
                    // winit permits only one event loop per process. Mixed
                    // backends or extents require a different window/device.
                    for (key, _) in items {
                        let result = std::process::Command::new(std::env::current_exe()?)
                            .arg("compare")
                            .arg(r.path())
                            .arg("--revision")
                            .arg(rev.to_string())
                            .arg("--scope")
                            .arg(string("scope"))
                            .arg("--frame")
                            .arg(&key)
                            .output()?;
                        if !result.status.success() {
                            return Err(invalid(String::from_utf8_lossy(&result.stdout)));
                        }
                        let pair = r
                            .comparison(&key, scope)?
                            .ok_or_else(|| invalid("missing comparison result"))?;
                        pairs[&key] = json!(pair.folder);
                    }
                    continue;
                }
                let stage = r.render_stage()?;
                let output = stage.path().join("shots");
                let mut request = r.request(items[0].1, Some(scope), live, output.clone())?;
                for &(_, viewpoint) in items.iter().skip(1) {
                    request
                        .shots
                        .extend([false, true].map(|after| crate::Shot { viewpoint, after }));
                }
                host.render(&r.data.assets, &backend, request)?;
                if !live {
                    for (i, (key, _)) in items.into_iter().enumerate() {
                        pairs[&key] = json!(r.store_comparison(&key, scope, &output, i)?.folder);
                    }
                }
            }
            if r.reload()?.data.revision != rev {
                return Err(invalid("review changed while rendering"));
            }
            extra["comparisons"] = pairs;
        }
        "finalize" => r.finalize(rev, string("token").parse()?)?,
        _ => return Err(invalid("unknown command")),
    }
    let mut result = json!({
        "path": r.path(),
        "revision": r.data.revision,
        "base": r.data.base,
        "candidate": r.data.candidate,
        "preview": r.data.preview,
        "published": r.data.published,
    });
    result
        .as_object_mut()
        .unwrap()
        .append(extra.as_object_mut().unwrap());
    Ok(result)
}

pub fn main(name: &'static str, project: &Project, host: &impl Display) -> ExitCode {
    let args = parser(name).get_matches();
    let (action, options) = args.subcommand().expect("required command");
    let (result, code) = match run(project, host, action, options) {
        Ok(Value::Null) => return ExitCode::SUCCESS,
        Ok(value) => (value, ExitCode::SUCCESS),
        Err(e) => (
            json!({"error":e.to_string(),"action":action}),
            ExitCode::FAILURE,
        ),
    };
    if writeln!(io::stdout().lock(), "{result}").is_err() {
        return ExitCode::FAILURE;
    }
    code
}
