#![cfg(feature = "animation")]
use sashiko::animation::{AnimationLibrary, MotionManifest, PoseWorkspace};
use sashiko_asset::Digest;
use std::{collections::HashMap, io, sync::Arc};

#[test]
fn selected_captures_follow_distinct_human_and_quadruped_rest_lengths()
-> Result<(), Box<dyn std::error::Error>> {
    use glam::{Mat4, Vec3};
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../verification/fixtures/characters");
    let mut library = AnimationLibrary::new(150_000);
    for (name, count, gait, joint) in [
        ("traveller", 53, "walk", "foot_l"),
        ("primary", 62, "walk", "foot_l"),
        ("fox", 24, "prowl", "b_LeftHand_011"),
        ("shepherd", 31, "prowl", "Front_Paw_L"),
    ] {
        let set = library.open(&folder.join(format!("{name}.json")), &[])?;
        let rig = set.rig();
        assert_eq!(rig.skeleton().joint_count(), count);
        let mut pose = PoseWorkspace::all(rig.skeleton());
        let pos = |m: [[f32; 4]; 4]| Mat4::from_cols_array_2d(&m).w_axis.truncate();
        let foot = rig.joint(joint).unwrap();
        let parent = rig.skeleton().parents()[foot].unwrap();
        let expected = pos(rig.bind_pose().joint(parent).unwrap())
            .distance(pos(rig.bind_pose().joint(foot).unwrap()));
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = -min;
        for action in set.names() {
            let clip = set.clip(action)?;
            for frame in 0..clip.timeline().frames() {
                clip.sample_at(frame as u64, clip.timeline().sample_rate())
                    .evaluate(&mut pose)?;
                let ankle = pos(pose.joint(foot).unwrap());
                let knee = pos(pose.joint(parent).unwrap());
                assert!(
                    (ankle.distance(knee) - expected).abs() < 1e-5,
                    "{name}/{action}"
                );
                if action == gait {
                    min = min.min(ankle);
                    max = max.max(ankle);
                }
            }
        }
        assert!(max.z - min.z > 0.25 && max.y - min.y > 0.04, "{name}");
        if name == "primary" {
            assert!(set.clip("roll").is_err());
        }
    }
    Ok(())
}

type Files = HashMap<Digest, Vec<u8>>;
fn asset(files: &mut Files, data: Vec<u8>) -> Digest {
    let digest = Digest::of(&data);
    files.insert(digest, data);
    digest
}
fn rig(files: &mut Files, height: f32) -> Digest {
    let mut bytes = b"SKRIG001".to_vec();
    bytes.extend(
        serde_json::to_vec(
            &serde_json::json!({"joints":[{"name":"root","parent":null,"local":{
                "translation":[0,height,0],"scale":[1,1,1],"rotation":[0,0,0,1]
            }}]}),
        )
        .unwrap(),
    );
    asset(files, bytes)
}

fn clip(files: &mut Files, rig: Digest, step: f32) -> Digest {
    let metadata = br#"{"frames":2,"looping":true,"hz":60,"tracks":{}}"#;
    let mut data = b"SKCLIP01".to_vec();
    data.extend(rig.to_bytes());
    data.extend(1u32.to_le_bytes());
    data.extend((metadata.len() as u32).to_le_bytes());
    data.extend(metadata);
    data.push(2);
    for component in [0., 1., 0., step, 1., 0.] {
        data.extend(component.to_le_bytes());
    }
    data.extend([0, 0]);
    asset(files, data)
}

#[test]
fn sharing_is_by_rest_skeleton_and_clip_not_mesh_or_name() {
    let mut files = Files::new();
    let first = rig(&mut files, 1.);
    let other = rig(&mut files, 2.);
    let a = clip(&mut files, first, 0.5);
    let b = clip(&mut files, first, 1.);
    let manifest = |rig: Digest, alias: u8| {
        let data = serde_json::to_vec(&serde_json::json!({
            "version":2,"rig":rig,"chains":{(alias.to_string()):[0]},"clips":{"walk":a,"same":a,"run":b}
        }))
        .unwrap();
        MotionManifest::parse(&data).unwrap()
    };
    let mut bank = AnimationLibrary::new(2);
    let mut fetch = |path: Digest| {
        files
            .get(&path)
            .cloned()
            .ok_or(io::ErrorKind::NotFound.into())
    };
    assert!(bank.prepare(&manifest(first, 1), &[], &mut fetch).is_err());
    assert_eq!(bank.remaining_samples(), 2);
    let original = bank
        .prepare(&manifest(first, 1), &["walk", "same"], &mut fetch)
        .unwrap();
    let variant = bank
        .prepare::<&[u8]>(&manifest(first, 2), &["walk"], |_| panic!("duplicate load"))
        .unwrap();
    assert!(Arc::ptr_eq(original.rig(), variant.rig()));
    assert!(Arc::ptr_eq(
        original.clip("same").unwrap(),
        variant.clip("walk").unwrap()
    ));
    assert!(original.clip("run").is_err());
    assert_eq!(bank.remaining_samples(), 0);
    assert!(
        bank.prepare(&manifest(other, 3), &["walk"], &mut fetch)
            .is_err()
    );
    let mut out = PoseWorkspace::all(original.rig().skeleton());
    variant
        .clip("walk")
        .unwrap()
        .sample_phase(0.5)
        .unwrap()
        .evaluate(&mut out)
        .unwrap();
    assert_eq!(out.joint(0).unwrap()[3], [0.5, 1., 0., 1.]);
}

#[test]
fn reading_a_clock_checks_the_asset_and_rig_without_loading_poses() {
    let mut files = Files::new();
    let id = rig(&mut files, 1.);
    let other = rig(&mut files, 2.);
    let good = clip(&mut files, id, 0.25);
    let wrong = clip(&mut files, other, 0.25);
    let manifest = MotionManifest::parse(
        &serde_json::to_vec(&serde_json::json!({
            "version":2, "rig":id, "clips":{"walk":good,"other":wrong}
        }))
        .unwrap(),
    )
    .unwrap();
    let mut reads = Vec::new();
    let walk = manifest
        .timeline("walk", |key| {
            reads.push(key);
            Ok(files[&key].as_slice())
        })
        .unwrap();
    assert_eq!(reads, [good]);
    assert_eq!(walk.frames(), 2);
    assert!(walk.is_looping());
    assert!(
        manifest
            .timeline("other", |key| Ok(files[&key].as_slice()))
            .is_err()
    );
    assert!(manifest.timeline("walk", |_| Ok(&[0u8; 4])).is_err());
}

#[test]
fn selecting_from_one_manifest_is_incremental_and_atomic() {
    let mut files = Files::new();
    let id = rig(&mut files, 1.);
    let a = clip(&mut files, id, 0.25);
    let b = clip(&mut files, id, 0.75);
    let data = serde_json::to_vec(&serde_json::json!({
        "version":2, "rig":id, "clips":{"walk":a,"run":b}, "chains":{"prop":[0]}
    }))
    .unwrap();
    let manifest = MotionManifest::parse(&data).unwrap();
    let mut library = AnimationLibrary::new(4);
    let mut reads = vec![];
    let mut read = |key: Digest| {
        reads.push(key);
        Ok(files[&key].as_slice())
    };
    let first = library.prepare(&manifest, &["walk"], &mut read).unwrap();
    assert!(
        library
            .prepare(&manifest, &["run", "missing"], &mut read)
            .is_err()
    );
    assert_eq!(library.remaining_samples(), 2);
    let second = library
        .prepare(&manifest, &["run", "walk", "walk"], &mut read)
        .unwrap();
    assert_eq!(reads, [id, a, b]);
    assert_eq!(library.remaining_samples(), 0);
    assert!(Arc::ptr_eq(
        first.clip("walk").unwrap(),
        second.clip("walk").unwrap()
    ));
    assert_eq!(first.names().collect::<Vec<_>>(), ["walk"]);
    assert!(second.names().eq(manifest.names()));
    drop((manifest, library));
    assert_eq!(second.endpoint("prop").unwrap(), 0);
}

#[test]
fn invalid_sockets_and_paths_are_rejected_even_when_the_clip_is_cached() {
    let mut files = Files::new();
    let id = rig(&mut files, 1.);
    let a = clip(&mut files, id, 0.5);
    let manifest = |path: &[usize]| {
        let data = serde_json::to_vec(&serde_json::json!({
            "version": 2, "rig": id, "clips": {"walk": a}, "chains": {"mount": path}
        }))
        .unwrap();
        MotionManifest::parse(&data).unwrap()
    };
    let mut library = AnimationLibrary::new(2);
    let first = library
        .prepare(&manifest(&[0]), &[], |key| Ok(files[&key].as_slice()))
        .unwrap();
    for path in [&[][..], &[1], &[0, 0], &[0, 1]] {
        assert!(
            library
                .prepare::<&[u8]>(&manifest(path), &[], |_| panic!("duplicate load"))
                .is_err()
        );
    }
    assert_eq!(first.endpoint("mount").unwrap(), 0);
}

#[test]
fn wrong_rest_pose_and_corrupt_content_fail_before_publication() {
    let mut files = Files::new();
    let first = rig(&mut files, 1.);
    let other = rig(&mut files, 2.);
    let a = clip(&mut files, first, 0.5);
    let manifest = |rig: Digest| {
        let data = serde_json::to_vec(&serde_json::json!({"version":2,"rig":rig,"clips":{"a":a}}))
            .unwrap();
        MotionManifest::parse(&data).unwrap()
    };
    let mut bank = AnimationLibrary::new(100);
    assert!(
        bank.prepare(&manifest(other), &[], |path| Ok(files[&path].clone()))
            .is_err()
    );
    files.get_mut(&a).unwrap().pop();
    assert!(
        bank.prepare(&manifest(first), &[], |path| Ok(files[&path].clone()))
            .is_err()
    );
    assert_eq!(bank.remaining_samples(), 100);
}

#[test]
fn manifests_are_motion_only() {
    let id = Digest::of(b"test");
    let mut data = serde_json::json!({"version":1,"rig":id,"clips":{"a":id}});
    let parse = |v: &serde_json::Value| MotionManifest::parse(&serde_json::to_vec(v).unwrap());
    assert!(parse(&data).is_err());
    data["version"] = 2.into();
    assert!(parse(&data).is_ok());
    data["mesh"] = serde_json::json!(id);
    assert!(parse(&data).is_err());
}
