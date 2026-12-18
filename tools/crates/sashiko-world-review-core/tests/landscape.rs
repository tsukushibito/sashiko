//! A small second project exercises the whole review / cook / publish path
//! including virtual pages, without loading the valley's art or a GPU.
use sashiko::{
    asset::world::{
        Grid, Layers, Limits, WorldSource,
        biome::{BiomeSource, EnvironmentProvider},
    },
    authoring::world::apply,
};
use sashiko_world_review_core::{
    Decision, Mark, Mode, Note, Project, Proposal, Review, ReviewLayer, Scope, Subject, Tool,
    Viewpoint, storage::Stage,
};
use serde_json::{Value, json};
use std::{fs, io, sync::Arc};

fn grid() -> Grid {
    Grid {
        world: "moon".into(),
        base: 1,
        origin: [-4, -4],
        dimensions: [2, 2],
        region_m: 4,
        step_m: 1,
    }
}
struct Moon;
impl EnvironmentProvider for Moon {
    fn elevation(&self, [x, _]: [f32; 2]) -> f32 {
        x * 0.2
    }
}

fn setup() -> (Stage, Review) {
    let tmp = Stage::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path().canonicalize().unwrap();
    const RULES: sashiko::authoring::world::TerrainRules =
        sashiko::authoring::world::TerrainRules {
            base: |[x, _]| f32::from(x) * 0.2,
            editable: |_| true,
            max_cm: 1200,
            capacity: 81,
        };
    let p = Project {
        terrain: RULES,
        prepare_assets: None,
        game: root.join("moon"),
        root,
        title: "月",
        kinds: &[],
        masked_kinds: &[],
        grid: grid(),
        limits: Limits {
            samples: 81,
            placements: 8,
        },
        viewpoint: Viewpoint {
            eye: [0., 5., 2.],
            yaw: 0.,
            pitch: -0.3,
            fov_y: 55.,
            extent: [192, 192],
            tick: 0,
            terrain_only: false,
            layer: ReviewLayer::Biomes,
            overhead: true,
        },
        edit: |source, map, ops| apply(source, &grid(), map, ops, RULES).map_err(io::Error::other),
        bake: |source| {
            let mut layers = source.layers.clone();
            layers.biomes = Some(Arc::new(
                source.biomes.as_ref().unwrap().bake(&grid(), &Moon)?,
            ));
            Ok(layers)
        },
        positions: |_| Ok(Vec::new()),
    };
    let source=WorldSource{routes:Vec::new(),layers:Layers::default(),biomes:Some(BiomeSource{
        catalog:serde_json::from_value(json!({
            "seed":42,"paging":{"side":16,"gutter":1},"materials":["dust","ice"],
            "fallback":"plain","fields":{"flux":{}},
            "rules":{
                "gems":{"asset":"gem","candidates_per_m2":1,"spacing_m":0,"scale":[1,2]},
                "debris":{"asset":"sand","candidates_per_m2":1,"spacing_m":0,"scale":[1,1],"ground_cover":true}
            }
        })).unwrap(),
        definitions:serde_json::from_value(json!({
            "plain":{"name":"平原","color":[80,60,90],"surface":{"dust":1},"scatter":{"gems":0.4,"debris":1}},
            "frozen":{"name":"氷","parent":"plain","color":[110,200,210],"surface":{"dust":0,"ice":1},"conditions":{"flux":{"min":2,"max":3}}}
        })).unwrap(),
        edits:Default::default(),
    })};
    fs::create_dir(&p.game).unwrap();
    source.write(&p.source(), &p.grid, p.limits).unwrap();
    let assets = p.root.join("assets");
    p.prepare(&assets).unwrap();
    let mut review =
        Review::create(&p, &assets, &Review::inbox(&assets).unwrap(), "氷の調整").unwrap();
    let photos = tmp.path().join("photos");
    review
        .overview(p.viewpoint, "vulkan", None, &photos)
        .unwrap();
    review.capture(1, &[photos.join("0000")]).unwrap();
    (tmp, review)
}

fn annotate(r: &mut Review, placement: Option<String>) -> String {
    let mode = if placement.is_some() {
        Mode::Generated
    } else {
        Mode::Terrain
    };
    r.annotate(
        r.data.revision,
        Note {
            mode,
            placement,
            frame: "F001".into(),
            text: "分布の調整".into(),
            strokes: vec![Mark {
                tool: Tool::Brush,
                points: vec![[96, 96]],
                radius: 27,
            }],
        },
        None,
    )
    .unwrap()
}
fn proposal(ops: Value) -> Proposal {
    serde_json::from_value(json!({"summary":"変更案","operations":ops})).unwrap()
}
fn snapshot(r: &Review, root: &std::path::Path) -> Layers {
    let snapshot = Layers::open(root, &grid(), r.project.limits).unwrap();
    snapshot.verify_pages().unwrap();
    snapshot.layers
}

#[test]
fn moving_one_instance_preserves_identity_across_cells_and_reversible_publication() {
    let (tmp, mut r) = setup();
    let original = snapshot(&r, &r.data.original_world());
    let frame = r.frame("F001").unwrap();
    let a = &frame.info.generated[0];
    let b = &frame.info.generated[1];
    let first = annotate(&mut r, Some(a.id.clone()));
    assert!(
        matches!(&r.data.instructions[&first].target.subject, Subject::Generated{instance} if instance.id==a.id)
    );
    let second = annotate(&mut r, Some(b.id.clone()));
    let target = a.xz.map(|v| if v < 0. { 2.25 } else { -2.25 });
    r.propose(
        r.data.revision,
        &first,
        proposal(json!([{"op":"move_generated","id":a.id,"xz":target,"yaw":2.0}])),
    )
    .unwrap();
    r.propose(
        r.data.revision,
        &second,
        proposal(json!([{"op":"exclude_generated","id":b.id}])),
    )
    .unwrap();
    let impact = r.chosen(Scope::Candidate).unwrap().impact.as_ref().unwrap();
    assert_eq!(impact.by_rule["gems"].removed, 1);
    assert!(impact.cells.contains(&grid().region(a.xz).unwrap()));
    assert!(impact.cells.contains(&grid().region(target).unwrap()));
    r.decide(
        r.data.revision,
        &[(first, Decision::Accepted, String::new())],
    )
    .unwrap();
    r.preview(r.data.revision).unwrap();
    let preview = r.chosen(Scope::Preview).unwrap().clone();
    let d = preview.impact.as_ref().unwrap().by_rule["gems"];
    assert_eq!((d.pinned, d.moved, d.modified, d.removed), (1, 1, 1, 0));
    let pair = r.compare_overview("F001", Scope::Preview).unwrap();
    assert_ne!(pair.before.rgba, pair.after.rgba);
    assert_eq!(
        r.project.verify(&r.data.original_world()).unwrap(),
        r.data.base
    );
    assert_eq!(preview.changed.len(), 1);
    assert!(preview.changed[0].ends_with("/generated.json"));
    assert!(!r.project.source().join(&preview.changed[0]).exists());
    r.finalize(r.data.revision, preview.token.unwrap()).unwrap();
    let active = snapshot(&r, &r.data.original_world());
    let list = active.biomes.unwrap();
    let moved = list
        .instances()
        .find(|g| format!("{:016x}", g.id) == a.id)
        .unwrap();
    assert!(moved.pinned && moved.xz == target && moved.yaw == 2.);
    assert_eq!(
        list.instances().count(),
        original.biomes.unwrap().instances().count()
    );
    let clear = proposal(json!([{"op":"clear_override","target":{"layer":"generated","id":a.id}}]));
    let reset = r
        .project
        .compile(
            &r.project.source(),
            &tmp.path().join("reset"),
            &clear.operations,
        )
        .unwrap();
    assert_eq!(reset.revision, r.data.base);
}

#[test]
fn painting_and_clearing_materials_preserves_the_underlying_biome() {
    let (_tmp, mut r) = setup();
    let key = annotate(&mut r, None);
    let area = json!({"shape":"samples","grid_spans":[[0,-1,1]]});
    let paint = proposal(json!([{"op":"set_material","material":"ice","area":area,"strength":1}]));
    r.propose(r.data.revision, &key, paint).unwrap();
    let version = r.chosen(Scope::Candidate).unwrap();
    assert_eq!(version.impact.as_ref().unwrap().edited_points, 3);
    let dir = r.version(version.revision);
    let selected = snapshot(&r, &dir.join("world"));
    let p = selected.biomes.as_ref().unwrap().sample([0., 0.]).unwrap();
    assert_eq!(p.material(1), Some(1.));
    assert_eq!(p.dominant().id, "plain");
    assert_eq!(p.overrides() & 8, 8);
    let clear =
        proposal(json!([{"op":"clear_override","target":{"layer":"material","area":area}}]));
    let restored = r
        .project
        .compile(
            &dir.join("source"),
            &r.folder.join("restored"),
            &clear.operations,
        )
        .unwrap();
    assert_eq!(restored.revision, r.data.base);
}

#[test]
fn painted_samples_and_rule_edits_use_the_same_cook_and_ordered_write_set() {
    let (_tmp, mut r) = setup();
    let a = annotate(&mut r, None);
    let b = annotate(&mut r, None);
    let Subject::Terrain { grid_spans, .. } = &r.data.instructions[&a].target.subject else {
        panic!()
    };
    let area = json!({"shape":"samples","grid_spans":grid_spans});
    let disk = json!({"shape":"circle","center":[0,0],"radius":1});
    r.propose(r.data.revision,&a,proposal(json!([
        {"op":"set_environment","area":area,"field":"flux","value":2.5},
        {"op":"set_biome","area":area,"biome":"frozen","strength":1},
        {"op":"set_density","area":area,"rule":"debris","multiplier":0},
        {"op":"update_scatter","id":"gems","rule":{"asset":"gem","spacing_m":0,"scale":[1,2],"candidates_per_m2":1}},
        {"op":"update_biome","id":"frozen","definition":{"name":"氷原","parent":"plain","surface":{"dust":0,"ice":1},"conditions":{"flux":{"min":2,"max":3}}}}
    ]))).unwrap();
    let version = r.chosen(Scope::Candidate).unwrap();
    let impact = version.impact.as_ref().unwrap();
    assert!(impact.edited_points > 1 && impact.changed_samples > 1 && impact.cells.len() == 4);
    assert!(impact.by_rule["debris"].removed > 0);
    let layers = snapshot(&r, &r.version(version.revision).join("world"));
    let sample = layers.biomes.as_ref().unwrap().sample([0., 0.]).unwrap();
    assert_eq!(sample.dominant().name, "氷原");
    assert_eq!(sample.environment("flux"), Some(2.5));
    assert_eq!(sample.material(1), Some(1.));
    let mut overlap = proposal(
        json!([{"op":"clear_override","target":{"layer":"density","area":disk,"rule":"debris"}}]),
    );
    let revision = r.data.revision;
    assert!(
        r.propose(revision, &b, overlap.clone())
            .unwrap_err()
            .to_string()
            .contains("dependency")
    );
    assert_eq!(r.data.revision, revision);
    overlap.requires = vec![a.clone()];
    overlap.reason = "先の案の中央を再生成".into();
    r.propose(revision, &b, overlap).unwrap();
    assert!(
        r.decide(r.data.revision, &[(b, Decision::Accepted, String::new())])
            .is_err()
    );
}

#[test]
fn invalid_and_ground_cover_edits_cannot_install_a_partial_candidate() {
    let (_tmp, mut r) = setup();
    let key = annotate(&mut r, None);
    let original = snapshot(&r, &r.data.original_world()).biomes.unwrap();
    let debris = original
        .instances()
        .find(|g| original.rules()[g.rule as usize].ground_cover)
        .unwrap();
    let rev = r.data.revision;
    let id = r.frame("F001").unwrap().info.generated[0].id.clone();
    for bad in [
        json!({"op":"move_generated","id":id,"xz":[4,2]}),
        json!({"op":"exclude_generated","id":"deadbeefdeadbeef"}),
        json!({"op":"pin_generated","id":format!("{:016x}",debris.id)}),
        json!({"op":"set_environment","area":{"shape":"circle","center":[0,0],"radius":1},"field":"slope","value":5}),
        json!({"op":"update_biome","id":"frozen","definition":{"name":"氷","parent":"frozen"}}),
        json!({"op":"update_scatter","id":"gems","rule":{"asset":"gem","spacing_m":-1,"scale":[1,2],"candidates_per_m2":1}}),
    ] {
        let result = r.propose(
            rev,
            &key,
            proposal(json!([{"op":"pin_generated","id":id},bad])),
        );
        assert!(result.is_err(), "{bad}");
        assert_eq!(r.reload().unwrap().data.revision, rev);
        assert!(r.data.candidate.is_none());
    }
}
