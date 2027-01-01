use super::*;
fn world(rest: &RestSkeleton, pose: &[Trs]) -> Vec<DMat4> {
    let mut out = Vec::new();
    for (joint, p) in rest.joints.iter().zip(pose) {
        let local = DMat4::from_scale_rotation_translation(
            p.scale.map(f64::from).into(),
            DQuat::from_array(p.rotation.map(f64::from)).normalize(),
            p.translation.map(f64::from).into(),
        );
        out.push(joint.parent.map_or(DMat4::IDENTITY, |p| out[p]) * local);
    }
    out
}

fn position(mesh: &MeshBlob, skin: &SkinBlob, world: &[DMat4], corner: usize) -> DVec3 {
    let i = mesh.indices[corner] as usize;
    let p = DVec3::from(mesh.vertices[i].position.map(f64::from));
    let v = skin.influences[i];
    let mut result = DVec3::ZERO;
    for (j, w) in v.joints.into_iter().zip(v.weights) {
        let j = usize::from(j);
        let rows = skin.inverse_bind[j];
        let bind = DMat4::from_cols_array_2d(
            &[rows[0], rows[1], rows[2], [0., 0., 0., 1.]].map(|v| v.map(f64::from)),
        )
        .transpose();
        result += (world[skin.joints[j] as usize] * bind).transform_point3(p) * f64::from(w);
    }
    result
}

// Direct glTF evaluation, without joint normalization, rest baking or palette remapping.
fn reference(part: usize, p: DVec3, t: f64) -> DVec3 {
    let u = 2. * t;
    let root = DMat4::from_scale(DVec3::splat(3.))
        * DMat4::from_translation(DVec3::X)
        * DMat4::from_rotation_z(u * std::f64::consts::FRAC_PI_2)
        * DMat4::from_scale(DVec3::new(-0.01, 0.01, 0.01));
    let hand = DMat4::from_translation(DVec3::new(
        1. + 2. * u + 2. * u * u - 2. * u * u * u,
        2. - 4. * u * u + 3. * u * u * u,
        0.,
    )) * DMat4::from_scale(if t < 0.5 {
        DVec3::new(2., 1., 1.)
    } else {
        DVec3::new(1., 2., 1.)
    });
    if part == 0 {
        return (root * hand).transform_point3(p + DVec3::new(4., 1., 0.));
    }
    let mut joints = [
        hand,
        DMat4::from_translation(3. * DVec3::X),
        DMat4::from_translation(4. * DVec3::X),
        DMat4::from_translation(5. * DVec3::X),
    ];
    if part == 2 {
        joints.swap(0, 1);
    }
    let mut result = DVec3::ZERO;
    for (i, (local, w)) in joints.into_iter().zip([6., 4., 3., 2.]).enumerate() {
        let q = if part == 1 {
            p + (i + 1) as f64 * DVec3::Y
        } else {
            p
        };
        result += (root * local).transform_point3(q) * w / 15.;
    }
    result
}

#[test]
fn animated_positions_match_source_in_metres() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let m = character();
    let (asset, report) = m.cook(tmp, false, 3., &[])?;
    assert!(report["notes"].to_string().contains("Reduced 4"));
    assert_eq!(asset, m.cook(tmp, true, 3., &[])?.0);
    assert!(asset.primitives[3].skin.is_none());
    let rig = asset.rig.unwrap();
    let rest = RestSkeleton::decode(&load(tmp, rig)?)?;
    assert_eq!(rest.joints.len(), 6);
    assert_eq!(rest.joints[0].local.scale, [1.; 3]);
    let bytes = load(tmp, asset.clips["Wave"])?;
    let tracks = LocalTracks::decode(&bytes)?;
    assert_eq!(tracks.skeleton, rig.hash);
    let mut poses = vec![rest.joints[0].local; 31 * 6];
    tracks.expand(&rest.joints, &mut poses, |v| v)?;
    let bind: Vec<_> = rest.joints.iter().map(|j| j.local).collect();
    let points = [
        DVec3::ZERO,
        2. * DVec3::Y,
        2. * DVec3::X,
        2. * DVec3::Y,
        2. * (DVec3::X + DVec3::Y),
        2. * DVec3::X,
    ];
    for (part, primitive) in asset.primitives[..3].iter().enumerate() {
        let mesh = MeshBlob::decode(&load(tmp, primitive.mesh)?)?;
        let skin = SkinBlob::decode(&load(tmp, primitive.skin.unwrap())?)?;
        assert_eq!(skin.skeleton, rig.hash);
        assert_eq!(skin.influences.len(), mesh.vertices.len());
        for (frame, pose) in std::iter::once((0, bind.as_slice()))
            .chain([0, 7, 15, 29, 30].map(|i| (i, &poses[6 * i..6 * i + 6])))
        {
            let matrices = world(&rest, pose);
            for (i, p) in points.into_iter().enumerate() {
                let expected = reference(part, p, frame as f64 / 60.);
                let actual = position(&mesh, &skin, &matrices, i);
                assert!(
                    actual.abs_diff_eq(expected, 2e-6),
                    "{part} {frame} {i} {actual} vs {expected}"
                );
            }
        }
    }
    let (looped, report) = m.cook(tmp, true, 3., &["Wave"])?;
    assert_eq!(looped.primitives, asset.primitives);
    assert!(
        report["events"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["stage"] == "clip" || e["action"] == "reused")
    );
    let bytes = load(tmp, looped.clips["Wave"])?;
    let timeline: Value = serde_json::from_slice(LocalTracks::decode(&bytes)?.timeline)?;
    assert_eq!(
        timeline,
        json!({"frames":30,"hz":60,"looping":true,"tracks":{}})
    );
    assert!(
        m.cook(tmp, true, 3., &["missing"])
            .unwrap_err()
            .to_string()
            .contains("Wave")
    );
    Ok(())
}

#[test]
fn animation_alone_attaches_a_mesh_and_preserves_its_rest_offset() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let mut m = quad();
    let t = m.floats("SCALAR", &[[0.], [0.25]]);
    let v = m.floats("VEC3", &[[1., 2., 3.], [3., 2., 3.]]);
    m.json["nodes"] =
        json!([{"translation":[1,2,3],"children":[1]},{"mesh":0,"translation":[0,2,0]}]);
    m.json["animations"] = json!([{"samplers":[{"input":t,"output":v}],"channels":[{"sampler":0,"target":{"node":0,"path":"translation"}}]}]);
    let (asset, _) = m.cook(tmp, true, 2., &[])?;
    let rig = RestSkeleton::decode(&load(tmp, asset.rig.unwrap())?)?;
    let bytes = load(tmp, *asset.clips.values().next().unwrap())?;
    let tracks = LocalTracks::decode(&bytes)?;
    let mut poses = vec![rig.joints[0].local; 16];
    tracks.expand(&rig.joints, &mut poses, |v| v)?;
    let p = &asset.primitives[0];
    let mesh = MeshBlob::decode(&load(tmp, p.mesh)?)?;
    let skin = SkinBlob::decode(&load(tmp, p.skin.unwrap())?)?;
    for (frame, pose) in poses.iter().enumerate() {
        let actual = position(&mesh, &skin, &world(&rig, std::slice::from_ref(pose)), 1);
        assert!(actual.abs_diff_eq(DVec3::new(6. + 4. * frame as f64 / 15., 8., 6.), 1e-6));
    }
    assert!(
        Source::open(
            &tmp.join("model.GLB"),
            &tmp.canonicalize()?,
            &Default::default()
        )
        .err()
        .unwrap()
        .to_string()
        .contains("static")
    );
    m.data.truncate(m.data.len() - 12);
    m.data
        .extend([5f32, 2., 3.].into_iter().flat_map(f32::to_le_bytes));
    let (edited, report) = m.cook(tmp, true, 2., &[])?;
    assert_eq!(asset.primitives, edited.primitives);
    assert_ne!(asset.clips, edited.clips);
    assert!(
        report["events"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["stage"] == "clip" || e["action"] == "reused")
    );
    Ok(())
}

#[test]
fn split_draws_preserve_equal_vertices_with_different_joints() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let mut m = Model::new();
    let pos = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
    m.floats("VEC3", &pos.repeat(43));
    let joints: Vec<_> = (0..129u8).flat_map(|i| [i, 0, 0, 0]).collect();
    m.add("VEC4", 5121, 129, &joints);
    m.add("VEC4", 5121, 129, &[255, 0, 0, 0].repeat(129));
    let d = &mut m.json;
    d["accessors"][0]["min"] = json!([0, 0, 0]);
    d["accessors"][0]["max"] = json!([1, 1, 0]);
    d["accessors"][2]["normalized"] = true.into();
    d["meshes"][0]["primitives"][0]["attributes"] =
        json!({"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2});
    d["nodes"][0]["skin"] = 0.into();
    for i in 0..129 {
        d["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"translation":[i,0,0]}));
    }
    d["scenes"][0]["nodes"] = json!((0..130).collect::<Vec<_>>());
    d["skins"] = json!([{"joints":(1..130).collect::<Vec<_>>()}]);
    let (asset, _) = m.cook(tmp, true, 1., &[])?;
    assert_eq!(asset.primitives.len(), 2);
    let rest = RestSkeleton::decode(&load(tmp, asset.rig.unwrap())?)?;
    let matrices = world(
        &rest,
        &rest.joints.iter().map(|j| j.local).collect::<Vec<_>>(),
    );
    let mut count = 0;
    for p in asset.primitives {
        let mesh = MeshBlob::decode(&load(tmp, p.mesh)?)?;
        let skin = SkinBlob::decode(&load(tmp, p.skin.unwrap())?)?;
        assert!(skin.joints.len() <= 128);
        for i in 0..mesh.indices.len() {
            assert_eq!(
                position(&mesh, &skin, &matrices, i),
                DVec3::from(pos[i % 3].map(f64::from)) + count as f64 * DVec3::X
            );
            count += 1;
        }
    }
    assert_eq!(count, 129);
    Ok(())
}

#[test]
fn cubic_rotation_normalizes_after_sampling_and_loops_omit_the_end() -> Result<()> {
    let Sandbox(ref tmp) = Sandbox::new()?;
    let mut m = quad();
    let t = m.floats("SCALAR", &[[0.], [0.125]]);
    let q = m.floats(
        "VEC4",
        &[
            [0.; 4],
            [0., 0., 0., 1.],
            [0., 0., 4., 0.],
            [0., 0., 0., -2.],
            [0., 0., 1., 0.],
            [0.; 4],
        ],
    );
    let anim = json!({"name":"Turn","samplers":[{"input":t,"output":q,"interpolation":"CUBICSPLINE"}],
        "channels":[{"sampler":0,"target":{"node":0,"path":"rotation"}}]});
    m.json["animations"] = json!([anim, anim]);
    let (asset, _) = m.cook(tmp, true, 1., &["Turn"])?;
    let rest = RestSkeleton::decode(&load(tmp, asset.rig.unwrap())?)?;
    for (name, frames) in [("Turn", 8), ("Turn_2", 9)] {
        let bytes = load(tmp, asset.clips[name])?;
        let tracks = LocalTracks::decode(&bytes)?;
        let timeline: Value = serde_json::from_slice(tracks.timeline)?;
        assert_eq!(timeline["frames"], frames);
        let mut poses = vec![rest.joints[0].local; frames];
        tracks.expand(&rest.joints, &mut poses, |v| v)?;
        for (frame, pose) in poses.iter().enumerate() {
            let u = if frames == 8 {
                frame as f64 / 8.
            } else {
                (frame as f64 / 7.5).min(1.)
            };
            let z = 0.5 * u + 2. * u * u - 1.5 * u * u * u;
            let w = 1. - 2.75 * u * u + 1.75 * u * u * u;
            let expected = DQuat::from_xyzw(0., 0., z, w).normalize();
            let actual = DQuat::from_array(pose.rotation.map(f64::from));
            assert!((actual.length() - 1.).abs() < 1e-6);
            assert!((actual * DVec3::X).abs_diff_eq(expected * DVec3::X, 1e-6));
        }
    }
    Ok(())
}
