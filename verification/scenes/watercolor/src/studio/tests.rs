//! Pixel contracts on a real adapter. No reference PNGs or third-party assets.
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
        ("backdrop", 6., -1., [0.05, 0.35, 0.65]),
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

fn verify(backend: &str, size: [u32; 2]) -> PipelineResult<()> {
    let mut opts = Options::parse(
        backend,
        ["--capture", "unused.png"].map(str::to_string).into_iter(),
    )?;
    opts.size = size;
    opts.state.orbit = [0., 0., 8.];
    opts.map = Some(Map {
        size: [1, 16],
        bytes: (0..16)
            .flat_map(|i| [128, 128, if i < 8 { 0 } else { 255 }, 128])
            .collect(),
    });
    for i in 0..crate::config::EFFECTS.len() {
        *crate::config::gain(&mut opts.state.settings, i) = 0.;
    }
    let setup = Setup::with_scene(&opts, size, false, layers()?)?;
    let runtime = Runtime::new(setup.api, setup.limits, setup.prep.working_set())?;
    let mut studio = setup.start(&opts, runtime)?;
    let [w, h] = size.map(|n| n as usize);
    let mut plain = vec![0; w * h * 4];
    let mut wet = plain.clone();
    let mut masks = plain.clone();
    let mut state = opts.state;
    drop(studio.draw(state, Some(&mut plain))?);
    state.settings.bleeding = 1.;
    drop(studio.draw(state, Some(&mut wet))?);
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
    let dry_max = (x - 24..x - 1).map(|i| delta(i, dry)).max().unwrap();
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
