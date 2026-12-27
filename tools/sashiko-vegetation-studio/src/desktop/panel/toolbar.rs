//! Application commands, view switches and read-only preview statistics.
use super::{Action, DARK, Editor, GOLD, GREEN, LIGHT, MUTED, PANEL, Panel, Result, WIDTH, rect};
use crate::desktop::{
    editor::{Lighting, Mode},
    geometry::EXPOSURE,
};
use crate::studio::Preview;

impl Panel {
    pub(super) fn toolbar(&mut self, e: &Editor) -> Result<()> {
        let [w, h] = self.size;
        self.fill(rect(0., 0., w, 60.), DARK, 0.);
        for (from, to) in [
            ([34., 47.], [34., 12.]),
            ([34., 37.], [19., 23.]),
            ([34., 31.], [48., 17.]),
            ([34., 24.], [26., 16.]),
            ([34., 43.], [48., 29.]),
        ] {
            self.line(from, to, 2.4, GREEN);
        }
        self.label(rect(66., 4., 235., 30.), "植生スタジオ", 19., LIGHT, false)?;
        self.label(
            rect(67., 31., 242., 20.),
            "S A S H I K O    /    V E G E T A T I O N",
            11.,
            GREEN,
            false,
        )?;
        for (i, (a, name)) in [
            (Action::Undo, "元に戻す"),
            (Action::Redo, "やり直す"),
            (Action::Pin, "A に記録"),
            (
                Action::Compare,
                if e.comparing {
                    "B に戻る"
                } else {
                    "A を表示"
                },
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                rect(
                    WIDTH + 16. + i as f32 * 92. + (i / 2) as f32 * 13.,
                    13.,
                    85.,
                    34.,
                ),
                name,
                a,
                a == Action::Compare && e.comparing,
            )?;
        }
        let shown = e.shown().as_ref();
        if matches!(shown, Preview::Pine(_)) {
            let compact = w < WIDTH + 893.;
            let width = if compact { 61. } else { 92. };
            let save = w - if compact { 297. } else { 391. };
            self.button(
                rect(save - width - 7., 13., width, 34.),
                "読込",
                Action::Load,
                false,
            )?;
            self.button(rect(save, 13., width, 34.), "保存", Action::Save, false)?;
            let export = save + width + 7.;
            let game = w - if compact { 136. } else { 151. };
            self.button(
                rect(export, 13., game - export - 7., 34.),
                if compact { "glTF" } else { "glTF 書き出し" },
                Action::Export,
                false,
            )?;
            self.button(
                rect(game, 13., w - game - 17., 34.),
                "ゲーム用出力",
                Action::CookPine,
                true,
            )?;
        } else {
            self.button(rect(w - 349., 13., 92., 34.), "読込", Action::Load, false)?;
            self.button(rect(w - 250., 13., 92., 34.), "保存", Action::Save, false)?;
            self.button(
                rect(w - 151., 13., 134., 34.),
                "glTF 書き出し",
                Action::Export,
                true,
            )?;
        }
        self.fill(rect(WIDTH + 18., 79., 372., 42.), DARK, 9.);
        let views: &[(Mode, &str)] = match shown {
            Preview::Pine(_) => &[(Mode::Tree, "全体"), (Mode::Bare, "枝幹")],
            Preview::Grass(_) => &[
                (Mode::Tree, "全体"),
                (Mode::Wire, "ワイヤ"),
                (Mode::Skeleton, "骨格"),
            ],
            Preview::Imported(t) if t.woodland.is_some() => &[
                (Mode::Tree, "全体"),
                (Mode::Bare, "枝幹"),
                (Mode::Wire, "ワイヤ"),
                (Mode::Normals, "法線"),
            ],
            Preview::Imported(_) => &[
                (Mode::Tree, "全体"),
                (Mode::Wire, "ワイヤ"),
                (Mode::Normals, "法線"),
            ],
            Preview::Tree(_) => &[
                (Mode::Tree, "全体"),
                (Mode::Bare, "枝幹"),
                (Mode::Skeleton, "骨格"),
                (Mode::Exposure, "受光量"),
                (Mode::Normals, "法線"),
            ],
            Preview::Herb(_) => &[
                (Mode::Tree, "全体"),
                (Mode::Wire, "ワイヤ"),
                (Mode::Skeleton, "骨格"),
                (Mode::Normals, "法線"),
                (Mode::Proxy, "影形状"),
            ],
        };
        for (i, (mode, name)) in views.iter().copied().enumerate() {
            if !mode.available(shown) {
                self.label(
                    rect(WIDTH + 23. + 73. * i as f32, 84., 69., 32.),
                    "影なし",
                    13.,
                    MUTED,
                    true,
                )?;
                continue;
            }
            self.button(
                rect(WIDTH + 23. + 73. * i as f32, 84., 69., 32.),
                name,
                Action::Mode(mode),
                e.mode == mode,
            )?;
        }
        let tree = shown.canopy().is_some();
        if let Preview::Pine(p) = shown {
            use crate::desktop::pine::Framing;
            self.button(
                rect(WIDTH + 170., 84., 88., 32.),
                "岩と土",
                Action::SiteVisible,
                e.site_visible,
            )?;
            self.button(
                rect(WIDTH + 263., 84., 121., 32.),
                "風揺れ  W",
                Action::Wind,
                e.wind,
            )?;
            self.fill(rect(WIDTH + 18., 129., 194., 40.), DARK, 9.);
            self.button(
                rect(WIDTH + 23., 133., 89., 32.),
                "曇り  C",
                Action::Cloud,
                e.meadow.cloud,
            )?;
            self.button(
                rect(WIDTH + 117., 133., 89., 32.),
                "濡れ  R",
                Action::Wet,
                e.meadow.values[0] > 0.,
            )?;
            let step = ((w - WIDTH - 426.) / 7.).min(66.);
            if e.orbit.framing.is_bark() {
                let x = WIDTH + 220.;
                self.fill(rect(x, 129., 255., 40.), DARK, 9.);
                for (i, (f, label)) in Framing::PATCH
                    .into_iter()
                    .zip(["正面  8", "48°  9", "72°  0"])
                    .enumerate()
                {
                    self.button(
                        rect(x + 5. + 83. * i as f32, 133., 79., 32.),
                        label,
                        Action::Frame(f),
                        e.orbit.fixed_patch && e.orbit.framing == f,
                    )?;
                }
            }
            let left = w - 25. - step * 7.;
            self.fill(rect(left, 79., step * 7. + 7., 42.), DARK, 9.);
            for (i, (f, label)) in Framing::ALL.into_iter().zip(Framing::LABELS).enumerate() {
                if f == Framing::Cone && p.model.cone.is_none() {
                    continue;
                }
                self.button(
                    rect(left + 5. + step * i as f32, 84., step - 3., 32.),
                    label,
                    Action::Frame(f),
                    e.orbit.framing == f,
                )?;
            }
        } else if matches!(shown, Preview::Grass(_)) {
            self.grass_tools(e)?;
        } else {
            let (left, width, labels): (_, _, &[&str]) = if tree {
                (
                    if shown.tree().is_some_and(|t| t.maps.woodland) {
                        w - 474.
                    } else {
                        w - 423.
                    },
                    51.,
                    if shown.tree().is_some_and(|t| t.maps.woodland) {
                        &["LOD 0", "LOD 1", "LOD 2", "LOD 3", "LOD 4", "自動", "原本"]
                    } else if shown.lobes().is_some() {
                        &["LOD 0", "LOD 1", "LOD 2", "LOD 3", "LOD 4", "自動"]
                    } else {
                        &["LOD 0", "LOD 1", "LOD 2", "LOD 3", "遠景", "自動"]
                    },
                )
            } else {
                (w - 334., 72., &["LOD 0", "LOD 1", "LOD 2"])
            };
            self.fill(rect(left, 79., w - left - 18., 42.), DARK, 9.);
            for (i, label) in labels.iter().enumerate() {
                self.button(
                    rect(left + 5. + width * i as f32, 84., width - 3., 32.),
                    label,
                    Action::Lod(i),
                    e.display_lod() == i,
                )?;
            }
            self.button(
                rect(w - 111., 84., 88., 32.),
                "全景  F",
                Action::Reset,
                false,
            )?;
        }
        self.fill(rect(w - 334., 129., 316., 40.), DARK, 9.);
        for (i, (light, name)) in Lighting::ALL
            .into_iter()
            .zip(["標準", "順光", "側光", "逆光"])
            .enumerate()
        {
            self.button(
                rect(w - 329. + 77. * i as f32, 133., 74., 32.),
                name,
                Action::Light(light),
                e.lighting == light,
            )?;
        }
        if tree && e.mode == Mode::Tree {
            self.fill(rect(w - 423., 129., 85., 40.), DARK, 9.);
            self.button(
                rect(w - 419., 133., 77., 32.),
                "風揺れ",
                Action::Wind,
                e.wind,
            )?;
        }
        if let Preview::Herb(h) = shown {
            self.fill(rect(WIDTH + 18., 129., 372., 40.), DARK, 9.);
            self.button(
                rect(WIDTH + 23., 133., 95., 32.),
                "風揺れ",
                Action::Wind,
                e.wind,
            )?;
            let text = if h.asset.is_patch() {
                format!("群落   /   {} 株", h.asset.kind().clumps())
            } else {
                "単株".into()
            };
            self.label(rect(WIDTH + 123., 133., 256., 32.), &text, 14., GREEN, true)?;
        } else if let Preview::Tree(t) = shown
            && let crate::Document::Tree(design) = &t.design
            && matches!(e.mode, Mode::Tree | Mode::Normals)
        {
            self.fill(rect(WIDTH + 18., 129., 372., 40.), DARK, 9.);
            self.label(
                rect(WIDTH + 25., 133., 67., 32.),
                "葉の法線",
                13.,
                MUTED,
                true,
            )?;
            for (i, (n, label)) in sashiko_vegetation_cook::tree::LeafNormals::ALL
                .into_iter()
                .zip(["面", "枝", "樹冠", "混合"])
                .enumerate()
            {
                self.button(
                    rect(WIDTH + 96. + 73. * i as f32, 133., 69., 32.),
                    label,
                    Action::Transfer(n),
                    design.species.leaf_normals == n,
                )?;
            }
        }
        if e.mode == Mode::Exposure {
            self.fill(rect(WIDTH + 18., 131., 289., 31.), PANEL, 6.);
            for (i, (v, c)) in EXPOSURE.into_iter().enumerate() {
                self.fill(rect(WIDTH + 30. + 69. * i as f32, 142., 10., 10.), c, 5.);
                self.label(
                    rect(WIDTH + 46. + 69. * i as f32, 133., 48., 27.),
                    v,
                    12.,
                    LIGHT,
                    false,
                )?;
            }
        }
        let lod = e.display_lod();
        let (title, stats) = match shown {
            Preview::Pine(p) => (
                format!("アカマツ原木   {:.2} m", p.model.height()),
                format!(
                    "針葉 {} 本   /   {} 三角形",
                    p.model.counts.pairs * 2,
                    p.model.triangles()
                ),
            ),
            Preview::Grass(g) => (
                format!(
                    "{}   {:.3} m",
                    e.meadow.key.as_deref().unwrap_or(g.design.name()),
                    g.mesh.height
                ),
                format!(
                    "{} 株    /    {} 三角形",
                    g.mesh.count.iter().sum::<usize>(),
                    g.mesh.triangles
                ),
            ),
            Preview::Imported(t) => {
                let n: usize = t
                    .model
                    .parts
                    .iter()
                    .map(|part| part.levels[lod.min(2)].indices.len() / 3)
                    .sum();
                (
                    format!("取り込み木    {:.2} m", shown.height()),
                    format!("{} パーツ    /    {} 三角形", t.model.parts.len(), n),
                )
            }
            Preview::Tree(t) => {
                let stats = &t.asset.lods[lod.min(2)];
                let n = match e.mode {
                    Mode::Tree | Mode::Normals | Mode::Wire => stats.triangles(),
                    Mode::Bare => stats.wood.indices.len() / 3,
                    _ => t.tree.segments().len() * 8,
                };
                (
                    match &t.design {
                        crate::Document::Tree(d) => format!(
                            "{}    {} 年    {:.2} m",
                            d.species.name, d.growth.age, t.asset.height
                        ),
                        _ => format!("{}    {:.2} m", t.design.name(), t.asset.height),
                    },
                    match t.tree.specimen() {
                        Some(s) if lod == 6 => format!(
                            "原本 {} 枚 / {} 三角形",
                            s.leaves,
                            s.triangles() + t.asset.lods[0].wood.indices.len() / 3
                        ),
                        Some(_) => format!("LOD {lod}    /    {n} 三角形"),
                        None => format!("{} 節    /    {} 三角形", t.tree.segments().len(), n),
                    },
                )
            }
            Preview::Herb(h) => {
                let a = &h.asset;
                let shadow = a.shadow.as_ref().map_or(0, |m| m.indices.len() / 3);
                (
                    format!("{}    {:.2} m", a.kind().name(), a.height),
                    format!(
                        "{} 三角形    /    影 {} 三角形",
                        a.lods[lod.min(2)].indices.len() / 3,
                        shadow
                    ),
                )
            }
        };
        let stats = match (lod, shown.canopy()) {
            (3 | 4, Some(_)) if let Some(shapes) = shown.lobes() => {
                format!(
                    "LOD {lod}    /    {} 三角形",
                    shapes[lod - 3].indices.len() / 3
                )
            }
            (5, Some(_)) if shown.lobes().is_some() => "自動    /    里山    LOD 0–4".into(),
            (3, Some(c)) => format!("LOD 3    /    {} 三角形", c.relief.indices.len() / 3),
            (4, Some(_)) => "Impostor    /    9 方向".into(),
            (5, Some(_)) => "自動    /    投影誤差 2 px".into(),
            _ => stats,
        };
        self.fill(rect(WIDTH, h - 76., w - WIDTH, 76.), DARK, 0.);
        let x = WIDTH + 19.;
        self.fill(
            rect(x, h - 56., 34., 34.),
            if e.comparing { GOLD } else { GREEN },
            6.,
        );
        self.label(
            rect(x, h - 56., 34., 34.),
            if e.comparing { "A" } else { "B" },
            18.,
            DARK,
            true,
        )?;
        self.label(rect(x + 49., h - 66., 238., 26.), &title, 16., LIGHT, false)?;
        self.label(rect(x + 49., h - 39., 256., 27.), &stats, 13., MUTED, false)?;
        let status = if e.studio.busy {
            "生成中…"
        } else if e.status.is_empty() {
            if e.in_field() {
                "WASD  移動   Q / E  高さ   Shift  加速   左ドラッグ  視線"
            } else {
                "左ドラッグ  回転     右ドラッグ  移動     ホイール  拡大・縮小"
            }
        } else {
            &e.status
        };
        self.label(
            rect(x + 292., h - 66., w - x - 306., 26.),
            status,
            14.,
            if status.starts_with('!') { GOLD } else { LIGHT },
            false,
        )?;
        self.label(
            rect(x + 292., h - 38., w - x - 306., 26.),
            "Space  A / B 切替      N  次のシード      L  照明切替      JSON / .tree をドロップ",
            13.,
            MUTED,
            false,
        )
    }
}
