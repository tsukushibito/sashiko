#![cfg(feature = "animation")]
use sashiko::animation::{AnimationLibrary, PoseWorkspace};
use sashiko_asset::Digest;
use std::{collections::HashMap, io, sync::Arc};

type Files = HashMap<String, Vec<u8>>;
fn asset(files: &mut Files, ext: &str, data: Vec<u8>) -> Digest {
    let digest = Digest::of(&data);
    files.insert(format!("{digest}.{ext}"), data);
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
    asset(files, "srig", bytes)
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
    asset(files, "sclip", data)
}

#[test]
fn sharing_is_by_rest_skeleton_and_clip_not_mesh_or_name() {
    let mut files = Files::new();
    let first = rig(&mut files, 1.);
    let other = rig(&mut files, 2.);
    let a = clip(&mut files, first, 0.5);
    let b = clip(&mut files, first, 1.);
    let manifest = |rig: Digest, mesh: u8| {
        serde_json::to_vec(&serde_json::json!({
            "version":1,"rig":rig,"mesh":Digest::of(&[mesh]),"clips":{"walk":a,"same":a,"run":b}
        }))
        .unwrap()
    };
    let mut bank = AnimationLibrary::new(2);
    let mut fetch = |path: &str| {
        files
            .get(path)
            .cloned()
            .ok_or(io::ErrorKind::NotFound.into())
    };
    assert!(bank.prepare(&manifest(first, 1), &[], &mut fetch).is_err());
    assert_eq!(bank.remaining_samples(), 2);
    let original = bank
        .prepare(&manifest(first, 1), &["walk", "same"], &mut fetch)
        .unwrap();
    let variant = bank
        .prepare(&manifest(first, 2), &["walk"], |_| panic!("duplicate load"))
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
fn wrong_rest_pose_and_corrupt_content_fail_before_publication() {
    let mut files = Files::new();
    let first = rig(&mut files, 1.);
    let other = rig(&mut files, 2.);
    let a = clip(&mut files, first, 0.5);
    let manifest = |rig: Digest| {
        serde_json::to_vec(&serde_json::json!({"version":1,"rig":rig,"clips":{"a":a}})).unwrap()
    };
    let mut bank = AnimationLibrary::new(100);
    assert!(
        bank.prepare(&manifest(other), &[], |path| Ok(files[path].clone()))
            .is_err()
    );
    files.get_mut(&format!("{a}.sclip")).unwrap().pop();
    assert!(
        bank.prepare(&manifest(first), &[], |path| Ok(files[path].clone()))
            .is_err()
    );
    assert_eq!(bank.remaining_samples(), 100);
}
