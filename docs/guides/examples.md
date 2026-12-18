# サンプルゲームと機能別の検証

リポジトリのルートで `cargo sashiko list` を実行すると、公開サンプル「残響の谷」の場所と操作が分かります。エンジンの一部を確認したいときは `cargo sashiko list --verification` で検証用プロジェクトを探します。どちらも一覧を表示するだけで、ゲームや素材の変換は起動しません。

<a id="echoes-of-the-valley"></a>

## 残響の谷

Windows の三人称ゲームです。[起動と遊び方](../../examples/echoes-of-the-valley/docs/play.md)でフォント、樹木、音源を取得し、[素材を変換](assets.md)して、返されたゲーム素材の場所を `$game` に設定してから起動します。

```powershell
cargo sashiko --project examples/echoes-of-the-valley run --assets $game
```

<a id="world-review"></a>
<a id="gui-hud-terminal"></a>

- [ワールド編集と提案の採否](../../examples/echoes-of-the-valley/docs/review.md)では地形を変え、木や岩を配置します。
- [入力と再生](../../examples/echoes-of-the-valley/docs/inspection.md)では同じ経路でゲームの状態を調べます。
- [森林、画面効果、HUD と端末](../../examples/echoes-of-the-valley/docs/rendering.md)ではカメラや描画設定を比較します。

<a id="frame-scene"></a>

## 描画機能を一つだけ調べる

[frame-scene](../../verification/scenes/frame/) は Windows の D3D12 と Vulkan に対応し、板と背景をその場で生成します。個別の機能を短い入力で再現できます。ゲームの素材、Git LFS の取得、シナリオの通しプレイは不要です。

| 調べるもの | QA と計測で共通の名前 | 変化を確認する場所 |
|---|---|---|
| 物体の移動 | `motion` | 左右に移動する板のモーションベクトル |
| カメラカット | `cut` | 5 枚目の履歴破棄と 6 枚目の再利用 |
| LOD の切り替え | `lod` | 色の同じ二つの LOD の被覆と画素の所属 |
| 太陽の影 | `shadow` | 固定した板から背景に落ちる影の変化 |

### 準備

初回とシェーダー更新時に [共通ステージと材質をクック](../development/shaders.md#sample-cook)します。`cargo xtask shaders cook`、`cargo xtask shaders materials --project frame` の順で実行します。次に PowerShell 7 で[作業ディレクトリ](getting-started.md#出力を分ける)の `$taskRun` を用意し、共通シェーダーを照合して配置します。同じ課題で入力が変わらない間は `$assets` を使い回せます。

```powershell
$project = "verification/scenes/frame"
$prepared = cargo sashiko --project $project cook --output "$taskRun/frame" --json | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Shader preparation failed" }
$assets = $prepared.assets
```

### 画質を確認したいとき

次はカメラカットだけを 256×160 で 8 枚検査する例です。シナリオ名を省略したときも `cut` を使います。別の機能なら `cut` を表の名前に、Vulkan なら `d3d12` を `vulkan` に替えます。収録ごとに新しい出力先を使います。実機を共有する場合は[共有 GPU の利用手順](../development/testing.md#shared-gpu)に従います。

```powershell
$out = "$taskRun/cut"
cargo sashiko --project $project qa run cut --assets $assets --api d3d12 --output $out --json
cargo sashiko qa summary $out
```

[収録から対象の変化を確かめる](../../verification/scenes/frame/check.py)には、標準の 8 枚に対して `python -B verification/scenes/frame/check.py $out` を使います。変化が欠けた場合や収録不足はエラーになります。`REVIEW` は元の判定のまま表示されます。移動や影の境界で変化を検出したら、`cargo sashiko qa issues $out` と[該当画素の調査](visual-qa.md)で内容を確認できます。

### フレーム時間を測りたいとき

同じ動作を反復し、画像の読み戻しを行わずに計測できます。次の例はウォームアップ 8 枚を含む 36 枚です。比較用の提示間隔だけが必要なときは `--mode baseline` を使えます。

```powershell
$out = "$taskRun/motion"
cargo sashiko --project $project profile run motion --assets $assets --api d3d12 --no-vsync --frames 36 --warmup 8 --output $out --json
cargo sashiko profile summary $out
```

両方の操作で CLI が必要な Release ビルドを用意します。同じビルドを繰り返し使うときは `cargo build --locked --release -p frame-scene --features native` で用意した実行ファイルを `--exe` に指定できます。コードや設定を変更したら再ビルドしてください。[実測時間と範囲](../verification/runtime.md#frame-scene)は起動を含む例です。ゲーム全体の負荷や操作の確認には対象ゲームの[計測プリセット](profiling.md)や [QA シナリオ](visual-qa.md)を選びます。

<a id="physics-lab"></a>

## 物理とアニメーション

画面を開く場合は、初回とシェーダー更新後に Windows で[シェーダーの事前クック](../development/shaders.md#sample-cook)を行います。

画面を開かずに確認する場合は、次のうち対象のコマンドを選びます。

```sh
cargo run --locked --release -p physics-lab -- --scene rain --ticks 180
cargo run --locked --release -p animation-lab -- --check
```

表示する場合は次のコマンドを使います。

```sh
cargo sashiko --project verification/scenes/physics run
cargo sashiko --project verification/scenes/animation run -- --human --bones
```

[Physics Lab](../../verification/scenes/physics/README.md) で箱をクリックすると衝突や回転を観察できます。[Animation Lab](../../verification/scenes/animation/README.md) では人型と四足型のクリップ、骨格、目標位置への補正を切り替えます。

## 音とブラウザーのジョブ

音の空間配置は [Audio Demo](assets.md#audio-demo) で確認できます。ブラウザーのジョブを試すには [Jobs Web をパッケージ化](packaging.md)します。

<a id="character-rendering-lab"></a>

## 描画シーン

[標準ビューアー](../../verification/scenes/renderer/docs/viewer.md)では Bistro を起動できます。Sponza の取得、Lucy の[ライトマップとプローブ](../../verification/scenes/renderer/docs/baking.md)、[Namaqualand の生成と配信](../../verification/scenes/renderer/docs/namaqualand.md)、[FaceWorks の肌と目](../../verification/scenes/renderer/docs/faceworks.md)は、シーンごとの固定入力と専用レシピを使います。

描画機能を一つずつ試すには、[小さな PBR シーンやヘッドレス描画の例](../development/renderer-examples.md)を使います。
