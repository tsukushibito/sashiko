# FaceWorks の検査

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

<a id="character-rendering-lab"></a>

## FaceWorks で肌と眼球を比較する

[人物撮影サンプル](../src/bin/character-rendering-lab.rs)は静止した頭部の照明と眼球を比較する。Digital Ira は肌、左右の目、眉・まつ毛、Lee Perry-Smith は肌の評価に使う。顔のリグ、まばたき、髪や全身アニメーションは扱わない。

### 原本と比較環境の準備

Windows x64、Git、Rust、Python 3.11 と Tk、ネイティブ GPU を使う。NVIDIA 版の再ビルドには Visual Studio 2022 の C++ ツールセット v143 と Windows SDK 10、D3D11 が必要。Vulkan の検証には SDK の検証レイヤー、D3D12 の検証には Windows のグラフィックスツールも用意する。

[FaceWorks の利用条件](https://github.com/NVIDIAGameWorks/FaceWorks/blob/1624b67e26b984d393f053fbf2761e5c6207b44e/license.txt)を確認する。準備スクリプトは [NVIDIA FaceWorks](https://github.com/NVIDIAGameWorks/FaceWorks/tree/1624b67e26b984d393f053fbf2761e5c6207b44e) と DXUT の固定リビジョンを各自の環境で取得する。[原本のハッシュ](../pipeline/faceworks/assets.json)を照合し、`sashiko-asset-cook` のプロジェクトとして変換する。原本、変換したモデル、NVIDIA のライブラリ、撮影画像は Git・配布用シェーダー・CI に含めない。

Infinite, 3D Head Scan by Lee Perry-Smith（[原配布のクレジット](https://github.com/NVIDIAGameWorks/FaceWorks/blob/1624b67e26b984d393f053fbf2761e5c6207b44e/samples/media/LPSHead/Infinite-Scan_License.txt)、[CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)）。Morgan McGuire と Guedis Cardenas による配布版を FaceWorks 経由で取得し、単位・UV の変換、曲率と材質マップの生成、再描画を行う。

リポジトリ直下で PowerShell を使う。`$work` は課題の生成物フォルダー。別の課題で再実行するときは ID を置き換える。`export` には新しい出力先を使う。既存の `assets` を使うときは `prepare.py` を省略できる。

```powershell
$main = Split-Path (git rev-parse --path-format=absolute --git-common-dir)
$work = Join-Path $main "task-runs/sashiko-xxxxx"
$tools = "examples/renderer-scenes/pipeline/faceworks"
$buildDir = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
$lab = Join-Path $buildDir "release/character-rendering-lab.exe"
$cook = Join-Path $buildDir "release/sashiko-asset-cook.exe"
python -m pip install -r "$tools/requirements.txt"
cargo build --locked --release -p sashiko-asset-cook
cargo build --locked --release -p renderer-scenes --bin character-rendering-lab --no-default-features --features character-lab,d3d12,memory-profiling
python -B "$tools/prepare.py" "$work" --cook "$cook"
python -B "$tools/reference.py" "$work" --build
```

`reference.py` は独立した作業コピーに撮影コードを追加する。参照画像が不要ならこの手順を省ける。NVIDIA 版は D3D11 の SSS と深部散乱を有効にし、テッセレーション、MSAA、GUI を無効にする。両実装とも表示変換の前に線形 RGB を保存する。カメラ、指向性光、一定の環境光、露出、表示変換を固定するが、シャドウ生成や材質実装には違いがある。

### 操作と設定の復元

```powershell
python -B "$tools/studio.py" "$work" --lab "$lab" --width 960 --api vulkan --technique forward
```

プリセットでモデル、カメラと照明を選ぶ。左ドラッグで周回、右ドラッグで平行移動、ホイールで距離を変える。主光源の方位・高さ・強度と環境光を変更できる。`Gaze X°`、`Gaze Y°`、`Pupil` は視線と瞳孔に対応する。`Converge on target` を有効にすると、指定した距離の一点に左右別の角度で視線を合わせる。

| 表示 | 使い方 |
|---|---|
| `A` | `pbr` は標準材質、`skin` は肌と眼球の基本方式、`extended` は角膜屈折とまぶたの遮蔽を追加 |
| `Skin diffusion` / `Sclera diffusion` | 肌と白目の散乱と影のぼかしを部位ごとに切り替える |
| `B` | PBR、事前に撮影した NVIDIA、基本方式のいずれか。NVIDIA はプリセットの位置と照明を保つ |
| `Split` / `Difference` | 左 B・右 A の境界を動かす。差分は表示 RGB の絶対差を 4 倍にしたもの |
| `Reset` / `Save A` | プリセットに戻す。保存は Ctrl+S でも可能。`captures` に PNG、RGBA16F と JSON が残る |

```powershell
$shot = Get-ChildItem "$work/captures/studio-*.json" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
& $lab --assets "$work/assets" --output "$work/replay" --replay $shot.FullName
```

`--replay` は保存時の撮影条件と API を使う。検証の有無は実行ファイルのビルド設定で決まる。リプレイに使うアセットと実行ファイルの版を揃える。

### 48 条件の撮影と比較

[固定条件](../pipeline/faceworks/shots.py)は両モデルの正面、斜め、横顔、耳、会話距離と、Ira の正面・斜めの眼球接写。各構図で主光、側光、逆光、環境光のみを撮る。`--width` の既定値は 1920、アスペクト比は 16 対 9。数値比較には既定解像度を使う。

```powershell
foreach ($variant in "pbr","skin","extended") {
    & $lab --assets "$work/assets" --output "$work/final-$variant" --variant $variant
    if ($LASTEXITCODE -ne 0) { throw "撮影失敗 $variant" }
}
python -B "$tools/evaluate.py" "$work" final-pbr final-skin final-extended --output "$work/metrics-final.json" --review
```

`evaluate.py` は集計前に参照画像の条件表と各撮影の JSON を読み、カメラと照明が固定条件に一致するか調べる。`--lamp` を使った撮影や別の解像度は別フォルダーに出力する。`metrics-final.json` は線形 RGB と輝度の誤差、表示輝度 SSIM、角膜の明点の位置を全画面・前景・部位別に記録する。

`$work/review.html` を開くと、参照画像と各方式の PNG を切り替えて比較できる。同じフォルダーにある画像を読み込むため、HTML と各撮影フォルダーは一緒に保管する。

`--shot ira-eye-key` のように名前の先頭で絞り込める。`--api` は `vulkan` または `d3d12`、`--technique` は `forward`、`forward-plus`、`deferred` を指定する。`--mask` で眉とまつ毛を半透明からマスクに変更する。`--lamp` は局所光を 1 個加え、`--no-shadows` は太陽の影を無効にする。

### 実機の計測と回帰試験

```powershell
foreach ($api in "vulkan","d3d12") {
    foreach ($mode in "forward","forward-plus","deferred") {
        $dest = Join-Path $work "perf-$api-$mode"
        & $lab --assets "$work/assets" --output $dest --api $api --technique $mode --bench
        if ($LASTEXITCODE -ne 0) { throw "計測失敗 $api $mode" }
        python -B "$tools/performance.py" $dest --require-zero
        if ($LASTEXITCODE -ne 0) { throw "計測結果を確認 $dest" }
    }
}
```

`--bench` は読み戻しと表示を外し、カメラ・主光源・視線・瞳孔を動かす。`--warmup 120 --frames 600 --repeats 3` が既定値。接写、会話距離、3 人の比較と、接写で各効果を 1 つずつ無効にした計 15 条件を測る。`--shot close-extended` で接写の拡張方式を選べる。`close-no-diffusion` は肌だけ、`close-no-sclera-diffusion` は白目だけ散乱を無効にする。`benchmark.json` に各フレームとメモリカウンター、`summary.json` に分位点と同じ構図の差を出力する。`--require-zero` には `memory-profiling` が必要。

原本を取得せずに実行できるテストもある。最後の 2 コマンドは Windows の実機で Vulkan と D3D12 の両方を使う。

```powershell
python -B "$tools/test_cook.py"
cargo xtask test -p renderer-scenes --no-default-features --features character-lab --bin character-rendering-lab
cargo xtask test --release -p sashiko-renderer --no-default-features --features vulkan,d3d12,development-validation --test pbr_gpu character_surfaces -- --ignored --test-threads=1
cargo xtask test --release -p sashiko-renderer --no-default-features --features vulkan,d3d12,memory-profiling --test pbr_gpu character_surfaces -- --ignored --test-threads=1
```

[材質の使い方](../../../docs/development/rendering.md#character-materials)・[マップと照明の設計](../../../docs/design/asset-pipeline.md#character-materials)・[画質・性能の結果](../../../docs/verification/renderer.md#character-rendering-lab)
