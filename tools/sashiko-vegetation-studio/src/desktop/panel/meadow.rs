use super::{Action, DARK, Editor, GREEN, LIGHT, MUTED, Panel, Result, WIDTH, rect};
use crate::desktop::{
    fields::Field,
    meadow::{CLIMATE, Command},
};
use sashiko_vegetation_cook::grass::{Control::*, GrassDesign, Plot, Season};
impl Panel {
    pub(super) fn grass_tools(&mut self, e: &Editor) -> Result<()> {
        let x = self.size[0] - 415.;
        self.fill(rect(x, 79., 397., 42.), DARK, 9.);
        for (i, text) in ["接写", "40 cm", "立ち", "俯瞰", "30 cm", "全景 F"]
            .into_iter()
            .enumerate()
        {
            self.button(
                rect(x + 5. + i as f32 * 65., 84., 62., 32.),
                if i == 5 && e.in_field() {
                    "初期 F"
                } else {
                    text
                },
                if i == 5 {
                    Action::Reset
                } else {
                    Action::Grass(Command::Camera(i))
                },
                false,
            )?;
        }
        self.fill(rect(WIDTH + 18., 129., 372., 40.), DARK, 9.);
        for (i, (text, action, on)) in [
            (
                if e.wind {
                    "一時停止"
                } else {
                    "風を再生"
                },
                Action::Wind,
                e.wind,
            ),
            if e.in_field() {
                (
                    "LOD 設定",
                    Action::Grass(Command::Tab(6)),
                    e.meadow.tab == 6,
                )
            } else {
                ("土の試験区", Action::Grass(Command::Ground), e.meadow.soil)
            },
            ("曇天", Action::Grass(Command::Cloud), e.meadow.cloud),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                rect(WIDTH + 23. + i as f32 * 121., 133., 117., 32.),
                text,
                action,
                on,
            )?;
        }
        if matches!(e.shown().as_ref(),crate::studio::Preview::Grass(g) if g.levels.is_some()) {
            self.button(
                rect(WIDTH + 18., 178., 126., 34.),
                if e.in_field() {
                    "試験区に戻る G"
                } else {
                    "草原を歩く G"
                },
                Action::Grass(Command::Prairie),
                e.in_field(),
            )?;
            self.button(
                rect(WIDTH + 151., 178., 126., 34.),
                "自動 LOD",
                Action::Grass(Command::Automatic),
                e.meadow.automatic,
            )?;
            self.button(
                rect(WIDTH + 284., 178., 130., 34.),
                "色分け V",
                Action::Grass(Command::Paint),
                e.meadow.colors,
            )?;
            self.button(
                rect(WIDTH + 421., 178., 148., 34.),
                if e.meadow.gpu {
                    "GPU 再構築 U"
                } else {
                    "原本 U"
                },
                Action::Grass(Command::Gpu),
                e.meadow.gpu,
            )?;
        }
        Ok(())
    }
    pub(super) fn grass_panel(&mut self, e: &Editor, g: &GrassDesign) -> Result<()> {
        use Command::*;
        let v = &e.meadow;
        let h = self.size[1];
        let tall = if let Some(current) = g.season() {
            for (i, (season, label)) in [(Season::Summer, "夏 葉"), (Season::Autumn, "秋 穂")]
                .into_iter()
                .enumerate()
            {
                self.button(
                    rect(20. + i as f32 * 58., 69., 54., 29.),
                    label,
                    Action::Grass(SetSeason(season)),
                    season == current,
                )?;
            }
            self.label(rect(138., 69., 21., 29.), "Y", 14., MUTED, false)?;
            "ススキ"
        } else {
            self.label(rect(20., 68., 100., 30.), "草地", 17., GREEN, false)?;
            "チガヤ"
        };
        self.button(
            rect(165., 69., 140., 29.),
            "樹木・草花",
            Action::Herb(sashiko_vegetation_cook::herb::HerbKind::Grass),
            false,
        )?;
        for (i, (name, plot, preset)) in [
            ("ノシバ", Plot::Noshiba, 0),
            ("チガヤ", Plot::Chigaya, 1),
            ("ススキ", Plot::Susuki, 7),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                rect(20. + i as f32 * 97., 106., 92., 30.),
                name,
                Action::Grass(Preset(preset)),
                g.plot == plot,
            )?;
        }
        for (i, name) in ["低草地", "群生", "混生", "路肩", "白穂"]
            .into_iter()
            .enumerate()
        {
            self.button(
                rect(20. + i as f32 * 58., 141., 54., 30.),
                name,
                Action::Grass(Preset(i + 2)),
                false,
            )?;
        }
        for (i, label) in ["夏ススキ群落", "秋ススキ群落"].into_iter().enumerate() {
            self.button(
                rect(20. + i as f32 * 145., 176., 141., 30.),
                label,
                Action::Grass(Preset(8 + i)),
                false,
            )?;
        }
        self.label(rect(20., 212., 60., 28.), "シード", 14., MUTED, false)?;
        self.number(e, rect(80., 212., 168., 28.), None)?;
        self.button(rect(255., 212., 51., 28.), "+ 1", Action::Next, false)?;
        for (i, name) in [
            "形態", "生育", "材質", "群落", "環境", "比較", "LOD", "反応",
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                rect(20. + 36. * i as f32, 250., 34., 32.),
                name,
                Action::Grass(Tab(i)),
                v.tab == i,
            )?;
        }
        let species = g.single().unwrap_or(v.species);
        let mut top = 298.;
        if (v.tab < 3 || v.tab == 7) && g.single().is_none() {
            for (i, name) in ["ノシバ", tall].into_iter().enumerate() {
                self.button(
                    rect(20. + i as f32 * 145., top, 141., 31.),
                    name,
                    Action::Grass(Species(i)),
                    species == i,
                )?;
            }
            top += 44.;
        }
        if v.tab == 7 {
            if g.single().is_some() {
                return self.button(
                    rect(20., top, 286., 36.),
                    "群落を作成して反応を編集",
                    Action::Grass(Promote),
                    true,
                );
            }
            for (i, (name, cmd, on)) in [
                (
                    ["雨なし", "小雨 5", "雨 25", "豪雨 90"][v.rain],
                    Rain,
                    v.rain > 0,
                ),
                ("接地歩行", WalkMode, v.walking),
                ("走行", Pace, v.running),
                ("踏む", Try(false), v.test == Some(false)),
                ("雨粒", Try(true), v.test == Some(true)),
                ("初期化", Clear, false),
            ]
            .into_iter()
            .enumerate()
            {
                self.button(
                    rect(
                        20. + 96. * (i % 3) as f32,
                        top + (i / 3) as f32 * 34.,
                        92.,
                        31.,
                    ),
                    name,
                    Action::Grass(cmd),
                    on,
                )?;
            }
            top += 75.;
            for (i, name) in [
                "曲げやすさ",
                "減衰",
                "復元時間 s",
                "踏圧耐性",
                "保水量",
                "乾燥速度",
                "雨の衝撃",
                "草擦れ音",
            ]
            .into_iter()
            .enumerate()
            {
                let (low, high) = sashiko_vegetation_cook::grass::GrassResponse::LIMITS[i];
                let val = g.response[species].0[i];
                let y = top + i as f32 * ((h - top - 24.) / 8.).min(55.);
                let x = 24. + 277. * (val - low) / (high - low);
                self.label(rect(20., y, 185., 20.), name, 14., LIGHT, false)?;
                self.label(
                    rect(210., y, 94., 20.),
                    &format!("{val:.2}"),
                    14.,
                    GREEN,
                    true,
                )?;
                self.line([24., y + 27.], [301., y + 27.], 3., 0x4b645b);
                self.line([24., y + 27.], [x, y + 27.], 3., GREEN);
                self.fill(rect(x - 5., y + 22., 10., 10.), GREEN, 5.);
                self.hit
                    .push((rect(24., y + 18., 277., 18.), Action::Grass(Response(i))));
            }
            return Ok(());
        }
        let fields: &[_] = match v.tab {
            0 if species == 0 || g.season().is_some() => &[
                Length, Width, Arch, Twist, Fold, Stiffness, Nodes, Internode,
            ],
            0 => &[Length, Width, Arch, Twist, Fold, Stiffness],
            1 if species == 0 => &[Maturity, Straw, Injury],
            1 if g.season() == Some(Season::Summer) => &[Maturity, Straw, Injury],
            1 if g.season() == Some(Season::Autumn) => {
                &[Maturity, Straw, Injury, Bloom, Plume, Silk]
            }
            1 => {
                self.button(
                    rect(20., top, 286., 34.),
                    "白い穂",
                    Action::Grass(Blossom),
                    g.plants[1].bloom > 0.,
                )?;
                top += 46.;
                &[Maturity, Straw, Injury, Bloom, Plume, Loft, Silk]
            }
            2 => {
                for (i, name) in ["通常", "色", "法線", "粗さ", "透過", "遮蔽"]
                    .into_iter()
                    .enumerate()
                {
                    self.button(
                        rect(20. + 48. * i as f32, top, 45., 34.),
                        name,
                        Action::Grass(Diagnostic(i as u32)),
                        v.channel == i as u32,
                    )?;
                }
                top += 52.;
                &[Pigment, Fresh, Veins, Transmission, Roughness]
            }
            3 if g.single().is_some() => {
                self.button(
                    rect(20., top, 286., 38.),
                    "この単株から群落を作る",
                    Action::Grass(Promote),
                    true,
                )?;
                return Ok(());
            }
            3 => &[
                Side, Density, Ratio, Scale, Edge, Gaps, Variation, Track, Offset, Direction,
                Pressure,
            ],
            4 => {
                for (i, name) in ["無風", "微風", "強風", "突風"].into_iter().enumerate() {
                    self.button(
                        rect(20. + 72. * i as f32, top, 69., 34.),
                        name,
                        Action::Grass(Wind(i)),
                        false,
                    )?;
                }
                top += 47.;
                for (i, (name, lo, hi)) in CLIMATE.into_iter().enumerate() {
                    let y = top + i as f32 * ((h - top - 20.) / 8.).min(64.);
                    let x = 24. + 277. * (v.values[i] - lo) / (hi - lo);
                    self.label(rect(20., y, 185., 22.), name, 14., LIGHT, false)?;
                    self.label(
                        rect(210., y, 94., 22.),
                        &format!("{:.2}", v.values[i]),
                        14.,
                        GREEN,
                        true,
                    )?;
                    self.line([24., y + 34.], [301., y + 34.], 3., 0x4b645b);
                    self.line([24., y + 34.], [x, y + 34.], 3., GREEN);
                    self.fill(rect(x - 5., y + 29., 10., 10.), GREEN, 5.);
                    self.hit
                        .push((rect(24., y + 24., 277., 20.), Action::Grass(Climate(i))));
                }
                return Ok(());
            }
            6 if g.single().is_some() => {
                self.label(
                    rect(20., top, 286., 32.),
                    "LOD は群落を作成して調整します",
                    14.,
                    LIGHT,
                    false,
                )?;
                self.button(
                    rect(20., top + 44., 286., 36.),
                    "この単株から群落を作る",
                    Action::Grass(Promote),
                    true,
                )?;
                return Ok(());
            }
            6 => {
                use sashiko_vegetation_cook::grass::lod::Knob;
                let l = v.level;
                for i in 0..6 {
                    self.button(
                        rect(20. + 48. * i as f32, top, 44., 32.),
                        &i.to_string(),
                        Action::Grass(Stage(i)),
                        i == l,
                    )?;
                }
                top += 40.;
                if e.in_field() && !v.automatic {
                    self.button(
                        rect(20., top, 284., 27.),
                        if v.isolate {
                            "I   周囲も表示    /    0 で自動へ"
                        } else {
                            "I   中央の区画だけ表示    /    0 で自動へ"
                        },
                        Action::Grass(Isolate),
                        v.isolate,
                    )?;
                } else {
                    self.label(
                        rect(20., top, 286., 24.),
                        if v.automatic {
                            "自動表示中  /  数字で固定して調整"
                        } else {
                            "試験区に固定  /  0 で自動へ"
                        },
                        13.,
                        MUTED,
                        false,
                    )?;
                }
                top += 32.;
                let row = ((h - top - 156.) / 5.).min(60.);
                for (i, &k) in Knob::list(l).iter().enumerate() {
                    let y = top + i as f32 * row;
                    self.slider(e, Field::GrassLod(k, l), y)?;
                    let mut settings = g.lod[l];
                    let manual = k.slot(&mut settings).is_some();
                    self.button(
                        rect(163., y, 61., 23.),
                        if manual { "戻す" } else { "自動" },
                        Action::Grass(ResetLod(Some(k))),
                        manual,
                    )?;
                }
                top += row * Knob::list(l).len() as f32 + 4.;
                self.button(
                    rect(20., top, 286., 30.),
                    "この段の設定をすべて自動に戻す",
                    Action::Grass(ResetLod(None)),
                    false,
                )?;
                if let crate::studio::Preview::Grass(source) = e.shown().as_ref()
                    && let Some(levels) = &source.levels
                {
                    let tri = levels.layers[l].triangles();
                    let base = levels.layers[0].triangles().max(1);
                    self.label(
                        rect(20., top + 39., 286., 26.),
                        &format!(
                            "LOD {l}    {tri} 三角形   /   {:.4} %",
                            100. * tri as f32 / base as f32
                        ),
                        14.,
                        GREEN,
                        false,
                    )?;
                    if l >= 3 {
                        let label = if l == 5 {
                            format!(
                                "地表被覆 {:.1}%    白穂 {:.2}%",
                                levels.projected.coverage * 100.,
                                levels.projected.white * 100.
                            )
                        } else {
                            format!("葉・穂・穂軸  {} 本", tri / (2 * (6 - l)))
                        };
                        self.label(rect(20., top + 66., 286., 24.), &label, 13., LIGHT, false)?;
                    }
                }
                self.label(
                    rect(20., h - 42., 286., 30.),
                    "P で A に記録    Space で比較",
                    13.,
                    MUTED,
                    false,
                )?;
                return Ok(());
            }
            _ => {
                for (i, line) in [
                    "A に記録して編集し、Space で比較",
                    "更新案は保存で採用、Ctrl+Z で取消",
                ]
                .into_iter()
                .enumerate()
                {
                    self.label(
                        rect(20., top + 30. * i as f32, 290., 25.),
                        line,
                        14.,
                        LIGHT,
                        false,
                    )?;
                }
                if g.single().is_none() {
                    for (i, name) in ["ノシバ", tall].into_iter().enumerate() {
                        let p = &g.plants[i];
                        self.button(
                            rect(20., top + 90. + 56. * i as f32, 285., 40.),
                            &format!("{name}  v{}   最新の単株と比較", p.revision),
                            Action::Grass(Update(i)),
                            false,
                        )?;
                    }
                }
                return Ok(());
            }
        };
        let row = ((h - top - 12.) / fields.len() as f32).min(69.);
        for (i, &f) in fields.iter().enumerate() {
            self.slider(
                e,
                Field::Grass(f, species, g.season().is_some()),
                top + i as f32 * row,
            )?;
        }
        Ok(())
    }
}
