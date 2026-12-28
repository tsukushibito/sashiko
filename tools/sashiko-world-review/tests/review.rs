//! Exercise publication, selection and the review desk without a game or GPU.
#![cfg(feature = "studio")]
use sashiko::asset::world::{Grid, Layers, Limits};
use sashiko_world_cook::{TerrainRules, biome::EnvironmentProvider};
use sashiko_world_review_core::{
    Decision, Image, Mark, Metadata, Mode, Note, Proposal, Review, Subject, Tool,
    storage::{self, Stage},
};
use sashiko_world_review_core::{Project, Viewpoint};
use serde_json::json;
use std::{fs, path::Path};

const HILL: &str =
    r#"{"op":"sculpt","stroke":{"center":[50,190],"radius":6,"strength":2,"brush":"lower"}}"#;
const MOVE: &str = r#"{"op":"move","id":"marker","x":56,"z":190}"#;
const TREE: &str =
    r#"{"op":"add","item":{"kind":"tree","id":"tree","x":68,"z":190,"turn":2,"scale":2}}"#;

fn grid() -> Grid {
    Grid {
        world: "review-test".into(),
        base: 1,
        origin: [-250; 2],
        dimensions: [5; 2],
        region_m: 100,
        step_m: 2,
    }
}

struct Plain;
impl EnvironmentProvider for Plain {
    fn elevation(&self, _: [f32; 2]) -> f32 {
        0.
    }
}

fn project(root: std::path::PathBuf) -> Project {
    const RULES: TerrainRules = TerrainRules {
        base: |_| 0.,
        editable: |_| true,
        max_cm: 1200,
        capacity: 4096,
    };
    Project {
        game: root.join("fixture"),
        root,
        title: "Review fixture",
        kinds: &["tree", "fir", "boulder", "bush"],
        masked_kinds: &["tree", "fir", "bush"],
        viewpoint: Viewpoint {
            eye: [39., 11., 209.],
            yaw: 0.26,
            pitch: -0.25,
            fov_y: 58.,
            extent: [1280, 720],
            tick: 240,
            terrain_only: false,
            layer: Default::default(),
            overhead: false,
        },
        grid: grid(),
        limits: Limits {
            samples: RULES.capacity,
            placements: 16,
        },
        terrain: RULES,
        edit: |source, map, ops| {
            sashiko_world_cook::apply(source, &grid(), map, ops, RULES)
                .map_err(std::io::Error::other)
        },
        bake: |source| {
            let mut layers = RULES.bake(&grid(), source)?;
            if let Some(biomes) = &source.biomes {
                layers.biomes = Some(std::sync::Arc::new(biomes.bake(&grid(), &Plain)?));
            }
            Ok(layers)
        },
        prepare_assets: None,
        positions: |layers| {
            Ok(layers
                .placements
                .iter()
                .map(|item| [item.x.into(), 0., item.z.into()])
                .collect())
        },
    }
}

fn write_forest(p: &Project) {
    let dir = p.source().join("biomes");
    fs::create_dir_all(&dir).unwrap();
    storage::write(&p.source().join("world.json"), &p.grid).unwrap();
    storage::write(
        &dir.join("catalog.json"),
        &json!({
            "seed":42, "paging":{"side":32,"gutter":1}, "materials":["soil","rock"],
            "fallback":"forest", "fields":{"moisture":{"base":0.5,"gradient":[0.002,0]},"trail":{}},
            "rules":{"fir":{"asset":"fir","candidates_per_m2":0.005,"spacing_m":1,"scale":[1,2]}}
        }),
    )
    .unwrap();
    storage::write(
        &dir.join("forest.json"),
        &json!({
            "name":"森","color":[30,60,40],"surface":{"soil":1},"scatter":{"fir":0.005},"properties":{"dust":0}
        }),
    )
    .unwrap();
}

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
    let layers = Layers::open(&assets.join("world"), &p.grid, p.limits)
        .unwrap()
        .layers;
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
        generated: vec![],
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
fn preview(r: &mut Review) -> (u64, sashiko_world_review_core::Digest) {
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
fn directed_strokes_keep_order_without_bridging_erased_pixels_or_sky() {
    let (_tmp, mut review) = fixture();
    let mut n = note();
    n.strokes = serde_json::from_value(json!([
        {"type":"path","points":[[82,48],[62,48],[42,48]]},
        {"type":"erase","points":[[62,48]],"radius":3},
        {"type":"path","points":[[44,9],[46,1],[51,9]]}
    ]))
    .unwrap();
    let id = review.annotate(2, n, None).unwrap();
    let saved = review.reload().unwrap();
    let paths = &saved.data.instructions[&id].target.paths;
    assert_eq!(paths.len(), 4);
    for p in &paths[..2] {
        assert!(p.windows(2).all(|pair| pair[0][0] > pair[1][0]));
    }
    assert!(paths[0].last().unwrap()[0] > paths[1][0][0]);
    assert!(paths[2].first().unwrap()[1] > paths[2].last().unwrap()[1]);
    assert!(paths[3].first().unwrap()[1] < paths[3].last().unwrap()[1]);
}

#[test]
fn survey_and_profile_measure_the_chosen_cook_without_changing_the_review() {
    use sashiko_world_review_core::survey::{ProfileQuery, SurveyQuery};
    let (_tmp, mut r) = fixture();
    let id = propose(
        &mut r,
        r#"{"op":"grade","area":{"shape":"circle","center":[58,190],"radius":7},
        "target":{"shape":"plane","origin":[58,190],"y":2,"slope":[0.1,0]},"feather":3}"#,
    );
    let candidate = r.data.candidate.as_ref().unwrap();
    assert_eq!(candidate.instructions, [id]);
    let rev = candidate.revision;
    let impact = candidate.earthworks.as_ref().unwrap();
    assert!(!impact.cells.is_empty() && impact.cut_m3 + impact.fill_m3 > 0.);
    let query = SurveyQuery {
        points: vec![[58., 190.], [46., 190.]],
        ..Default::default()
    };
    let base = r.survey(r.data.base, query.clone()).unwrap();
    let changed = r.survey(rev, query).unwrap();
    assert_eq!(base.points[1].manual, ["marker"]);
    let point = changed.points[0].terrain;
    assert!((point.y - 2.).abs() < 0.01);
    assert!((point.slope_deg - 0.1f32.atan().to_degrees()).abs() < 0.3);
    assert!((point.normal[1] - 1. / 1.01f32.sqrt()).abs() < 0.005);
    let mut line: ProfileQuery =
        serde_json::from_value(json!({"line":[[54,190],[58,190],[62,190]],"spacing":1})).unwrap();
    let profile = r.profile(rev, &line).unwrap();
    assert_eq!(profile.samples.len(), 9);
    assert_eq!(profile.samples[4].after, point.y);
    assert_eq!(profile.samples[4].before, base.points[0].terrain.y);
    for spacing in [0., 0.00001] {
        line.spacing = Some(spacing);
        assert!(r.profile(rev, &line).is_err());
    }
    assert!(
        r.survey(
            rev,
            SurveyQuery {
                points: vec![[-270., 0.]],
                ..Default::default()
            }
        )
        .is_err()
    );
    line.line[1] = [0., 300.];
    line.spacing = Some(2000.);
    assert!(r.profile(rev, &line).is_err());
    assert_eq!(r.data.revision, r.reload().unwrap().data.revision);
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
    assert!(
        r.propose(5, &b, proposal(HILL))
            .unwrap_err()
            .to_string()
            .contains("both edit")
    );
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
    lock.unlock().unwrap();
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
fn a_project_can_add_a_biome_without_changing_the_adapter() {
    let tmp = Stage::new(&std::env::temp_dir()).unwrap();
    let p = project(tmp.path().canonicalize().unwrap());
    write_forest(&p);
    storage::write(
        &p.source().join("biomes/wet_forest.json"),
        &json!({
            "name":"湿潤林", "parent":"forest", "priority":6, "color":[35,94,99],
            "conditions":{"moisture":{"min":0.85,"max":2.0,"falloff":0.05}},
            "scatter":{"fir":0}, "properties":{"mist":0.9,"echo":0.65}
        }),
    )
    .unwrap();
    let assets = p.root.join("game");
    p.prepare(&assets).unwrap();
    let snapshot = Layers::open(&assets.join("world"), &p.grid, p.limits).unwrap();
    snapshot.surface.unwrap().verify().unwrap();
    let map = snapshot.layers.biomes.unwrap();
    let [width, height] = map.size();
    let point = (0..height)
        .flat_map(|z| (0..width).map(move |x| [x, z]))
        .map(|xy| {
            std::array::from_fn(|i| {
                p.grid.origin[i] as f32 + xy[i] as f32 * f32::from(p.grid.step_m)
            })
        })
        .map(|xz| map.sample(xz).unwrap())
        .find(|s| s.dominant().id == "wet_forest")
        .expect("the new biome should cover part of the map");
    assert_eq!(point.dominant().name, "湿潤林");
    assert_eq!(point.dominant().properties["dust"], 0);
    assert!(point.property("echo") > 0.);
    assert!(point.environment("moisture").unwrap() > 0.7);
}

fn biome_project() -> (Stage, Review) {
    let tmp = Stage::new(&std::env::temp_dir()).unwrap();
    let mut p = project(tmp.path().canonicalize().unwrap());
    p.viewpoint.extent = [480, 320];
    let assets = p.root.join("game");
    write_forest(&p);
    p.prepare(&assets).unwrap();
    let r = Review::create(&p, &assets, &Review::inbox(&assets).unwrap(), "森の境界").unwrap();
    (tmp, r)
}

fn pick_generated(r: &Review, key: &str) -> ([u32; 2], String) {
    let frame = r.frame(key).unwrap();
    let pixels = fs::read(r.folder.join("frames").join(key).join("selection.bin")).unwrap();
    let start = 3 + frame.info.placements.len();
    let (index, label) = pixels
        .as_chunks::<6>()
        .0
        .iter()
        .enumerate()
        .map(|(i, b)| (i, usize::from(u16::from_le_bytes([b[0], b[1]]))))
        .find(|p| p.1 >= start)
        .unwrap();
    let w = frame.image.size[0];
    (
        [(index as u32) % w, (index as u32) / w],
        frame.info.generated[label - start].id.clone(),
    )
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
    failure.project.edit = |_, _, _| Err(std::io::Error::other("recook failed"));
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

#[test]
fn open_snapshot_is_stable_across_publication() {
    let (_tmp, mut r) = fixture();
    let (v, token) = preview(&mut r);
    let root = r.data.original_world();
    let p = r.project.clone();
    let open = || Layers::open(&root, &p.grid, p.limits);
    let before = open().unwrap();
    r.finalize(v, token).unwrap();
    let after = open().unwrap();
    let version = r.data.published.as_ref().unwrap();
    assert_eq!(after.revision, version.revision);
    assert_ne!(before.revision, after.revision);
    assert!(before.layers.terrain.is_empty());
    assert_eq!(after.layers.terrain.len(), version.samples);
    // The brush is centred at (50, 190) metres on a 2 m lattice.
    assert!(after.layers.terrain.contains(&([25, 95], -200)));
    assert_eq!(after.layers.placements, before.layers.placements);
    fs::remove_file(root.join(version.revision.to_string()).join("index.json")).unwrap();
    assert!(open().is_err());
}

mod studio {
    use super::*;
    use sashiko_world_review_tools::{
        cli::GuiOptions,
        studio::{Action, Desk, Event, Key, Modifiers, Pointer, View},
    };

    fn open(r: &Review) -> Desk {
        let mut desk = Desk::open(
            &r.project,
            GuiOptions {
                froxel: None,
                assets: None,
                inbox: None,
                review: Some(r.path()),
                backend: "vulkan".into(),
                capture_ui: None,
            },
        )
        .unwrap();
        assert!(desk.prepare([1440., 880.]).unwrap());
        desk
    }
    fn act(d: &mut Desk, a: Action) {
        d.action(a, Default::default()).unwrap();
        d.prepare([1440., 880.]).unwrap();
    }
    fn stroke(d: &mut Desk, a: [u32; 2], b: [u32; 2]) {
        d.event(Event::Move(d.canvas().point(a))).unwrap();
        d.event(Event::Button(Pointer::Left, true, Default::default()))
            .unwrap();
        d.event(Event::Move(d.canvas().point(b))).unwrap();
        d.event(Event::Button(Pointer::Left, false, Default::default()))
            .unwrap();
    }
    #[test]
    fn live_motion_keeps_history_until_a_shot_is_restored() {
        let (_tmp, r) = fixture();
        let mut d = open(&r);
        act(&mut d, Action::Display(View::Live));
        let shot = d.scene().pose;
        assert!(d.take_camera_cut());

        d.event(Event::Move(d.canvas().point([48, 32]))).unwrap();
        d.event(Event::Wheel(1.)).unwrap();
        assert_ne!(d.scene().pose.fov_y, shot.fov_y);
        assert!(!d.take_camera_cut());
        d.event(Event::Key(Key::W, true, Default::default()))
            .unwrap();
        d.tick(std::time::Duration::from_millis(50)).unwrap();
        d.event(Event::Key(Key::W, false, Default::default()))
            .unwrap();
        assert_ne!(d.scene().pose.eye, shot.eye);
        assert!(!d.take_camera_cut());

        act(&mut d, Action::Home);
        assert_eq!(d.scene().pose, shot);
        assert!(d.take_camera_cut());
        assert!(!d.take_camera_cut());
    }

    #[test]
    fn map_selection_correction_layers_and_jump_preserve_the_instruction() {
        let (_tmp, r) = biome_project();
        let mut d = open(&r);
        act(&mut d, Action::Overview);
        assert_eq!(d.view(), View::Still);
        let key = d.snapshot().frame.clone();
        let (xy, id) = pick_generated(d.review(), &key);
        let f = d.review().frame(&key).unwrap();
        assert!(f.info.viewpoint.overhead);
        let center = f.ground([240, 160]).unwrap();
        assert!(center[0].abs() < 1. && center[2].abs() < 1.);
        assert!(f.ground([0, 0]).is_none());
        stroke(&mut d, xy, xy);
        assert!(
            matches!(f.select(d.snapshot(),&[]).unwrap().target.subject,Subject::Generated{instance} if instance.id==id)
        );
        act(&mut d, Action::Mode(Mode::Terrain));
        assert!(matches!(
            f.select(d.snapshot(), &[]).unwrap().target.subject,
            Subject::Terrain { .. }
        ));
        act(&mut d, Action::Mode(Mode::Generated));
        act(&mut d, Action::Placement(0));
        assert_eq!(d.snapshot().placement.as_deref(), Some(id.as_str()));
        act(&mut d, Action::Edit);
        d.event(Event::Text("この生成物の周囲を空ける".into()))
            .unwrap();
        act(&mut d, Action::Save);
        let saved = &d.review().data.instructions["I001"];
        let location = saved.target.landscape.as_ref().unwrap();
        assert!(location.environment.contains_key("trail"));
        let xz = location.xz;
        assert!(d.take_camera_cut());
        act(&mut d, Action::Jump);
        assert!(d.take_camera_cut());
        assert_eq!(d.view(), View::Live);
        let pose = d.scene().pose;
        assert!(!pose.overhead && (pose.eye[0] - xz[0]).abs() < 0.01);
        assert_eq!(d.snapshot().text, "この生成物の周囲を空ける");
        act(&mut d, Action::Layers);
        act(
            &mut d,
            Action::Layer(sashiko_world_review_core::ReviewLayer::Environment(0)),
        );
        assert_eq!(
            d.scene().pose.layer,
            sashiko_world_review_core::ReviewLayer::Environment(0)
        );
        act(&mut d, Action::Overview);
        assert_eq!(d.review().data.frames.len(), 2);
        assert_ne!(
            d.review().frame(&d.snapshot().frame).unwrap().image.rgba,
            f.image.rgba
        );
    }

    #[test]
    fn original_first_stroke_is_held_until_color_and_selection_arrive() {
        let (tmp, r) = fixture();
        let mut desk = open(&r);
        act(&mut desk, Action::Tool(Tool::Path));
        act(&mut desk, Action::Display(View::Live));
        act(&mut desk, Action::Edit);
        desk.event(Event::Text("この先の斜面を整える".into()))
            .unwrap();
        let ctrl = Modifiers {
            ctrl: true,
            shift: false,
        };
        desk.event(Event::Key(Key::Enter, true, ctrl)).unwrap();
        assert!(desk.review().data.instructions.is_empty());
        assert!(desk.field_cursor().is_some());
        let pose = desk.scene().pose;
        stroke(&mut desk, [16, 17], [35, 40]);
        assert!(desk.busy());
        assert!(desk.snapshot().strokes.is_empty());
        desk.event(Event::Key(Key::W, true, Default::default()))
            .unwrap();
        desk.tick(std::time::Duration::from_millis(80)).unwrap();
        assert_eq!(pose, desk.scene().pose);
        fs::rename(tmp.path().join("shot"), tmp.path().join("0000")).unwrap();
        desk.received(tmp.path()).unwrap();
        assert_eq!(desk.view(), View::Still);
        assert_eq!(desk.snapshot().frame, "F002");
        assert_eq!(desk.snapshot().text, "この先の斜面を整える");
        assert_eq!(desk.snapshot().strokes[0].points, [[16, 17], [35, 40]]);
        assert!(!desk.busy());
        act(&mut desk, Action::Undo);
        assert!(desk.snapshot().strokes.is_empty());
        act(&mut desk, Action::Redo);
        assert_eq!(desk.snapshot().strokes.len(), 1);
        act(&mut desk, Action::Settings);
        act(&mut desk, Action::Theme(2));
        act(&mut desk, Action::Shape);
        let style = desk.ui().theme;
        act(&mut desk, Action::Close);
        act(&mut desk, Action::Frame(0));
        assert!(desk.snapshot().text.is_empty());
        assert!(desk.snapshot().strokes.is_empty());
        act(&mut desk, Action::Frame(1));
        assert_eq!(desk.snapshot().strokes.len(), 1);
        desk.flush().unwrap();
        drop(desk);
        let mut desk = open(&r);
        assert_eq!(desk.ui().theme, style);
        assert_eq!(desk.snapshot().text, "この先の斜面を整える");
        assert_eq!(desk.snapshot().strokes[0].points, [[16, 17], [35, 40]]);
        for size in [[950., 640.], [1280., 720.], [1720., 1040.]] {
            desk.prepare(size).unwrap();
            assert!(!desk.prepare(size).unwrap());
        }
    }
    fn drag(d: &mut Desk, from: [f32; 2], to: [f32; 2]) {
        for event in [
            Event::Move(from),
            Event::Button(Pointer::Left, true, Default::default()),
            Event::Move(to),
            Event::Button(Pointer::Left, false, Default::default()),
        ] {
            d.event(event).unwrap();
            d.prepare([1440., 880.]).unwrap();
        }
    }
    #[test]
    fn panel_changes_keep_the_editor_and_persist_after_resize() {
        let (_tmp, r) = fixture();
        let mut d = open(&r);
        let area = d.canvas().area;
        let find = |d: &Desk, a| {
            (0..1440)
                .find(|x| d.ui().action_at([*x as f32, 310.]) == Some(a))
                .unwrap() as f32
        };
        let x = find(&d, Action::Left);
        drag(&mut d, [x, 310.], [266., 310.]);
        let x = find(&d, Action::Right);
        drag(&mut d, [x, 310.], [995., 310.]);
        let wide = d.canvas().area;
        assert!(wide.min[0] > area.min[0] && wide.max[0] < area.max[0]);
        act(&mut d, Action::Fold);
        act(&mut d, Action::Navigator);
        assert!(d.canvas().area.min[0] < area.min[0]);
        d.prepare([920., 650.]).unwrap();
        act(&mut d, Action::Edit);
        let text = "岩を動かす 🪨\r\n".repeat(55);
        d.event(Event::Text(text.clone())).unwrap();
        d.prepare([920., 650.]).unwrap();
        assert!(d.field_cursor().is_some_and(|r| r.max[1] < 650.));
        assert_eq!(d.snapshot().text, text.replace("\r\n", "\n"));
        d.flush().unwrap();
        drop(d);
        let mut d = open(&r);
        assert!(d.canvas().area.min[0] < area.min[0]);
        act(&mut d, Action::Navigator);
        assert_eq!(d.canvas().area, wide);
        act(&mut d, Action::Edit);
        let folded_y = d.field_cursor().unwrap().min[1];
        act(&mut d, Action::Fold);
        act(&mut d, Action::Edit);
        assert!(d.field_cursor().unwrap().min[1] >= folded_y);
        assert_eq!(d.snapshot().text, text.replace("\r\n", "\n"));
    }
    #[test]
    fn shortcut_and_button_share_save_state_and_only_publish_once() {
        let (_tmp, r) = fixture();
        let mut d = open(&r);
        let ctrl = Modifiers {
            ctrl: true,
            shift: false,
        };
        stroke(&mut d, [10, 9], [10, 9]);
        act(&mut d, Action::Edit);
        d.event(Event::Text("  丘を下げる\r\n".into())).unwrap();
        d.event(Event::Key(Key::Enter, true, ctrl)).unwrap();
        let saved = d.review().data.revision;
        assert_eq!(d.review().data.instructions.len(), 1);
        act(&mut d, Action::Mode(Mode::Auto));
        act(&mut d, Action::Edit);
        d.event(Event::Key(Key::Left, true, Default::default()))
            .unwrap();
        assert_eq!(d.snapshot().text, "丘を下げる");
        d.event(Event::Key(Key::Enter, true, ctrl)).unwrap();
        act(&mut d, Action::Save);
        assert_eq!(d.review().data.revision, saved);
        act(&mut d, Action::Edit);
        d.event(Event::Text("下書きの追記".into())).unwrap();
        act(&mut d, Action::Prompt);
        let prompt = d.take_copy().unwrap();
        assert!(prompt.contains("review.json") && !prompt.contains("下書きの追記"));
        assert_eq!(
            r.reload().unwrap().data.instructions["I001"].note.text,
            "丘を下げる"
        );
    }
    #[test]
    fn local_drafts_survive_ime_tab_and_external_proposals() {
        let (_tmp, mut r) = fixture();
        let mut desk = open(&r);
        stroke(&mut desk, [10, 9], [10, 9]);
        act(&mut desk, Action::Edit);
        desk.event(Event::Compose("なだらか".into(), Some((0, 3))))
            .unwrap();
        assert!(desk.snapshot().text.is_empty());
        desk.event(Event::Text("斜面をなだらかに".into())).unwrap();
        act(&mut desk, Action::Display(View::Live));
        let pose = desk.scene().pose;
        act(&mut desk, Action::Edit);
        desk.event(Event::Key(Key::W, true, Default::default()))
            .unwrap();
        desk.tick(std::time::Duration::from_millis(50)).unwrap();
        assert_eq!(desk.scene().pose, pose);
        act(&mut desk, Action::Display(View::Still));
        desk.flush().unwrap();
        assert!(r.reload().unwrap().data.instructions.is_empty());
        drop(desk);
        let mut desk = open(&r);
        assert_eq!(desk.snapshot().text, "斜面をなだらかに");
        act(&mut desk, Action::Save);
        act(&mut desk, Action::Edit);
        desk.event(Event::Text("。岩を移動".into())).unwrap();
        r = r.reload().unwrap();
        r.annotate(r.data.revision, note(), None).unwrap();
        desk.refresh().unwrap();
        assert!(!desk.has_conflict());
        assert!(desk.snapshot().text.ends_with("。岩を移動"));
        r.propose(r.data.revision, "I001", proposal(HILL)).unwrap();
        desk.refresh().unwrap();
        assert!(desk.has_conflict());
        desk.prepare([1440., 880.]).unwrap();
        act(&mut desk, Action::SaveCopy);
        let notes = &desk.review().data.instructions;
        assert!(notes["I001"].proposal.is_some());
        assert_eq!(notes["I003"].note.text, "斜面をなだらかに。岩を移動");
        assert!(notes["I003"].proposal.is_none());
        act(&mut desk, Action::Note(0));
        act(&mut desk, Action::Decide(Decision::Accepted));
        act(&mut desk, Action::Preview);
        assert!(desk.busy());
        assert_eq!(desk.capture_index(), 0);
        assert!(desk.review().data.published.is_none());
    }
}
