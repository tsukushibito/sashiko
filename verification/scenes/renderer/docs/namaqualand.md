# Namaqualand の生成と配信

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

<a id="namaqualand"></a>

## Namaqualand の岩場と花畑を歩く

Poly Haven の Blender シーンから岩場・花畑・遠景の低木を含む区画を作る。素材は CC0。配布ページの「Download the Blender Scene」から取得できる。公式 UE5 ショーケースは景観の比較に使う。[公式素材](https://polyhaven.com/collections/namaqualand)・[ライセンス](https://polyhaven.com/license)・[ショーケースと画像](https://www.fab.com/listings/295ed897-fe78-4711-a583-d9b80fde554a)

### 元素材からの再生成

Windows、Vulkan Ray Query、Python 3.11、Node.js を使います。[課題の出力先](../../../../docs/development/workflow.md#task-outputs)に `source` を作り、上の配布ページから入手した ZIP を `source/namaqualand.zip` として保存します。展開前に SHA-256 を照合してください。

```powershell

$source = Join-Path $taskRun "source"
$task = Join-Path $taskRun "namaqualand"
New-Item -ItemType Directory -Force $task | Out-Null

$python = ".tools/namaqualand-blender/Scripts/python.exe"
if ((Get-FileHash "$source/namaqualand.zip").Hash -ne "e2c61ac273ca291e7f0ddb0f27a4b22a8c2375133228d918c86169ad464a97e7") { throw "Namaqualand ZIP hash mismatch" }
Expand-Archive "$source/namaqualand.zip" $source
py -3.11 -m venv .tools/namaqualand-blender
& $python -m pip install bpy==4.2.0 numpy==1.26.4 opencv-python-headless==4.11.0.86 imageio-ffmpeg==0.8.1 psutil pywin32
npm install --prefix .tools/namaqualand-meshopt meshoptimizer@0.23.0
```

共有する形状と配置を取り出し、テクスチャ・空・環境照明・LOD を含むパッケージを生成する。地表の散布は Blender 座標の X が −5～6 m、Y が −15～0 m の範囲で全配置を使い、外側の 14 m では元の配置を決定的に間引く。地形と遠景の樹木は区画の外にも残す。色・法線・粗さ・抜きマスクを変換し、テクスチャの長辺は植生で 1,024、地形等で 2,048 texel に制限する。地面の多層シェーダーは単層のタイル材質に近似する。背景と環境光には同梱の Rogland Sunset 8K HDR を使う。背景には元の全天球を4096×4096の等面積 RGBA16F（128 MiB）に再投影して線形補間し、記録時の倍率を描画時に戻す。照明用には太陽中心から半径0.32°の円内を周囲の空で補い、取り出したRGB放射輝度を各画素の立体角で積分して指向光の方向・色・照度を求める。両エンジンが使う値とマップの倍率は `solar.json` に保存する。

```powershell
& $python verification/scenes/renderer/pipeline/namaqualand/export.py "$source/Namaqualand.blend" "$task/gltf"
& $python verification/scenes/renderer/pipeline/namaqualand/prepare.py $task "$source/textures/rogland_sunset_8k.hdr" .tools/namaqualand-meshopt/node_modules/meshoptimizer
cargo build --locked --release -p sashiko-asset-cook --features bake-vulkan
$cook = "target/release/sashiko-asset-cook.exe"
& $cook scene "$task/gltf/section.gltf" "$task/scene-only.json" "$task/package"
& $cook bake-budget "$task/package" "$task/budget.json" "$task/atlas"
& $cook attach-budget "$task/package" "$task/atlas"
python -B verification/scenes/renderer/pipeline/namaqualand/shaders.py "$task/package"
```

[照合手順](viewer.md#material-inventory)に従い、両 API の一覧を審査して
`SASHIKO_MATERIALS_VULKAN_SHA256` と `SASHIKO_MATERIALS_D3D12_SHA256` を設定する。
同じ値を配布用 ZIP の作成時にも使う。

```powershell
cargo build --locked --release -p renderer-scenes --features scene-viewer,d3d12,vulkan --bin scene-viewer
target/release/scene-viewer.exe "$task/package" rock --walk-route verification/scenes/renderer/assets/namaqualand/walk.json
```

生成した `recipe.json` を `scene` に渡すと、形状の cook から表面ページとプローブの公開までを一括実行できる。分割実行には `scene-only.json` と `budget.json` を使う。

Namaqualand の植物は、太陽の直射光と影を描画時に計算し、間接光の拡散成分を照度プローブから、環境の鏡面反射を反射プローブから受ける。地形と岩は表面ライトマップを使う。植生の受光指定をベイカーに渡し、照度の分割と反射の配置には共通の容量上限を使う。[花・葉の同視点比較](../../../../docs/verification/lightmaps.md#namaqualand-vegetation-lighting)

R で30秒の固定経路と自由移動を切り替える。Home で初期視点に戻り、L で通常と最高詳細を切り替える。F12 で現在のカメラの PNG を作業ディレクトリに保存する。自由移動では WASD で前後左右へ移動し、矢印キーで視線を変える。Esc で終了する。静止画の視点名は `rock`、`flowers`、`vista`。最高詳細は書き出した各配置の元形状、通常は同じ位置・材質・テクスチャで距離に応じて簡略形状を使う。どちらも対象資産を起動時に常駐させる。

```powershell
$viewer = "target/release/scene-viewer.exe"
& $python verification/scenes/renderer/pipeline/namaqualand/measure.py $viewer $task --mode still
& $python verification/scenes/renderer/pipeline/namaqualand/measure.py $viewer $task --mode timing
& $python verification/scenes/renderer/pipeline/namaqualand/measure.py $viewer $task --mode profile
& $python verification/scenes/renderer/pipeline/namaqualand/measure.py $viewer $task --mode movie
& $python verification/scenes/renderer/pipeline/namaqualand/compare.py "$task/evidence"
```

NVIDIA GPU を使い、計測中はほかの GPU 作業を止める。各モードで VSync 無効・1920×1080 のウィンドウを開き、1周ウォームアップした後に3周測る。`profile` は別走行で GPU タイムスタンプを有効にする。動画は同じ時刻を 24 fps で記録する。対話表示のフレーム時間は `timing` に保存する。`package` は再生用で、`gltf` と `*.rgb8` は変換・比較用の中間データ。結果を保存した後は元の ZIP とレシピから再生成できる。[実機検証の結果](../../../../docs/verification/scenes.md#namaqualand)

<a id="display-route"></a>

### 歩行中の自動露出を測る

上で生成した `$task/package` と、D3D12 と Vulkan を有効にした `scene-viewer` を使います。[固定経路](../assets/namaqualand/walk.json)を 30 秒間、毎秒 30 フレームで進め、同じフレームの露出を比較します。表示変換は Neutral、補正は 0 EV です。

```powershell
$viewer = "target/release/scene-viewer.exe"
$route = "verification/scenes/renderer/assets/namaqualand/walk.json"
$recipe = "$task/neutral-auto.json"
$exposures = @{}
'{"curve":"neutral","compensation_ev":0}' | Set-Content -Encoding utf8NoBOM $recipe
foreach ($api in "vulkan","d3d12") {
    $report = "$task/exposure-$api.json"
    & $viewer --api $api "$task/package" rock --display-route $route 30 forward-plus $recipe $report
    if ($LASTEXITCODE) { throw "Exposure capture failed ($api)" }
    $frames = Get-Content -Raw $report | ConvertFrom-Json
    if ($frames.Count -ne 900 -or $null -in $frames.base_ev) { throw "Incomplete exposure data" }
    $exposures[$api] = $frames.base_ev
    $frames | Measure-Object -Property base_ev -Minimum -Maximum
}
0..899 | ForEach-Object {
    [Math]::Abs($exposures.vulkan[$_] - $exposures.d3d12[$_])
} | Measure-Object -Maximum
```

JSON には `frame`、露出の `base_ev`、Graph の GPU 時間 `graph_gpu_ms` が入ります。露出の読み戻しを省いた時間を測る場合は [測光と撮影の設定](../../../../docs/development/renderer-examples.md#camera-display)の `--timing-route` を使い、出力先を分けます。[実機での測定値](../../../../docs/verification/renderer.md#camera-display)

### Windows 配布版

Windows 11 x64 で D3D12 または Vulkan を使います。配布物のランチャーが ZIP のハッシュを照合し、初回にローカルへ展開します。出典と利用条件は ZIP 内の `attribution.json` と `notices/` に同梱します。

配布担当者は本節の手順で構築した歩行シーンと製品構成のビューアから、次のコマンドでローカル配布用の新規フォルダを生成できる。

```powershell
python -B verification/scenes/renderer/pipeline/namaqualand/package_windows.py "$task/package" target/release/scene-viewer.exe namaqualand-v1 "$taskRun/Namaqualand-v1"
```

### アプリに組み込む

メッシュと画像を段階的に読む開発用シーンは、固定常駐の歩行パッケージから新しい出力先へ生成する。既定では最低詳細の画像は最長辺512 px、原型の追加予算は768 MiB・40件、転送予算は1回32 MiB。動作の比較には両パッケージに同じカメラ経路を渡す。ストリーミング版への変換と Windows 用 ZIP の作成は、元の `display.json` と、AgX を選んだ場合の `agx-base.rgba16f` を引き継ぐ。

```powershell
python -B verification/scenes/renderer/pipeline/namaqualand/prepare_stream.py "$task/package" "$taskRun/stream" --route verification/scenes/renderer/assets/namaqualand/walk.json
python -B verification/scenes/renderer/pipeline/namaqualand/shaders.py "$taskRun/stream"
# 一覧が変わった場合は再審査してビューアーを再ビルドする。
target/release/scene-viewer.exe --api d3d12 "$taskRun/stream" rock --walk-route verification/scenes/renderer/assets/namaqualand/walk.json
```

既存アプリでは `SceneLoad::open(&package, "rock", extent)?` で初期データを読み込む。
[`scene-viewer` の初期化例](../src/bin/scene_viewer/setup.rs)のように、アプリの Windows ウィンドウ、描画 API、`load.camera()`、`load.assets()` とシェーダーを使って `WindowRenderer` を作る。フレーム数は `load.frame_slots()` 以上を確保する。
次の例は初期転送から描画までの流れを示す。`extent` はクライアント領域のピクセル寸法。

```rust
let mut scene = load.upload(&mut renderer, WindowRenderer::load_surface_lighting)?;
renderer.prepare_scene(scene.assets())?;

// 描画イベントごとにアプリのカメラを適用する。
let pose = scene.named_view();
renderer.set_camera(pose.camera(extent, [0.02, 1500.0])?.camera);
scene.advance_streaming(&mut renderer, &pose, extent, false)?;
renderer.draw(|frame| {
    scene.select_lods(&pose, frame.scene_view().extent[1]);
    if let Some(film) = scene.film_output(frame.scene_view()) {
        frame.draw_film(scene.input(), film)?;
    } else {
        frame.draw_scene(scene.input(), 1.0)?;
    }
    Ok(())
})?;
```

イベントループではサイズ変更を `renderer.resize(extent, scene.assets())` に通知し、準備中のフレームは次の描画イベントで再試行する。終了時は `renderer.into_runtime()` と `scene.release(&mut runtime)` で資源を解放する。[入力・リサイズ・終了処理を含む実装](../src/bin/scene_viewer/window.rs)

<a id="namaqualand-contact"></a>

### Namaqualandの岩と地面を同じ形状で比較する

生成したパッケージと同じ順序の `section.gltf` を使い、岩・崖・地面の 19 メッシュを元の詳細度に固定します。ベイク後のパッケージでは `lighting-inputs/` 内の、現在の `scene.json` の SHA-256 に対応する元の配置を照合します。元の入力がない場合や素材名・インデックス数が違う場合は、この課題で上の手順から再生成してください。

```powershell
$aligned = Join-Path $taskRun "aligned"
python -B verification/scenes/renderer/pipeline/namaqualand/prepare_contact_reference.py "$task/package" "$task/gltf/section.gltf" $aligned
& $viewer --api vulkan $aligned rock
```

[接線と UV の比較条件](../../../../docs/verification/scenes.md#namaqualand-tangents)を揃えて判定します。
