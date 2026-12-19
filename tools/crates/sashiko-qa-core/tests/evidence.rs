use half::f16;
use sashiko_inspect::QualityPort;
use sashiko_inspector_core::report::{Manifest, Outcome};
use sashiko_qa_core::{
    Analyzer, Check, Controller, Frame, HostCapabilities, Info, Part, Plane, Recorder, Run,
    Scenario, VIEWS, Verdict, issues, read_json, write_json,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new(scenario: Scenario) -> (Self, Run) {
        let scenario = Scenario {
            game: "fixture".into(),
            route: "play".into(),
            ..scenario
        };
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let temp = std::env::temp_dir().join(format!(
            "sashiko-qa-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&temp).unwrap();
        let run = Run {
            scenario,
            session: "test".into(),
            build: "checked".into(),
            executable_sha256: "exe".into(),
            assets_sha256: "assets".into(),
            shaders_sha256: "shader".into(),
            api: "test".into(),
            technique: None,
            material_lod: None,
            occlusion: None,
            machine: json!({}),
        };
        write_json(&temp.join("run.json"), &run).unwrap();
        (Self(temp), run)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn rgba(v: [f32; 4]) -> [u8; 8] {
    v.map(|x| f16::from_f32(x).to_le_bytes())
        .as_flattened()
        .try_into()
        .unwrap()
}

fn test_frame(n: u32, side: u32, edit: impl FnOnce(&mut [Vec<u8>])) -> Frame {
    shadow_frame(n, side, None, edit)
}
fn shadow_frame(
    n: u32,
    side: u32,
    vsm: Option<sashiko_qa_core::VirtualShadow>,
    edit: impl FnOnce(&mut [Vec<u8>]),
) -> Frame {
    use Plane::*;
    let size = [side, side];
    let info = Info {
        frame: n,
        tick: n,
        clock: n.to_string(),
        display: size,
        scene: size,
        history: size,
        shadow: [2, 2],
        has_previous: n > 1,
        view_projection: [[0.; 4]; 4],
        eye: [0.; 3],
        jitter: [0.; 2],
        previous_jitter: [0.; 2],
        exposure: 1.,
        vsm,
        reused: [false; 4],
        state: Value::Null,
    };
    let parts = (1..=2)
        .map(|token| Part {
            token,
            object: format!("tree/{token}"),
            source: "grove".into(),
            part: "trunk".into(),
            lod: Some(if n == 1 { 0 } else { 1 }),
            coverage: 255,
            casts_shadow: true,
            morph: None,
        })
        .collect();
    let mut data = Plane::ALL.map(|p| {
        let count = p.extent(&info).map_or(0, |[w, h]| (w * h) as usize);
        match p {
            Color => [20, 30, 40, 255].repeat(count),
            Identity => 1u32.to_le_bytes().repeat(count),
            Depth | Shadow0 | Shadow1 | Shadow2 | Shadow3 => 0.5f32.to_le_bytes().repeat(count),
            Motion => rgba([0., 0., if n == 1 { 0. } else { 3. }, 3.]).repeat(count),
            Scene | History | Previous => rgba([1., 1., 1., 3.]).repeat(count),
            Sun => rgba([0.75, 1., 0.25, 1.]).repeat(count),
            Statistics | PreviousStatistics => [8, 128, 0, 0].repeat(count),
            Decision => rgba(if n == 1 {
                [0., 1., 0., 0.]
            } else {
                [0.5, 0., 0., 0.]
            })
            .repeat(count),
        }
    });
    edit(&mut data);
    Frame::copy(info, parts, |p| &data[p as usize]).unwrap()
}
#[test]
fn virtual_sun_distinguishes_fallback_from_unmapped_and_invalid_levels() {
    let v = sashiko_qa_core::VirtualShadow {
        requested: 2,
        resident: 1,
        missing: 1,
        capacity: 1,
        ..Default::default()
    };
    let make = |sun, vsm| {
        shadow_frame(1, 3, Some(vsm), |p| {
            p[Plane::Sun as usize] = rgba(sun).repeat(9)
        })
    };
    let scan = |f: &Frame| Analyzer::default().scan(f, None, &[Check::Shadow], None);
    let frame = make([0.4, 7., 1., 1.], v);
    assert!(frame.view_size("shadow0").is_err());
    assert!(frame.view_size("cascade").is_err());
    assert!(frame.picture("vsm_level", None, None).is_ok());
    assert!(frame.picture("vsm_fallback", None, None).is_ok());
    let ok = scan(&frame);
    assert_eq!(ok.verdict, Verdict::Pass);
    assert_eq!(ok.metrics.vsm_levels[7], 9);
    assert_eq!(ok.metrics.vsm_fallback, 9);
    assert_eq!(ok.metrics.cascade_pixels, [0; 4]);
    for (sun, reason) in [
        ([1., 0., 0., 2.], "vsm_receiver_missing"),
        ([1., 8., 0., 1.], "invalid_sun_sample"),
    ] {
        let result = scan(&make(sun, v));
        assert_eq!(result.verdict, Verdict::Fail);
        assert_eq!(result.issues[0].reason, reason);
    }
    let mut bad = v;
    bad.invalid_mapping = 1;
    assert_eq!(scan(&make([1., 1., 0., 1.], bad)).verdict, Verdict::Fail);
}

fn frame(n: u32) -> Frame {
    test_frame(n, 3, |_| {})
}

#[test]
fn mask_hole_and_foreground_tap_are_distinct() {
    let f = test_frame(2, 3, |p| {
        p[Plane::Identity as usize][..4].copy_from_slice(&0u32.to_le_bytes());
        p[Plane::Depth as usize][..4].copy_from_slice(&1f32.to_le_bytes());
        p[Plane::Identity as usize][8..12].copy_from_slice(&2u32.to_le_bytes());
        p[Plane::Decision as usize][8..16].copy_from_slice(&rgba([0.25, 72., 1., 0.]));
    });
    assert!(f.pick([0, 0]).unwrap()["object"].is_null());
    let sample = f.pick([1, 0]).unwrap();
    let first = f.objects("tree/", None, 0, 1);
    let obj = &first["objects"][0];
    assert_eq!(obj["area"], 7);
    assert_eq!(obj["levels"], json!([1]));
    assert_eq!(first["total"], 2);
    assert_eq!(first["next"], 1);
    let pixel = serde_json::from_value(obj["pixel"].clone()).unwrap();
    assert_eq!(f.pick(pixel).unwrap()["object"], obj["object"]);
    assert_eq!(
        f.objects("tree/2", None, 0, 1)["objects"][0]["pixel"],
        json!([2, 0])
    );
    assert_eq!(sample["object"], "tree/1");
    assert_eq!(sample["part"]["lod"], 1);
    assert_eq!(sample["taa"]["tap_part"]["object"], "tree/2");
    assert_eq!(
        sample["taa"]["reasons"],
        json!(["depth_rejection", "recovered"])
    );
    assert_eq!(sample["sun"]["visibility"], 0.75);
    assert_eq!(sample["sun"]["blend"], 0.25);
    assert_eq!(f.texel("shadow3", [0, 0]).unwrap()["value"], 0.5);
    assert_eq!(f.texel("id", [2, 0]).unwrap()["value"]["token"], 2);
    assert!(f.pick([3, 0]).is_err());
    for view in VIEWS {
        if view.starts_with("vsm_") {
            assert!(f.view_size(view).is_err());
            continue;
        }
        let img = f.picture(view, Some([0, 0, 2, 2]), None).unwrap();
        assert_eq!(img.rgb.len(), 12);
        assert!(f.texel(view, [1, 1]).is_ok());
        assert!(f.texel(view, [u32::MAX, 0]).is_err());
        assert!(f.picture(view, Some([u32::MAX, 0, 2, 2]), None).is_err());
    }
}

#[test]
fn lod_filter_selects_the_minor_side_of_a_dithered_placement() {
    let source = test_frame(1, 3, |p| {
        for i in [1, 5] {
            p[Plane::Identity as usize][4 * i..4 * i + 4].copy_from_slice(&2u32.to_le_bytes());
        }
    });
    let mut parts = source.parts().to_vec();
    parts[1].object = parts[0].object.clone();
    parts[0].lod = Some(2);
    parts[1].lod = Some(3);
    let f = Frame::copy(source.info().clone(), parts, |p| source.plane(p)).unwrap();
    let both = f.objects("tree/", None, 0, 1);
    assert_eq!(both["objects"][0]["levels"], json!([2, 3]));
    assert_eq!(both["objects"][0]["area"], 9);
    assert_eq!(f.objects("", Some(1), 0, 1)["total"], 0);
    assert_eq!(f.objects("", Some(2), 0, 1)["objects"][0]["area"], 7);
    let filtered = f.objects("tree/1", Some(3), 0, 1);
    let small = &filtered["objects"][0];
    assert_eq!(small["area"], 2);
    assert_eq!(small["bounds"], json!([1, 0, 2, 1]));
    let pixel = serde_json::from_value(small["pixel"].clone()).unwrap();
    let pick = f.pick(pixel).unwrap();
    assert_eq!(pick["object"], "tree/1");
    assert_eq!(pick["part"]["lod"], 3);

    let (tmp, run) = Fixture::new(Scenario::default());
    let mut c = Controller::new(
        &tmp.0,
        run,
        HostCapabilities {
            routes: &["play"],
            ..Default::default()
        },
    )
    .unwrap();
    c.command(json!({"op":"step","ticks":1})).unwrap();
    c.begin().unwrap();
    c.complete(f).unwrap();
    let reply = c
        .command(json!({
            "op":"objects","prefix":"tree/1","lod":3,"offset":0,"limit":1
        }))
        .unwrap();
    assert_eq!(reply, filtered);
    c.finish(None).unwrap();
}

#[test]
fn matches_reprojected_surfaces_across_lod_and_rejects_occlusion() {
    let source = frame(1);
    let mut swapped = source.parts().to_vec();
    swapped[0].object = "tree/2".into();
    swapped[1].object = "tree/1".into();
    let prev = Frame::copy(source.info().clone(), swapped, |plane| source.plane(plane)).unwrap();
    let f = test_frame(2, 3, |p| {
        p[Plane::Motion as usize] = rgba([-1., 0., 3., 3.]).repeat(9);
        p[Plane::Identity as usize] = 2u32.to_le_bytes().repeat(9);
        p[Plane::Identity as usize][4..8].copy_from_slice(&1u32.to_le_bytes());
    });
    let s = Analyzer::default().scan(&f, Some(&prev), &Check::ALL, Some("tree/2"));
    assert_eq!(s.verdict, Verdict::Pass);
    assert_eq!(s.metrics.surface_pairs, 5);
    assert_eq!(s.metrics.lod_changes, 5);
    assert_eq!(s.metrics.max_motion_px, 1.);
    assert_eq!(s.tracked.unwrap().area, 8);
}

#[test]
fn history_inputs_are_the_exact_last_outputs_across_consecutive_ticks() {
    let stale = test_frame(3, 3, |p| {
        p[Plane::Previous as usize][24] ^= 1;
        p[Plane::Previous as usize][25] ^= 1;
        p[Plane::PreviousStatistics as usize][4] ^= 1;
    });
    let mut analyzer = Analyzer::default();
    let s = analyzer.scan(&stale, Some(&frame(2)), &Check::ALL, None);
    assert_eq!(s.verdict, Verdict::Fail);
    assert_eq!(s.issues.len(), 2);
    assert_eq!(s.issues[0].reason, "previous_history_mismatch");
    assert_eq!(s.issues[0].count, 1);
    assert_eq!(s.issues[0].pixel, [0, 1]);
    assert_eq!(s.issues[1].reason, "previous_statistics_mismatch");
    assert_eq!(s.issues[1].pixel, [1, 0]);
    for prior in [None, Some(frame(1))] {
        assert_eq!(
            analyzer
                .scan(&stale, prior.as_ref(), &Check::ALL, None)
                .verdict,
            Verdict::Pass
        );
    }
    assert_eq!(
        analyzer
            .scan(&stale, Some(&frame(2)), &[Check::Values], None)
            .verdict,
        Verdict::Pass
    );
}

#[test]
fn a_static_resolved_edge_does_not_move_with_raster_jitter() {
    let make = |n| {
        let data = test_frame(n, 3, |p| {
            for i in 0..9 {
                p[Plane::Color as usize][4 * i] = (i % 3 * 100) as u8;
            }
            if n == 2 {
                p[Plane::Motion as usize] = rgba([-0.75, 0., 3., 3.]).repeat(9);
            }
        });
        let mut info = data.info().clone();
        info.jitter[0] = if n == 1 { -0.375 } else { 0.375 };
        info.previous_jitter[0] = -0.375;
        Frame::copy(info, data.parts().to_vec(), |p| data.plane(p)).unwrap()
    };
    let s = Analyzer::default().scan(&make(2), Some(&make(1)), &Check::ALL, None);
    // The left column has no matching depth sample. Six pairs remain.
    assert_eq!(s.metrics.surface_pairs, 6);
    assert_eq!(s.metrics.color_pairs, 6);
    assert_eq!(s.metrics.mean_color_error, 0.);
}

#[test]
fn reprojected_means_count_only_comparable_samples() {
    let f = test_frame(2, 3, |p| {
        p[Plane::Motion as usize][..8].copy_from_slice(&rgba([0., 0., 4., 3.]));
        p[Plane::Sun as usize] = rgba([0.25, 0., 0., 1.]).repeat(9);
        p[Plane::Sun as usize][8..16].copy_from_slice(&rgba([1., 0., 0., 0.]));
        p[Plane::Color as usize] = [71, 81, 91, 255].repeat(9);
    });
    let s = Analyzer::default().scan(&f, Some(&frame(1)), &Check::ALL, None);
    assert_eq!(s.metrics.surface_pairs, 9);
    assert_eq!(s.metrics.depth_disagreement, 1);
    assert_eq!(s.metrics.color_pairs, 8);
    assert_eq!(s.metrics.sun_pairs, 7);
    assert!((s.metrics.mean_color_error - 0.2).abs() < 1e-6);
    assert_eq!(s.metrics.mean_sun_change, 0.5);
}

#[test]
fn independent_plane_violations_are_not_hidden_by_an_invalid_motion_or_decision() {
    // Same extent for shadow and scene. A shadow texel still has no scene ID.
    use Plane::*;
    let f = test_frame(2, 2, |p| {
        p[Shadow2 as usize][8..12].copy_from_slice(&1.5f32.to_le_bytes());
        p[Sun as usize][8..16].copy_from_slice(&rgba([0.5, 4., 0., 1.]));
        for plane in [Motion, Scene, Decision, History, Previous] {
            p[plane as usize][..8].copy_from_slice(&rgba([f32::NAN, 0., 1., 1.]));
        }
    });
    let s = Analyzer::default().scan(&f, None, &Check::ALL, None);
    assert_eq!(s.verdict, Verdict::Fail);
    for (plane, reason) in [
        (Shadow2, "invalid_cascade_depth"),
        (Sun, "invalid_sun_sample"),
        (Motion, "invalid_motion"),
        (Scene, "nonfinite_radiance"),
        (Decision, "invalid_decision"),
        (History, "nonfinite_history"),
        (Previous, "nonfinite_previous"),
    ] {
        let issue = s.issues.iter().find(|v| v.plane == plane).unwrap();
        assert_eq!(issue.reason, reason);
        assert_eq!(issue.count, 1);
        if plane == Shadow2 {
            assert_eq!(issue.pixel, [0, 1]);
            assert!(issue.object.is_none());
        }
    }
}

#[test]
fn stores_only_requested_frames_and_event_context_once() {
    let (tmp, run) = Fixture::new(Scenario {
        save: vec![[1, 1], [4, 4]],
        ..Default::default()
    });
    let mut recorder = Recorder::new(&tmp.0, run).unwrap();
    for n in 1..=9 {
        let f = test_frame(n, 3, |p| {
            if n == 5 {
                p[Plane::Motion as usize][..8].copy_from_slice(&rgba([f32::NAN, 0., 1., 1.]));
                p[Plane::Identity as usize][4..8].copy_from_slice(&9876u32.to_le_bytes());
            }
        });
        recorder.push(f, None).unwrap();
    }
    let s = recorder.finish(None).unwrap();
    assert_eq!(s.checked, 9);
    assert_eq!(s.saved, [1, 3, 4, 5, 6, 7]);
    assert_eq!(s.verdict, Verdict::Fail);
    let found = issues(&tmp.0)
        .unwrap()
        .collect::<sashiko_qa_core::Result<Vec<_>>>()
        .unwrap();
    assert!(
        found
            .iter()
            .any(|i| i.reason == "unknown_token" && i.pixel == [1, 0])
    );
    assert!(
        found
            .iter()
            .any(|i| i.reason == "invalid_motion" && i.pixel == [0, 0])
    );
    assert!(matches!(
        Manifest::read(&tmp.0).unwrap().outcome,
        Outcome::Complete
    ));
    let recovered = Frame::load(&tmp.0, 5).unwrap();
    assert_eq!(recovered.pick([1, 0]).unwrap()["token"], 9876);
    assert!(Frame::load(&tmp.0, 2).is_err());
    let path = tmp.0.join("frames/000005.bin");
    let mut bytes = fs::read(&path).unwrap();
    bytes[1] ^= 1;
    fs::write(path, bytes).unwrap();
    assert!(Frame::load(&tmp.0, 5).is_err());
}

#[test]
fn missing_context_and_absent_history_are_never_a_pass() {
    let (tmp, run) = Fixture::new(Scenario {
        limit_mib: 1,
        save: vec![[1, 1]],
        ..Default::default()
    });
    let mut recorder = Recorder::new(&tmp.0, run).unwrap();
    recorder.push(test_frame(1, 160, |_| {}), None).unwrap();
    let s = recorder.finish(None).unwrap();
    assert_eq!(s.missing, [1]);
    assert_eq!(s.verdict, Verdict::Unverified);
    let report = Manifest::read(&tmp.0).unwrap();
    assert!(matches!(report.outcome, Outcome::Partial { .. }));
    assert_eq!(report.gaps[0].first, 1);
}

#[test]
fn commands_cannot_mutate_an_inflight_tick_and_replay_is_complete() {
    let (tmp, run) = Fixture::new(Scenario::default());
    let mut c = Controller::new(
        &tmp.0,
        run,
        HostCapabilities {
            routes: &["play"],
            input: true,
            camera: true,
            recapture: false,
        },
    )
    .unwrap();
    assert!(c.begin().is_err());
    assert!(c.command(json!({"op":"save","path":"ignored"})).is_err());
    c.command(json!({"op":"step","ticks":2})).unwrap();
    assert!(c.begin().unwrap().is_empty());
    assert_eq!(
        c.command(json!({"op":"input","command":{}})),
        Err("RUNNING")
    );
    c.command(json!({"op":"pause"})).unwrap();
    assert!(!c.can_start());
    assert!(c.complete(frame(2)).is_err());
    c.complete(frame(1)).unwrap();
    assert_eq!(c.status()["paused"], true);
    c.command(json!({"op":"input","command":{"op":"input.key","key":"W","down":true}}))
        .unwrap();
    c.command(json!({"op":"camera","pose":{"eye":[0,2,0],"forward":[0,0,-1],"cut":true}}))
        .unwrap();
    c.command(json!({"op":"track","object":"tree/1"})).unwrap();
    c.command(json!({"op":"capture","frames":1})).unwrap();
    assert_eq!(c.begin().unwrap().len(), 1);
    assert!(c.take_cut());
    assert!(!c.take_cut());
    c.complete(frame(2)).unwrap();
    assert_eq!(c.status()["tracked"]["area"], 9);
    c.command(json!({"op":"close"})).unwrap();
    assert!(c.closing());
    let s = c.finish(None).unwrap();
    assert_eq!(s.saved, [1, 2]);
    let replay: Scenario = read_json(&tmp.0.join("replay.json")).unwrap();
    replay.validate().unwrap();
    assert_eq!(replay.actions.len(), 3);
    assert_eq!(replay.end(), 2);
    assert_eq!(replay.save, [[1, 2]]);
    assert!(
        matches!(&replay.actions[2],sashiko_qa_core::Action::Track{object:Some(id),..} if id=="tree/1")
    );
    assert_eq!(replay.actions[1].tick(), 2);
    let log = fs::read_to_string(tmp.0.join("operations.ndjson")).unwrap();
    let ops: Vec<Value> = log
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(ops[0], json!({"after":0,"request":{"op":"step","ticks":2}}));
    assert_eq!(ops[2]["after"], 1);
    assert_eq!(ops[2]["request"]["op"], "input");
    assert_eq!(ops.last().unwrap()["request"]["op"], "close");
    assert_eq!(ops.len(), 7);
}

#[test]
fn full_black_or_white_needs_review_and_resets_must_agree() {
    for value in [0, 255] {
        let f = test_frame(2, 3, |data| data[Plane::Color as usize].fill(value));
        let sample = Analyzer::default().scan(&f, None, &Check::ALL, None);
        assert_eq!(sample.verdict, Verdict::Review);
        assert_eq!(sample.issues[0].count, 9);
        assert!(f.pick([1, 1]).unwrap()["taa"]["previous_at_same_pixel"].is_object());
    }
    let f = test_frame(1, 3, |data| data[Plane::Decision as usize].fill(0));
    let sample = Analyzer::default().scan(&f, None, &Check::ALL, None);
    assert_eq!(sample.verdict, Verdict::Fail);
    assert_eq!(sample.issues[0].reason, "history_reset_mismatch");
    assert!(f.pick([1, 1]).unwrap()["taa"]["previous_at_same_pixel"].is_null());
}

#[test]
fn individual_sources_can_be_paged_while_the_host_is_paused() {
    let (tmp, run) = Fixture::new(Scenario::default());
    let list = json!({"stand/5":[{"object":"tree/1"},{"object":"tree/3"}]});
    write_json(&tmp.0.join("groups.json"), &list).unwrap();
    let mut c = Controller::new(
        &tmp.0,
        run,
        HostCapabilities {
            routes: &["play"],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        c.command(json!({"op":"camera","pose":null})),
        Err("UNSUPPORTED")
    );
    assert_eq!(
        c.command(json!({"op":"input","command":{}})),
        Err("UNSUPPORTED")
    );
    assert_eq!(
        c.command(json!({"op":"recapture","from":1,"frames":1})),
        Err("UNSUPPORTED")
    );
    let caps = c.command(json!({"op":"capabilities"})).unwrap();
    assert!(
        !caps["operations"]
            .as_array()
            .unwrap()
            .contains(&json!("camera"))
    );
    let page = c
        .command(json!({"op":"members","object":"stand/5","offset":1,"limit":1}))
        .unwrap();
    assert_eq!(page["total"], 2);
    assert_eq!(page["members"][0]["object"], "tree/3");
    assert!(page["next"].is_null());
    c.finish(None).unwrap();
    assert_eq!(
        Manifest::read(&tmp.0).unwrap().files["groups"],
        "groups.json"
    );
}

#[test]
fn explicit_ranges_have_priority_over_event_context() {
    let (tmp, run) = Fixture::new(Scenario {
        limit_mib: 1,
        around: 2,
        save: vec![[3, 3], [3, 3]],
        ..Default::default()
    });
    let mut recorder = Recorder::new(&tmp.0, run).unwrap();
    for i in 1..=3 {
        recorder
            .push(
                test_frame(i, 102, |p| {
                    if i == 1 {
                        p[Plane::Identity as usize][..4].copy_from_slice(&42u32.to_le_bytes());
                    }
                }),
                None,
            )
            .unwrap();
    }
    let s = recorder.finish(None).unwrap();
    assert_eq!(s.saved, [3]);
    assert_eq!(s.missing, [1, 2]);
    assert!(s.evidence_bytes < 1024 * 1024);
    assert_eq!(s.verdict, Verdict::Fail);
}

#[test]
fn paused_preview_is_replaceable_and_recapture_is_conditioned_on_the_host() {
    let (tmp, run) = Fixture::new(Scenario::default());
    let mut c = Controller::new(
        &tmp.0,
        run,
        HostCapabilities {
            routes: &["play"],
            recapture: true,
            ..Default::default()
        },
    )
    .unwrap();
    let replay = json!({"op":"recapture","from":2,"frames":1});
    assert_eq!(c.command(replay.clone()), Err("INTERVAL_NOT_RECORDED"));
    c.command(json!({"op":"step","ticks":2})).unwrap();
    for n in 1..=2 {
        c.begin().unwrap();
        c.complete(frame(n)).unwrap();
    }
    let mut path = Value::Null;
    for view in ["lod", "previous_statistics"] {
        let p = c
            .command(json!({"op":"preview","view":view,"crop":[1,0,2,3]}))
            .unwrap();
        assert_eq!(p["extent"], json!([2, 3]));
        if !path.is_null() {
            assert_eq!(p["path"], path);
        }
        path = p["path"].clone();
        assert!(std::path::Path::new(path.as_str().unwrap()).is_file());
    }
    assert!(c.command(json!({"op":"preview","view":"../run"})).is_err());
    assert!(
        c.command(json!({"op":"preview","view":"id","path":"run.json"}))
            .is_err()
    );
    assert_eq!(c.status()["frame"], 2);
    assert_eq!(c.command(replay).unwrap()["recapturing"], true);
    assert!(c.closing());
    let next = c.take_recapture().unwrap();
    assert_eq!(next.save, [[2, 2]]);
    assert!(!next.save_events);
    assert!(c.finish(None).unwrap().saved.is_empty());
}

#[test]
fn cuts_block_history_and_the_visual_threshold_only_requests_review() {
    let invalid = test_frame(1, 3, |p| {
        p[Plane::Decision as usize] = rgba([0.75, 1., 0., 0.]).repeat(9)
    });
    assert_eq!(
        Analyzer::default()
            .scan(&invalid, None, &Check::ALL, None)
            .verdict,
        Verdict::Fail
    );
    let mut analyzer = Analyzer::default();
    for n in 2..=5 {
        analyzer.scan(&frame(n), Some(&frame(n - 1)), &Check::ALL, None);
    }
    let jump = test_frame(6, 3, |p| {
        p[Plane::Sun as usize] = rgba([0., 0., 0., 1.]).repeat(9)
    });
    let s = analyzer.scan(&jump, Some(&frame(5)), &Check::ALL, None);
    assert_eq!(s.verdict, Verdict::Review);
    assert_eq!(s.issues[0].reason, "sun_visibility_change");
    assert_eq!(
        analyzer.scan(&jump, None, &Check::ALL, None).verdict,
        Verdict::Pass
    );
}
