# Sashiko UI の設計と制作ツールへの適用

HUD、メニュー、インベントリ、設定画面は、Rust の型付き Builder でゲーム状態から宣言する。UI ランタイムはノードを保持し、入力を型付きの Action としてゲームへ返す。本書は実装と受入の基準を定める。制作ツールでは同じ入力と描画の仕組みを使い、長い文章、画像の比較、繰り返し使うパネルの配置を扱う。

## クレートの依存方向と呼び出し元

Cargo の依存方向は `sashiko-ui ← sashiko-ui-renderer → sashiko-renderer-pbr` とする。矢印の先が依存先である。

| クレート | 所有する契約と役割 |
|---|---|
| `sashiko-ui` | Widget、Tree、入力、レイアウトを実装し、論理座標の Display List と画像・グリフの論理識別子を定義する。Taffy は内部依存とする。画面部品は GPU なしで記述・テストできる。 |
| `sashiko-ui-renderer` | Display List の識別子を画像やアトラスに解決し、頂点を準備する。既存の `sashiko-renderer-pbr` の公開 API を使い、指定された画像に描く UI パスを構築する。 |
| `sashiko-renderer-pbr` | Graph、描画資源、パスの実行と完了を管理する。GUI クレートへの依存は持たない。 |

実行時はエンジンのフレーム処理が両者を接続する。UI ランタイムから確定済み Display List を受け取り、描画先と一緒にアダプターへ渡し、組み立てた Graph を Renderer で実行する。

小さな画素単位の表示には、`rendering` で利用できる [`sashiko::ui`](../../crates/sashiko/src/ui.rs) がある。ゲームが予約した Canvas のレイヤー列に矩形、メーター、ビットマップ文字を出力し、一次元メニューのフォーカスを扱う。`live-inspector` を選ぶと [`ui::debug`](../../crates/sashiko/src/ui/debug.rs) が同じ列の残り容量に診断図形を加える。この経路にレイアウトやフォント整形の依存を持ち込まず、永続ノードや日本語の整形が必要な作品が上記の GUI クレートを組み合わせる。

### 要素の配置と描画

画面は親インデックスと兄弟内 Key を持つ `Element<Action>` 列を `Screen::update` に渡す。[`Screen::input`](../../crates/sashiko-ui/src/widgets/input.rs) で入力を一件ずつ適用し、[`Screen::paint`](../../crates/sashiko-ui/src/widgets/paint.rs) の命令を `UiRenderer::record` で指定画像へ記録する。画像と NineSlice はゲームが登録した画像 ID を使う。NineSlice の九つの領域は行優先で指定し、表示幅が左右の縁の合計より小さい場合は縁を比例縮小する。

`Element::style` には共有できる [`Arc<LayoutStyle>`](../../crates/sashiko-ui/src/widgets/layout.rs) を指定する。既定はパネルの軸に沿う Flexbox で、要素自身の寸法を使う。`grid` に行・列の長さや残り幅の配分を指定すると、子を宣言順に並べる。`Length::Percent(0.5)` は親の対応する長さの半分を表す。`aspect_ratio` は幅を高さで割った値である。`margin`・`padding`・絶対配置の `inset` は左、上、右、下の順で、`gap` は横、縦の順である。原点を指定する `Element::placed` は `inset` より優先する。レイアウトの機能はこの公開型に用途を絞って追加し、Taffy への変換を `widgets/layout.rs` に集める。

<a id="canvas-scaler"></a>

### 解像度に合わせてキャンバスを広げる

[`CanvasScaler`](../../crates/sashiko-ui/src/canvas.rs) は、[Godot の Expand](https://docs.godotengine.org/en/stable/tutorials/rendering/multiple_resolutions.html#stretch-aspect) と同じように縦横比を保って画面を使い切る。
既定の基準サイズは 1920×1080。2560×1080 では横に 640、1600×1200 では縦に 360 の論理領域が増える。
右下に固定するボタンは、毎回解決した論理サイズの右下から位置を決める。

```rust
use sashiko_ui::{
    Rect,
    canvas::{CanvasScaler, DpiAxis, DpiCurve},
    widgets::{Axis, Element, Input, Screen},
};

let scaler = CanvasScaler {
    dpi_curve: Some(DpiCurve::new(DpiAxis::ShortestSide, &[(720, 1.2), (1080, 1.)]).unwrap()),
    ..CanvasScaler::default()
};
let canvas = scaler.resolve([1280, 720]).unwrap();
let size @ [w, h] = canvas.logical_size();
let mut screen = Screen::with_capacity(2, 2);
let elements = [
    Element::panel(0, None, size, Axis::Column, [0.; 4]),
    Element::button(1, 0, [120., 48.], "heal", true)
        .placed(Rect::xywh(w - 140., h - 68., 120., 48.)),
];
screen.update(&elements, size).unwrap();
let pointer = [1216., 685.];
screen.input(canvas.input(Input::Press(pointer)));
assert_eq!(screen.input(canvas.input(Input::Release(pointer))).action, Some("heal"));
```

倍率は `min(物理幅 / 基準幅, 物理高さ / 基準高さ) × カーブの補正値 × ui_scale`。
カーブ省略時の補正値と `ui_scale` の既定値は 1。上の例では 720 px の短辺に対して 1.2 倍補正し、
倍率は約 0.8、論理領域は約 1600×900 になる。補正値やユーザー倍率を上げると一度に表示できる論理領域は狭くなる。
物理ピクセルで指定するため、OS の表示倍率は自動で掛けない。

カーブの入力軸は [Unreal Engine の DPI Scale Rule](https://dev.epicgames.com/documentation/en-us/unreal-engine/dpi-scaling-in-unreal-engine) に合わせ、
短辺・長辺・幅・高さから選ぶ。`DpiCurve::new` は画素数が昇順で重複がなく、補正値が有限の正数である
1 点以上のキーを借用する。キーの間は線形補間し、範囲外では端の補正値を使う。

- 画面サイズや設定を変えたら `resolve` を呼ぶ。最小化で幅や高さが 0 のときや設定が不正なときは `None` が返る。
  分割画面では `resolve_in(物理原点, 物理サイズ)` でプレイヤーごとに解決する。
- レイアウトには `canvas.logical_size()`、描画には `Target::from_canvas(image, canvas, load)` を使う。
  全画面の制作ツールでは `Studio::begin` と `Surface::logical_size` に同じ論理サイズを渡す。
- `local_at` は右端と下端を含まない位置判定に使う。キャプチャ中は領域外でも `canvas.input` が座標を変換する。
  IME の候補位置は `to_physical` で戻す。固定寸法のパネルには `region` を使うと、描画と入力が同じ整数画素の境界を使う。

[HUD の例](../../crates/sashiko-ui-renderer/examples/gui_hud_terminal/model.rs)では 320×180 を基準に、
短辺 180 px で等倍、720×405 の画面で 2 倍になるように設定した。ウィンドウ表示でテキスト編集中を除き、
`-` と `=` で HUD のユーザー倍率を 50～200% の範囲で変更できる。3D 端末の投影は変わらない。
[入力と描画の検証](../verification/gameplay.md#canvas-scaler)

<a id="indicators"></a>

### 残量と進捗の表示

[`Gauge`・`ProgressBar`・`Spinner`](../../crates/sashiko-ui/src/widgets/indicators.rs) は表示専用で、
ポインター入力やフォーカスを受け取らない。ボタンの上にも重ねられる。

| 表示したいもの | 作り方 | 予約する描画命令 |
|---|---|---:|
| HP や燃料などの現在量 | `Gauge::new(現在値, 上限)`。下限の `min` は既定で 0 | 2 |
| 全体のうち完了した割合 | `ProgressBar::new(完了率)`。0.6 は 60% | 2 |
| 処理が続いていること | `Spinner::new(経過時間)`。上から時計回りに 1 秒で 1 周 | `Spinner::DRAWS`（12） |

次の例では親パネルの 1 命令を含めて容量を決める。読み込みの経過時間にはアプリが管理する
累積の `Duration` を渡す。再生を止めたい間は同じ値を渡す。

```rust
use sashiko_ui::widgets::{Axis, Element, Gauge, ProgressBar, Screen, Spinner};
use std::time::Duration;

let size = [160., 48.];
let mut screen = Screen::<()>::with_capacity(4, 5 + Spinner::DRAWS);
let elapsed = Duration::from_millis(250);
let elements = [
    Element::panel(0, None, size, Axis::Column, [0.02, 0.03, 0.04, 1.]),
    Element::gauge(1, 0, [160., 12.], Gauge::new(30., 100.)),
    Element::progress_bar(2, 0, [160., 8.], ProgressBar::new(0.6)),
    Element::spinner(3, 0, [160., 28.], Spinner::new(elapsed)),
];
screen.update(&elements, size).unwrap();
let list = screen.paint();
```

ゲージとバーの `style` で背景色 `track`、塗り色 `fill`、向き `axis` を指定する。
`Axis::Row` は左から右、`Axis::Column` は下から上に伸びる。
スピナーは短辺に収まる正方形を中央に置き、`color` の濃淡で回転を表す。色は前乗算した線形 RGBA を使う。
値や色だけを変えるときはキーと配置を保って `Screen::update` を呼ぶ。制作画面では同じ設定を
`Studio::gauge`、`Studio::progress_bar`、`Studio::spinner` に矩形と一緒に渡せる。

有限の範囲外の値は表示時に端で止める。現在値・上下限・完了率が非有限の場合と
`min >= max` の場合、`Screen::update` は `ViewError::InvalidIndicator` を返し、前の画面を保つ。
`Studio` では `finish` が `StudioError::View` で同じエラーを返す。
[HUD と端末の実装例](../../crates/sashiko-ui-renderer/examples/gui_hud_terminal/model.rs)・[描画とメモリの検証](../verification/gameplay.md#ui-indicators)

### 大きな一覧と入力状態

ホストは Esc とパッド B を同じ戻る操作に割り当てる。`Screen::input(Input::Back)` は押下キャプチャの取消、モーダルの解除の順に一件を処理し、処理済みかを返す。別画面へ移るゲームは `focus_path` で親からの Key 列を保存し、戻った画面で `restore_focus` を呼ぶ。復帰先が消えた場合や無効になった場合の既定フォーカスはゲームが選ぶ。

`CollectionTarget::Item` は永続 Key を現在の並びから解決し、`Slot` は位置を保持する。サンプルは持ち上げた品物を Key で、移動先を空き枠を含むスロットで保持する。編集では `TextEditor::prepare_edit` が候補のテキスト・選択・変換状態と準備結果をまとめて返す。失敗時は呼出側のエラー型を返し、文字数の制限、通知文言と表示先はゲームが決める。

`VirtualGrid::list` は固定行高のリスト、`VirtualGrid::new` は均一セルのグリッドを構成する。ゲームが項目と永続 Key を所有し、`visible(overscan_rows)` が返した範囲だけ要素を作る。描画・ヒットテストは親の矩形でクリップする。選択や移動中の項目を画面外でも保持する責任はゲームにある。列数や順序を変える直前に `anchor` で最上段の Key と行内距離を保存し、変更後に `restore` する。削除された Key は以前の順番に最も近い有効な項目へ戻す。

可変行高が必要になったら、累積高さから表示範囲と各行の矩形を求める。測定値の更新と幅変更時の無効化はその配置処理に持たせる。同じ項目 Key、親クリップ、表示範囲から作る要素、スクロールアンカーを再利用する方針とする。

設定画面はチェックボックス、選択、段階式スライダーから値に対応する Action を返す。ゲームが値を適用して画面を更新する。テキスト編集は書記素境界で選択・削除し、IME の未確定文字列を確定まで別に保持する。折り返し後のキャレットと選択矩形は文字を描く cosmic-text のランから得る。Windows の入力、クリップボード、候補位置の通知はサンプルのホストが担当する。

アトラスは準備時に作る不変の配置世代である。Display List はグリフ ID を保持し、描画時にその世代の UV を解決する。デモの Graph はアップロード時に画素を所有するので、CPU 側で新世代を準備しても投入済みフレームの画像は変わらない。静止画面と数値更新中の計測では固定寸法・準備済み文字列を用いた。新しい文字列の shaping、アトラス再作成、レイアウトの再構築は割り当てを伴う。[起動と操作](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#gui-hud-terminal)・[測定条件](../verification/gameplay.md#gui-hud-terminal)

<a id="studio"></a>

## 制作ツールのスタイルと SDF 文字

[`Studio<Action>`](../../crates/sashiko-ui/src/studio.rs) は `Screen` に入力領域を登録し、同じ論理座標で `DisplayList` に描画する。モデル、入力状態、外観、レイアウトが変わったときに組み直し、背後の 3D だけが動くフレームには前回の命令列を使う。[ワールドレビュー](open-world-action.md#world-review) がこの経路を使う。

- [`Theme`](../../crates/sashiko-ui/src/style.rs) は `Scheme` の配色と `Shape` の角・枠線を独立して選ぶ。`resolve` はボタン、主要操作、ツール、タブ、入力欄、行などの役割と、ホバー、押下、フォーカス、選択、無効の状態から前景・背景・枠を決める。作品はパレットを差し替え、`Button::styled` で個々の部品に指定できる。画像、視点、選択と編集中の文字列を保ったまま外観を変える。
- [`Panels`、`Canvas`、`Selection`](../../crates/sashiko-ui/src/workspace.rs) は伸縮可能な列と境界、画像を収める矩形・ズーム・移動・画素の逆変換、複数選択を持つ。狭いときの幅制限と明示指定を分ける。永続化先、案件や視点の識別子、業務上の判断は利用側が所有する。
- [`TextEngine`](../../crates/sashiko-ui/src/text.rs) の既定は被覆率。`Studio` は `Rasterization::SignedDistance` を選び、文字の配置とヒットテストには指定サイズの cosmic-text の結果を使う。字形は 48 px/em に揃え、周囲に 6 px の余白を確保する。輪郭の部分被覆を初期値に[縦横の距離変換](../../crates/sashiko-ui/src/text/distance.rs)を行い、内外の距離差を幅 10 px の単一チャンネルに符号化する。同じフォント・字形の距離場は表示サイズをまたいで共有する。描画時には拡大率を含む距離幅を渡し、[ピクセル内の 4 点](../../crates/sashiko-renderer-pbr/shaders/canvas/ui.frag.hlsl)から被覆率を得る。長文のスクロールではクリップにかかる字形だけをアトラスに要求する。
- [`SurfaceRenderer`](../../crates/sashiko-ui-renderer/src/surface.rs) は線分、角丸、枠線、距離場、sRGB 画像と線形画像を描画順に記録する。`Frame::compose_surface` では必要に応じて同一 Graph 内のシーン画像を受け取り、ウィンドウ寸法の線形ターゲット全体を構成する。シーンの FXAA は UI 合成前に終える。表示と[撮影範囲](vulkan.md#world-review-readback)を区別する。
- [レビューの画像管理](../../tools/sashiko-world-review/src/desktop/textures.rs) は表示中のアトラス、サムネイルと写真の容量を準備し、変更時だけ不足する世代を転送する。地形の配信や提示が Graph・実行・結果の枠を使用中なら、UI を再構築せず同じ提示を再試行する。未受理の画像だけを再送し、受理後はチケットで完了を確認する。変更分が揃ってから表示し、投入済み Graph は旧スナップショットを保持する。リサイズと終了時に受理済みの転送を回収する。編集・文字の整形・撮影・切り替えと定常描画の[計測範囲](../verification/world.md#biome)を区別する。

## 状態の所有と更新

ゲームは HP、所持品、開いている画面、確定した設定値を所有する。画面部品は通常の Rust 関数として構成し、ゲーム状態の読み取りから短命の `Element<Action>` を生成する。例えば HP パネルは現在値、上限、回復可能かを受け取り、ボタンに `Heal` を結び付ける。回復量と実行可否の最終判断はゲームの Action ハンドラが持つ。

| 担当 | 所有するデータと更新の境界 |
|---|---|
| ゲームと画面部品 | 画面ごとに表示とイベントに必要な入力をまとめる。ゲームが入力を更新した時点で画面のリビジョンを進める。再評価の契約を持たずゲーム状態全体を読む画面は毎フレーム評価する。 |
| UI ランタイム | 永続ノード、親子関係、Hover、Pressed、Focus、キャプチャ、スクロール位置、編集中の入力を扱う。View の差分を反映し、一時状態の変化は該当ノードへ直接反映する。 |
| レイアウトとテキスト | Flexbox、Grid と絶対配置を扱う。日本語の改行、フォントフォールバック、shaping で得たグリフ列と位置を計測・描画で共有する。 |
| Paint と Renderer | Paint は矩形、画像、文字、Clip、変換を描画順に並べた Display List を確定する。描画アダプターがその資源を解決し、RenderGraph の UI パスを構築する。UI Core はバックエンドに依存しない。 |

画面の入力が変われば View を再評価する。動的リストにはスタック個体 ID など並べ替えても意味が変わらない Key を使う。同じ親の直下で Key と Widget の種類が一致すればフォーカスとキャプチャを引き継ぐ。チェックボックス、選択、スライダーはそれぞれ異なる種類として扱う。削除、親の変更、種類の変更でその部分木の入力先は失効する。モーダルと復帰先も同じ規則で追跡する。

[`Screen::update`](../../crates/sashiko-ui/src/widgets.rs) は親を子より前に要求する。親インデックス・Key・種類が同じ並びなら、確定済みの親順序と Key の一意性を引き継ぐ。構造が変わったときは [予約済みの索引](../../crates/sashiko-ui/src/widgets/reconcile.rs) に新しい親インデックスと Key の組を登録し、重複を拒否する。旧ノードを親から順に一度たどり、親の移動先と Key から新しい位置を得る。旧画面と入力先は候補の容量、値、配置が確定するまで変更しない。`focused` や `bounds` に使うインデックスはその画面でのみ有効で、画面をまたぐ保存には `focus_path` を使う。

色や入力状態の変更は Paint を更新する。絶対配置の原点だけが移動したときは寸法を再利用し、位置とクリップを更新する。Viewport、親インデックス、寸法、軸、配置方法、共有スタイルが変わればレイアウトを計算し直す。同じスタイルを使い続けるときは `Arc` を再利用する。シーンとの最終合成は表示フレームごとに行う。

## 入力と画面遷移

1. 入力を到着順に扱う。初回と座標系の変更時は先にレイアウトを確定し、物理座標から論理座標へ変換する。ヒットテストは描画の前後関係、変換、クリップ、可視性、操作可否を反映する。
2. ポインターは有効なキャプチャ先、ゲームパッド・キーはアクティブな画面のフォーカス先へ配送する。最前面のモーダルが入力範囲を限定する。ゲームへは UI が消費せず、モーダルも遮断しなかった入力だけを渡す。
3. 一件の配送が終わってから Action を適用する。画面遷移、モーダル開閉、操作可否や配置の変更は、後続イベントの配送前にツリーと判定に必要な状態へ反映する。Tree 更新中に入力処理へ再入しない。消えたキャプチャ先への押下はキャンセルし、解放だけで別の対象を起動しない。
4. 入力後にアニメーションを進め、必要なレイアウトと Paint を確定する。モーダルを明示的に閉じたときも、画面更新でモーダルが消えたときも、押下を解除して元のフォーカス先へ戻す。元の対象が消えた、無効になった、または完全にクリップされた場合は、描画順で最初の操作可能な対象へ移す。候補がなければフォーカスを解除する。この既定対象への移動は通常のノード削除では行わない。

## 容量と描画資源の寿命

[処理ごとのメモリ規約](memory.md)に従い、`Screen::update` の初回配置、画面変更による再配置、レイアウトを再利用する表示更新を分けて測る。同じスタイルの `Arc` を使い、キーと配置を保ったままボタンの有効状態や絶対座標を変えれば、確保済みのノードと描画リストを再利用できる。[反復更新のテスト](../../crates/sashiko-ui/tests/heap.rs)はこの範囲を検査する。一般の Flex・Grid の再計算では Taffy の木と作業配列を生成する。毎フレーム再計算する用途はゼロ保証が未達で、結果の再利用や作業領域の準備が必要になる。

`Screen::with_capacity` はルートを含むノード数と、クリップ前の描画命令数を受け取る。照合用の索引と旧位置から新位置への対応表もここで予約する。レイアウトの寸法、間隔、比率は再計算時に有限値と範囲を確認し、符号付きの余白 (`margin`) と端からの変位 (`inset`) は負値を許す。[画面更新の試験](../../crates/sashiko-ui/tests/interaction.rs) は親の移動・差し替え、重複 Key、ノード容量超過、不正なスタイルで入力状態と描画結果を確認する。[部品の試験](../../crates/sashiko-ui/tests/controls.rs) は種類の変更時のキャプチャ解除と NineSlice の描画容量を扱う。

画面を開く時点などの明示的な準備境界で、ノード・兄弟差分の作業領域、Element、整形文字列、グリフ、描画命令、頂点、実行中フレームの枠を予約する。変動する HP 表示は再利用バッファへ書き込む。短命の View 領域は差分反映後に戻せるが、永続ノードや確定済みの描画データが参照する文字列は各所有者の領域に保持する。容量不足は種類と必要量を呼び出し側へ返し、最後に確定した状態を保って明示的な再準備を可能にする。[通常フレームのメモリ規約](implementation-policy.md#steady-state-memory)

グリフや画像のアトラスには配置世代を持たせ、描画アダプターの解決済み描画キャッシュに参照したページと世代を記録する。追い出し・再配置の際は、その配置を使う静止ノードの描画命令も次の記録前に再解決する。アダプターは解決済みの各フレームが参照する領域を保持する。記録中・投入済みの旧フレームがある間は旧領域を上書きせず、予約済みの別領域へ転送する。旧領域の再利用は CPU 側の参照解放と関連する GPU 完了の両方を条件とする。転送の書き込みと UI の読み取りは Graph に宣言する。[RenderGraph の契約](rendergraph.md)・[Vulkan の投入と資源管理](vulkan.md)

## 描画先の指定と 3D 空間内の端末

初版から、フレーム処理が Graph のカラー描画先、描画範囲、UI の論理サイズ、既存画素の保持またはクリアを指定する。アダプターは論理座標を描画範囲に写す。同じ Widget と Display List の契約を次の二つの経路で使う。

| 用途 | Graph の実行順 | UI に入力を渡す側の責務 |
|---|---|---|
| HUD | トーンマッピングしたシーンの線形色を保持して UI を重ね、表示・キャプチャへ渡す。 | ホストが画面座標を HUD の論理座標に変換する。 |
| 壁の操作端末 | UI パスが準備済みテクスチャをクリアして描き、シーンパスがその画像を端末のマテリアルからサンプルする。遠近、遮蔽、最終表示変換はシーンが扱う。 | ゲームが操作レイの最前面の交点から端末を特定する。表示に使う UV の向き・範囲に合わせて交点を論理座標に写し、その端末の UI へ配送する。手前の壁に当たった入力は端末へ渡さない。 |

端末画像への書き込みとマテリアルによる読み取りを Graph に宣言し、先行フレームが読む内容も完了まで保持する。カメラ、3D 配置、交差判定はゲーム／シーン側に置く。

## Tween による演出

ゲームが演出対象ごとに `sashiko_ui::tween::Tween<T>` を保持する。開始する Action、目標値、時間、曲線はゲームで選ぶ。例えばパネルの位置なら `Tween<[f32; 2]>`、前乗算した線形 RGBA なら `Tween<[f32; 4]>` を使う。独自型は `Interpolate` を実装できる。曲線には Linear、EaseIn、EaseOut、EaseInOut と関数指定の Custom がある。

`retarget` は現在の表示値から新しい目標へ向かい、時間ゼロならすぐに到達する。ゲームループで経過時間を `advance` に渡し、進んだフレームだけ `value` を表示に適用する。終了フレームも一度更新される。サンプルでは回復 Action のたびに緑から通常色へ戻る演出を開始し、HUD と端末に同じ値を使う。

## HUD の SDR 合成

トーンマッピング後の表示用線形 RGB に UI を合成し、表示とキャプチャは同じ合成結果を一度だけ sRGB エンコードする。sRGB 指定色・画像は線形化し、色にアルファを乗じてからブレンドする。文字の被覆率は色とアルファの両方に掛ける。前乗算済みの入力の表現は素材登録時に明示する。合成式は前乗算 RGB とアルファの各成分について `src + dst × (1 − src_alpha)` とする。描画順を維持し、Clip・Material・Blend・参照資源が互換な連続命令をまとめる。HDR 出力の UI 基準輝度と変換は HDR 対応時に別途定める。

## 実装順と受入

| 段階 | 通す操作と観測する結果 |
|---|---|
| 1. SDR 描画 | 明暗二種類の背景に半透明矩形、日本語の文字縁、クリップした画像を重ねる。既知の入力から上式で求めた画素値と表示用出力・キャプチャを量子化誤差内で照合する。小さいアトラスで複数フレームを同時に保持し、別ラベルが更新されても静止ラベルと旧フレームの文字が化けないことを確認する。 |
| 2. Tree・入力 | 初回、リサイズ、DPI 変更後に実運用と同じ座標イベントを流す。同一キューでモーダルを開いて直後に決定し、背後のボタンとゲームへの Action がともにゼロであることを確認する。 |
| 3. Builder・Action | 最初の縦断例は HP 表示と Heal ボタンとする。押下から Action 一件、HP 更新、文字列更新、合成画素までを追う。「満タン時は無効」の変更を加え、見た目と入力の両方を確認する。同種アイテムの二つのスタックを並べ替え、フォーカスした個体の ID が Action に残ることを確認する。 |
| 4. ゲーム画面 | HUD、インベントリ、設定をゲームパッドで往復する。テーマ、スクロール、モーダル終了後のフォーカス復帰を検証する。Grid、Nine-Slice は必要な画面から加える。 |
| 5. 拡張と性能 | 静止 HUD、毎フレーム HP が変わる HUD、大きな一覧、Tween 中の画面で Build・Diff・Layout・Paint・GPU 時間と描画回数を記録する。準備容量内では更新中も CPU の確保・再確保・解放と Renderer の native 生成・破棄を個別に数え、各ゼロを受入条件とする。仮想化や Custom Material は該当する負荷と効果を測って導入する。 |

段階 1 では指定したオフスクリーン画像にも同じ命令列を描けることを確認する。World Space UI の最初の縦断試験では段階 3 の Heal ボタンを壁の端末に表示する。端末を斜めから見てボタンを押すと Heal Action が一件届き、更新後の HP が端末に映ることを確認する。手前に壁を置いた場合はボタンが隠れ、同じレイで Action が発生しないことを確認する。

段階 2 から Tree Dump に親からの Key パス、型、Bounds、Clip、可視性、Focus を出す。疑似入力はパスで対象を特定した後、通常の入力経路を通して実際の配送先と Action を照合する。画像回帰では解像度、DPI、フォント、時刻を固定する。診断用の全走査、シリアライズ、専用メタデータは製品構成から除き、入力配送、容量管理、資源の保持・完了処理は全構成で維持する。[製品版と開発用の検証方針](../development/validation-policy.md)

型付き部品と Action の設計は [iced](https://github.com/iced-rs/iced)、レイアウト接続は [Taffy](https://github.com/DioxusLabs/taffy)、ノードの同一性と無効化は [Flutter のアーキテクチャ](https://docs.flutter.dev/resources/architectural-overview)を参照する。初版では通常の Rust 関数と画面単位の差分を使う。細粒度の依存追跡は実測で再評価し、IME、アクセシビリティ、マークアップ、Visual Editor は対象作品の要件に応じて設計する。
