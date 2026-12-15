//! Scale and point readout in the margins of an orthographic review.
use super::*;
use crate::{Frame, Target, studio::survey::Survey};
use sashiko_ui::workspace::Canvas;

pub(super) fn map_margins(
    ui: &mut Ui,
    canvas: Canvas,
    frame: &Frame,
    s: &Survey,
    cursor: [f32; 2],
    target: Option<&Target>,
) {
    let b = canvas.bounds();
    let [cx, cy] = b.center();
    let px =
        canvas.scale() * (frame.info.clip_from_world[0][0] as f32 * canvas.pixels[0] as f32 * 0.5);
    let width = f32::from(frame.info.grid.region_m) * f32::from(frame.info.grid.dimensions[0]) * px;
    let margin = (cx - width * 0.5 - b.min[0]).min(b.max[0] - cx - width * 0.5);
    if margin >= 142. && canvas.zoom == 1. && b.size()[1] > 235. {
        let x = b.min[0] + 18.;
        let y = b.min[1] + 18.;
        let soft = rgb(0x9aafbd);
        let white = rgb(0xeff6fa);
        let cyan = rgb(0x67dfc1);
        left(ui, R(x, y, 115., 22.), "ワールド全域", 13., white);
        let grid = &frame.info.grid;
        left(
            ui,
            R(x, y + 24., 122., 20.),
            &format!("{} × {}  区画", grid.dimensions[0], grid.dimensions[1]),
            12.,
            soft,
        );
        let count = frame.info.generated.len();
        if !frame.info.viewpoint.terrain_only {
            let instances = format!("生成物   {count}");
            for (i, (c, label)) in [
                (0xd5ede4, instances.as_str()),
                (0xffac3d, "固定済み"),
                (0xff5f47, "手置き"),
            ]
            .iter()
            .enumerate()
            {
                let row = y + 62. + i as f32 * 23.;
                dot(ui, [x + 5., row + 11.], 7., rgb(*c));
                left(ui, R(x + 19., row, 105., 22.), label, 12., white);
            }
        }
        let north = [b.max[0] - 46., y + 32.];
        center(ui, R(north[0] - 15., y, 30., 20.), "N", 13., white);
        path(
            ui,
            north,
            &[[-7., 9.], [0., -9.], [7., 9.], [0., 5.], [-7., 9.]],
            1.6,
            cyan,
        );
        let scale = f32::from(grid.region_m);
        let scale = scale / (scale * px / 100.).ceil().max(1.);
        let dx = scale * px;
        let ruler = b.max[1] - 24.;
        path(
            ui,
            [x, ruler],
            &[[0., -5.], [0., 0.], [dx, 0.], [dx, -5.]],
            1.6,
            white,
        );
        left(
            ui,
            R(x, ruler - 30., 104., 22.),
            &format!("{scale:.0} m"),
            12.,
            soft,
        );
        let hover = canvas
            .pixel(cursor)
            .and_then(|xy| frame.ground(xy))
            .map(|p| [p[0] as f32, p[2] as f32]);
        let selected = target.and_then(|t| t.focus());
        if let Some(pos) = hover.or(selected)
            && let Some(sample) = s.map.sample(pos)
        {
            let x = b.max[0] - margin + 16.;
            left(
                ui,
                R(x, cy - 76., margin - 24., 22.),
                &sample.dominant().name,
                15.,
                cyan,
            );
            let mut line = |line: f32, key: &str, v: f32| {
                left(
                    ui,
                    R(x, cy + line, margin - 24., 22.),
                    &format!("{key}   {v:.1}"),
                    12.,
                    white,
                );
            };
            line(-47., "X", pos[0]);
            line(-24., "Z", pos[1]);
            line(4., "標高", sample.environment("elevation").unwrap());
            line(27., "傾斜", sample.environment("slope").unwrap());
            if let crate::ReviewLayer::Environment(index) = frame.info.viewpoint.layer
                && index >= 2
                && let Some(field) = s.map.fields().get(index as usize)
            {
                line(50., field, sample.environment(field).unwrap());
            } else if let Some((route, _)) = s.routes.as_ref().and_then(|r| r.at(pos)) {
                if let Some(w) = route.water(pos, sample.environment("elevation").unwrap()) {
                    line(50., "水深", w.depth);
                }
                left(ui, R(x, cy + 74., margin - 18., 24.), route.id(), 12., cyan);
            }
        } else {
            let x = b.max[0] - margin + 16.;
            left(
                ui,
                R(x, cy - 28., margin - 20., 24.),
                "地図をポイント",
                12.,
                white,
            );
            left(
                ui,
                R(x, cy, margin - 20., 24.),
                "座標と標高を表示",
                12.,
                soft,
            );
        }
    }
}
