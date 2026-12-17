use super::*;
use sashiko_ui::style::{Palette, Scheme};

impl Desk {
    pub(super) fn dialog(&mut self, modal: Modal) {
        let ui = &mut self.ui;
        ui.modal();
        let [w, h] = ui.size;
        let p = ui.theme.colors;
        ui.fill(R(0., 0., w, h), opacity(rgb(0x050913), 0.60));
        let (title, height, confirm) = match modal {
            Modal::Sections => ("地形の断面", 516., None),
            Modal::Settings => ("外観とレイアウト", 350., None),
            Modal::Cases => ("レビュー案件", 484., None),
            Modal::Placement => ("手動配置を選択", 484., None),
            Modal::Generated => ("生成物を選択", 484., None),
            Modal::Layers => ("表示レイヤー", 484., None),
            Modal::New => ("新しいレビュー", 244., Some("案件を作成")),
            Modal::Rework => ("再修正の依頼", 306., Some("再修正を依頼")),
            Modal::Help => ("ワールドレビューの操作", 456., None),
            Modal::Replace => ("提案のある指示を変更", 272., Some("更新する")),
            Modal::Discard => ("下書きを破棄", 226., Some("破棄する")),
            Modal::Conflict => ("編集中の指示が更新されました", 280., Some("外部版に戻す")),
            Modal::Confirm => ("採用分の一括確定", 434., Some("一括確定する")),
            Modal::Details => ("指示と修正案", 480., None),
            Modal::Error => ("操作を完了できませんでした", 350., None),
        };
        let width = if modal == Modal::Sections {
            (w - 48.).clamp(548., 740.)
        } else {
            548.
        };
        let x = (w - width) / 2.;
        let y = (h - height) / 2.;
        let r = R(x, y, width, height);
        let radius = ui.theme.radius * 1.5;
        ui.panel(r, p.panel, radius);
        ui.border(r, p.line, radius, 1.);
        left(
            ui,
            R(x + 26., y + 10., width - 94., 54.),
            title,
            18.,
            p.text,
        );
        ui.fill(R(x + 24., y + 68., width - 48., 1.), p.line);
        let (x, y, w, b) = (x + 26., y + 83., width - 52., r.max[1] - 58.);
        let mut close_x = x + w - 100.;
        if let Some(label) = confirm {
            let enable = !matches!(modal, Modal::New | Modal::Rework)
                || !self.dialog_editor.text().trim().is_empty();
            button(
                ui,
                R(x + w - 137., b, 137., 36.),
                A::Confirm,
                if modal == Modal::Discard {
                    Role::Danger
                } else {
                    Role::Primary
                },
                label,
                enable,
            );
            close_x -= 147.;
        }
        button(
            ui,
            R(close_x, b, 100., 36.),
            A::Close,
            Role::Button,
            if confirm.is_some() {
                "キャンセル"
            } else {
                "閉じる"
            },
            true,
        );
        let mut message = String::new();
        match modal {
            Modal::Sections => {
                if let Some(chart) = &self.sections {
                    sections::draw(ui, chart, x, y, w);
                }
            }
            Modal::Settings => {
                left(ui, R(x, y, w, 28.), "カラーテーマ", 14., p.text);
                for (idx, (s, label)) in [
                    (Scheme::Dark, "グラファイト"),
                    (Scheme::Light, "ライト"),
                    (Scheme::Indigo, "インディゴ"),
                ]
                .into_iter()
                .enumerate()
                {
                    let colors = Palette::from_scheme(s);
                    let width = (w - 20.) / 3.;
                    let x = x + (width + 10.) * idx as f32;
                    let r = R(x, y + 36., width, 86.);
                    let c = ui.control(
                        r,
                        Button::new(A::Theme(idx as u8), Role::Button)
                            .selected(self.local.prefs.scheme() == s),
                    );
                    let tile = R(x + 8., y + 44., width - 16., 41.);
                    ui.panel(tile, colors.panel, 4.);
                    ui.panel(R(x + 14., y + 50., 24., 29.), colors.raised, 2.);
                    ui.panel(R(x + 44., y + 51., 51., 5.), colors.text, 2.);
                    ui.panel(R(x + 44., y + 62., 35., 4.), colors.muted, 2.);
                    ui.panel(R(x + width - 44., y + 65., 29., 13.), colors.accent, 3.);
                    center(ui, R(x, y + 85., width, 33.), label, 13., c);
                }
                left(ui, R(x, y + 136., 210., 36.), "部品スタイル", 14., p.text);
                button(
                    ui,
                    R(x + w - 223., y + 136., 223., 36.),
                    A::Shape,
                    Role::Button,
                    if self.local.prefs.square {
                        "直角・枠線あり  →  角丸"
                    } else {
                        "角丸  →  直角・枠線あり"
                    },
                    true,
                );
                button(
                    ui,
                    R(x, b, 144., 36.),
                    A::Reset,
                    Role::Ghost,
                    "初期設定に戻す",
                    true,
                );
            }
            Modal::Cases | Modal::Placement | Modal::Generated | Modal::Layers => {
                let cases = modal == Modal::Cases;
                let count = if cases {
                    self.cases.len()
                } else if modal == Modal::Layers {
                    self.survey.as_ref().map_or(0, |s| s.layers.len())
                } else {
                    self.choices.len()
                };
                let start = self.dialog_page * 7;
                for n in start..count.min(start + 7) {
                    let y = y + (n - start) as f32 * 42.;
                    if cases {
                        let case = &self.cases[n].data;
                        let fg = ui.control(
                            R(x, y, w, 38.),
                            Button::new(A::Case(n), Role::Row)
                                .selected(case.id == self.review.data.id),
                        );
                        left(ui, R(x + 11., y, w - 192., 38.), &case.title, 14., fg);
                        let status = if case.published.is_some() {
                            "確定済み"
                        } else {
                            "編集中"
                        };
                        right(
                            ui,
                            R(x + w - 182., y, 170., 38.),
                            &format!(
                                "{} 件  ·  r{}  ·  {status}",
                                case.instructions.len(),
                                case.revision
                            ),
                            12.,
                            p.muted,
                        );
                    } else if modal == Modal::Layers {
                        if let Some(s) = &self.survey {
                            let layer = &s.layers[n];
                            let fg = ui.control(
                                R(x, y, w, 38.),
                                Button::new(A::Layer(layer.kind), Role::Row)
                                    .selected(layer.kind == self.pose.layer),
                            );
                            let room = if layer.range.is_some() {
                                w - 235.
                            } else {
                                w - 22.
                            };
                            left(ui, R(x + 11., y, room, 38.), &layer.caption, 14., fg);
                            if let Some(range) = &layer.range {
                                right(ui, R(x + w - 208., y, 192., 38.), range, 12., p.muted);
                            }
                        }
                    } else {
                        let id = &self.choices[n];
                        let selected = self.draft.note.placement.as_ref() == Some(id);
                        let fg = ui.control(
                            R(x, y, w, 38.),
                            Button::new(A::Placement(n), Role::Row).selected(selected),
                        );
                        let generated = modal == Modal::Generated;
                        let label = if generated {
                            self.frame
                                .as_ref()
                                .and_then(|f| f.info.generated.iter().find(|g| g.id == *id))
                                .map(|g| {
                                    format!(
                                        "{}   {}   ({:.1}, {:.1})",
                                        g.rule, id, g.xz[0], g.xz[1]
                                    )
                                })
                        } else {
                            None
                        };
                        left(
                            ui,
                            R(x + 11., y, w - 90., 38.),
                            label.as_deref().unwrap_or(id),
                            14.,
                            fg,
                        );
                        if self.target.as_ref().is_some_and(|t| {
                            if generated {
                                t.generated_candidates.contains(id)
                            } else {
                                t.manual_candidates.contains(id)
                            }
                        }) {
                            right(ui, R(x + w - 78., y, 66., 38.), "候補", 12., p.accent);
                        }
                    }
                }
                if cases {
                    button(
                        ui,
                        R(x, b, 142., 36.),
                        A::NewCase,
                        Role::Primary,
                        "＋ 新しい案件",
                        true,
                    );
                }
                arrow(
                    ui,
                    R(x + w * 0.5 - 68., b, 33., 36.),
                    A::Previous,
                    false,
                    false,
                    start != 0,
                );
                center(
                    ui,
                    R(x + w * 0.5 - 35., b, 70., 36.),
                    &format!("{} / {}", self.dialog_page + 1, count.div_ceil(7)),
                    12.,
                    p.muted,
                );
                arrow(
                    ui,
                    R(x + w * 0.5 + 35., b, 33., 36.),
                    A::Next,
                    false,
                    true,
                    start + 7 < count,
                );
            }
            Modal::Help => {
                for (i, (key, label)) in [
                    ("右ドラッグ  /  ホイール", "3D で見回す・画角を変更"),
                    ("W A S D  /  Q E  /  Shift", "前後左右・上下移動・加速"),
                    ("T  /  Home  /  Space", "地形のみ・視点を戻す・撮影"),
                    ("俯瞰  /  地点を 3D で", "地図で指定した場所を 3D で開く"),
                    (
                        "左クリック・ドラッグ",
                        "基準の 3D を撮影し、静止画に注釈を追加",
                    ),
                    (
                        "ホイール  /  中ドラッグ",
                        "静止画を拡大・縮小、表示範囲を移動",
                    ),
                    ("Ctrl + Z  /  Ctrl + Y", "注釈を戻す・やり直す"),
                    ("Ctrl + Enter", "指示を保存。入力中の下書きは手元のみ"),
                    ("Ctrl・Shift + クリック", "指示を複数選択してまとめて判断"),
                    ("Tab  /  Esc", "3D 比較で変更前後を切り替え・比較を終了"),
                ]
                .into_iter()
                .enumerate()
                {
                    let y = y + i as f32 * 33.;
                    left(ui, R(x, y, 182., 30.), key, 13., p.accent);
                    left(ui, R(x + 188., y, w - 188., 30.), label, 13., p.text);
                }
            }
            Modal::New | Modal::Rework => {
                let hint = if modal == Modal::New {
                    "案件名を入力"
                } else {
                    "修正してほしい点を入力"
                };
                self.field(R(x, y, w, b - y - 21.), true, hint);
                return;
            }
            Modal::Discard => {
                message = "この下書きを破棄して、最後に保存した内容に戻します。".into()
            }
            Modal::Conflict | Modal::Replace => {
                message = if modal == Modal::Conflict {
                    "保存済みの内容と下書きが異なります。外部版に戻すと下書きを破棄します。別の指示として保存すれば両方を残せます。"
                } else {
                    "この指示を更新すると、現在の修正案と判断が取り消されます。両方を残すには別の指示として保存してください。"
                }.into();
                let ready = self.review.data.published.is_none()
                    && self.target.is_some()
                    && !self.editor.text().trim().is_empty();
                button(
                    ui,
                    R(x, b, 180., 36.),
                    A::SaveCopy,
                    Role::Button,
                    "別の指示として保存",
                    ready,
                );
            }
            Modal::Confirm => {
                if let Some(v) = &self.review.data.preview {
                    message = format!(
                        "採用した {} 件の変更を制作データに書き込みます。\nクック済みのワールドは次回起動時に反映されます。\n\n対象の指示　{}{}\n\n変更する原本  ·  {} ファイル\n{}",
                        v.instructions.len(),
                        v.instructions.join(", "),
                        v.impact
                            .as_ref()
                            .map_or_else(String::new, |v| format!("\n\n{}", impact_summary(v))),
                        v.changed.len(),
                        v.changed.join("\n")
                    );
                    if let Some(earth) = &v.earthworks {
                        message.push_str(&earthworks_summary(earth));
                    }
                    if self.dirty || self.local.has_edits() {
                        message.push_str("\n\n保存していない下書きは確定に含まれません。");
                    }
                }
            }
            Modal::Details => {
                if let Some(item) = self
                    .draft
                    .edit
                    .as_ref()
                    .and_then(|k| self.review.data.instructions.get(k))
                {
                    let proposal = item.proposal.as_ref().map_or_else(
                        || "提案待ち".into(),
                        |a| {
                            format!(
                                "{}\n{}\n{} 操作    前提  {}",
                                a.summary,
                                a.reason,
                                a.operations.len(),
                                if a.requires.is_empty() {
                                    "なし".into()
                                } else {
                                    a.requires.join(", ")
                                }
                            )
                        },
                    );
                    message = format!(
                        "{}  ·  {}\n{}\n\n修正案\n{}\n\n{}",
                        item.note.frame,
                        decision(ui, item.decision).0,
                        item.note.text,
                        proposal,
                        item.feedback
                    );
                    if let Ok(v) = self.review.chosen(self.scope) {
                        let scope = if self.scope == crate::Scope::Preview {
                            "採用分のみ"
                        } else {
                            "採用＋保留"
                        };
                        message.push_str(&format!("\n\n{scope}の全体"));
                        if let Some(impact) = &v.impact {
                            message.push('\n');
                            message.push_str(&impact_summary(impact));
                        }
                        if let Some(earth) = &v.earthworks {
                            message.push_str(&earthworks_summary(earth));
                        }
                    }
                }
            }
            Modal::Error => message.clone_from(&self.error),
        }
        if !message.is_empty()
            && let Some(text) = ui.text_layout(&message, 14., Some(w))
        {
            let clip = R(x, y, w, b - y - 18.);
            self.dialog_scroll.resize(clip.size()[1], text.size()[1]);
            ui.text([x, y - self.dialog_scroll.offset()], clip, text, p.text);
            if let Some(thumb) = self
                .dialog_scroll
                .thumb(R(x + w + 7., y, 4., clip.size()[1]))
            {
                ui.panel(thumb, p.subtle, 2.);
            }
        }
    }
}

fn earthworks_summary(value: &crate::survey::Earthworks) -> String {
    use std::fmt::Write;
    if value.cells.is_empty() && value.routes.is_empty() {
        return String::new();
    }
    let mut msg = format!(
        "\n\n地形  {} 区画    切土 {:.1} m³    盛土 {:.1} m³",
        value.cells.len(),
        value.cut_m3,
        value.fill_m3
    );
    for r in &value.routes {
        let _ = write!(
            msg,
            "\n{}    {:.1} m    最大勾配 {:.1} %",
            r.id,
            r.length,
            r.max_grade * 100.
        );
        for note in &r.warnings {
            let _ = write!(msg, "\n  {note}");
        }
    }
    msg
}

fn impact_summary(value: &crate::Impact) -> String {
    use std::fmt::Write;
    let mut message = format!(
        "景観の差分　{} 区画　指定 {} 点　地表の変化 {} 点",
        value.cells.len(),
        value.edited_points,
        value.changed_samples
    );
    for (rule, c) in &value.by_rule {
        let _ = write!(
            message,
            "\n{rule}　追加 {}　除外 {}　移動 {}　変更 {}　固定 {}　解除 {}",
            c.added, c.removed, c.moved, c.modified, c.pinned, c.unpinned
        );
    }
    message
}
