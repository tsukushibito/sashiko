use super::*;
use crate::{
    core::runtime::{Runtime, RuntimeConfig},
    pbr::Projection,
};
use sashiko_vfx::{Emitter, Sprite, VfxAsset, VfxDefinition, VfxLibrary};
use std::{error::Error, num::NonZeroUsize, path::Path, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn check(config: RuntimeConfig) -> Result<()> {
    let fmt = config.shader_format();
    let cap = VfxCapacity {
        instances: 8,
        particles: 4096,
        batches: 8,
    };
    let programs = VfxPrograms::import(
        fmt,
        |name| -> Result<_> {
            Ok(std::fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("standard-shaders")
                    .join(fmt.asset_directory())
                    .join(format!("{name}.{}", fmt.extension())),
            )?)
        },
        Some(cap),
        &[cap],
    )?;
    let e = Emitter {
        sprite: "a".into(),
        size: [0.75; 2],
        color: [[1., 0., 0., 1.]; 2],
        lifetime: 4,
        ..Default::default()
    };
    let definitions = [
        ("red", e.clone()),
        (
            "green",
            Emitter {
                color: [[0., 1., 0., 1.]; 2],
                blend: Blend::Additive,
                ..e.clone()
            },
        ),
        (
            "soft",
            Emitter {
                softness: 2.,
                ..e.clone()
            },
        ),
        (
            "mark",
            Emitter {
                normal: [0., 0., -1.],
                kind: Kind::Decal,
                ..e.clone()
            },
        ),
        (
            "trail",
            Emitter {
                kind: Kind::Ribbon,
                interval: 1,
                ..e.clone()
            },
        ),
        (
            "ui",
            Emitter {
                size: [8.; 2],
                color: [[0., 0., 1., 1.]; 2],
                ..e
            },
        ),
    ];
    let lib = VfxLibrary::new(VfxAsset {
        atlas: "fixture".into(),
        sprites: [(
            "a".into(),
            Sprite {
                rect: [0., 0., 1., 1.],
                frames: 2,
            },
        )]
        .into(),
        effects: definitions
            .into_iter()
            .map(|(name, e)| (name.into(), VfxDefinition { emitters: vec![e] }))
            .collect(),
    })?;
    let mut layer = VfxLayer::new(VfxWorld::new(lib.into(), cap, 60.try_into()?))?;
    layer.rain = rain::RainRenderer::prepare(cap);
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    programs.reserve(&mut prep, SampleCount::X1)?;
    let hdr = ImageDesc::rgba16_float(32, 32);
    let depth = ImageDesc::depth32(32, 32);
    let sprite = ImageDesc::rgba8(2, 1);
    for desc in [hdr, depth, sprite] {
        prep.reserve_image(desc, 1)?;
    }
    let limits = prep.runtime_limits(Default::default())?;
    let mut pool = GraphPool::new(limits.graph, 1)?;
    let mut rt = Runtime::new(config, limits, prep.working_set())?;
    let view = ViewInput::new(
        [
            [1., 0., 0., 0.],
            [0., -1., 0., 0.],
            [0., 0., 0.125, 0.],
            [0., 0., -0.125, 1.],
        ],
        [0.; 3],
        [0., 0., 1.],
        [1., 9.],
        Projection::Orthographic,
    )?;
    let mut render = |effects: &[(&str, [f32; 3])],
                      ticks: usize,
                      overlay: bool|
     -> Result<[[f32; 3]; 2]> {
        layer.world.clear();
        layer.rain.clear();
        for &(name, pos) in effects {
            if name == "rain" {
                layer
                    .rain
                    .segment([pos[0], -0.32, pos[2]], [pos[0], 0.32, pos[2]], 0.025, 1.)?;
                continue;
            }
            let h = layer.world.play(name, 0, pos, 0)?;
            if name == "trail" {
                layer.world.set_transform(h, [0.8, 0., 4.]);
            }
        }
        for _ in 0..ticks {
            layer.world.tick();
        }
        let mut g = pool.begin()?;
        let color = g.image("target", hdr)?;
        let wall = g.image("wall", depth)?;
        let sheet = g.image("flipbook", sprite)?;
        g.upload_image("atlas", sheet, &[255, 255, 255, 255, 64, 64, 64, 255])?;
        g.attachment_pass(
            "fixture",
            RasterAttachments {
                colors: &[Attachment {
                    view: g.image_view(color, 0, 0)?,
                    load: LoadOp::Clear([0.; 4]),
                    store: StoreOp::Store,
                }],
                depth: Some(Attachment {
                    view: g.image_view(wall, 0, 0)?,
                    load: LoadOp::Clear(0.5),
                    store: StoreOp::Store,
                }),
                color_resolves: &[],
            },
        )?;
        let atlas = g.image_view(sheet, 0, 0)?;
        layer.draw_world(
            &mut g,
            &programs,
            VfxTarget {
                color,
                atlas,
                extent: [32, 32],
                clip: None,
            },
            wall,
            view,
        )?;
        if overlay {
            layer.world.clear();
            layer.world.play("ui", 0, [8., 8., 0.], 0)?;
            layer.draw_screen(
                &mut g,
                &programs,
                VfxTarget {
                    color,
                    atlas,
                    extent: [16, 16],
                    clip: Some(RasterRect::new(16, 0, 16, 32)),
                },
                0,
            )?;
        }
        let read = g.readback_image("read", color)?;
        let submit = rt.submit(&g.compile()?)?;
        let mut frame = rt
            .wait_for_frame(submit.id(), Duration::from_secs(20))?
            .ok_or("VFX timeout")?;
        let mut bytes = [0; 32 * 32 * 8];
        frame.readback_into(read, &mut bytes)?;
        Ok([15, 16].map(|x| {
            std::array::from_fn(|i| {
                let k = (16 * 32 + x) * 8 + 2 * i;
                half::f16::from_le_bytes([bytes[k], bytes[k + 1]]).to_f32()
            })
        }))
    };
    // A 0.4 pixel wide streak sweeps a full pixel in 1/16 pixel steps.
    // Compare integrated linear radiance, including the half-pixel phase.
    let mut flux = [0.; 17];
    for (phase, energy) in flux.iter_mut().enumerate() {
        let x = (phase as f32 / 16. - 0.5) / 16.;
        *energy = render(&[("rain", [x, 0., 4.])], 0, false)?
            .iter()
            .map(|p| p[1])
            .sum();
    }
    let mean = flux.iter().sum::<f32>() / flux.len() as f32;
    assert!(
        mean > 0. && flux.iter().all(|f| (f / mean - 1.).abs() < 0.1),
        "{flux:?}"
    );
    assert_eq!(render(&[("rain", [0., 0., 6.])], 0, false)?, [[0.; 3]; 2]);
    let visible = ("red", [0., 0., 4.]);
    assert_eq!(render(&[visible], 0, false)?, [[1., 0., 0.]; 2]);
    assert_eq!(render(&[("red", [0., 0., 6.])], 0, false)?, [[0.; 3]; 2]);
    assert_eq!(
        render(&[("mark", [0., 0., 5.])], 0, false)?,
        [[1., 0., 0.]; 2]
    );
    assert_eq!(render(&[("mark", [0., 0., 4.])], 0, false)?, [[0.; 3]; 2]);
    assert_eq!(
        render(&[("trail", [-0.8, 0., 4.])], 1, false)?,
        [[1., 0., 0.]; 2]
    );
    assert_eq!(
        render(&[visible, ("green", [0., 0., 4.])], 0, false)?,
        [[1., 1., 0.]; 2]
    );
    assert!((render(&[("soft", [0., 0., 4.])], 0, false)?[0][0] - 0.5).abs() < 0.001);
    assert!((render(&[visible], 2, false)?[0][0] - 0.25).abs() < 0.005);
    assert_eq!(render(&[visible], 4, false)?, [[0.; 3]; 2]);
    assert_eq!(render(&[visible], 0, true)?, [[1., 0., 0.], [0., 0., 1.]]);
    // Only test code reads GPU counters. A projector completely behind
    // the eye must never enter the near-plane fullscreen fallback.
    layer.world.clear();
    for pos in [[0., 0., 5.], [0., 0., -5.], [90., 0., 2.]] {
        layer.world.play("mark", 0, pos, 0)?;
    }
    let perspective = ViewInput::new(
        [
            [1., 0., 0., 0.],
            [0., -1., 0., 0.],
            [0., 0., 1.125, 1.],
            [0., 0., -1.125, 0.],
        ],
        [0.; 3],
        [0., 0., 1.],
        [1., 9.],
        Projection::Perspective,
    )?;
    let mut g = pool.begin()?;
    let sheet = g.image("atlas", sprite)?;
    let atlas = g.image_view(sheet, 0, 0)?;
    let camera = camera(perspective, perspective, [32, 32], Sun::OFF, None)?;
    let draws = layer.record(&mut g, &programs, atlas, camera, 1)?;
    let count = g.readback_buffer("visible decals", draws.pages[0].list, 5 * 4, 4)?;
    let submission = rt.submit(&g.compile()?)?;
    let mut result = rt
        .wait_for_frame(submission.id(), Duration::from_secs(20))?
        .ok_or("VFX count timeout")?;
    let mut bytes = [0; 4];
    result.readback_into(count, &mut bytes)?;
    assert_eq!(u32::from_le_bytes(bytes), 1);
    drop(result);
    drop(submission);
    crate::validation::check_validation(rt)
}
#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_vfx() -> Result<()> {
    check(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_vfx() -> Result<()> {
    check(RuntimeConfig::D3D12(Default::default()))
}
