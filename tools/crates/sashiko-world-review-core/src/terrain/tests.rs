use super::*;
use sashiko_terrain::{GridSpec, TerrainSample};
use sashiko_world_cook::terrain::*;

fn doc() -> TerrainDocument {
    let mut d = TerrainDocument::new(TerrainRecipe {
        grid: GridSpec {
            origin: [-8; 2],
            spacing_mm: 500,
            tile_cells: 8,
            tiles: [2, 2],
        }
        .try_into()
        .unwrap(),
        seed: 3,
        source: TerrainSource::Uniform {
            sample: TerrainSample::soil(2.),
        },
        erosion: Default::default(),
    });
    d.layers.push(TerrainLayer::new(1, "soil"));
    d
}
fn part(id: u64, x: f32) -> TerrainProposal {
    Proposal {
        summary: format!("bank {id}"),
        requires: vec![],
        reason: String::new(),
        operations: vec![TerrainOperation::Draw {
            layer: 1,
            stroke: TerrainStroke {
                id,
                area: BrushPath::circle([x, 0.], 1.),
                effect: TerrainEffect::Raise { metres: 1. },
            },
        }],
    }
}

#[test]
#[cfg(feature = "edit-timing")]
fn edit_trace_distinguishes_a_new_source_from_a_history_read() -> Result<()> {
    use std::time::Instant;
    let stage = storage::Stage::new(&std::env::temp_dir())?;
    let mut editor = TerrainReview::open(stage.path(), doc)?;
    let initial = editor.data().base;
    for undo in [false, true] {
        let trace = edit_timing::Capture::begin();
        let start = Instant::now();
        if undo {
            editor.history(false)?;
        } else {
            editor.edit(&part(1, 0.).operations)?;
        }
        let names: Vec<_> = trace
            .finish(start, Instant::now())
            .into_iter()
            .map(|s| s.0)
            .collect();
        assert_eq!(names.contains(&"history_read"), undo);
        let write = [
            "file_create",
            "file_write",
            "file_sync",
            "file_close",
            "file_rename",
        ];
        let writes = names.windows(write.len()).filter(|w| *w == write).count();
        assert_eq!(writes, if undo { 1 } else { 2 });
    }
    assert_eq!(TerrainReview::open(stage.path(), doc)?.data().base, initial);
    Ok(())
}

#[test]
fn abandoned_and_stale_edits_preserve_the_saved_source_and_history() -> Result<()> {
    let root = std::env::temp_dir().join(format!("pending-terrain-{}", storage::unique()));
    let mut editor = TerrainReview::open(&root, doc)?;
    let initial = editor.data().base;
    let op = part(1, 0.);
    {
        let edit = editor.prepare_edit(&op.operations)?;
        assert_eq!(edit.cook().surface().height([0.; 2]), Some(3.));
        assert_eq!(TerrainReview::open(&root, doc)?.data().base, initial);
    }
    assert_eq!(editor.data().base, initial);
    assert!(editor.history(false).is_err());
    let edit = editor.prepare_edit(&op.operations)?;
    let mut other = TerrainReview::open(&root, doc)?;
    other.request("bank", [0.; 2], 2., [1.; 3])?;
    assert!(edit.commit().is_err());
    assert!(editor.reload()?);
    editor.prepare_edit(&op.operations)?.commit()?;
    let changed = editor.data().base;
    drop(editor.prepare_history(false)?);
    drop(editor.prepare_replace(doc())?);
    assert!(other.reload()?);
    assert_eq!(other.data().base, changed);
    assert_eq!(other.data().undo, [initial]);
    assert!(other.data().redo.is_empty());
    editor.history(false)?;
    assert_eq!(editor.data().base, initial);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn independent_readers_preview_only_selected_parts_and_restore_saved_history() -> Result<()> {
    let root = std::env::temp_dir().join(format!("terrain-case-{}", storage::unique()));
    let mut editor = TerrainReview::open(&root, doc)?;
    let id = editor.request("両岸を分けて提案", [0.; 2], 3., [1.; 3])?;
    let base = editor.data().base;
    let mut cli = TerrainReview::open(&root, doc)?;
    let ids = cli.propose(&id, base, vec![part(1, -2.), part(2, 2.), part(3, -2.)])?;
    assert!(editor.edit(&part(4, 0.).operations).is_err());
    assert!(editor.poll()? || editor.reload()?);
    assert!(editor.preview(&ids).is_err());
    let both = editor.preview(&ids[..2])?;
    assert_eq!(both.cook().surface().height([2., 0.]), Some(3.));
    let first = editor.preview(&ids[..1])?;
    editor.accept(first)?;
    assert_eq!(editor.surface().height([-2., 0.]), Some(3.));
    assert_eq!(editor.surface().height([2., 0.]), Some(2.));
    assert!(editor.accept(both).is_err());
    assert!(cli.publish().is_err());
    let saved = editor.publish()?;
    assert!(cli.reload()?);
    assert_eq!(cli.data().base, editor.data().base);
    cli.history(false)?;
    assert_eq!(cli.data().base, base);
    drop(cli);
    let mut restart = TerrainReview::open(&root, doc)?;
    restart.history(true)?;
    assert_eq!(restart.publish()?.revision, saved.revision);
    assert_eq!(restart.publish()?.written, 0);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn explicit_order_and_dependency_closure() -> Result<()> {
    let root = std::env::temp_dir().join(format!("terrain-case-{}", storage::unique()));
    let mut r = TerrainReview::open(&root, doc)?;
    let id = r.request("重ねる", [0.; 2], 2., [1.; 3])?;
    let mut second = part(2, 0.);
    second.requires.push(id.clone());
    let ids = r.propose(&id, r.data().base, vec![part(1, 0.), second])?;
    assert!(r.preview(&ids[1..]).is_err());
    let preview = r.preview(&r.data().with_dependencies(&ids[1])?)?;
    assert_eq!(preview.cook().surface().height([0.; 2]), Some(4.));
    r.reject(&id, true)?;
    assert!(r.accept(preview).is_err());
    assert_eq!(r.pending().count(), 0);
    let mut other = TerrainReview::open(&root, doc)?;
    assert_eq!(other.pending().count(), 0);
    let reply = r.propose(&id, r.data().base, vec![part(3, 0.), part(4, -2.)])?;
    assert_eq!(reply, ["t001", "t001.3"]);
    assert!(other.reload()?);
    assert_eq!(
        other.pending().collect::<Vec<_>>(),
        ["t001", "t001.2", "t001.3"]
    );
    let proposal = other.preview(&other.data().with_dependencies(&ids[1])?)?;
    assert_eq!(proposal.cook().surface().height([0.; 2]), Some(4.));
    other.reject(&id, false)?;
    assert_eq!(other.pending().collect::<Vec<_>>(), ["t001.3"]);
    let remaining = other.preview(&reply[1..])?;
    other.accept(remaining)?;
    assert_eq!(other.surface().height([-2., 0.]), Some(3.));
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn previews_are_bound_to_one_case_even_on_the_same_revision() -> Result<()> {
    let root = std::env::temp_dir().join(format!("two-cases-{}", storage::unique()));
    let open = |label: &str, x: f32| -> Result<_> {
        let mut desk = TerrainReview::open(&root.join(label), doc)?;
        let key = desk.request("bank", [0.; 2], 3., [1.; 3])?;
        let ids = desk.propose(&key, desk.data().base, vec![part(1, x)])?;
        let preview = desk.preview(&ids)?;
        Ok((desk, preview))
    };
    let (mut left, _) = open("left", -2.)?;
    let (_, right) = open("right", 2.)?;
    assert!(left.accept(right).is_err());
    assert_eq!(left.pending().count(), 1);
    assert!(
        part(1, 0.).operations[0]
            .writes(left.surface().grid(), 1)
            .is_err()
    );
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn cover_proposal_publishes_and_recovers_painted_and_plain_tiles() -> Result<()> {
    use sashiko_asset::{ObjectStore, terrain::TerrainIndex};
    let root = std::env::temp_dir().join(format!("cover-{}", storage::unique()));
    let mut r = TerrainReview::open(&root, doc)?;
    let world = root.join("world");
    r.publish()?;
    let store = ObjectStore::new(&world);
    let original = TerrainIndex::open(&world)?;
    let key = r.request("dry patch", [2., 2.], 1., [1.; 3])?;
    let mut proposal = part(1, 2.);
    proposal.operations = vec![TerrainOperation::Draw {
        layer: 1,
        stroke: TerrainStroke {
            id: 1,
            area: BrushPath::circle([2., 2.], 1.),
            effect: TerrainEffect::GroundCover {
                style: Some("dry".into()),
                strength: 1.,
            },
        },
    }];
    let ids = r.propose(&key, r.data().base, vec![proposal])?;
    let candidate = r.preview(&ids)?;
    r.accept(candidate)?;
    assert_eq!(r.publish()?.written, 1);
    let snapshot = TerrainIndex::open(&world)?.snapshot(&store, 0)?;
    assert_eq!(snapshot.query([2., 2.]).unwrap().cover[2], 1.);
    assert_eq!(snapshot.query([-2., -2.]).unwrap().cover, [0.; 5]);
    assert_eq!(
        original.snapshot(&store, 0)?.query([2., 2.]).unwrap().cover,
        [0.; 5]
    );
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn regeneration_requires_the_same_case_and_revision() -> Result<()> {
    let root = std::env::temp_dir().join(format!("terrain-worker-{}", storage::unique()));
    let mut editor = TerrainReview::open(&root, doc)?;
    let mut next = doc();
    next.recipe.seed += 1;
    let pending = editor.regenerate(next.clone())?;
    editor.edit(&part(1, 0.).operations)?;
    let changed = editor.data().base;
    assert!(pending.finish(&mut editor)?.is_none());
    assert_eq!(editor.data().base, changed);
    let pending = editor.regenerate(next.clone())?;
    let ready = pending.finish(&mut editor)?.unwrap();
    assert_eq!(ready.cook().document(), &next);
    ready.commit()?;
    editor.history(false)?;
    assert_eq!(editor.data().base, changed);
    fs::remove_dir_all(root)?;
    Ok(())
}
