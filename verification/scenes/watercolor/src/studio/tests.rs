//! Pixel contracts on a real adapter. No reference PNGs or third-party assets.
mod views;

use super::*;
use crate::{
    control::Map,
    still::{Extras, Paint, TARGET},
};
use sashiko_renderer::{
    geometry::SurfaceVertex,
    instance::{Instance, MaterialSlot},
    mesh::{MeshCapacity, MeshData, Meshes},
};
use sashiko_renderer_watercolor::WatercolorView;

fn layers() -> PipelineResult<Still> {
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 2,
        retired_mesh_versions: 0,
    })?;
    let mut objects = Vec::new();
    let mut paints = Vec::new();
    // Facing down -Z. The full-height foreground quad ends at the image
    // midpoint. A single UV0 mask splits it into dry and wet test regions.
    for (name, right, z, color) in [
        ("linen", 6., -1., [0.72, 0.82, 0.95]),
        ("vermilion", 0., 1., [0.94, 0.015, 0.012]),
    ] {
        let vertex = |x, y, u, v| {
            SurfaceVertex::new([x, TARGET.y + y, z], [0., 0., 1.], [1., 0., 0., 1.], [u, v])
                .unwrap()
        };
        let vertices = [
            vertex(-6., -2.8, 0., 1.),
            vertex(right, -2.8, 1., 1.),
            vertex(right, 2.8, 1., 0.),
            vertex(-6., 2.8, 0., 0.),
        ];
        let mesh = meshes.create(MeshData::surface(&vertices, &[0, 1, 2, 0, 2, 3])?)?;
        let slot = MaterialSlot::fresh();
        objects.push(Instance::<Extras>::new(mesh, slot));
        paints.push(Paint { name, slot, color });
    }
    Ok(Still {
        meshes,
        objects,
        paints,
    })
}

fn probe(backend: &str, size: [u32; 2], map: Map) -> PipelineResult<(Studio, State)> {
    let mut opts = Options::parse(
        backend,
        ["--capture", "unused.png"].map(str::to_string).into_iter(),
    )?;
    opts.size = size;
    opts.fxaa = false;
    opts.state.orbit = [0., 0., 8.];
    opts.map = Some(map);
    for i in 0..crate::config::EFFECTS.len() {
        *crate::config::gain(&mut opts.state.settings, i) = 0.;
    }
    let setup = Setup::with_scene(&opts, size, false, layers()?)?;
    let runtime = Runtime::new(setup.api, setup.limits, setup.prep.working_set())?;
    Ok((setup.start(&opts, runtime)?, opts.state))
}

fn verify(backend: &str, size: [u32; 2]) -> PipelineResult<()> {
    let map = Map {
        size: [1, 16],
        bytes: (0..16)
            .flat_map(|i| [128, 128, if i < 8 { 0 } else { 255 }, 128])
            .collect(),
    };
    let (mut studio, mut state) = probe(backend, size, map)?;
    let [w, h] = size.map(|n| n as usize);
    let mut plain = vec![0; w * h * 4];
    let mut wet = plain.clone();
    let mut edges = plain.clone();
    let mut masks = plain.clone();
    drop(studio.draw(state, Some(&mut plain))?);
    state.settings.view = WatercolorView::Wash;
    drop(studio.draw(state, Some(&mut masks))?);
    assert!(
        plain == masks,
        "disabling composition must preserve the wash"
    );
    state.settings.view = WatercolorView::Painting;
    state.settings.bleeding = 1.;
    drop(studio.draw(state, Some(&mut wet))?);
    state.settings.bleeding = 0.;
    state.settings.edge_darkening = 1.;
    drop(studio.draw(state, Some(&mut edges))?);
    state.settings.view = WatercolorView::Controls;
    drop(studio.draw(state, Some(&mut masks))?);
    studio.finish()?;

    let pixel = |x: usize, y: usize| (x + y * w) * 4;
    let x = w / 2;
    let dry = h / 4;
    let damp = 3 * h / 4;
    // The nearest half-resolution taps have a different footprint for
    // odd extents. The full-resolution foreground must stay protected.
    assert_eq!(masks[pixel(x - 4, dry) + 2], 0);
    assert_eq!(masks[pixel(x - 4, damp) + 2], 255);
    let delta = |x, y| {
        let i = pixel(x, y);
        plain[i..i + 3]
            .iter()
            .zip(&wet[i..i + 3])
            .map(|(&a, &b)| a.abs_diff(b))
            .max()
            .unwrap()
    };
    // With flat fields the undisturbed backdrop also stays uniform.
    let dry_max = (x - 24..x + 24).map(|i| delta(i, dry)).max().unwrap();
    let line = pixel(x - 1, dry);
    let damp_line = pixel(x - 1, damp);
    assert!(plain[line].saturating_sub(edges[line]) > 5);
    assert_eq!(
        &edges[damp_line..damp_line + 4],
        &plain[damp_line..damp_line + 4]
    );
    let inward = delta(x - 3, damp);
    let outward = delta(x + 3, damp);
    println!("{backend} {w}x{h} dry max {dry_max}, wet inside {inward}, outside {outward}");
    assert!(dry_max <= 1);
    assert!(inward > 8 && outward > 8);
    assert!(delta(x - 32, damp) <= 1 && delta(x + 32, damp) <= 1);
    assert!(wet.as_chunks::<4>().0.iter().all(|rgba| rgba[3] == 255));
    Ok(())
}

#[test]
#[ignore = "requires a native adapter and reviewed watercolor stages"]
fn dry_foreground_occludes_wet_background() -> PipelineResult<()> {
    for size in [[256, 144], [257, 145]] {
        #[cfg(feature = "vulkan")]
        verify("vulkan", size)?;
        #[cfg(all(windows, feature = "d3d12"))]
        verify("d3d12", size)?;
    }
    Ok(())
}

// Every strip differs from the first in exactly one channel. Sample the
// interior of each, far from both the mask ramp and the silhouette.
fn check_map(backend: &str) -> PipelineResult<()> {
    let strips = [
        [128; 4],
        [0, 128, 128, 128],
        [128, 0, 128, 128],
        [128, 128, 0, 128],
        [128, 128, 255, 128],
        [128, 128, 128, 0],
        [128, 128, 128, 255],
    ];
    let map = Map {
        size: [1, 100],
        bytes: (0usize..100)
            .flat_map(|v| strips[(v.saturating_sub(15) / 10).min(6)])
            .collect(),
    };
    let (mut studio, mut state) = probe(backend, [256, 144], map)?;
    let mut rgba = vec![0; 256 * 144 * 4];
    let mut read = |mode| -> PipelineResult<[[u8; 3]; 7]> {
        state.settings.view = mode;
        drop(studio.draw(state, Some(&mut rgba))?);
        // The quad spans 5.6 world units at z=7. At 30 degrees vertical
        // FOV these rows project to v=0.2 through v=0.8 in steps of 0.1.
        Ok([7, 28, 50, 72, 93, 115, 136].map(|y: usize| {
            let i = (256 * y + 64) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2]]
        }))
    };
    let mask = read(WatercolorView::Controls)?;
    let wash = read(WatercolorView::Wash)?;
    let depth = read(WatercolorView::Depth)?;
    studio.finish()?;

    let [r, g, b] = mask[0];
    assert!(r > 0 && g > 0 && b > 0 && b < 255);
    assert_eq!(
        mask,
        [
            [r, g, b],
            [0, g, b],
            [r, 0, b],
            [r, g, 0],
            [r, g, 255],
            [r, g, b],
            [r, g, b]
        ]
    );
    assert!(wash[..5].iter().all(|c| *c == wash[0]));
    // Zero pigment leaves paper, but never punches a hole in depth.
    assert!(wash[5].into_iter().all(|c| c > 240));
    assert!(wash[0][0] > wash[0][1]);
    assert!(wash[6][0] < wash[0][0]);
    assert_eq!(depth, [depth[0]; 7]);
    println!(
        "{backend} mask {mask:?}, pigment {:?} -> {:?} -> {:?}",
        wash[5], wash[0], wash[6]
    );
    Ok(())
}

#[test]
#[ignore = "requires a native adapter and reviewed watercolor stages"]
fn control_channels_are_independent_and_density_is_not_opacity() -> PipelineResult<()> {
    #[cfg(feature = "vulkan")]
    check_map("vulkan")?;
    #[cfg(all(windows, feature = "d3d12"))]
    check_map("d3d12")?;
    Ok(())
}

#[cfg(feature = "memory-profiling")]
#[global_allocator]
static HEAP: sashiko_renderer::core::measurement::CountingAllocator<std::alloc::System> =
    sashiko_renderer::core::measurement::CountingAllocator::new(std::alloc::System);

fn replay(backend: &str) -> PipelineResult<()> {
    let mut opts = Options::parse(
        backend,
        ["--capture", "unused.png", "--size", "640x360"]
            .map(str::to_string)
            .into_iter(),
    )?;
    opts.compare = cfg!(feature = "pbr-compare");
    let mut studio = Studio::new(&opts)?;
    let mut reference = vec![0; 640 * 360 * 4];
    let mut output = reference.clone();
    let mut texture = reference.clone();
    let mut s = opts.state;
    drop(studio.draw(s, Some(&mut reference))?);
    s.time = 1.5;
    drop(studio.draw(s, Some(&mut output))?);
    let changes = reference
        .as_chunks::<4>()
        .0
        .iter()
        .zip(output.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    assert!(changes > 1000);
    s.settings.view = WatercolorView::Paper;
    drop(studio.draw(s, Some(&mut texture))?);
    s.orbit[0] += 0.18;
    s.time = 3.;
    drop(studio.draw(s, Some(&mut output))?);
    assert!(texture == output, "paper grain must stay on screen");

    // Repeat with the original pose and alternate material tables without
    // rebuilding the renderer. Include readback and reclamation in the probe.
    for i in 0..20 {
        let mut state = opts.state;
        state.pbr = opts.compare && i % 2 == 0;
        #[cfg(feature = "memory-profiling")]
        let before = sashiko_renderer::core::measurement::Snapshot::now();
        drop(studio.draw(state, Some(&mut output))?);
        studio.runtime.collect_released_images()?;
        #[cfg(feature = "memory-profiling")]
        if i >= 4 {
            let delta = sashiko_renderer::core::measurement::Snapshot::now().since(before);
            assert!(delta.is_allocation_free(), "{backend} frame {i}: {delta:?}");
        }
        assert_eq!(output == reference, !state.pbr, "{backend} frame {i}");
    }
    studio.finish()?;
    println!(
        "{backend} animated pixels {changes}, comparison enabled {}",
        opts.compare
    );
    Ok(())
}

#[test]
#[ignore = "requires an adapter and cooked shaders for the enabled techniques"]
fn pose_and_style_changes_preserve_paper_and_replay() -> PipelineResult<()> {
    #[cfg(feature = "vulkan")]
    replay("vulkan")?;
    #[cfg(all(windows, feature = "d3d12"))]
    replay("d3d12")?;
    Ok(())
}
