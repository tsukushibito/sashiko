# クレートの責務とビルド環境

<a id="crate-boundaries"></a>
## クレートとモジュールの分け方

新しいコードを置くときは、どのデータを作り、どこまでその整合性と寿命を保証するかで判断する。
次の表は現在の責務を探すための目安である。依存先やフォルダー名の固定リストとしては使わない。
表ではクレート名の `sashiko-` を省いている。

| 主な責務 | 置き場所と境界 |
|---|---|
| 基盤 | `math`、`jobs`、`heap` が座標、ジョブ実行、メモリ計測を提供する。利用するゲームの都合や描画方式は呼び出し側が決める。 |
| 地形 | [`terrain`](../../crates/sashiko-terrain/) が格子・確定した区画・補間・法線・遠景メッシュと LOD 遷移を担う。`physics` が衝突形状を作る。[地形エディタ](../../tools/sashiko-terrain-editor/) が [地形生成と層の合成](../../tools/crates/sashiko-terrain-cook/) と植生共通の [素材ライブラリ](../../tools/crates/sashiko-asset-library/) を使う。[区画の保存・公開](../design/terrain.md)は asset、world-cook、world-review-core で分担する。 |
| 区画配信 | [`streaming`](../../crates/sashiko-streaming/) が要求・取消・公開、先読み、CPU メモリと処理量の予約、容量変更を扱う。ゲームが優先順位や同時保持数を決め、描画資源の寿命は描画側が管理する。 |
| 屋外環境 | [`environment`](../design/environment.md) が太陽・天候・風と受け面の水量を計算する。ゲームは時計と衝突判定を担当し、`sashiko::rain` が濡れと雨粒を描画につなぐ。 |
| 植生 | [`vegetation`](../../crates/sashiko-vegetation/) がカタログ、原型と森林の常駐・描画を扱う。[`vegetation-cook`](../../tools/crates/sashiko-vegetation-cook/) が成長、メッシュの生成・簡略化と遠景の焼き込みを行う。 |
| 個別機能 | `input`、`audio`、`physics`、`vfx`、`ui` は各機能の状態と更新を所有する。特定の入出力先や GPU を必要とする処理は接続部分にまとめ、単独で動かす構成を保つ。 |
| アニメーション | `animation` は骨格と姿勢の評価、`animation-character` はキャラクター制御、`animation-motion-matching` は任意の動作検索を担当する。 |
| 描画品質の検査 | `inspect` がゲーム内の観測と入力、`inspector-core` が通信・操作・記録、`qa-core` がフレームの検査・記録・再生条件を担当する。`tools/sashiko-qa` が CLI、個別のゲームが経路と描画データを提供する。[収録と調査](../guides/visual-qa.md) |
| 制作 | [`authoring`](../../tools/crates/sashiko-authoring/) がシーン編集、取り消しとクリップの試聴を、[`world-cook`](../../tools/crates/sashiko-world-cook/) が地形・経路の編集、植生分布と区画の生成を担う。`asset` に読込側と共通の形式・検査と `world-encode` の書込処理を置く。 |
| ワールド編集 | [`world-review-core`](../../tools/crates/sashiko-world-review-core/) はレビュー・履歴・公開と調査データを扱う。`tools/sashiko-world-review` が CLI とウィンドウを実装し、プロジェクトが操作対象を渡す。 |
| アセットと描画 | `asset` は保存形式・読込・CPU 上のキャッシュ、[`asset-renderer`](../../crates/sashiko-asset-renderer/) はシーン変換・転送と仮想テクスチャの GPU 資源、`renderer-core` は Graph と実行環境、`renderer` はカメラ・形状・ビューの記録と合成、`renderer-pbr` は標準の材質・照明・フレームを担当する。[描画クレートの境界](../design/renderer-pipelines.md)に従う。`ui-renderer` が UI の描画データを変換する。 |
| 材質 | `material` は[型付きの表面グラフ](../design/materials.md)、共通の中間表現と保存済み LOD の検査を所有する。[材質クック](../../tools/crates/sashiko-material-cook/)が自動簡略化、CPU 評価とベイクへの投影を担う。 |
| 音声 | `audio` が再生、ストリームと任意の計測を担う。[Audio Studio](../../tools/sashiko-audio-studio/) は WAV の読み込み・範囲編集・試聴・書き出しを担当し、`inspector-core` が検査レポートを作る。 |
| 照明 | 制作用の [`lighting`](../../tools/crates/sashiko-lighting/) が光輸送計算、[`lightmap-bake`](../../tools/crates/sashiko-lightmap-bake/) がライトマップ生成を担当する。実行時の DDGI と加速構造は描画側が管理する。 |
| 統合と観測 | `sashiko` はゲーム向けの入口と複数機能の連携を担当する。`inspect` は入力と観測の契約を持つ。起動オプション、素材の選択、バックエンドの選択は使うアプリに置く。 |

### ランタイムと制作機能の境界

ワークスペースは一つに保ち、用途で配置を決める。

| 配置 | 担当 | 許可するリポジトリ内の通常依存・ビルド依存 |
|---|---|---|
| `crates/` | ゲーム実行、ゲーム内でのみ取得できる観測と入力の接点 | ランタイム、`compat/` |
| `tools/crates/` | 編集・変換・検査・解析を共有するライブラリ | ランタイム、制作ライブラリ、`compat/` |
| `tools/<アプリ>/` | 利用者が呼び出すコマンドと画面。Rust と Python を併用できる | ランタイム、制作ライブラリ、`compat/` |
| `examples/` | 作品固有の規則と起動構成 | 通常はランタイムと `compat/`。開発用 feature だけで制作機能を選択する |
| `verification/` | 複数のクレートにまたがる試験、独立した参照計算、ベンチマーク | 試験対象と必要な検証用ヘルパー |

`cargo xtask check deps` は Cargo の通常依存・ビルド依存と、ゲームの機能選択を検査する。
ゲームの `Cargo.toml` の `[package.metadata.sashiko]` で `development-features` に列挙した
機能だけが、任意依存として宣言した制作ツールを有効にできる。既定機能と通常の機能から
別名や機能の転送を経由して有効になる場合も検出する。
CPU 用の asset、material、terrain、streaming、environment、ui から共通基盤・共通ビュー・PBR・水彩の各クレートへつながる依存を、任意依存やビルド依存を含めて検出する。
描画基盤から上位の描画方式への逆依存、共通のビュー実行層から画風や標準材質への依存、UI 描画から個別の画風への依存も検査する。
PBR と [水彩](../guides/watercolor.md) は相互に依存しない。水彩から標準材質へ至る経路も検査対象に含む。
描画との接続は利用側や描画用クレートで行う。

アプリ同士は CLI、ファイルまたは通信で連携する。ひとつのアプリで完結する処理はその中に置く。
複数の利用側が同じ処理を必要とする場合や、依存を個別に選択したい場合に制作ライブラリを設ける。
ゲームに組み込む制作画面は、プロジェクトが開発機能を選んだときだけリンクする。
谷の `review-cli` と `review-studio` は CPU だけで動作する。描画した深度から配置物を選ぶ
[選択処理](../../tools/crates/sashiko-world-review-core/src/view/selection.rs) は
`review` から `sashiko-world-review-core/selection` を有効にしたときに使う。
ゲーム側の [機能選択](../design/game-engine.md) では植生カタログと森林描画、
画面取得と品質検査を個別に選べる。
製品経路からは計測後の集計、外部操作のプロトコル、制作データの編集と公開を分離する。

`crates/` の通常依存・ビルド依存は外部パッケージと `crates/`・`compat/` 内で完結させる。
`tools/`、`examples/`、`verification/`、`xtask/` をビルド時の入力にしない。
共通テスト用のヘルパーは `dev-dependencies` に限定する。
描画用サンプルには [事前クック](shaders.md#sample-cook)した `sashiko-renderer-pbr` の `standard-shaders/` と `canvas-shaders/`、
日本語フォントには `sashiko-ui/fonts/` のフォントとライセンスを使う。

### 変更時の判断

- 一つの階層では同じ基準で分ける。例えば機能ごとに分けた後で生成、保存、GPU 連携のように責務を分ける。
  短い実装は一つのファイルでよい。親は `foo.rs`、子は `foo/bar.rs` に置く。
  テストを含めて `mod.rs` は使わず、[ワークスペース](../../Cargo.toml)の `clippy::mod_module_files` を `deny` に保つ。
- 実装と一緒に変わる型はその実装に置く。上位の設定一式を下位に渡したくなったら、
  下位が本当に読む入力と返す結果を特定する。複数の利用者が必要とする最小限の契約だけを共有する。
  単独で済む計算をゲーム用の統合層へ持ち込まない。
- 公開 API に外部ライブラリの型を出すと、その型と更新時期が利用者の契約になる。
  呼び出し側が扱う必要のない詳細は実装側で変換する。ワークスペース全体の Cargo 置換は
  [`compat/`](../../compat/) にまとめ、[ルート設定](../../Cargo.toml)に理由と外せる条件を書く。
- 同じ選択や判定を複数箇所で直すときは、作成側と利用側で共用できる判断を探す。
  検証済みの内容は変更境界まで引き継ぐ。入力の信頼性が変わる場合や実行時にしか判明しない容量、
  同期、失敗は[検証方針](validation-policy.md)に沿って扱う。
- 層の分け方が合わなくなったら、変更理由と新しい境界を該当の設計に反映する。
  レビューでは必要な構成で `cargo tree --locked -e normal -p <対象>` や
  `cargo tree --locked -e features -i <依存先>` を使い、意図しない機能の有効化や
  試験用依存の混入がないかを確認する。ファイルの移動時は利用側、文書リンク、生成ツール、
  CI の対象選定も合わせて確認する。

## 必要なツール

| 用途 | 必要なもの |
|---|---|
| 通常のCPUライブラリビルド | Git、rustup、Rust 1.99.0（edition 2024）、対象OSのリンカー |
| テスト・benchmark・全target確認 | 上記に加えてCコンパイラー。Criterionの依存allocaがC helperをビルドする |
| Vulkan featureのビルド | C++コンパイラー。vk-memが同梱VMAのC++をビルドする |
| 実Vulkan試験 | Vulkan 1.3対応ドライバー／ローダー、Validation Layer、debug_utils、layer_settings |
| M4のD3D12準備試験 | Windows x64、D3D12対応実GPU、Windows Graphics ToolsのDebug Layer／GBV、Vulkan比較環境 |
| 実行環境・シェーダーの調査 | Vulkan SDK 1.4.341.1のvulkaninfo、glslc、spirv-val |
| 依存・GPU内容の調査 | cargo-deny 0.20.2、RenderDoc 1.47。[ツールガイド](tooling.md)を参照 |
| WindowsのCPUサンプリング・待機分析 | Python 3.11以降、WPR/WPA exporter/xperf、行解決用LLVM、収集時の管理者権限。[CPUプロファイル手順](diagnostics.md#cpu-profiling)を参照 |
| 非管理者でのCPU zone調査 | optional `tracy` featureのビルド用C++コンパイラー、対応するTracy 0.14.1 portable tools、Python 3.11以降。[Tracy手順](diagnostics.md#tracy-profiling)を参照 |
| 課題管理 | Beads v1.3.4。[導入・同期手順](../../.beads/README.md)を参照 |
| Bistro の原本・変換済み素材の共有 | Git LFS。[素材一覧とライセンス](../../verification/scenes/renderer/assets/bistro/README.md)を参照 |
| Bistroのruntime cook | Python/NumPy/Pillow、Clang。固定MikkTSpaceのoffline helperをビルドする。Rustの通常ビルド・描画にはClang不要 |

[rust-toolchain.toml](../../rust-toolchain.toml)がRust・rustfmt・clippyを固定します。
初回のrustupやCargoによる取得にはネットワーク接続が必要です。
[Cargo.lock](../../Cargo.lock)も管理し、通常の確認では`--locked`を使います。
通常のCPUライブラリビルドは開発用依存を使わず、GPU・native依存を持ちません。
テストやbenchmarkのビルド条件はそれと区別します。

### Windows

rustupの`x86_64-pc-windows-msvc`を使います。
Visual Studio 2022またはBuild Tools 2022の「C++によるデスクトップ開発」から、
MSVC x64/x86ビルドツールとWindows SDKを用意してください。
この構成で、CriterionのC helperとVMAのC++をビルドできます。
MSVCが検出されない場合はDeveloper PowerShell for VS 2022で実行します。

実Vulkan試験とシェーダー開発ではVulkan SDK **1.4.341.1**を使います。
複数SDKがある環境では、固定版のパスを明示してください。

```powershell
& C:/VulkanSDK/1.4.341.1/Bin/vulkaninfoSDK.exe --summary
& C:/VulkanSDK/1.4.341.1/Bin/glslc.exe --version
```

### Linux

Ubuntu 24.04でrustupとネイティブビルドツールを用意します。

```sh
sudo apt-get update
sudo apt-get install -y build-essential
rustup show active-toolchain
```

CPU側のテスト・benchmarkにはgcc、Vulkan featureにはg++も必要です。
CIのLinux確認ジョブではgccを明示的に用意し、Vulkanジョブではg++も追加します。
Windowsジョブはrunner付属のMSVCを使います。
ビルド確認とLinux実GPUでの確認は別の結果として扱います。

<a id="rust-checks"></a>

## ビルド・品質確認

エンジンを変更したときは、リポジトリのルートから `cargo xtask list` で保守コマンドを確認します。
`cargo xtask doctor --json` は PATH から呼び出せるツールと用途を表示します。
[実装](../../xtask/src/main.rs) がローカルと CI で共用する検査を選び、[ci/](../../ci/) は CI の構成選択とキャッシュ再利用を扱います。

| 目的 | 操作 |
|---|---|
| CPU 構成で形式、依存、シェーダー一覧、全ターゲットの型を確認 | `cargo xtask check` |
| 個別の試験とベンチマーク | `cargo xtask test -p sashiko-math`、`cargo xtask bench -p sashiko-renderer-core --bench <名前>` |
| CI 選定と保守スクリプトの試験 | `cargo xtask check ci` |
| サンプル用シェーダーと試験用の反射情報を用意 | `cargo xtask shaders cook` と `cargo xtask shaders materials` |
| クック済みの両ネイティブ形式と承認済みのハッシュを照合 | `cargo xtask shaders verify` |
| Windows の生成コードを照合 | `cargo xtask bindings verify` |
| [文書](html-docs.md)の生成・リンク検査・ブラウザ確認 | `cargo xtask docs check` の後に `cargo xtask docs browser` |
| 課題の出力先を確認 | `cargo xtask task outputs sashiko-xxxxx` |

`cargo xtask verify --help` で実機検証の入口を確認できます。CPU の検査に続いて、変更範囲に対応した実機試験を選んでください。

Vulkanの同期・寿命・資源更新・機能導入のレビューには
[ベストプラクティス](vulkan-best-practices.md)を参照します。
仕様要件、対象GPUで測る最適化候補、現行実装の契約を区別しています。

単一クレート内の修正は対象を `-p` で選べます。例えば数学クレートでは次を使います。

```sh
cargo xtask test -p sashiko-math
cargo clippy --locked -p sashiko-math --all-targets -- -D warnings
```

ワークスペース全体を確認する場合の例を以下に示します。

CPU経路の確認にはVulkan SDK、ローダー、GPU、ウィンドウシステムは不要です。
テスト・全target確認には前述のCコンパイラーが必要です。

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --no-default-features -- -D warnings
cargo xtask test --workspace --no-default-features
```

Vulkan実装もビルド対象へ含めます。
ashは実行時ロードするため、ビルドにVulkan SDKやリンクライブラリは不要です。
以下の通常テストはVulkanローダーを読み込まず、Instanceも作成しません。

```sh
cargo clippy --locked --workspace --all-targets --no-default-features --features vulkan -- -D warnings
cargo xtask test --workspace --no-default-features --features vulkan
```
