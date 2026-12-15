use super::*;
use crate::desktop::editor::Editor;

impl Hud {
    pub(super) fn survey(&mut self, v: ImageView, g: &Game, e: &Editor) {
        if e.active {
            self.rect(30., 28., 365., 148., INK);
            self.rect(30., 28., 4., 148., JADE);
            self.text(
                v,
                49.,
                42.,
                18.,
                if e.sculpting {
                    "地形造形    /    TERRAIN"
                } else {
                    "谷の配置編集    /    FIELD EDIT"
                },
            );
            let title = if e.sculpting {
                match e.brush {
                    Brush::Raise => "隆起",
                    Brush::Lower => "掘削",
                    Brush::Flatten => "均す",
                    Brush::Smooth => "平滑",
                    Brush::Restore => "復元",
                }
            } else {
                match e.cursor.prop {
                    Prop::Tree => "樹木",
                    Prop::Fir => "針葉樹",
                    Prop::Boulder => "岩石",
                    Prop::Bush => "低木",
                    Prop::Fern => "シダ",
                }
            };
            self.text(v, 48., 72., 31., title);
            self.text(v, 132., 82., 17., &e.selection);
            self.text(v, 49., 118., 18., &e.coordinates);
            self.text(
                v,
                49.,
                147.,
                16.,
                if e.dirty {
                    "未保存の変更あり"
                } else {
                    "保存データと一致"
                },
            );
            self.rect(30., 558., 672., 126., INK);
            self.text(v, 48., 572., 20., e.status);
            self.text(
                v,
                48.,
                604.,
                18.,
                if e.sculpting {
                    "WASD 移動   Shift 高速   C 種類   Q 強さ   R 半径   Space 造形   X 復元"
                } else {
                    "WASD 移動   Shift 高速   C 種類   Q 回転   R 大きさ   Space 配置   X 削除"
                },
            );
            self.text(
                v,
                48.,
                639.,
                18.,
                "T 地形 / 配置   Z 戻す   Y やり直す   P 保存   L 読込   M プレイ   V 区画",
            );
        }
        if !e.debug {
            return;
        }
        let x = self.width - 256.;
        self.rect(x, 28., 226., 326., INK);
        self.text(v, x + 18., 43., 19., "区画    /    100 m");
        for i in 0..25 {
            let r = cell(i);
            let u = x + 18. + r.x as f32 * 38.;
            let w = 76. + r.z as f32 * 38.;
            let active = g.world.active(r);
            self.rect(
                u,
                w,
                35.,
                35.,
                if active {
                    [0.04, 0.27, 0.27, 1.]
                } else {
                    [0.07, 0.10, 0.14, 1.]
                },
            );
            if e.ready[i] {
                self.rect(u + 3., w + 29., 29., 3., JADE);
            }
        }
        let mut point = |p: sashiko::math::Vec3, r: f32, color| {
            self.rect(
                x + 18. + (p.x() + 250.) * 0.38 - r,
                76. + (p.z() + 250.) * 0.38 - r,
                r * 2.,
                r * 2.,
                color,
            );
        };
        for item in g.world.layout().items() {
            point(item.position(), 2., [1.; 4]);
        }
        point(g.player, 4., GOLD);
        if e.active {
            point(e.cursor.position(), 4., [1.; 4]);
        }
        self.text(v, x + 16., 276., 16., "色面  物理     下線  描画");
        self.text(v, x + 16., 301., 16., &e.stream);
        self.text(
            v,
            x + 16.,
            326.,
            16.,
            if e.active {
                "白  編集点     橙  旅人"
            } else {
                "M 編集へ    V 表示切替"
            },
        );
    }
}
