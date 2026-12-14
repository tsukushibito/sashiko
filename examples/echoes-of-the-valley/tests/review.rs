//! Exercise the actual Valley adapter. Only the GPU capture is a fixture.
#![cfg(feature = "review-cli")]
use echoes_of_the_valley::review::project;
use sashiko_world_review::{
    Decision, Image, Mark, Metadata, Mode, Note, Proposal, Review, Subject, Tool,
    storage::{self, Stage},
};
use serde_json::json;
use std::{fs, path::Path};

const HILL: &str =
    r#"{"op":"sculpt","stroke":{"center":[50,190],"radius":6,"strength":2,"brush":"lower"}}"#;
const MOVE: &str = r#"{"op":"move","id":"marker","x":56,"z":190}"#;
const TREE: &str =
    r#"{"op":"add","item":{"kind":"tree","id":"tree","x":68,"z":190,"turn":2,"scale":2}}"#;

fn fixture() -> (Stage, Review) {
    let tmp = Stage::new(&std::env::temp_dir()).unwrap();
    let p = project(tmp.path().canonicalize().unwrap());
    let assets = p.root.join("game");
    let source = p.source();
    fs::create_dir_all(source.join("2-4")).unwrap();
    storage::write(&source.join("world.json"), &p.grid).unwrap();
    storage::write(
        &source.join("2-4/placements.json"),
        &json!([{"id":"marker","kind":"boulder","x":46,"z":190,"turn":0,"scale":2}]),
    )
    .unwrap();
    p.prepare(&assets).unwrap();
    let mut r =
        Review::create(&p, &assets, &Review::inbox(&assets).unwrap(), "木の奥の丘").unwrap();
    let dir = tmp.path().join("shot");
    fs::create_dir(&dir).unwrap();
    let mut viewpoint = p.viewpoint;
    viewpoint.extent = [96, 64];
    let (_, layers) =
        sashiko::asset::world::Layers::open(&assets.join("world"), &p.grid, p.limits).unwrap();
    let m = Metadata {
        format: 1,
        revision: r.data.base,
        viewpoint,
        backend: "vulkan".into(),
        after: false,
        viewport: [0, 0, 96, 64],
        focus_cell: [2, 4],
        exposure_ev: -13.,
        grid: p.grid,
        placements: layers.placements,
        clip_from_world: [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    };
    storage::write(&dir.join("frame.json"), &m).unwrap();
    Image {
        size: [96, 64],
        rgba: vec![255; 96 * 64 * 4],
    }
    .save(&dir.join("color.png"))
    .unwrap();
    let mut pixels = Vec::new();
    for y in 0..64 {
        for x in 0..96 {
            let (id, z): (u16, f32) = match (x, y) {
                (_, 0..4) => (0, 1.),
                (8..20, 8..20) => (3, 0.5),
                (22..40, 22..40) => (2, 0.5),
                _ => (1, 0.5),
            };
            pixels.extend(id.to_le_bytes());
            pixels.extend(z.to_le_bytes());
        }
    }
    fs::write(dir.join("selection.bin"), pixels).unwrap();
    assert_eq!(r.capture(1, &[dir]).unwrap(), "F001");
    (tmp, r)
}
fn note() -> Note {
    Note {
        frame: "F001".into(),
        text: "斜面を低く".into(),
        mode: Mode::Terrain,
        placement: None,
        strokes: vec![Mark {
            tool: Tool::Pin,
            points: vec![[10, 9]],
            radius: 10,
        }],
    }
}
fn proposal(op: &str) -> Proposal {
    Proposal {
        summary: "検証案".into(),
        operations: vec![serde_json::from_str(op).unwrap()],
        requires: Vec::new(),
        reason: String::new(),
    }
}
fn propose(r: &mut Review, op: &str) -> String {
    let key = r.annotate(r.data.revision, note(), None).unwrap();
    r.propose(r.data.revision, &key, proposal(op)).unwrap();
    key
}
fn accept(key: &str) -> (String, Decision, String) {
    (key.into(), Decision::Accepted, String::new())
}
fn preview(r: &mut Review) -> (u64, sashiko_world_review::Digest) {
    let key = propose(r, HILL);
    r.decide(r.data.revision, &[accept(&key)]).unwrap();
    r.preview(r.data.revision).unwrap();
    (
        r.data.revision,
        r.data.preview.as_ref().unwrap().token.unwrap(),
    )
}

#[test]
fn strokes_selection_corrections_and_frame_identity() {
    let (_tmp, mut r) = fixture();
    let f = r.frame("F001").unwrap();
    let select = |n: &Note| f.select(n, &["tree", "bush"]).map(|a| a.target);
    let mut n = note();
    assert!(matches!(
        select(&n).unwrap().subject,
        Subject::Terrain { pixels: 1, .. }
    ));
    n.mode = Mode::Auto;
    assert!(
        matches!(select(&n).unwrap().subject,Subject::Manual{placement} if placement.id=="marker")
    );
    n.strokes[0].points[0] = [25, 25];
    assert!(select(&n).unwrap().uncertain);
    n.mode = Mode::Manual;
    n.placement = Some("generated".into());
    assert!(select(&n).is_err());
    n.mode = Mode::Terrain;
    n.strokes[0].points[0] = [1, 1];
    assert!(select(&n).is_err());
    n.strokes = serde_json::from_value(json!([
        {"type":"path","points":[[41,41],[77,52]]},{"type":"brush","points":[[66,40]],"radius":5},
        {"type":"erase","points":[[65,39]],"radius":2}
    ]))
    .unwrap();
    let id = r.annotate(2, n.clone(), None).unwrap();
    let old = r.reload().unwrap();
    assert_eq!(old.data.instructions[&id].note, n);
    assert!(r.folder.join(&old.data.instructions[&id].image).is_file());
    r.propose(3, &id, proposal(HILL)).unwrap();
    assert_eq!(r.annotate(4, n, Some(&id)).unwrap(), id);
    assert!(r.data.instructions[&id].proposal.is_none());
    assert!(r.data.candidate.is_none());
    fs::write(r.folder.join("frames/F001/selection.bin"), [0]).unwrap();
    assert!(r.propose(5, &id, proposal(HILL)).is_err());
}

#[test]
fn partial_selection_is_rebuilt_and_stale_changes_rejected() {
    let (_tmp, mut r) = fixture();
    let hill = propose(&mut r, HILL);
    let rock = propose(&mut r, MOVE);
    let tree = propose(&mut r, TREE);
    let mut other = r.reload().unwrap();
    let version = r.data.revision;
    r.decide(
        version,
        &[
            accept(&hill),
            (rock.clone(), Decision::Rejected, String::new()),
            (tree.clone(), Decision::Rework, "木の間隔を広げたい".into()),
        ],
    )
    .unwrap();
    assert!(other.decide(version, &[accept(&rock)]).is_err());
    assert!(r.decide(version + 1, &[accept(&tree)]).is_err());
    other.preview(version + 1).unwrap();
    let choice = other.data.preview.as_ref().unwrap();
    assert_eq!(choice.instructions, [hill]);
    assert_eq!(choice.placements.len(), 1);
    assert_eq!(choice.placements[0].x, 46);
    let token = choice.token.unwrap();
    assert_eq!(
        r.project.verify(&r.data.original_world()).unwrap(),
        r.data.base
    );
    r.decide(version + 2, &[accept(&rock)]).unwrap();
    assert!(other.finalize(version + 2, token).is_err());
    other.preview(version + 3).unwrap();
    let approved = other.data.preview.clone().unwrap();
    assert_eq!(approved.placements[0].x, 56);
    other
        .finalize(version + 4, approved.token.unwrap())
        .unwrap();
    assert_eq!(
        r.project.verify(&r.data.original_world()).unwrap(),
        approved.revision
    );
    assert!(r.project.source().join("3-4/placements.json").is_file());
    assert!(!r.project.source().join("2-4/placements.json").exists());
    assert!(
        r.folder
            .join("publication/original/2-4/placements.json")
            .is_file()
    );
    assert_eq!(
        r.project.verify(&r.folder.join("base/world")).unwrap(),
        r.data.base
    );
}

#[test]
fn dependencies_conflicts_and_worktrees() {
    let (tmp, mut r) = fixture();
    let a = propose(&mut r, HILL);
    let b = r.annotate(4, note(), None).unwrap();
    let mut p = proposal(MOVE);
    p.requires.push(a.clone());
    p.reason = "丘が必要".into();
    r.propose(5, &b, p).unwrap();
    assert!(r.decide(6, &[accept(&b)]).is_err());
    r.decide(6, &[accept(&a), accept(&b)]).unwrap();
    let c = r.annotate(7, note(), None).unwrap();
    assert!(
        r.propose(8, &c, proposal(MOVE))
            .unwrap_err()
            .to_string()
            .contains("both edit")
    );
    assert!(
        r.propose(8, &c, proposal(r#"{"op":"remove","id":"generated"}"#))
            .is_err()
    );
    assert!(Review::open(&project(tmp.path().join("other")), &r.path()).is_err());
    assert_eq!(r.reload().unwrap().data.revision, 8);
}

#[test]
fn shared_destination_source_and_token_checked_before_writes() {
    let (_tmp, mut r) = fixture();
    let (v, token) = preview(&mut r);
    let lock = fs::File::open(r.data.original_world().join(".publish.lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(r.finalize(v, token).is_err());
    drop(lock);
    assert!(r.finalize(v, r.data.base).is_err());
    let file = r.project.source().join("world.json");
    let mut bytes = fs::read(&file).unwrap();
    bytes.push(b' ');
    fs::write(file, bytes).unwrap();
    assert!(
        r.finalize(v, token)
            .unwrap_err()
            .to_string()
            .contains("world.json")
    );
    assert!(!r.project.game.join(".world-transaction").exists());
    assert_eq!(
        r.project.verify(&r.data.original_world()).unwrap(),
        r.data.base
    );
}

fn copy_tree(source: &Path, dest: &Path) {
    fs::create_dir(dest).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let e = entry.unwrap();
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &dest.join(e.file_name()));
        } else {
            fs::copy(e.path(), dest.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn interrupted_exchange_recook_and_repeated_confirmation() {
    let (_tmp, mut r) = fixture();
    let (v, token) = preview(&mut r);
    let approved = r.data.preview.clone().unwrap();
    let txn = r.project.game.join(".world-transaction");
    fs::create_dir(&txn).unwrap();
    let staged = txn.join("new");
    let prepared = r.version(approved.revision);
    copy_tree(&prepared.join("source"), &staged);
    storage::write(
        &txn.join("owner.json"),
        &json!({"review":r.path(),"revision":v,"token":token,"new":approved.files}),
    )
    .unwrap();
    fs::rename(r.project.source(), txn.join("original")).unwrap();
    fs::remove_file(prepared.join("world/current")).unwrap();
    let mut failure = r.reload().unwrap();
    failure.project.edit = |_, _| Err(std::io::Error::other("recook failed"));
    assert!(
        failure
            .finalize(v, token)
            .unwrap_err()
            .to_string()
            .contains("recook failed")
    );
    assert_eq!(
        r.project.verify(&r.data.original_world()).unwrap(),
        r.data.base
    );
    assert!(txn.join("original/world.json").exists());
    r.finalize(v, token).unwrap();
    assert!(!txn.exists());
    assert_eq!(
        r.project.verify(&r.data.original_world()).unwrap(),
        approved.revision
    );
    r.finalize(v, token).unwrap();
    // Recreate the boundary just after the active pointer was exchanged,
    // before writing the updated review and retiring its transaction.
    fs::rename(r.folder.join("publication"), &txn).unwrap();
    r.data.published = None;
    r.data.revision = v;
    storage::write(&r.path(), &r.data).unwrap();
    r.finalize(v, token).unwrap();
    assert!(r.data.published.is_some());
    assert!(!txn.exists());
}

#[test]
fn damaged_active_chunk_does_not_allow_a_new_edit() {
    let (_tmp, mut r) = fixture();
    let chunk = r
        .data
        .original_world()
        .join(r.data.base.to_string())
        .join("2-4-placements.bin");
    assert!(chunk.exists());
    fs::write(chunk, b"damaged").unwrap();
    assert!(r.annotate(2, note(), None).is_err());
}

#[cfg(feature = "qa")]
#[test]
fn active_game_keeps_its_snapshot_across_publication() {
    use serde_json::Value;
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Command, Stdio},
    };
    let (_tmp, mut r) = fixture();
    let (v, token) = preview(&mut r);
    let assets = r.data.assets.clone();
    let game = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_echoes-of-the-valley"));
        command.args(["--headless", "--assets"]).arg(&assets);
        command
    };
    let probe = || {
        game()
            .args(["--probe-world", "50", "190"])
            .output()
            .unwrap()
    };
    let before: Value = serde_json::from_slice(&probe().stdout).unwrap();
    let session = |change: &mut dyn FnMut()| {
        let mut child = game()
            .arg("--inspect-stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut n = 0;
        let mut call = |mut request: Value| {
            n += 1;
            request["id"] = json!(n.to_string());
            writeln!(child.stdin.as_mut().unwrap(), "{request}").unwrap();
            let mut line = String::new();
            output.read_line(&mut line).unwrap();
            let reply: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(reply["ok"], true, "{reply}");
            reply["result"].clone()
        };
        call(json!({"op":"hello"}));
        let player = call(json!({"op":"find","kind":"Player"}))["objects"][0]["id"].clone();
        let query =
            json!({"op":"read","object":player,"fields":["terrain_samples","placements","page"]});
        let samples = call(query.clone())["values"]["terrain_samples"].clone();
        change();
        for down in [true, false] {
            call(json!({"op":"input.action","action":"confirm","down":down}));
        }
        call(json!({"op":"step","ticks":1}));
        let values = call(query)["values"].clone();
        assert_eq!(values["page"], "play");
        assert_eq!(values["terrain_samples"], samples);
        assert_eq!(values["placements"].as_f64(), Some(1.));
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        samples.as_f64().unwrap()
    };
    assert_eq!(session(&mut || r.finalize(v, token).unwrap()), 0.);
    let version = r.data.published.as_ref().unwrap();
    assert_eq!(session(&mut || {}), version.samples as f64);
    let after: Value = serde_json::from_slice(&probe().stdout).unwrap();
    assert_eq!(after["placements"], before["placements"]);
    assert_eq!(after["revision"], json!(version.revision));
    assert!(
        (after["height"].as_f64().unwrap() - before["height"].as_f64().unwrap() + 2.).abs()
            < 0.0001
    );
    fs::remove_file(
        assets
            .join("world")
            .join(version.revision.to_string())
            .join("index.json"),
    )
    .unwrap();
    assert!(!probe().status.success());
}
