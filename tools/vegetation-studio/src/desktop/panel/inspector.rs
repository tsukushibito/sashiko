//! The inspector owns the species, growth curves, and scalar controls.
use super::{
    Action, BUTTON, DARK, Editor, GOLD, GREEN, LIGHT, MUTED, PANEL, Panel, Rect, Result, WIDTH,
    rect,
};
use crate::desktop::fields::{self, Field};
use sashiko_vegetation::{Habitat, Preset, Simulation, SugiStand};

impl Panel {
    fn number(&mut self, e: &Editor, r: Rect, f: Option<Field>) -> Result<()> {
        let active = e.entry.as_ref().filter(|(key, _)| *key == f);
        let value = if let Some((_, v)) = active {
            format!("{v}|")
        } else if let Some(f) = f {
            format!("{:.*}", f.range().precision, f.read(e.studio.document()))
        } else {
            e.studio.document().growth.seed.to_string()
        };
        self.hit.push((r, Action::Edit(f)));
        self.fill(
            r,
            if active.is_some() {
                GREEN
            } else if self.hover == Some(Action::Edit(f)) {
                BUTTON
            } else {
                DARK
            },
            4.,
        );
        self.label(
            r,
            &value,
            13.,
            if active.is_some() { DARK } else { LIGHT },
            true,
        )
    }
    fn curve(&mut self, e: &Editor, y: f32, field: fn(usize) -> Field) -> Result<()> {
        let range = field(0).range();
        self.label(rect(20., y, 180., 23.), range.label, 15., LIGHT, false)?;
        self.label(
            rect(193., y, 121., 23.),
            &format!("0 ～ {} 年", e.studio.document().species.maturity),
            13.,
            MUTED,
            true,
        )?;
        let r = rect(41., y + 37., 244., 104.);
        self.fill(r.inset(-7.), DARK, 7.);
        for i in 0..5 {
            let x = r.min[0] + 61. * i as f32;
            self.line([x, r.min[1]], [x, r.max[1]], 1., BUTTON);
            let h = r.min[1] + 26. * i as f32;
            self.line([r.min[0], h], [r.max[0], h], 1., BUTTON);
        }
        let mut last = None;
        for i in 0..5 {
            let f = field(i);
            let x = r.min[0] + i as f32 * 61.;
            let y = r.max[1] - r.size()[1] * range.ratio(f.read(e.studio.document()));
            if let Some(prev) = last {
                self.line(prev, [x, y], 2.2, GREEN);
            }
            let a = Action::Curve(f);
            self.hit
                .push((rect(x - 23., r.min[1], 46., r.size()[1]), a));
            self.fill(
                rect(x - 5., y - 5., 10., 10.),
                if self.hover == Some(a) { GOLD } else { GREEN },
                5.,
            );
            self.number(e, rect(x - 24., r.max[1] + 14., 48., 25.), Some(f))?;
            last = Some([x, y]);
        }
        Ok(())
    }
    pub(super) fn inspector(&mut self, e: &Editor) -> Result<()> {
        use Action::*;
        let h = self.size[1];
        let d = e.studio.document();
        self.fill(rect(0., 60., WIDTH, h - 60.), PANEL, 0.);
        self.label(
            rect(20., 76., 130., 24.),
            "樹種プリセット",
            14.,
            MUTED,
            false,
        )?;
        self.label(
            rect(174., 76., 132., 24.),
            &d.species.name,
            14.,
            GREEN,
            true,
        )?;
        for (i, preset) in Preset::ALL.into_iter().enumerate() {
            let name = match preset {
                Preset::Sugi => "スギ",
                Preset::Keyaki => "ケヤキ",
                Preset::Akamatsu => "アカマツ",
            };
            self.button(
                rect(20. + 97. * i as f32, 106., 92., 34.),
                name,
                Species(preset),
                d.species.material == preset.name(),
            )?;
        }
        self.label(rect(20., 152., 57., 30.), "シード", 14., MUTED, false)?;
        self.number(e, rect(80., 152., 168., 30.), None)?;
        self.button(rect(255., 152., 51., 30.), "+ 1", Next, false)?;
        self.label(rect(20., 196., 200., 24.), "生育環境", 14., MUTED, false)?;
        for (i, (key, name)) in Habitat::ALL
            .into_iter()
            .zip(["開放地", "林縁", "林内"])
            .enumerate()
        {
            self.button(
                rect(20. + 97. * i as f32, 226., 92., 32.),
                name,
                Site(key),
                d.environment.habitat == key,
            )?;
        }
        self.fill(rect(0., 277., WIDTH, 43.), DARK, 0.);
        for (i, (key, name)) in [
            fields::Tab::Form,
            fields::Tab::Foliage,
            fields::Tab::Site,
            fields::Tab::Curves,
        ]
        .into_iter()
        .zip(["樹形", "枝葉", "環境", "曲線"])
        .enumerate()
        {
            let r = rect(7. + 78. * i as f32, 277., 78., 42.);
            self.hit.push((r, Tab(key)));
            let on = e.tab == key;
            if on {
                self.fill(rect(r.min[0] + 12., 317., 54., 3.), GREEN, 1.5);
            }
            self.label(r, name, 15., if on { GREEN } else { MUTED }, true)?;
        }
        let rows = if e.tab == fields::Tab::Site { 9. } else { 8. };
        let row = ((h - 365.) / rows).min(65.);
        for (i, &f) in e.tab.fields().iter().enumerate() {
            let y = 332. + row * i as f32;
            let range = f.range();
            self.label(rect(20., y, 190., 23.), range.label, 14., LIGHT, false)?;
            self.number(e, rect(231., y, 75., 23.), Some(f))?;
            let x = 24. + 277. * range.ratio(f.read(d));
            self.line([24., y + 34.], [301., y + 34.], 3., 0x4b645b);
            if x > 24. {
                self.line([24., y + 34.], [x, y + 34.], 3., GREEN);
            }
            self.hit.push((rect(24., y + 24., 277., 20.), Slide(f)));
            self.fill(
                rect(x - 5., y + 29., 10., 10.),
                if self.hover == Some(Slide(f)) {
                    GOLD
                } else {
                    GREEN
                },
                5.,
            );
        }
        if e.tab == fields::Tab::Curves {
            self.curve(e, 342., Field::Extension)?;
            self.curve(e, 547., Field::Control)?;
        }
        if e.tab == fields::Tab::Site {
            let y = 344. + row * 5.;
            self.label(
                rect(20., y, 280., 26.),
                "シミュレーション",
                14.,
                MUTED,
                false,
            )?;
            for (i, (key, label)) in [
                (Simulation::Architecture, "樹形規則"),
                (Simulation::Space, "＋空間"),
                (Simulation::Light, "＋日照"),
                (Simulation::Full, "＋荷重"),
            ]
            .into_iter()
            .enumerate()
            {
                self.button(
                    rect(
                        20. + (i % 2) as f32 * 146.,
                        y + 31. + (i / 2) as f32 * 37.,
                        140.,
                        31.,
                    ),
                    label,
                    Model(key),
                    d.growth.simulation == key,
                )?;
            }
            self.label(rect(20., y + 106., 60., 30.), "スギ林", 14., MUTED, false)?;
            for (i, (stand, name)) in SugiStand::ALL
                .into_iter()
                .zip(["空き地", "林縁", "林内", "過密"])
                .enumerate()
            {
                self.button(
                    rect(78. + i as f32 * 58., y + 106., 54., 30.),
                    name,
                    Stand(stand),
                    false,
                )?;
            }
            self.label(
                rect(20., y + 139., 285., 24.),
                &format!(
                    "障害物  {} 個   /   JSON で指定",
                    d.environment.obstacles.len()
                ),
                13.,
                MUTED,
                false,
            )?;
        }
        self.label(
            rect(20., h - 34., 296., 22.),
            if e.entry.is_some() {
                "Enter  確定       Esc  キャンセル"
            } else {
                "数値をクリックして直接入力"
            },
            13.,
            MUTED,
            false,
        )
    }
}
