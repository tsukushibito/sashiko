use super::*;
use sashiko_asset::{
    MeshVertex,
    motion::{RestJoint, Trs},
    skin::Influence,
};

#[test]
fn bind_a_partial_palette_and_reject_invalid_skins() -> CatalogResult<()> {
    let local = Trs {
        translation: [0.; 3],
        rotation: [0., 0., 0., 1.],
        scale: [1.; 3],
    };
    let bytes = RestSkeleton {
        joints: vec![
            RestJoint {
                name: "root".into(),
                parent: None,
                local,
            },
            RestJoint {
                name: "tip".into(),
                parent: Some(0),
                local,
            },
        ],
    }
    .encode()?;
    let rig = &Arc::new(MotionRig::decode(Digest::of(&bytes), &bytes)?);
    let mesh = &MeshBlob {
        vertices: [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
            .map(|position| MeshVertex {
                position,
                normal: [0., 0., 1.],
                tangent: [1., 0., 0., 1.],
                uv: [0.; 2],
                uv1: None,
            })
            .to_vec(),
        indices: vec![0, 1, 2],
    };
    let skin = SkinBlob {
        skeleton: rig.id(),
        joints: vec![1],
        inverse_bind: vec![[[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]]],
        influences: vec![
            Influence {
                joints: [0; 4],
                weights: [1., 0., 0., 0.]
            };
            3
        ],
    };
    let binding = MeshBinding::new(rig, mesh, &skin)?;
    assert_eq!(binding.palette_len(), 1);
    assert_eq!(binding.joints[0].0, 1);
    let mut bad = skin.clone();
    bad.skeleton = Digest::of(b"unrelated");
    assert!(MeshBinding::new(rig, mesh, &bad).is_err());
    bad = skin.clone();
    bad.influences.pop();
    assert!(MeshBinding::new(rig, mesh, &bad).is_err());
    bad = skin.clone();
    bad.joints[0] = 2;
    assert!(MeshBinding::new(rig, mesh, &bad).is_err());
    bad = skin.clone();
    bad.influences[0].joints[0] = 1;
    assert!(MeshBinding::new(rig, mesh, &bad).is_err());
    bad = skin.clone();
    bad.inverse_bind[0][1] = [0.; 4];
    assert!(MeshBinding::new(rig, mesh, &bad).is_err());
    Ok(())
}
