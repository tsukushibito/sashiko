use super::*;
use crate::studio::LIVE;
use crate::{Scope, Tool};
impl Desk {
    pub(super) fn viewport(&mut self, area: Rect) {
        let [x, y] = area.min;
        let [w, h] = area.size();
        let narrow = w < 650.;
        let ui = &mut self.ui;
        let p = ui.theme.colors;
        let live = self.view == View::Live;
        let paired = self.view.paired();
        let can_compare = self.review.chosen(self.scope).is_ok();
        let writable = self.review.data.published.is_none();
        let has_image = self.frame.is_some();
        let normal = live && !self.live_pair;
        ui.fill(R(x, y, w, 54.), p.panel);
        let nav = R(x + 9., y + 11., 32., 32.);
        let c = ui.control(
            nav,
            Button::new(A::Navigator, Role::Ghost).selected(!self.local.prefs.collapsed),
        );
        ui.border(R(x + 16., y + 20., 18., 14.), c, 2., 1.5);
        ui.line([x + 22., y + 20.], [x + 22., y + 34.], 1.5, c);
        let start = x + 49.;
        let tw = if narrow { 54. } else { 70. };
        ui.panel(
            R(start - 3., y + 9., tw * 3. + 6., 36.),
            p.canvas,
            ui.theme.radius,
        );
        tab(
            ui,
            R(start, y + 12., tw, 30.),
            A::Display(View::Live),
            "3D",
            normal,
            true,
        );
        tab(
            ui,
            R(start + tw, y + 12., tw, 30.),
            A::Display(View::Still),
            "静止画",
            self.view == View::Still,
            has_image,
        );
        tab(
            ui,
            R(start + tw * 2., y + 12., tw, 30.),
            A::Compare,
            "比較",
            paired || self.live_pair,
            can_compare && has_image,
        );
        let end = area.max[0] - 14.;
        if live {
            let l = if narrow { 70. } else { 86. };
            if !narrow {
                button(
                    ui,
                    R(end - l * 3. - 18., y + 11., l, 32.),
                    A::Home,
                    Role::Ghost,
                    "視点を戻す",
                    true,
                );
            }
            tab(
                ui,
                R(end - l * 2. - 9., y + 11., l, 32.),
                A::Terrain,
                "地形のみ",
                self.pose.terrain_only,
                true,
            );
            if self.live_pair {
                button(
                    ui,
                    R(end - l, y + 11., l, 32.),
                    A::Switch,
                    Role::Primary,
                    "切り替え",
                    true,
                );
            } else {
                button(
                    ui,
                    R(end - l, y + 11., l, 32.),
                    A::Capture,
                    Role::Primary,
                    "撮影",
                    writable,
                );
            }
        } else {
            if can_compare {
                button(
                    ui,
                    R(end - 89., y + 11., 89., 32.),
                    A::LivePair,
                    Role::Button,
                    "3D で比較",
                    true,
                );
            }
            let end = if can_compare { end - 100. } else { end };
            if w >= 480. {
                button(
                    ui,
                    R(end - 32., y + 11., 32., 32.),
                    A::ZoomIn,
                    Role::Ghost,
                    "＋",
                    true,
                );
            }
            let label = format!("{:.0}%", self.canvas.zoom * 100.);
            button(
                ui,
                R(end - if w >= 480. { 99. } else { 66. }, y + 11., 66., 32.),
                A::Fit,
                Role::Button,
                &label,
                true,
            );
            if w >= 480. {
                button(
                    ui,
                    R(end - 132., y + 11., 32., 32.),
                    A::ZoomOut,
                    Role::Ghost,
                    "−",
                    true,
                );
            }
        }
        ui.fill(R(x, y + 53., w, 1.), p.line);
        let row = if let Some(s) = &self.survey {
            let top = y + 63.;
            let layer = if live {
                self.pose.layer
            } else {
                self.frame
                    .as_ref()
                    .map_or(self.pose.layer, |f| f.info.viewpoint.layer)
            };
            let map = !live
                && self
                    .frame
                    .as_ref()
                    .is_some_and(|f| f.info.viewpoint.overhead);
            let caption = s
                .layers
                .iter()
                .find(|(v, _)| *v == layer)
                .map_or("レイヤー", |(_, v)| v.as_str());
            tab(
                ui,
                R(x + 14., top, 62., 29.),
                A::Overview,
                "俯瞰",
                map,
                writable && !self.live_pair && !paired,
            );
            let enabled = live || map && writable && !paired;
            let fg = ui.control(
                R(x + 81., top, 129., 29.),
                Button::new(A::Layers, Role::Button).enabled(enabled),
            );
            center(ui, R(x + 84., top, 107., 29.), caption, 13., fg);
            if enabled {
                path(
                    ui,
                    [x + 194., top + 15.],
                    &[[-4., -2.], [0., 2.], [4., -2.]],
                    1.6,
                    fg,
                );
            }
            let jump = map && !paired && self.target.as_ref().and_then(|t| t.focus()).is_some();
            if jump {
                button(
                    ui,
                    R(x + w - 127., top, 113., 29.),
                    A::Jump,
                    Role::Primary,
                    "地点を 3D で",
                    true,
                );
            }
            let mut left_edge = x + 228.;
            let right_edge = x + w - if jump { 137. } else { 12. };
            if layer == crate::ReviewLayer::Surface {
                if right_edge - left_edge > 176. {
                    left(
                        ui,
                        R(left_edge, top, right_edge - left_edge, 29.),
                        "地表と生成物の表示",
                        12.,
                        p.muted,
                    );
                }
            } else {
                for (color, label) in crate::landscape::legend(&s.map, layer) {
                    let space = label
                        .chars()
                        .map(|c| if c.is_ascii() { 7. } else { 12. })
                        .sum::<f32>()
                        + 30.;
                    if left_edge + space > right_edge {
                        break;
                    }
                    let [r, g, b] = color.map(u32::from);
                    dot(ui, [left_edge, top + 15.], 9., rgb(r << 16 | g << 8 | b));
                    left(
                        ui,
                        R(left_edge + 10., top, space - 12., 29.),
                        &label,
                        12.,
                        p.muted,
                    );
                    left_edge += space;
                }
            }
            39.
        } else {
            0.
        };
        self.canvas.area = R(x + 14., y + 70. + row, w - 28., h - 182. - row);
        self.canvas.pan_by([0.; 2]);
        let canvas = self.canvas;
        let b = canvas.bounds();
        let viewport = canvas.area;
        ui.region(viewport, A::Canvas, true);
        let clip = ui.clip;
        ui.clip = viewport;
        let radius = if canvas.zoom == 1. {
            ui.theme.radius
        } else {
            0.
        };
        let photo = |ui: &mut Ui, id: u64| {
            if id == LIVE {
                ui.draw(
                    b,
                    Paint::Texture {
                        image: ImageId::Asset(LIVE),
                        uv: Rect::UNIT,
                        srgb: false,
                        radius,
                        tint: [1.; 4],
                    },
                );
            } else {
                ui.photo(b, id, radius);
            }
        };
        let marks = if paired {
            self.compare_marks
        } else {
            self.show_marks
        };
        let can_mark = !live && self.target.is_some();
        let mark_image = |ui: &mut Ui| {
            if can_mark && marks {
                photo(ui, pictures::MASK);
            }
        };
        match self.view {
            View::Live => photo(ui, LIVE),
            View::Still => photo(ui, pictures::STILL),
            View::Before => photo(ui, pictures::BEFORE),
            View::After => photo(ui, pictures::AFTER),
            View::Difference => photo(ui, pictures::DIFFERENCE),
            View::Split => {
                photo(ui, pictures::BEFORE);
                let at = b.min[0] + self.split * b.size()[0];
                if let Some(visible) = viewport.intersection(Rect {
                    min: [at, b.min[1]],
                    max: b.max,
                }) {
                    ui.clip = visible;
                    photo(ui, pictures::AFTER);
                    ui.clip = viewport;
                }
                mark_image(ui);
                let [_, cy] = viewport.center();
                ui.region(R(at - 13., b.min[1], 26., b.size()[1]), A::Divider, true);
                ui.fill(R(at - 1., b.min[1], 2., b.size()[1]), rgb(0xffffff));
                dot(ui, [at, cy], 30., rgb(0xffffff));
                for dir in [-1., 1.] {
                    path(
                        ui,
                        [at, cy],
                        &[[dir * 4., -4.], [dir * 8., 0.], [dir * 4., 4.]],
                        1.6,
                        rgb(0x273449),
                    );
                }
            }
        }
        if self.view != View::Split {
            mark_image(ui);
        }
        if !live
            && !paired
            && let Some(frame) = self.frame.as_ref().filter(|f| f.info.viewpoint.overhead)
            && let Some(s) = &self.survey
        {
            let [cx, cy] = b.center();
            let px = canvas.scale()
                * (frame.info.clip_from_world[0][0] as f32 * canvas.pixels[0] as f32 * 0.5);
            let width =
                f32::from(frame.info.grid.region_m) * f32::from(frame.info.grid.dimensions[0]) * px;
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
                    for (i, (c, label)) in [
                        (0xd5ede4, format!("生成物   {count}")),
                        (0xffac3d, "固定済み".to_owned()),
                        (0xff5f47, "手置き".to_owned()),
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
                    .pixel(self.cursor)
                    .and_then(|xy| frame.ground(xy))
                    .map(|p| [p[0] as f32, p[2] as f32]);
                let selected = self.target.as_ref().and_then(|t| t.focus());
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
        if let Some(stroke) = &self.gesture {
            let brush = matches!(stroke.tool, Tool::Brush | Tool::Erase);
            let color = if stroke.tool == Tool::Erase {
                rgb(0xffffff)
            } else {
                rgb(0xffaa58)
            };
            let width = if brush {
                (stroke.radius as f32 * canvas.scale() * 2.).max(1.)
            } else {
                3.
            };
            let step = stroke.points.len().div_ceil(800).max(1);
            let mut prev = canvas.point(stroke.points[0]);
            if stroke.tool == Tool::Pin {
                dot(ui, prev, 14., color);
                dot(ui, prev, 6., rgb(0xffffff));
            } else {
                for &point in stroke
                    .points
                    .iter()
                    .skip(1)
                    .step_by(step)
                    .chain(stroke.points.last())
                {
                    let xy = canvas.point(point);
                    ui.line(prev, xy, width, opacity(color, 0.55));
                    prev = xy;
                }
                dot(ui, prev, width, opacity(color, 0.6));
            }
        }
        ui.clip = clip;
        let comparing = paired || self.live_pair;
        let is_preview = self.scope == Scope::Preview && comparing;
        let badge = if self.live_pair {
            if self.after { "変更後" } else { "変更前" }
        } else if live {
            "LIVE"
        } else {
            &self.draft.note.frame
        };
        let by = area.max[1] - 102.;
        let tint = if is_preview { p.warning } else { p.accent };
        dot(ui, [x + 22., by + 12.], 7., tint);
        left(ui, R(x + 34., by, 53., 24.), badge, 12., tint);
        let mut controls = x + 86.;
        if comparing && self.review.data.preview.is_some() && self.review.data.candidate.is_some() {
            ui.panel(R(controls, by - 3., 208., 30.), p.panel, ui.theme.radius);
            for (i, (scope, name)) in [
                (Scope::Candidate, "採用＋保留"),
                (Scope::Preview, "採用分のみ"),
            ]
            .into_iter()
            .enumerate()
            {
                tab(
                    ui,
                    R(controls + 2. + i as f32 * 102., by - 1., 102., 26.),
                    A::CompareScope(scope),
                    name,
                    self.scope == scope,
                    true,
                );
            }
            controls += 218.;
        }
        if can_mark {
            tab(
                ui,
                R(controls, by - 2., 62., 28.),
                A::ToggleMarks,
                "注釈",
                marks,
                true,
            );
            controls += 72.;
        }
        let hint = if self.live_pair {
            "Tab で変更前と変更後を切り替え"
        } else if live {
            if narrow {
                "右ドラッグで視点操作  ·  左で撮影と注釈"
            } else {
                "右ドラッグで見回す　 WASD で移動　 左ドラッグで撮影と注釈"
            }
        } else if self.view == View::Split {
            "境界をドラッグして変更前と変更後を比較"
        } else {
            "ホイールで拡大・縮小　 中ドラッグで移動"
        };
        let room = x + w - 18. - controls;
        if room >= 248. {
            right(ui, R(controls, by, room, 24.), hint, 12., p.muted);
        }
        let ty = area.max[1] - 66.;
        if paired {
            let cell = ((w - 40.) / 4.).min(102.);
            let tx = x + w * 0.5 - cell * 2.;
            ui.panel(
                R(tx - 5., ty - 5., cell * 4. + 10., 50.),
                p.surface,
                ui.theme.radius + 3.,
            );
            for (n, (v, label)) in [
                (View::Before, "変更前"),
                (View::Split, "左右比較"),
                (View::After, "変更後"),
                (View::Difference, "差分"),
            ]
            .into_iter()
            .enumerate()
            {
                tab(
                    ui,
                    R(tx + n as f32 * cell, ty, cell, 40.),
                    A::Display(v),
                    label,
                    self.view == v,
                    true,
                );
            }
        } else if self.live_pair {
            let start = x + w * 0.5 - 107.;
            ui.panel(
                R(start - 5., ty - 5., 224., 50.),
                p.surface,
                ui.theme.radius + 3.,
            );
            for (n, label) in ["変更前", "変更後"].into_iter().enumerate() {
                tab(
                    ui,
                    R(start + n as f32 * 107., ty, 107., 40.),
                    A::Side(n == 1),
                    label,
                    self.after == (n == 1),
                    true,
                );
            }
        } else {
            let brush = matches!(self.tool, Tool::Brush | Tool::Erase);
            let available = w - 38. - 83. - if brush { 101. } else { 0. };
            let tw = (available / 4.).min(98.);
            let len = tw * 4. + 83. + if brush { 101. } else { 0. };
            let tx = x + (w - len) * 0.5;
            ui.panel(
                R(tx - 6., ty - 6., len + 12., 52.),
                p.surface,
                ui.theme.radius + 4.,
            );
            ui.border(
                R(tx - 6., ty - 6., len + 12., 52.),
                p.line,
                ui.theme.radius + 4.,
                1.,
            );
            for (i, (tool, label)) in [
                (Tool::Pin, "ピン"),
                (Tool::Path, "経路"),
                (Tool::Brush, "ブラシ"),
                (Tool::Erase, "消しゴム"),
            ]
            .into_iter()
            .enumerate()
            {
                let r = R(tx + tw * i as f32, ty, tw, 40.);
                let color = ui.control(
                    r,
                    Button::new(A::Tool(tool), Role::Tool)
                        .enabled(writable && !(live && tool == Tool::Erase))
                        .selected(tool == self.tool),
                );
                if tw >= 84. {
                    tool_icon(ui, [r.min[0] + 18., r.center()[1]], tool, color);
                    center(ui, R(r.min[0] + 27., ty, tw - 30., 40.), label, 13., color);
                } else {
                    center(ui, r, label, 12., color);
                }
            }
            let bx = tx + tw * 4.;
            if brush {
                button(ui, R(bx, ty, 27., 40.), A::Smaller, Role::Ghost, "−", true);
                center(
                    ui,
                    R(bx + 27., ty, 46., 40.),
                    &format!("{} px", self.radius),
                    12.,
                    p.text,
                );
                button(
                    ui,
                    R(bx + 73., ty, 27., 40.),
                    A::Larger,
                    Role::Ghost,
                    "＋",
                    true,
                );
            }
            let ux = tx + len - 78.;
            ui.fill(R(ux, ty + 9., 1., 22.), p.line);
            for (i, (a, enabled)) in [
                (A::Undo, !self.draft.note.strokes.is_empty()),
                (A::Redo, !self.redo.is_empty()),
            ]
            .into_iter()
            .enumerate()
            {
                let r = R(ux + 4. + i as f32 * 37., ty, 36., 40.);
                let c = ui.control(
                    r,
                    Button::new(a, Role::Ghost).enabled(writable && !live && enabled),
                );
                let t = if i == 0 { 1. } else { -1. };
                path(
                    ui,
                    r.center(),
                    &[[-2. * t, -8.], [-7. * t, -3.], [-2. * t, 2.]],
                    1.7,
                    c,
                );
                path(
                    ui,
                    r.center(),
                    &[
                        [-7. * t, -3.],
                        [3. * t, -3.],
                        [6. * t, -1.],
                        [7. * t, 2.],
                        [6. * t, 5.],
                        [3. * t, 7.],
                        [-3. * t, 7.],
                    ],
                    1.7,
                    c,
                );
            }
        }
    }
}
fn tool_icon(ui: &mut Ui, o: [f32; 2], t: Tool, c: Color) {
    match t {
        Tool::Pin => {
            path(
                ui,
                o,
                &[
                    [0., 8.],
                    [-5., 1.],
                    [-6., -3.],
                    [-4., -7.],
                    [0., -8.],
                    [4., -7.],
                    [6., -3.],
                    [5., 1.],
                    [0., 8.],
                ],
                1.6,
                c,
            );
            dot(ui, [o[0], o[1] - 2.], 4., c);
        }
        Tool::Path => {
            path(ui, o, &[[-6., 5.], [0., -6.], [6., 4.]], 1.6, c);
            for [x, y] in [[-6., 5.], [0., -6.], [6., 4.]] {
                dot(ui, [o[0] + x, o[1] + y], 5., c);
            }
        }
        Tool::Brush => {
            path(
                ui,
                o,
                &[
                    [-4., 0.],
                    [5., -8.],
                    [8., -5.],
                    [0., 4.],
                    [-4., 0.],
                    [-7., 3.],
                    [-8., 8.],
                    [-3., 7.],
                    [0., 4.],
                ],
                1.6,
                c,
            );
        }
        Tool::Erase => path(
            ui,
            o,
            &[
                [1., 7.],
                [8., -2.],
                [1., -8.],
                [-8., 3.],
                [-3., 7.],
                [8., 7.],
                [1., 7.],
                [-5., 1.],
            ],
            1.6,
            c,
        ),
    }
}
