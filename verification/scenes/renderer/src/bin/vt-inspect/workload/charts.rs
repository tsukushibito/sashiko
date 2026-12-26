//! Sixteen independent synthetic UV2 charts. The same geometry can be
//! replayed with one shared physical cache or a separate cache per chart.
use super::*;
use sashiko_renderer_pbr::pbr::SurfacePageRecord;
const SIDE: u32 = 480;

fn light(index: usize) -> PipelineResult<LightmapTiles> {
    let stride = SIDE + 2;
    let origin = (stride + 1) as f32;
    let mut data = vec![
        [1., 1., 3., 2.],
        [origin, stride as f32, origin, stride as f32],
        [SIDE as f32, SIDE as f32, 0., 0.],
    ];
    for y in 0..stride + 1 {
        for x in 0..stride {
            let u = x.saturating_sub(1).min(SIDE - 1) + (index as u32 % 4) * SIDE;
            let v = y.saturating_sub(1).min(SIDE - 1) + (index as u32 / 4) * SIDE;
            let ambient = 0.55 + 0.25 * (u as f32 * 0.053).sin() + 0.18 * (v as f32 * 0.082).cos();
            let mask = if ((u / 21) ^ (v / 25)) & 1 == 0 {
                0x33cc55
            } else {
                0xeeccff
            };
            data.push([ambient, ambient * 0.8, ambient * 0.5, mask as f32]);
        }
    }
    data.resize((stride * (stride + 2)) as usize, [0.; 4]);
    let bytes = data
        .into_iter()
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    let record =
        SurfacePageRecord::from_texels(1, [stride, stride + 2], vec![index as u32], &bytes)?;
    let pages = SurfaceLightmapIndex::new(1, vec![record], [0; 32])?
        .load([0], None, |_| Ok(bytes.clone()))?;
    Ok(LightmapTiles::new(&pages.pages()[0], 1)?)
}
pub(super) fn build(opts: &Args) -> PipelineResult<Workload> {
    let pieces = ground_mesh(4, 512., height, true)?;
    let mut assets = Vec::new();
    for i in 0..pieces.len() {
        let surface = light(i)?;
        assets.push(Asset::cook(
            opts,
            i,
            pieces.len(),
            &surface,
            Some(surface.flags()),
            |m| Ok(Level::Surface(Arc::new(surface.surface_level(m)?))),
            |m| u64::from((SIDE >> m) + 2) * u64::from((SIDE >> m) + 3) * 16,
        )?);
    }
    Ok(Workload {
        placements: pieces.len(),
        pieces,
        assets,
        screen: opts.screen,
        route: None,
        view: PerspectiveView {
            position: [0., 12., -8.],
            forward: [0.26, -0.39, 0.88],
            up: [0., 1., 0.],
            vertical_fov_degrees: 56.,
            mirror_x: false,
        },
        sun: Sun::from_rgb_lux([0.48, 0.89, -0.25], [4.5, 4.35, 4.1])?,
        travel: 46.,
    })
}
