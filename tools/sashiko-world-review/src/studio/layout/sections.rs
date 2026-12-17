use super::*;
use crate::studio::sections::Sections;

pub(super) fn draw(ui: &mut Ui, s: &Sections, x: f32, y: f32, w: f32) {
    let p = ui.theme.colors;
    button(
        ui,
        R(x, y, 36., 30.),
        A::SectionMove(-1),
        Role::Button,
        "‹",
        s.count > 1,
    );
    button(
        ui,
        R(x + w - 36., y, 36., 30.),
        A::SectionMove(1),
        Role::Button,
        "›",
        s.count > 1,
    );
    center(ui, R(x + 40., y, w - 80., 30.), &s.title, 14., p.text);
    let step = (w + 6.) / 4.;
    for (i, (pct, label)) in [
        (None, "縦断"),
        (Some(25), "横断 25 %"),
        (Some(50), "横断 50 %"),
        (Some(75), "横断 75 %"),
    ]
    .into_iter()
    .enumerate()
    {
        tab(
            ui,
            R(x + i as f32 * step, y + 39., step - 6., 29.),
            A::SectionAt(pct),
            label,
            s.across == pct,
            s.route || pct.is_none(),
        );
    }
    let samples = &s.chart.samples;
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for s in samples {
        lo = lo.min(s.after).min(s.before);
        hi = hi
            .max(s.after)
            .max(s.before)
            .max(s.water.unwrap_or(s.after));
    }
    let pad = ((hi - lo) * 0.08).max(0.1);
    let len = samples.last().unwrap().distance;
    let top = y + 117.;
    let height = 152.;
    let start = x + 67.;
    let width = w - 81.;
    let horizontal = |d: f32| start + width * d / len;
    let elevation = |v: f32| top + height * (hi + pad - v) / (hi - lo + 2. * pad);
    let water = rgb(0x40b8ef);
    let before = p.warning;
    let after = p.success;
    for (i, (label, color)) in [("変更前", before), ("変更後", after), ("水位", water)]
        .into_iter()
        .enumerate()
    {
        let px = x + 74. + i as f32 * 124.;
        ui.line([px, y + 91.], [px + 18., y + 91.], 2.5, color);
        left(ui, R(px + 26., y + 78., 90., 26.), label, 12., p.text);
    }
    ui.panel(R(start, top, width, height), p.canvas, 3.);
    for i in 0..=4 {
        let t = i as f32 / 4.;
        let y = top + t * height;
        let v = hi + pad - t * (hi - lo + 2. * pad);
        ui.line([start, y], [start + width, y], 1., p.line);
        right(
            ui,
            R(x - 3., y - 10., 63., 20.),
            &format!("{v:.1} m"),
            11.,
            p.muted,
        );
        let d = len * t;
        let px = horizontal(d);
        ui.line([px, top], [px, top + height], 1., p.line);
        center(
            ui,
            R(px - 33., top + height + 3., 66., 22.),
            &format!("{d:.1} m"),
            11.,
            p.muted,
        );
    }
    for v in samples.windows(2) {
        let (a, b) = (&v[0], &v[1]);
        let mut segment = |first, last, color| {
            ui.line(
                [horizontal(a.distance), elevation(first)],
                [horizontal(b.distance), elevation(last)],
                2.,
                color,
            );
        };
        segment(a.before, b.before, before);
        segment(a.after, b.after, after);
        if let (Some(u), Some(v)) = (a.water, b.water) {
            segment(u, v, water);
        }
    }
    left(ui, R(x, y + 304., w, 27.), &s.numbers, 13., p.text);
    left(
        ui,
        R(x, y + 333., w, 27.),
        &s.status,
        13.,
        if s.warning { p.warning } else { p.muted },
    );
}
