//! The inspector owns the species, growth curves, and scalar controls.
use super::{
    Action, BUTTON, DARK, Editor, GOLD, GREEN, LIGHT, MUTED, PANEL, Panel, Rect, Result, WIDTH,
    rect,
};
use crate::{
    Document,
    desktop::fields::{self, Field, herb_fields},
};
use sashiko_vegetation_cook::{
    herb::HerbKind,
    tree::{Habitat, Preset, Simulation, SugiStand},
};

impl Panel {
    pub(super) fn slider(&mut self, e: &Editor, f: Field, y: f32) -> Result<()> {
        let range = f.range();
        self.label(rect(20., y, 190., 23.), range.label, 14., LIGHT, false)?;
        self.number(e, rect(231., y, 75., 23.), Some(f))?;
        let x = 24. + 277. * range.ratio(f.read(e.studio.document()));
        self.line([24., y + 34.], [301., y + 34.], 3., 0x4b645b);
        if x > 24. {
            self.line([24., y + 34.], [x, y + 34.], 3., GREEN);
        }
        self.hit
            .push((rect(24., y + 24., 277., 20.), Action::Slide(f)));
        self.fill(
            rect(x - 5., y + 29., 10., 10.),
            if self.hover == Some(Action::Slide(f)) {
                GOLD
            } else {
                GREEN
            },
            5.,
        );

        Ok(())
    }

    pub(super) fn number(&mut self, e: &Editor, r: Rect, f: Option<Field>) -> Result<()> {
        let active = e.entry.as_ref().filter(|(key, _)| *key == f);
        let value = if let Some((_, v)) = active {
            format!("{v}|")
        } else if let Some(f) = f {
            format!("{:.*}", f.range().precision, f.read(e.studio.document()))
        } else {
            e.studio.document().seed().to_string()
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
    fn curve(
        &mut self,
        e: &Editor,
        y: f32,
        field: fn(usize) -> Field,
        maturity: u16,
    ) -> Result<()> {
        let range = field(0).range();
        self.label(rect(20., y, 180., 23.), range.label, 15., LIGHT, false)?;
        self.label(
            rect(193., y, 121., 23.),
            &format!("0 ～ {} 年", maturity),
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
        if let Document::Grass(g) = d {
            return self.grass_panel(e, g);
        }
        if let crate::studio::Preview::Imported(t) = e.shown().as_ref() {
            self.label(
                rect(20., 76., 280., 32.),
                "取り込み木   /   参照 A",
                18.,
                LIGHT,
                false,
            )?;
            self.label(
                rect(20., 120., 284., 32.),
                "クック済みの形状を表示しています",
                14.,
                MUTED,
                false,
            )?;
            let labels: &[&str] = if t.woodland.is_some() {
                &["LOD 0", "LOD 1", "LOD 2", "LOD 3", "LOD 4", "LOD 5"]
            } else {
                &["LOD 0", "LOD 1", "LOD 2", "LOD 3", "Impostor"]
            };
            for (i, label) in labels.iter().enumerate() {
                let y = 186. + i as f32 * 35.;
                let triangles = match i {
                    3..=5 if let Some(w) = &t.woodland => w.lobes.triangles()[i - 3],
                    3 => t.model.canopy.relief.indices.len() / 3,
                    4 => 2,
                    _ => t
                        .model
                        .parts
                        .iter()
                        .map(|p| p.levels[i].indices.len() / 3)
                        .sum(),
                };
                self.label(rect(20., y, 110., 30.), label, 15., GREEN, false)?;
                self.label(
                    rect(145., y, 150., 30.),
                    &format!("{triangles} 三角形"),
                    15.,
                    LIGHT,
                    false,
                )?;
            }
            self.label(
                rect(20., 410., 290., 31.),
                if t.woodland.is_some() {
                    "枝ごとの立体樹冠"
                } else {
                    "水平方向 8 面 ＋ 上面"
                },
                14.,
                MUTED,
                false,
            )?;
            self.label(
                rect(20., 444., 290., 31.),
                if t.woodland.is_some() {
                    "樹皮と葉に共通の材質を適用"
                } else {
                    "色・透過率・法線・深度"
                },
                14.,
                MUTED,
                false,
            )?;
            self.button(
                rect(20., 524., 285., 40.),
                "編集側 B に戻る",
                Action::Compare,
                true,
            )?;
            return Ok(());
        }
        self.button(
            rect(20., 70., 68., 29.),
            "草地",
            Action::Grass(super::super::meadow::Command::Preset(0)),
            false,
        )?;
        self.button(
            rect(93., 70., 67., 29.),
            "樹木",
            Species(Preset::Sugi),
            matches!(d, Document::Tree(_) | Document::Pine(_)),
        )?;
        self.button(
            rect(165., 70., 67., 29.),
            "里山",
            Woodland(sashiko_vegetation_cook::tree::woodland::Species::Konara),
            matches!(d, Document::Woodland(_)),
        )?;
        self.button(
            rect(237., 70., 69., 29.),
            "草花",
            Herb(HerbKind::Grass),
            matches!(d, Document::Herb(_)),
        )?;
        self.label(rect(20., 152., 57., 30.), "シード", 14., MUTED, false)?;
        self.number(e, rect(80., 152., 168., 30.), None)?;
        self.button(rect(255., 152., 51., 30.), "+ 1", Next, false)?;
        match d {
            Document::Woodland(d) => {
                use sashiko_vegetation_cook::tree::woodland;
                for (i, (s, name)) in woodland::Species::ALL
                    .into_iter()
                    .zip(["コナラ", "アラカシ", "スギ", "ツツジ"])
                    .enumerate()
                {
                    self.button(
                        rect(20. + i as f32 * 72., 106., 69., 34.),
                        name,
                        Woodland(s),
                        d.species == s,
                    )?;
                }
                self.fill(rect(0., 196., WIDTH, 42.), DARK, 0.);
                self.label(
                    rect(20., 201., 275., 30.),
                    "里山の樹形と葉",
                    15.,
                    GREEN,
                    false,
                )?;
                let row = ((h - 300.) / woodland::Control::ALL.len() as f32).min(72.);
                for (i, k) in woodland::Control::ALL.into_iter().enumerate() {
                    self.slider(e, Field::Woodland(k, d.species), 250. + row * i as f32)?;
                }
            }
            Document::Pine(_) => {
                use sashiko_vegetation_cook::tree::pine::Parameter::*;
                self.button(rect(20., 106., 90., 34.), "標準原木", Master, false)?;
                self.button(rect(116., 106., 94., 34.), "草原の松", MeadowPine, false)?;
                self.button(
                    rect(216., 106., 90., 34.),
                    "従来版",
                    Species(Preset::Akamatsu),
                    false,
                )?;
                let leaves = e.tab == fields::Tab::Foliage;
                self.fill(rect(0., 196., WIDTH, 44.), DARK, 0.);
                self.button(
                    rect(20., 202., 140., 32.),
                    "樹形と根",
                    Tab(fields::Tab::Form),
                    !leaves,
                )?;
                self.button(
                    rect(166., 202., 140., 32.),
                    "枝と針葉",
                    Tab(fields::Tab::Foliage),
                    leaves,
                )?;
                let params: &[_] = if leaves {
                    &[
                        Scaffold,
                        Ramification,
                        Layering,
                        Density,
                        Length,
                        Old,
                        Cones,
                    ]
                } else {
                    &[Height, Diameter, Lean, Bend, Spread, Base, Flare]
                };
                let row = ((h - 304.) / 7.).min(66.);
                for (i, &field) in params.iter().enumerate() {
                    self.slider(e, Field::Pine(field), 254. + row * i as f32)?;
                }
            }
            Document::Grass(_) => unreachable!(),
            Document::Herb(d) => {
                for (i, (kind, name)) in HerbKind::ALL
                    .into_iter()
                    .zip(["イネ科", "シダ", "ササ", "黄花", "青花"])
                    .enumerate()
                {
                    self.button(
                        rect(20. + i as f32 * 58., 106., 54., 34.),
                        name,
                        Herb(kind),
                        kind == d.herb,
                    )?;
                }
                self.fill(rect(0., 196., WIDTH, 43.), DARK, 0.);
                self.label(rect(20., 200., 152., 35.), "形と生育", 15., LIGHT, false)?;
                {
                    self.button(rect(152., 201., 74., 32.), "単株", Patch(false), !d.patch)?;
                    self.button(rect(232., 201., 74., 32.), "群落", Patch(true), d.patch)?;
                }
                let rows = if d.herb.is_flower() { 10. } else { 8. };
                let row = ((h - 292.) / rows).min(68.);
                for (i, field) in herb_fields(d).enumerate() {
                    self.slider(e, field, 252. + row * i as f32)?;
                }
            }
            Document::Tree(d) => {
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
                if d.species.material == "akamatsu" && e.project.is_none() {
                    self.button(
                        rect(135., 190., 171., 31.),
                        "高精細な原木を作る",
                        Master,
                        false,
                    )?;
                }
                self.label(rect(20., 196., 110., 24.), "生育環境", 14., MUTED, false)?;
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
                    self.slider(e, f, 332. + row * i as f32)?;
                }
                if e.tab == fields::Tab::Curves {
                    self.curve(e, 342., Field::Extension, d.species.maturity)?;
                    self.curve(e, 547., Field::Control, d.species.maturity)?;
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
            }
        }
        self.label(
            rect(20., h - 34., 296., 22.),
            if e.entry.is_some() {
                "Enter  確定       Esc  キャンセル"
            } else if matches!(d, Document::Pine(_)) {
                "1 ～ 7  観察位置      8・9・0  樹皮の角度"
            } else {
                "数値をクリックして直接入力"
            },
            13.,
            MUTED,
            false,
        )
    }
}
