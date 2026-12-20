use super::{Action, DARK, Editor, GREEN, LIGHT, MUTED, Panel, Result, WIDTH, rect};
use crate::desktop::{
    fields::Field,
    meadow::{CLIMATE, Command},
};
use sashiko_vegetation_cook::grass::{Control::*, GrassDesign};
impl Panel {
    pub(super) fn grass_tools(&mut self, e: &Editor) -> Result<()> {
        let x = self.size[0] - 415.;
        self.fill(rect(x, 79., 397., 42.), DARK, 9.);
        for (i, text) in ["接写", "40 cm", "立ち", "俯瞰", "全景 F"]
            .into_iter()
            .enumerate()
        {
            self.button(
                rect(x + 5. + i as f32 * 78., 84., 75., 32.),
                text,
                if i == 4 {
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
            ("土の試験区", Action::Grass(Command::Ground), e.meadow.soil),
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
        Ok(())
    }
    pub(super) fn grass_panel(&mut self, e: &Editor, g: &GrassDesign) -> Result<()> {
        use Command::*;
        let v = &e.meadow;
        let h = self.size[1];
        self.label(rect(20., 68., 100., 30.), "草地", 17., GREEN, false)?;
        self.button(
            rect(165., 69., 140., 29.),
            "樹木・草花",
            Action::Herb(sashiko_vegetation_cook::herb::HerbKind::Grass),
            false,
        )?;
        for (i, name) in ["ノシバ", "チガヤ", "低草地", "群生", "混生", "路肩", "白穂"]
            .into_iter()
            .enumerate()
        {
            let (x, y, w) = if i < 2 {
                (20. + i as f32 * 145., 106., 141.)
            } else {
                (20. + (i - 2) as f32 * 58., 141., 54.)
            };
            self.button(
                rect(x, y, w, 30.),
                name,
                Action::Grass(Preset(i)),
                g.single() == Some(i),
            )?;
        }
        self.label(rect(20., 177., 60., 28.), "シード", 14., MUTED, false)?;
        self.number(e, rect(80., 177., 168., 28.), None)?;
        self.button(rect(255., 177., 51., 28.), "+ 1", Action::Next, false)?;
        for (i, name) in ["形態", "生育", "材質", "群落", "環境", "比較"]
            .into_iter()
            .enumerate()
        {
            self.button(
                rect(20. + 48. * i as f32, 215., 45., 32.),
                name,
                Action::Grass(Tab(i)),
                v.tab == i,
            )?;
        }
        let species = g.single().unwrap_or(v.species);
        let mut top = 263.;
        if v.tab < 3 && g.single().is_none() {
            for (i, name) in ["ノシバ", "チガヤ"].into_iter().enumerate() {
                self.button(
                    rect(20. + i as f32 * 145., top, 141., 31.),
                    name,
                    Action::Grass(Species(i)),
                    species == i,
                )?;
            }
            top += 44.;
        }
        let fields: &[_] = match v.tab {
            0 if species == 0 => &[
                Length, Width, Arch, Twist, Fold, Stiffness, Nodes, Internode,
            ],
            0 => &[Length, Width, Arch, Twist, Fold, Stiffness],
            1 if species == 0 => &[Maturity, Straw, Injury],
            1 => {
                self.button(
                    rect(20., top, 286., 34.),
                    "白い穂",
                    Action::Grass(Blossom),
                    g.plants[1].bloom > 0.,
                )?;
                top += 46.;
                &[Maturity, Straw, Injury, Bloom, Plume, Silk]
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
                &[Pigment, Veins, Transmission, Roughness]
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
                    for (i, name) in ["ノシバ", "チガヤ"].into_iter().enumerate() {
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
            self.slider(e, Field::Grass(f, species), top + i as f32 * row)?;
        }
        Ok(())
    }
}
