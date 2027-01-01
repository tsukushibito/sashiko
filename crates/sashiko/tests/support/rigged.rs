//! Generate the ordinary importer's catalog object formats without a cooker dependency.
use sashiko::animation::{AnimationLibrary, MotionSet, PoseWorkspace};
use sashiko_asset::{
    BlobRef, Equipment, ImageBlob, ImageBlobFormat, MaterialBlob, MeshBlob, MeshVertex,
    ObjectStore, Primitive, SkinBlob,
    motion::{RestJoint, RestSkeleton, Trs, encode_clip},
    skin::Influence,
};
use sashiko_renderer_pbr::{
    PipelineResult,
    material::graph::{LodPlan, MaterialGraph},
    pbr,
    view::{CameraView, IDENTITY, ViewId},
};
use std::collections::HashMap;

pub struct Fixture {
    pub store: ObjectStore,
    pub rigged: Equipment,
    pub reference: Equipment,
    pub motion: MotionSet,
    pub pose: PoseWorkspace,
    pub view: CameraView,
}

pub fn fixture() -> PipelineResult<Fixture> {
    let mut files = HashMap::new();
    let mut put = |bytes: Vec<u8>| {
        let r = BlobRef::of(&bytes);
        files.insert(r.hash.to_string(), bytes);
        r
    };
    let rest = Trs {
        translation: [1., 0., 0.],
        rotation: [0., 0., 0., 1.],
        scale: [1.; 3],
    };
    let skeleton = RestSkeleton {
        joints: vec![
            RestJoint {
                name: "root".into(),
                parent: None,
                local: rest,
            },
            RestJoint {
                name: "tip".into(),
                parent: Some(0),
                local: rest,
            },
        ],
    };
    let rig = put(skeleton.encode()?);
    let moved = Trs {
        translation: [-1., 0., 0.],
        ..rest
    };
    let clip = put(encode_clip(
        rig.hash,
        &skeleton,
        br#"{"frames":2,"looping":false,"hz":60,"tracks":{}}"#,
        &[rest, rest, rest, moved],
    )?);
    let mesh = |offset: f32| MeshBlob {
        vertices: [[-1., -1.], [-1., 1.], [1., 1.], [1., -1.]]
            .map(|[x, y]| MeshVertex {
                position: [x + offset, y, 0.375],
                normal: [0., 0., -1.],
                tangent: [1., 0., 0., -1.],
                uv: [(1. + x) * 0.5, (1. + y) * 0.5],
                uv1: Some([(1. - x) * 0.5, (1. + y) * 0.5]),
            })
            .to_vec(),
        indices: vec![0, 1, 2, 0, 2, 3],
    };
    let skin = put(SkinBlob {
        skeleton: rig.hash,
        joints: vec![1],
        inverse_bind: vec![[[1., 0., 0., -2.], [0., 1., 0., 0.], [0., 0., 1., 0.]]],
        influences: vec![
            Influence {
                joints: [0; 4],
                weights: [1., 0., 0., 0.]
            };
            4
        ],
    }
    .encode()?);
    let graph = MaterialGraph::from_json(include_bytes!("../skin_compare/rigged.material.json"))?;
    let material = MaterialBlob::from_plan(LodPlan::authored(graph)?)?;
    let surface = put(material.encode()?);
    let mut image = |srgb, pixels: [[u8; 4]; 4]| -> PipelineResult<_> {
        Ok(put(ImageBlob {
            width: 4,
            height: 1,
            mip_levels: 1,
            format: if srgb {
                ImageBlobFormat::Rgba8Srgb
            } else {
                ImageBlobFormat::Rgba8
            },
            pixels: pixels.as_flattened().to_vec(),
        }
        .encode()?))
    };
    let color = image(
        true,
        [
            [220, 60, 15, 0],
            [220, 60, 15, 255],
            [220, 60, 15, 255],
            [220, 60, 15, 255],
        ],
    )?;
    let normal = image(false, [[128, 128, 255, 255]; 4])?;
    let tilted = image(false, [[237, 128, 193, 255]; 4])?;
    let mr = image(
        false,
        [
            [0, 90, 48, 255],
            [0, 90, 48, 255],
            [0, 210, 48, 255],
            [0, 210, 48, 255],
        ],
    )?;
    let rough = image(false, [[0, 245, 48, 255]; 4])?;
    let images = |n, r| {
        material
            .template()
            .maps()
            .iter()
            .map(|m| match m.texture.image.as_str() {
                "color" => color,
                "normal" => n,
                "mr" => r,
                _ => unreachable!(),
            })
            .collect()
    };
    let mut posed = mesh(2.);
    let animated = put(posed.encode()?);
    let rigged = Equipment {
        primitives: [(normal, mr), (tilted, mr), (normal, rough)]
            .map(|(n, r)| Primitive {
                mesh: animated,
                skin: Some(skin),
                material: surface,
                images: images(n, r),
            })
            .to_vec(),
        rig: Some(rig),
        clips: [("move".into(), clip)].into(),
    };
    // The second sample moves the tip by -2 in X relative to bind.
    // Apply the known translation on the CPU, independently of the compute
    // shader. A translation leaves both tangent frame and UV charts unchanged.
    for v in &mut posed.vertices {
        v.position[0] -= 2.;
    }
    let reference = Equipment {
        primitives: vec![Primitive {
            mesh: put(posed.encode()?),
            skin: None,
            material: surface,
            images: images(normal, mr),
        }],
        ..Default::default()
    };
    let store = ObjectStore::with_reader(".", move |path, _| {
        files
            .get(path.file_name().unwrap().to_str().unwrap())
            .cloned()
            .ok_or(std::io::ErrorKind::NotFound.into())
    });
    let mut library = AnimationLibrary::new(4);
    let motion = library.prepare_stored(&rigged, &[], &store)?;
    assert_eq!(library.remaining_samples(), 0);
    let mut pose = PoseWorkspace::all(motion.rig().skeleton());
    motion
        .clip("move")?
        .sample_at(1, 60.try_into()?)
        .evaluate(&mut pose)?;
    let view = CameraView {
        id: ViewId(0),
        extent: [64, 32],
        camera: pbr::ViewInput::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            pbr::Projection::Orthographic,
        )?,
    };
    Ok(Fixture {
        store,
        rigged,
        reference,
        motion,
        pose,
        view,
    })
}
