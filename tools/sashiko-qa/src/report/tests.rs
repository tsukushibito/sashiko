use super::*;
use sashiko_qa_core::{Check, Info, Recorder, Run, Scenario};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn fixture(mutator: impl FnOnce(&mut [Vec<u8>])) -> Result<Temp> {
    fixture_options(None, None, mutator)
}
fn fixture_options(
    material_lod: Option<String>,
    occlusion: Option<String>,
    mutator: impl FnOnce(&mut [Vec<u8>]),
) -> Result<Temp> {
    let path = std::env::temp_dir().join(format!("qa-report-{}", pipe::id()?));
    fs::create_dir(&path)?;
    let dir = Temp(path);
    let run = Run {
        api: "test".into(),
        technique: None,
        material_lod,
        occlusion,
        session: "test".into(),
        build: "build".into(),
        machine: Value::Null,
        executable_sha256: "exe".into(),
        assets_sha256: "assets".into(),
        shaders_sha256: "shaders".into(),
        scenario: Scenario {
            game: "fixture".into(),
            route: "play".into(),
            checks: vec![Check::Values],
            extent: [2, 1],
            save: vec![[1, 1]],
            warmup: 0,
            frames: 1,
            ..Default::default()
        },
    };
    write_json(&dir.0.join("run.json"), &run)?;
    let mut r = Recorder::new(&dir.0, run)?;
    let info = Info {
        frame: 1,
        tick: 1,
        clock: "1".into(),
        scene: [2, 1],
        display: [2, 1],
        shadow: [1, 1],
        history: [2, 1],
        has_previous: false,
        view_projection: [[0.; 4]; 4],
        eye: [0.; 3],
        jitter: [0.; 2],
        previous_jitter: [0.; 2],
        exposure: 1.,
        vsm: None,
        reused: [false; 4],
        state: json!({}),
    };
    let mut data = Plane::ALL.map(|p| {
        vec![
            0;
            p.extent(&info)
                .map_or(0, |[w, h]| (w * h) as usize * p.bytes())
        ]
    });
    mutator(&mut data);
    r.push(Frame::copy(info, vec![], |p| &data[p as usize])?, None)?;
    r.finish(None)?;
    Ok(dir)
}

#[test]
fn coverage_gaps_remain_visible_without_hiding_failures() -> Result<()> {
    for (invalid, expected) in [(false, "UNVERIFIED"), (true, "FAIL")] {
        let a = fixture(|d| {
            if invalid {
                d[Plane::Depth as usize][..4].copy_from_slice(&f32::NAN.to_le_bytes());
            }
        })?;
        write_json(
            &a.0.join("quick.json"),
            &json!({"unobserved":["lod_changes"]}),
        )?;
        assert_eq!(summary(&a.0)?["verdict"], expected);
        assert_eq!(analyze(&a.0)?["online_verdict"], expected);
        assert_eq!(compare(&a.0, &a.0, None)?["before_verdict"], expected);
    }
    Ok(())
}

#[test]
fn timeline_can_rank_and_page_unsaved_ticks_without_loading_images() -> Result<()> {
    let a = fixture(|_| {})?;
    let mut s = sashiko_qa_core::samples(&a.0)?.next().unwrap()?;
    let mut lines = vec![];
    for (n, count) in [(1, 0), (2, 6), (3, 4), (4, 6)] {
        s.info.frame = n;
        s.info.tick = n;
        s.metrics.lod_changes = count;
        lines.push(serde_json::to_string(&s)?);
    }
    fs::write(a.0.join("samples.ndjson"), lines.join("\n"))?;
    let mut result = Summary::load(&a.0)?;
    result.checked = 4;
    result.missing = vec![4];
    fs::write(a.0.join("summary.json"), serde_json::to_vec(&result)?)?;
    let page = timeline(&a.0, 1, None, None, 2)?;
    assert_eq!(page["next"], 3);
    assert_eq!(page["frames"][0]["saved"], true);
    assert_eq!(page["frames"][1]["saved"], false);
    assert_eq!(page["frames"][1]["metrics"]["lod_changes"], 6);
    let top = timeline(&a.0, 1, None, Some("lod_changes"), 2)?;
    assert_eq!(top["frames"][0]["frame"], 2);
    assert_eq!(top["frames"][1]["frame"], 4);
    assert_eq!(top["frames"][1]["missing"], true);
    assert_eq!(top["frames"][1]["value"], 6.);
    let range = timeline(&a.0, 3, Some(3), None, 1)?;
    assert_eq!(range["frames"][0]["frame"], 3);
    assert!(range["next"].is_null());
    assert!(timeline(&a.0, 1, None, Some("history_reasons"), 2).is_err());
    assert!(timeline(&a.0, 1, None, Some("typo"), 2).is_err());
    assert!(timeline(&a.0, 4, Some(5), None, 1).is_err());
    fs::write(a.0.join("samples.ndjson"), &lines[0])?;
    assert!(timeline(&a.0, 1, None, Some("lod_changes"), 2).is_err());
    Ok(())
}

#[test]
fn replay_with_different_material_selection_is_not_a_like_for_like_pass() -> Result<()> {
    let a = fixture(|_| {})?;
    let b = fixture_options(Some("full".into()), None, |_| {})?;
    let report = compare(&a.0, &b.0, None)?;
    assert_eq!(report["changed_evidence"], 0);
    assert_eq!(report["same_material_lod"], false);
    assert_eq!(report["verdict"], "REVIEW");
    assert_eq!(compare(&b.0, &b.0, None)?["same_material_lod"], true);
    Ok(())
}

#[test]
fn identical_pixels_with_different_occlusion_modes_require_review() -> Result<()> {
    let a = fixture_options(None, Some("off".into()), |_| {})?;
    let b = fixture_options(None, Some("two-pass".into()), |_| {})?;
    let report = compare(&a.0, &b.0, None)?;
    assert_eq!(report["changed_evidence"], 0);
    assert_eq!(report["same_occlusion"], false);
    assert_eq!(report["verdict"], "REVIEW");
    assert_eq!(compare(&b.0, &b.0, None)?["same_occlusion"], true);
    Ok(())
}

#[test]
fn matching_colors_do_not_hide_changed_shadow_data() -> Result<()> {
    let a = fixture(|_| {})?;
    let b = fixture(|d| d[Plane::Shadow1 as usize].copy_from_slice(&0.5f32.to_le_bytes()))?;
    assert_eq!(compare(&a.0, &a.0, None)?["verdict"], "PASS");
    let result = compare(&a.0, &b.0, None)?;
    assert_eq!(result["changed_color"], 0);
    assert_eq!(result["changed_evidence"], 1);
    assert_eq!(result["frames"][0]["changed_planes"], json!(["shadow1"]));
    assert_eq!(
        result["frames"][0]["differences"],
        json!([
            {"view":"shadow1","count":1,"first":[0,0]}
        ])
    );
    assert!(result["frames"][0]["peak_pixel"].is_null());
    assert_eq!(result["verdict"], "REVIEW");
    let c = fixture(|d| d[Plane::Color as usize][0] = 255)?;
    let diff = compare(&a.0, &c.0, None)?;
    assert_eq!(diff["frames"][0]["changed_pixels"], 1);
    assert!(Path::new(diff["frames"][0]["absolute_srgb_x8"].as_str().unwrap()).is_file());
    Ok(())
}

#[test]
fn a_material_transition_can_renumber_draws_without_changing_visible_objects() -> Result<()> {
    let dir = fixture(|_| {})?;
    let frame = Frame::load(&dir.0, 1)?;
    let draw = |token: u32, object: &str| {
        let mut identity = [0; 8];
        identity[..4].copy_from_slice(&token.to_le_bytes());
        let part = sashiko_qa_core::Part {
            token,
            object: object.into(),
            source: "rock".into(),
            part: "0".into(),
            lod: None,
            coverage: 255,
            casts_shadow: true,
            morph: None,
        };
        Frame::copy(frame.info().clone(), vec![part], |p| {
            if p == Plane::Identity {
                &identity
            } else {
                frame.plane(p)
            }
        })
    };
    let before = draw(11, "rock/1")?;
    assert_eq!(
        changed_object_pixels(&before, &draw(12, "rock/1")?),
        Some(0)
    );
    assert_eq!(
        changed_object_pixels(&before, &draw(11, "rock/2")?),
        Some(1)
    );
    assert_eq!(changed_object_pixels(&before, &frame), Some(1));
    Ok(())
}

#[test]
fn compare_locates_native_samples_and_the_peak_rgb_delta() -> Result<()> {
    let a = fixture(|_| {})?;
    let b = fixture(|d| {
        d[Plane::Color as usize] = vec![1, 2, 0, 0, 0, 0, 3, 0];
        d[Plane::Identity as usize][4] = 5;
        d[Plane::Decision as usize][10] = 1;
    })?;
    let result = compare(&a.0, &b.0, None)?;
    let row = &result["frames"][0];
    assert!(row["changed_object_pixels"].is_null());
    assert_eq!(
        row["differences"],
        json!([
            {"view":"color","count":2,"first":[0,0]},
            {"view":"id","count":1,"first":[1,0]},
            {"view":"weight","count":1,"first":[1,0]}
        ])
    );
    assert_eq!(row["peak_pixel"], json!([1, 0]));
    assert_eq!(row["max_linear_u8"], 3);
    let x = Frame::load(&a.0, 1)?;
    let mut info = x.info().clone();
    info.has_previous = true;
    let y = Frame::copy(info, vec![], |p| {
        x.plane(match p {
            Plane::Previous => Plane::History,
            Plane::PreviousStatistics => Plane::Statistics,
            _ => p,
        })
    })?;
    assert_eq!(
        plane_difference(&x, &y, Plane::Previous),
        json!({"view":"previous","absent":"before"})
    );
    assert_eq!(
        plane_difference(&y, &x, Plane::PreviousStatistics),
        json!({"view":"previous_statistics","absent":"after"})
    );
    Ok(())
}

#[test]
fn buffered_or_truncated_issues_cannot_look_like_an_empty_result() -> Result<()> {
    let a = fixture(|data| {
        data[Plane::Depth as usize][..4].copy_from_slice(&f32::NAN.to_le_bytes());
        data[Plane::Scene as usize][..2].copy_from_slice(&0x7e00u16.to_le_bytes());
    })?;
    let root = &a.0;
    let first = issues(root, 1, 0)?;
    assert_eq!(first["total"], 2);
    assert_eq!(first["next"], 1);
    assert_eq!(issues(root, 2, 1)?["issues"].as_array().unwrap().len(), 1);
    assert!(issues(root, 2, usize::MAX)?["next"].is_null());
    fs::write(root.join("issues.ndjson"), b"")?;
    assert!(issues(root, 10, 0).is_err());
    let path = root.join("manifest.json");
    let mut manifest: Value = read_json(&path)?;
    manifest["outcome"] = json!({"state":"recording"});
    fs::write(&path, serde_json::to_vec(&manifest)?)?;
    assert!(
        issues(root, 10, 0)
            .unwrap_err()
            .to_string()
            .contains("not finalized")
    );
    assert!(summary(root).is_err());
    assert!(saved_frame(root, 1).is_err());
    assert!(analyze(root).is_err());
    manifest["outcome"] = json!({"state":"failed","reason":"disk full"});
    fs::write(path, serde_json::to_vec(&manifest)?)?;
    assert!(summary(root).unwrap_err().to_string().contains("disk full"));
    Ok(())
}

#[test]
fn a_partial_rescan_cannot_clear_the_online_verdict() -> Result<()> {
    let a = fixture(|_| {})?;
    let mut recorded = Summary::load(&a.0)?;
    recorded.checked = 8;
    recorded.reviews = 1;
    for verdict in [Verdict::Review, Verdict::Unverified, Verdict::Fail] {
        recorded.verdict = verdict;
        fs::write(a.0.join("summary.json"), serde_json::to_vec(&recorded)?)?;
        let answer = analyze(&a.0)?;
        assert_eq!(answer["online_checked"], 8);
        assert_eq!(answer["verdict"], json!(verdict));
        assert_eq!(answer["rescan"]["verdict"], "PASS");
        assert_eq!(answer["rescan"]["scanned"], 1);
    }
    Ok(())
}

#[test]
fn read_only_reports_use_the_recorded_grids_and_reject_missing_frames() -> Result<()> {
    let a = fixture(|_| {})?;
    assert_eq!(summary(&a.0)?["saved_count"], 1);
    let result = inspect(&a.0, 1, "color", Some([1, 0]), None, 2, None)?;
    assert_eq!(result["context"]["frames"], json!([1]));
    assert_eq!(result["sample"]["pixel"], json!([1, 0]));
    assert!(inspect(&a.0, 1, "previous", None, None, 0, None).is_err());
    assert!(inspect(&a.0, 2, "depth", None, None, 0, None).is_err());
    assert_eq!(analyze(&a.0)?["rescan"]["scanned"], 1);
    assert_eq!(issues(&a.0, 10, 0)?["issues"], json!([]));
    Ok(())
}
