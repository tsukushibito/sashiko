# 水彩レンダラーと Watercolor Lab

[sashiko-renderer-watercolor](../../crates/sashiko-renderer-watercolor/src/lib.rs) は、
不透明な 3D メッシュを紙と顔料の色で描く。Vulkan、Windows の D3D12、
[ブラウザーの WebGPU](#watercolor-webgpu) に対応する。
[Watercolor Lab](../../verification/scenes/watercolor/src/lib.rs) は花をスキニングで揺らし、
花瓶、果物、布と一緒に描く。メッシュと動きはすべて実行時に生成する。

<a id="watercolor-cook"></a>

## 最初の一枚

Windows x64 の Vulkan SDK 1.4.341.1 と Python 3.11 で次を実行する。
[課題別の出力先](../development/workflow.md#task-outputs)を `$taskRun` に設定しておく。
[GPU の共有時](../development/testing.md#shared-gpu)は描画コマンドを同じ排他区間で実行する。

```powershell
cargo xtask shaders watercolor --with-output
cargo run --locked --release -p watercolor-lab --no-default-features --features vulkan -- vulkan --capture "$taskRun/flowers.png"
```

水彩の 25 段（追加機能を含む）と共通の SDR 出力 4 種を API ごとに `crates/sashiko-renderer-watercolor/cooked/` へ書く。
縮小用の `reduce.frag` と合成時の入力が加わったため、旧版の出力がある場合も再クックする。
既定の `--backend native` は Vulkan と D3D12 を生成する。`vulkan`、`d3d12`、`webgpu` で
一つ、`all` で全形式を選べる。`webgpu` 単独では [WGSL 変換](../development/shaders.md#webgpu-用-wgsl-の生成と検証)
に必要な SPIR-V を一時領域で補える。
別のディレクトリにクックするときは `--output` を指定し、実行時に `SASHIKO_WATERCOLOR_ROOT` を同じ場所に設定する。
`--with-output` では共通の SDR 出力もクックする。WebGPU では Lab が花の変形に使う
`skin.comp.wgsl` も含む。水彩の 25 段だけが必要なら `--with-output` を省ける。
`cargo xtask shaders watercolor --with-output --verify` はクック済みの内容を SDK なしで照合する。

<a id="watercolor-webgpu"></a>

## ブラウザーで描く

上記のクック環境に `wasm32-unknown-unknown` ターゲットを追加し、
`Cargo.lock` に一致する `wasm-bindgen` コマンド（検証時は 0.2.130）を PATH に通す。
例えば Windows x64 用のツールを `.tools/wasm-bindgen-0.2.130-x86_64-pc-windows-msvc/`
に展開した場合は、次のように実行中の PowerShell でだけ PATH に加える。

```powershell
$env:PATH = "$PWD\.tools\wasm-bindgen-0.2.130-x86_64-pc-windows-msvc;$env:PATH"
wasm-bindgen --version
```

次の例は水彩だけをビルドする。

```powershell
rustup target add wasm32-unknown-unknown
cargo xtask shaders watercolor --backend webgpu --with-output
cargo xtask verify watercolor-webgpu --output "$taskRun/lab" --serve 8080
```

Windows の Chrome または Edge で [ローカルの Lab](http://127.0.0.1:8080/) を開く。
ドラッグで回転し、ホイールで拡大・縮小する。再生を止めるとスライダーで 4 秒のループ内の
時刻を指定できる。表示を切り替えて下塗りや深度を確認し、10 項目の水彩効果を調整する。
制御マップはネイティブ版と同じ RGBA8 PNG を使える。`PNG を保存` は選択した解像度で
現在の姿勢を描き、ブラウザーのダウンロード先に保存する。

`--serve` を省くと `$taskRun/lab/site/` に静的ファイルを作って終了する。
再度開くときは同じ出力先に `--no-build --serve 8080` を指定する。
別のホストではこのディレクトリだけを HTTPS で配信し、Wasm の MIME 型を `application/wasm`、
`.mjs` の MIME 型を `text/javascript` にする。
実行時には SDK とローカルファイルシステムを使わない。
Lab の既定の Cargo 機能はネイティブ向けで Vulkan を含む。Wasm のライブラリだけを
直接検査するときは、上のツールと同様に `--no-default-features` で機能を選ぶ。

```powershell
cargo check --locked --lib -p watercolor-lab --target wasm32-unknown-unknown --no-default-features --features webgpu
```

同じ構図で PBR と切り替える場合は `--pbr-compare` を付ける。
比較用の [Forward+ プロファイル](../../verification/scenes/watercolor/web/materials.json) から
必要な標準シェーダーと材質をクックし、[材質の承認済み一覧](../../verification/scenes/watercolor/web/materials-webgpu.review)と照合する。

```powershell
cargo xtask verify watercolor-webgpu --output "$taskRun/comparison" --pbr-compare --serve 8080
```

サーバーなしで持ち出す場合は `--single-file` を指定する。
Wasm、シェーダー、JavaScript、スタイルを同梱した `watercolor-lab.html` が
`site/` と同じ階層にできる。WebGPU を利用できる Chrome または Edge で直接開く。
ローカルファイルで WebGPU を使えない環境では上記の `--serve` を使う。

```powershell
cargo xtask verify watercolor-webgpu --output "$taskRun/comparison" --pbr-compare --single-file
```

[Lab の画面](../../verification/scenes/watercolor/web/lab.js)は
[`BrowserHost`](../design/game-engine.md#browser-host) の `run()` で更新する。
ホストは `site/` と単一 HTML の両方に含まれる。時間を止めて設定を変えると
`invalidate()` が次の描画を予約する。アプリ側で花の再生時刻、カメラ、画材を指定する。

[Wasm 側](../../verification/scenes/watercolor/src/browser.rs)は Canvas と同じデバイスで
Graph を実行する。`SdrOutput::capture` の符号化済み RGBA8 画像を出力に指定し、
[`FramesInFlight`](../design/renderer-pipelines.md#frames-in-flight) の Canvas 用 API で
描画と表示をまとめて提出する。花の変形には
`ComputeSkinProgram` を使い、頂点とウェイトを GPU に常駐させて毎回の姿勢を関節行列で渡す。
ネイティブ版の Lab は引き続き CPU で変形する。

ブラウザー版の `draw()` は完了分を回収してから、最大 2 枚まで提出する。
毎回の `requestAnimationFrame` で描くのは 1 枚まで。2 枚とも未完了の場合や
Canvas が利用できない場合は `false` を返す。ホストは次の機会に再生時刻を進めず最新の姿勢を描く。
`ready()` は未完了の描画がなくなると `true` を返す。一時停止時も回収が終わるまで呼ぶ。
PNG の保存、解像度・FXAA・制御マップの変更、終了時は未完了の描画をすべて回収する。
CPU への読み戻しは PNG を要求したときだけ行う。
デバイスを喪失した場合はページを再読み込みする。

### ブラウザーでの検証と計測

Python の Playwright とインストール済みの Chrome または Edge を使う。
Edge 159 では Playwright 1.49.1 で起動直後に終了したため、CI と同じ 1.65.0 で確認した。
次の例ではリポジトリの `.tools/` に分けて導入する。

```powershell
python -m pip install --target .tools/playwright-1.65.0 playwright==1.65.0
$env:PYTHONPATH = (Resolve-Path .tools/playwright-1.65.0).Path
```

`--channel chrome` と `--channel msedge` はどちらも実機アダプターを要求する。
次の例では開発検証、配布構成の時間、メモリ計測を別の出力先に分けている。

```powershell
cargo xtask verify watercolor-webgpu --output "$taskRun/checks" --channel chrome --development-validation --pbr-compare
cargo xtask verify watercolor-webgpu --output "$taskRun/timing" --channel chrome --playback --warmup 120 --frames 3000
cargo xtask verify watercolor-webgpu --output "$taskRun/offline" --channel chrome --single-file --playback --warmup 120 --frames 3000
cargo xtask verify watercolor-webgpu --output "$taskRun/timing" --channel chrome --no-build --warmup 120 --frames 3000
cargo xtask verify watercolor-webgpu --output "$taskRun/memory" --channel chrome --warmup 120 --frames 600 --memory-profiling
cargo xtask verify watercolor-webgpu --output "$taskRun/timing" --channel msedge --no-build --warmup 120 --frames 3000
```

`--no-build` は同じ課題で生成済みの `site/` を使う。ビルド時の機能を変える場合は作り直す。
`--frames` を省くと [操作と固定姿勢の試験](../../verification/scenes/watercolor/web_check.py)を行い、
指定した出力先の `chrome/` または `msedge/` に PNG と `report.json` を保存する。
固定姿勢では、提示直後の Canvas と PNG に保存した画像の全画素を照合する。
同じターンで異なる姿勢を 2 枚提出し、3 枚目が見送られ、最後の姿勢が保存されることも確認する。
[外部のループから駆動する試験](../../verification/scenes/watercolor/web/external.js)では
表示サイズがゼロのときの見送り、サイズ不一致による提出失敗からの復帰、停止後の再試行と回収も確認する。
`--single-file` も指定すると、通常の操作試験に続いてネットワークを無効化し、
単一 HTML を直接開いて操作し、両方で保存した PNG の一致を検査する。
`--development-validation` では同時に描いた 2 台のカメラ、平行投影、折り目、
乾いた境界と細線を表示変換前の RGBA16F でも検査する。

`--frames` を指定した[計測](../verification/renderer.md#watercolor-webgpu-results)では
1920×1080、FXAA 有効で花を動かす。PNG は保存しない。

- `--playback` を付けると、配布版の再生ボタンを押し、キューの完了待ちを追加せずに
  `playback.json` を記録する。既定ではローカル配信、`--single-file` を併用すると
  ネットワークを無効にして単一 HTML を直接開く。結果の `source` で両者を区別できる。
  `submissions_per_second` は最初から最後の `GPUQueue.submit`
  までの秒数で提出間隔の数を割った値。`raf_per_second` は同じ区間のブラウザーの更新頻度、
  `skipped_raf` はコールバックが来ても提出しなかった回数。ブラウザー自体が更新しなかった
  時間は見送り回数に入らない。長い間隔は `submission_interval_ms` の分布と
  25 ms 超の回数で確認する。モニターに表示された時刻は測っていない。
- `--playback` を省くと、1 枚ずつ Canvas へ提出し、キューの完了通知を待って回収する。
  `measurement.json` に各区間の時間と、計測用ビルドではメモリの集計を記録する。

1 枚ずつ測るときは、花の姿勢を毎回 1/60 秒進める。
時間は提出まで、完了通知と回収まで、連続する描画の開始間隔に分ける。
初期設定、801×451 への変更、元の寸法への復帰も別に測る。
メモリ計測時は Rust のヒープ操作と、ブラウザーに対する資源作成などの呼び出しを数える。
表示先の取得、Graph の構築、回収時のヒープ操作、Wasm メモリの拡張、再利用する資源の
作り直しや重複した提出を検出するとエラーになる。提出と非同期コールバックを含む
全区間でヒープ操作が残る場合は `rust_heap_free` が `false` になり、件数を表示する。

## 視点と時刻をそろえて比べる

比較用の `pbr-compare` 機能はネイティブ版 Lab の既定機能に含まれる。
[標準シェーダー](../development/shaders.md#sample-cook)と手続き材質を追加で準備する。
次の撮影では `vase.png` と `vase-pbr.png` に同じ時刻、カメラ、光の方向を使う。
光の応答と画材はそれぞれの描画方式で選ぶ。

```powershell
cargo xtask shaders cook
cargo xtask shaders materials --project renderer
cargo build --locked --release -p watercolor-lab --features d3d12,presentation
$lab = "target/release/watercolor-lab.exe"
& $lab vulkan --capture "$taskRun/vase.png" --compare --time 0.75 --size 1920x1080
& $lab d3d12 --window --size 1280x720 --snapshots "$taskRun/shots"
```

水彩専用のウィンドウは `--no-default-features --features vulkan,presentation` でビルドする。
PBR のみを撮影する場合は `--compare` を外して `--pbr` を付ける。
`--orbit 0.04,0.215,7.88` は初期の方位角、仰角、距離で、角度の単位はラジアン。
`--time` は秒。花は 4 秒周期で動く。

| 操作 | 動作 |
| --- | --- |
| 左ドラッグ、ホイール | 注視点の周りを回る、距離を変える |
| Space、Tab | 動きを止める・再開する、PBR と水彩を切り替える |
| ← →、↑ ↓、Enter | タイトルに表示する効果を選び、強さを調整し、オン・オフする |
| D、R | 中間結果を順に表示する、起動時の設定に戻す |
| S、Esc | `--snapshots` の保存先に現在の表示内容を撮影する、終了する |

`--set bleeding=0 --set edge=1.4` のように複数指定できる。各値は 0〜2 で、既定値は 1。
`shadows`、`dilution`、`cangiante`、`turbulence`、`tremor`、`bleeding`、`edge`、
`distortion`、`granulation`、`roughness` の順に影、希釈、光による色相変化、
顔料のむら、輪郭の揺らぎ、にじみ、縁の濃淡、歪み、粒状感、紙の凹凸を変える。
`--view` には `painting`、`wash`、`controls`、`depth`、`bleed`、`edges`、`paper`、`shadows` を指定する。
表示は線形 SDR、PNG は sRGB。中間結果も同じ出力変換を通す。
画素の値を直接調べるには `--no-fxaa` で輪郭のアンチエイリアスを切る。

## 花びらの制御マップを描き替える

```powershell
& $lab --write-control "$taskRun/petals.png"
& $lab vulkan --control "$taskRun/petals.png" --capture "$taskRun/control.png" --view controls
& $lab vulkan --neutral --capture "$taskRun/plain.png"
```

`--write-control` は花びらの既定マップを書き出す。UV0 の横方向が花びらの幅、縦方向が根元から先端。
`--control` は花びらに使うマップを置き換え、`--neutral` は壁と卓上も含めて制御マップを外し、材質の値をそのまま使う。
Lab は 1 枚の RGBA8 PNG を各辺 4096 画素まで読み込む。色変換やアルファの乗算を行わず、
各バイトを独立した値として使う。透明画素の RGB を保持するエディターで編集する。

| チャンネル | 0 | 128 | 255 |
| --- | --- | --- | --- |
| R | 紙による歪みと輪郭の揺らぎを抑える | 基準 | 約 2 倍 |
| G | 粒状感を抑える | 基準 | 約 2 倍 |
| B | 乾燥 | 材質の湿り気 | 最大の湿り気 |
| A | 紙を残す | 材質の顔料濃度 | 約 2 倍 |

`controls` には材質を反映した歪み、粒状感、湿り気を RGB で表示する。
不透明な面の A を 0 にするとその面で紙の色が見える。背面の物体は引き続き深度で隠れる。

## 自分のシーンに水彩を組み込む

[Lab の実装](../../verification/scenes/watercolor/src/artist.rs)と
[共通のビュー契約](../design/renderer-pipelines.md)に沿って、起動・変更とフレーム処理を分ける。

1. `WatercolorPrograms::load(config.shader_format(), root)` でレビュー済みのバイナリを読む。
   独自のアセットストアなら `WatercolorPrograms::import` に同じ名前のファイルを供給する。
   Wasm では水彩クレートの `webgpu` 機能を有効にし、`ShaderFormat::Wgsl` と
   `webgpu/` 内の各ファイルのバイト列を渡す。シェーダーの検証は取り込み時に完了する。
   `WatercolorPipeline::<E>::new(programs, max_objects, shadow_side)` に影だけの個体も含めて容量を渡す。
   入力数が上限を超えたら `GraphError::capacity()` の `Draws` から上限と必要数を取得できる。
2. `ViewRenderer<WatercolorScene<E>>` の `prepare_pipeline` にパイプライン、寸法、同時ビュー数、
   `None`、`Preparation` を渡す。メッシュ、ポーズ、出力先は別に予約する。
   各マップも `ControlMap::reserve_upload` で登録し、ステージングに行ピッチを含む転送容量を確保する。
3. `initialize_pipeline` と `ControlMap::upload` が返す提出の完了を回収する。
   WebGPU では `Runtime::wait_for_webgpu_frame` で非同期に待つ。
   `WatercolorMaterials` を作り、各 `Instance<E>` のスロットに
   `WatercolorMaterial::new([r,g,b])` を `bind` する。RGB は線形 Rec.709。
   `control` には `Option<ControlMap>` を渡す。複製して複数の材質で登録の所有権を共有できる。
4. `WatercolorCamera::new(camera)` に光、影の中心と半径、効果の設定を与え、
   `register_view` と `prepare_all` を呼ぶ。`E` はアプリ側で使う拡張データ。
   `MaterialSlot` が共通なら、同じ個体に水彩と PBR の別々の材質表を適用できる。
   材質を差し替えるときはテーブルを再束縛し、再び組み合わせを準備する。
5. 各フレームで `begin_host_frame`、`draw_scene` を呼ぶ。得られた
   `ViewImages.color` は表示用の線形 RGBA16F なので、`SdrProgram::write` で一度だけ符号化する。
   `finish_recording` の後に Graph を提出し、受理票で `publish` する。
   `ViewImages.depth` と `--view depth` は輪郭の揺らぎと紙の歪みを適用する前の深度。
   仕上がりの輪郭とは数画素ずれる場合がある。下塗りと仕上がりを比べるときは
   `--set tremor=0` で揺らぎも切る。
6. 終了時には未完了の提出を回収し、ドライバーを `clear` してマップの所有権を返し、
   メッシュの `release_gpu` とランタイムの `collect_released_images` を呼ぶ。

制御マップの各フレームでの再アップロードは不要。静的メッシュとスキニングは
`SurfaceVertex` の 48 バイト形式、UV0、1 サンプル、両面不透明の三角形に対応する。
独自の描画方式は [水彩のパス構成と制限](../design/renderer-pipelines.md#watercolor)を参照。

<a id="watercolor-points"></a>

### 点光源で面を照らす

ワールド座標の位置、届く半径、線形 RGB（各成分 0〜1）、強さ（0〜16）を指定する。
`WatercolorCamera::new` は点光源なしで始まる。毎フレーム、描画する前に
`CameraView` のカメラを更新できる。

```rust
use sashiko_renderer_watercolor::{WatercolorCamera, WatercolorPointLight, WatercolorPointLights};

let mut watercolor = WatercolorCamera::new(camera);
watercolor.points = WatercolorPointLights::new(&[WatercolorPointLight {
    position: [-1.0, 1.2, 0.0],
    radius: 3.0,
    color: [1.0, 0.42, 0.12],
    intensity: 1.6,
}])?;
```

1 ビューあたり最大 `WatercolorPointLights::CAPACITY`（24 灯）。
超過や不正な入力は作成時にエラーになる。半径は正で、二乗の逆数を通常の
単精度浮動小数点数で表せる値を使う。消灯時は `watercolor.points = Default::default();` で
元の下塗りへ戻せる。どちらの設定も描画の再準備は不要。

点光源は影を落とさない。光源に背を向けた面と範囲外の面には作用しないが、
遮蔽物の向こうの面には光が届くことがある。表示する範囲に合わせて光源を選び、
半径を調整する。半径が重なる場所でも色を足して白く塗りつぶさず、
[下塗りの段階で顔料を明るくする](../design/renderer-pipelines.md#watercolor)。
実機試験では 1 枚の板の手前、奥、左右に点光源を移し、消灯後まで画素を照合する。

<a id="watercolor-reflection"></a>

### 水平な面に景色を映す

[平面反射](../design/renderer-pipelines.md#watercolor-reflection)を使うビューでは、
通常のパイプラインを `PlanarPipeline` に渡し、`ViewRenderer<PlanarScene<E>>` に登録する。
`PlanarPrograms::load` または `import` は通常の 8 段に加えて `mirror.frag` と
`water.frag` を使う。通常の `WatercolorPipeline` だけならこの追加分の読み込みと予約は不要。

次の例では、個体の `surface` に `ReflectionRole` を直接入れる。
独自の拡張データがある場合は最後の関数で分類する。個体の数には影だけ、
映り込みだけのものも含める。例では 512 個のうち反射元を最大 256 個、
受け面を最大 4 個とし、2 種類の描画寸法を準備する。

```rust
use sashiko_renderer_watercolor::{
    PlanarPipeline, PlanarPrograms, ReflectionRole, WatercolorPipeline,
};

let base = WatercolorPipeline::<ReflectionRole>::new(programs, 512, 1024)?;
let pipeline = PlanarPipeline::new(
    base, PlanarPrograms::load(format, root)?,
    &[[640, 360], [320, 180]], 256, 4, |obj| obj.surface,
)?;
```

- `ReflectionRole::Surface` は水面。上面の不透明メッシュを水平に作る。
  下塗りと同じ材質、UV、制御マップを使う。映す範囲の外は元の色になる。
- `Source` は映る個体。画面外にあるものもシーンに残し、主視点では不要なら
  `camera_visible = false` にする。影の指定は独立している。
- `Excluded`（既定）は映らない。水面の上に描きたい小物などに使う。

カメラは `CameraView<PlanarCamera>`。以下は高さ 1.5 の楕円の例。
`base_camera` は `WatercolorCamera`。波の位相や輪の半径はアプリケーションで更新する。

```rust
use sashiko_renderer_watercolor::{
    PlanarCamera, PlanarReflection, ReflectionSettings, SurfaceRipple, SurfaceWave,
};

let settings = ReflectionSettings {
    center: [0.0, 1.5, 0.0], half_size: [4.0, 2.0], ellipse: true,
    strength: [0.2, 0.55], blur: 2.0, ..Default::default()
};
let waves = [SurfaceWave { k: [2.0, 1.0], phase: 0.8, amplitude: 0.01 }];
let rings = [SurfaceRipple { center: [1.0, 0.0], radius: 0.7, width: 0.2, slope: 0.1 }];
let camera = PlanarCamera {
    base: base_camera,
    reflection: Some(PlanarReflection::new([640, 360], settings, &waves, &rings)?),
};
```

`center` は XYZ、`half_size` は XZ の半径または矩形の半幅。`edge_width` は
縁で波を弱める幅。`strength` は真上、水平に近い角度の順に 0〜1。
`point_response` は水面の範囲内で点光源から直接受ける光の倍率（0〜1、既定値1）。
反射元の物体には元の強さの光を当てる。
`tint` は線形 RGB の倍率（各 0〜1）。`blur` と `streak` は画面の画素単位で指定する
横のにじみと明部の縦の広がり。`distortion` は波の傾きによる横と縦のずれの倍率。
`k` は XZ 各軸での単位距離あたりの角度、`phase` はラジアン。`width` は
輪の中心線からゆがみが収まるまでの距離。最大 8 波、48 輪。
同じカメラで寸法、範囲、濃さ、波、各個体の分類をフレームごとに切り替えられる。
水面が視野に入らないときは `reflection: None` にして追加の転送と描画を省く。

[実機試験](../../verification/scenes/watercolor/src/studio/tests/views/reflected.rs)では
直交・透視両方で色の付いた板を映す。次節のネイティブ試験と、
開発用の検証を有効にしたブラウザー試験で同じ画素と輪の移動を確認できる。

<a id="watercolor-measure"></a>

## 動きと負荷を再現する

```powershell
& $lab vulkan --sequence "$taskRun/frames" --tour
& $lab vulkan --measure 3000 --warmup 120 --samples "$taskRun/vulkan.csv"
cargo xtask test --release -p watercolor-lab --no-default-features --features vulkan,d3d12,development-validation,graph-diagnostics --lib -- --ignored --test-threads=1 --nocapture
```

`--sequence` は 60 Hz で 4 秒間、`frame-000.png` から `frame-239.png` までの 240 枚を保存する。
`--tour` を外すと視点が固定される。`--measure` は画面への表示と PNG 保存を省き、
毎フレーム、アニメーションの更新から GPU 完了と資源の回収までを測る。`--samples` は計測後に
ナノ秒単位で出力する。CPU の実行時間はグラフ構築とランタイムの処理時間の和。
`wait_call_ns` は完了処理と重複するため、その和には加えない。
実機試験では偶数・奇数寸法での前景の保護、細線の移動、乾湿の境界、折り目、
平行投影の横移動、RGBA 各成分の独立性、紙の固定、同じ姿勢の再現を確認する。
比較用のシェーダーも準備した場合は、上の試験から `--no-default-features` を外すと
水彩と PBR を交互に切り替える。ウィンドウ検査には `--window --smoke --snapshots DIR` を使う。
`memory-profiling` 機能を付けたビルドはウォームアップ後の各フレームでヒープ操作と GPU 資源の作り直しも検査する。
[実機の結果と測定範囲](../verification/renderer.md#watercolor-lab)も参照。

## シェーダーの変更と照合

`cargo xtask shaders watercolor --sources-only` は HLSL、インクルード、クック処理とツールチェーンのピンを調べる。
変更時は `cargo xtask shaders watercolor --candidate "$taskRun/review"` で全形式とネイティブの
リフレクションを課題用領域に生成する。`spirv-val`、SPIR-V と DXIL の入力・出力、定数、リソースの照合、
Naga による WGSL の再読込とバインドの照合を通した後、
[各シェーダー](../../crates/sashiko-renderer-watercolor/shaders/)と
[プログラムの契約](../../crates/sashiko-renderer-watercolor/src/programs.rs)を見比べる。
読み取り範囲、全サンプラーの組み合わせ、定数の静的参照、出力と副作用を確認してから
`shaders.sha256` を更新して再クック・再ビルドする。通常のクックは承認内容を変更しない。

## 不透明な個体のまとめ描き

同じ形状、部分範囲、姿勢、材質、可視性、影と反射の役割を持つ隣り合う個体を一緒に描くには、
従来の初期化後に pipeline.batched(BatchPrograms::import(format, read)?)? を使う。
通常の10段のほかに cast.vert、batch.vert、batch.frag、reflected.frag を配布する。
group_opaque() は同じ深度に異なる色を重ねない場面用。順番を保持する既定の動作から
形状と材質による並べ替えに切り替える。受け面はまとめない。

まとめ描きでは個体の入力位置、材質の世代、色と変換を参照して、前回と同じ描画定数を再利用する。
影行列が変わると投影定数を再計算する。整列する場合、キーの変わった個体だけを並べ直す。
領域は初期化時の個体上限に従って確保する。フレームをまたぐ Graph への参照は持たない。

<a id="watercolor-dither"></a>

### 個体ごとのディザ抜き

まとめ描きの主カメラで、個体ごとに残す画素の割合を指定できる。
例えば個体の拡張データに `coverage: f32` を持たせた場合は次のように登録する。
近くの影を使う場合は `with_detail` を先に呼ぶ。

```rust,ignore
let pipeline = pipeline.with_dither(format, read, |obj| obj.surface.coverage)?;
```

0 で全画素を抜き、0.5 で半分、1 で全画素を残す。範囲外は 0〜1 に収め、NaN は 1 として扱う。
16×16 の Bayer 配列を画面に固定し、同じ画素では個体をまたいで同じしきい値を使う。
抜いた画素には深度も書かない。影、平面反射の反射元と受け面には適用しない。
後段のにじみや紙の凹凸で、最終画像の点の濃さは変わり得る。

`dither.vert` と、通常は `dither.frag`、近くの影には `ditherDetail.frag`、
その照明検査には `ditherInspect.frag` を追加で配布する。
登録しなければ追加の読み込みも個体ごとの処理もない。
登録時は個体ページの `controls.x` に被覆率を毎回書き、希釈には元の描画定数を使う。
被覆率による描画の分割はない。カメラに表示する個体がすべて不透明なら通常の塗りを使う。
[実機での照合と予約量の検査](../verification/renderer.md#watercolor-dither)も参照。

## 近くの影を細かくする

BatchPipeline に with_detail(DetailPrograms::import(format, read)?, config)? を適用する。
config は Rc<Cell<NearShadow>>。描画を記録する直前に center、radius、blur、transition を
ワールド単位で設定する。半径は全体より小さく、混合幅は半径以下。near.vert、detail.frag、
detailMirror.frag を追加する。反射元にも同じ影を適用し、水の受け面は従来の全体影を使う。

## 拡散反射の受光

近景を準備した BatchPipeline に with_indirect(colors) を渡すと
Rc<Cell<Indirect>> に設定した Indirect::hemispheres(sky, ground) を面の向きで混ぜる。

Indirect::ambient は任意の箱の上側と隅で光を弱める。第4引数は半球色に足す局所色の係数で、
先頭8灯を使う。exposed で受光倍率と明部の圧縮量を指定できる。屋外では ground_levels に3枚までの水平面の高さと減衰幅を設定できる。
BounceView::Irradiance と Contribution は Wash ビューに合わせ、入射量と顔料に返す量を区別する。使い終えたら Painting に戻す。

### 接地の陰

with_detail の後に with_contact(ContactProgram::import(format, read)?, radius, attenuation)
を呼ぶ。radius はワールドの長さ、attenuation は RGB ごとの最大減光率（0 から 1）。
tint[3] が正の不透明な個体だけが陰を受け、0 の個体もほかの面を遮る。
反射面とクリア色は対象外。contact.frag と contactPaper.frag を用意する。
with_capsules(capacity, state) に Rc<RefCell<CapsuleLighting>> を渡し、各ビューの記録前に
shapes に世界座標の ShadowCapsule を指定する。姿勢の変換は呼び出し側で行う。
footprints には固定した面の中心、各軸の半径と強さを Footprint::new で渡す。
sun と lamps は単位の空に対する重みで、共に0なら上方からの拡散光を遮る。
登録数の上限は投影後の両種の有効候補の合計に対するもの。上限超過はエラーとなる。
with_valleys(0.) は深度差の補助だけを無効にする。薄い壁や床をまたぐ可能性がある。
対象を受光面に合わせ、別に描く接地色は外す。

### 線形の照明を見る

開発時に限り DetailPrograms の inspection(format, read) を使う。
追加の inspect.frag を読み込む。反射合成を無効にして
LightStudy::Gray.apply(&mut camera.settings, false) を呼び、出力の RGBA16F を直接読む。
第2引数を true にすると全体影だけを評価する。Albedo は元の反射色、Direct は直接光、
Shadows は影の可視率、Lights は点光源、Indirect は間接光、Contact は接地の透過率を示す。
Gray の反射率は0.5で無彩色の基礎光0.18を置く。色の飽和、紙、にじみ、縁取りを通さない。
診断用設定は使い捨てとし、通常のパイプラインに渡さない。

### 点光源の柔らかな影

Detail の受光面に限り、WatercolorPointLights::with_shadows で
（光源番号、発光半径、遮蔽率）の組を最大二つと ShadowCapsule の列を指定できる。
光源を選ぶ順番、切り替え時の重み、遮蔽物の選別は呼び出し側で決める。
光源とカプセルの合計は23以下。残り1枠を指定の格納に使う。無効時は24灯まで。
追加の画像は不要。向きは受光点から各光源までの線分を使い、重なる形の最大遮蔽を採る。
遮蔽物付近ほど濃く、距離に応じて半影が広くなる。直接光だけを減らして
影の寄与を接地マスクから差し引く。マスクは色ごとに段階化した近似である。
間接光に使う光源は元のまま。空のスライスで従来の描画に戻る。

### 線形の光を一度だけ圧縮する試作

Detail の拡張ビューで WatercolorPointLights::with_curve に Some と一定の露出倍率を渡す。
Highlight は指定の knee（0と1の間）まで直線で、以後は最大成分を1へ滑らかに近づける。
RGBに同じ比を掛けて色相を保つ。
紙、背景、合成後の出力には曲線を掛けない。LightStudy は圧縮前の値である。
無効化は None。新しい画像やパスは要らない。点光源がなくても設定できる。
距離の二乗は半径0.1の発光部で下限を設ける。
距離を到達半径で割った値を t とし、重みは max(0,1-t^4)^2。光源色と強さをそのまま使い、
床からの色は局所照明の色を重み付けして求める。
簡易の局所色は直接の照度に対する近似で、光源の近傍では係数を1までに抑える。

空など元の水彩のまま残す個体は Detail で Instance::tint[3] に負の値を渡す。
ただし −2 は下記の細い筆跡用に予約する。負の指定は接地の受光対象からも外れる。0は接地のみ無効、正の値は両方有効。
診断ビューには全ての物の入射光を出す。

with_local_response は曲線の指定後に使う。第1引数が true のときは元の有限範囲の減衰を維持する。距離による差と曲線による差を分けて評価できる。
第2引数（0〜1）は圧縮後の色に占める局所光と返り色の分を顔料に反映する強さ。既定は0。

with_emission で線形照明の発光部の半径（既定0.1）と、水平面の近くへ返す色の係数（既定0）を指定できる。
半径は逆二乗の上限だけに使う。返り色は先頭8灯の色と到達範囲、ambient の箱の床または
ground_levels の最近面との距離で決まる。範囲は実際の壁で遮られない。係数は0から1の間で選ぶ。

with_pigment_response の4つの係数（各0〜1、既定0）は、順に暗い顔料への光の加え過ぎを抑える量、
受光面に移す局所光の色、面の向きに応じて床からの色を弱める量、細い筆跡の元の色を残す量。
最後の項目は tint[3] が −2 の個体に適用する。曲線を使う場合だけ有効。
点光源の色の未使用成分を利用して光源枠、画像、パスの数を保つ。

### 反射色を光に掛ける描画

詳細描画で `with_curve` の後に `with_reflectance(ambient, directional_scale, gray)` を指定する。
線形RGBの環境光は各成分0〜1、平行光の倍率は0〜16。物の反射率を掛ける前に環境光、余弦と影を含む
平行光、局所光、間接光を合算する。積を指定した倍率とハイライト曲線で一度だけ圧縮する。
tintの第4成分が−1の自発光面は自身の色を放射輝度として使う。
grayで非発光面の反射率を一律0.5にできる。`WatercolorView::Wash` は筆跡のむらと紙の処理を省いた
圧縮後の下絵を表示する。通常表示では下絵を中心に顔料を変調し、既存のにじみ、縁、紙の処理を通す。
接地の陰は下絵と通常表示の両方に同じ画面空間パスで合成する。光源色の空き成分に格納し、
描画パスと画像は増えない。指定しない場合は従来の顔料処理を使う。

`with_color_response(highlights, low_light, white)` で反射色の圧縮に伴う明部の白への寄せ方、
暗部の彩度低下の強さとその白色点を設定する。いずれも0〜1で、白色点には黒を指定できない。
発光面は暗部補正から外す。暗部補正は圧縮前に輝度を保って行い、局所光と間接光に応じて弱める。
どちらの強さも既定はゼロ。

`with_wash_response(unlit, dilution)` の unlit は、反射率だけを表示し、照明と陰の印を出さない。
反射のカメラと合成を外し `WatercolorView::Wash` と組み合わせる。dilution は通常表示で
明るい部分を白へ近づける度合いを材質とカメラの値に乗算する。範囲0〜1、既定は0。

### 濡れた輪郭と乾いた筆

詳細描画と接地合成を有効にしたビューで、光源リストに `with_wet_edges(gain)` を指定する。
0 は従来どおり、1 で最も強い。既存の紙のパスで奥行きや色の境界をまたいで顔料を交換する。
幅と強さは紙に固定した凹凸と材質の濡れ具合で変わる。履歴画像と追加の描画パスは使わない。
最後に置く細い筆は個体の tint の第4成分を −3 にする。濡れた輪郭が有効な間、
通常の光を受けるが紙の変位やにじみを受けない。隣の画素の線形補間では一部が混ざり得る。
接地用の紙のシェーダーでは既存の拡張ビューの全域を参照する。通常の紙は従来の256バイトのまま。

### 塗り残しの紙

詳細描画と接地合成で `with_paper_margin(spread, paper)` を使うと、画面の短辺を基準に
周囲の塗りを薄くする。値は幅の係数と線形RGBで、すべて0〜1、各6ビットに丸める。
幅が0なら無効。紙の反射色は照明を含めて呼び出し側で決める。
紙に固定した筆跡、繊維と粒を使い、角で地を広く見せる。短辺の13.5%以上内側には掛けない。
後から重ねるUIや診断表示には作用しない。拡張ビューの既存の領域を使う。

### 広いにじみと濃淡の溜まり

`with_wicking(radius, pools)` を指定すると濡れた境界を横切る方向と距離を紙の凹凸と
流れで変える。半径は短辺720画素に対して0〜24画素。0は無効。`with_wet_edges` と
同じ領域を使い、最後の指定だけが有効。poolsを有効にすると反射色の中間調でも
物の表面に沿って筆の濃淡が生じる。細部の保護は同じ。標本は8点で細い線は消える場合がある。

### 透明な層と紙の白

詳細描画で光の曲線と反射率を指定した後に
`with_translucency(strength, veil, sheet)` を使う。最初の係数は顔料の濃淡、次は奥ほど
強い霞み。紙の色は照明を受けた線形RGBで渡す。いずれも0〜1。濃淡と各色を5ビット、
霞みを4ビットに丸める。両方の係数が0なら通常の塗りに戻る。`with_wash_response` と
同じ領域を使い、最後の指定を採用する。テクスチャや描画段は増えない。

物のUVで塗りの重なりと乾き際を、投影後の座標で紙の粒を決める。紙の色と顔料の
透過率から薄い層を求め、直接光がある所では紙にもその色を加える。濡れた境界の幅は
独立に選べる。個体の色の4成分目が−3なら乾いた細部、−4なら濃く残す面、−5なら
濃く残す接地の受け面。UVの継ぎ目をまたいで筆跡はつながらない。遠景の霞みは
遠側の切断面の距離に依存する。時間方向の履歴や水の流体計算は使わない。

`with_broken_margin(spread, paper)` は同じ紙の周囲を一部だけ塗り残す。
`with_paper_margin` と範囲、色、無効化の規則は共通。両方指定した場合は後者の指定で置き換える。

### 下地を残す

反射率を使う詳細描画で `with_reserves(strength, sheet)` を使うと、見えている
下地の色を指定できる。濃淡・霞みの指定と排他で、最後のものを使う。強さは0〜1.5、
0で無効。下地の線形RGBは各0〜1。いずれも6ビット。固定した紙の上の筆跡と
制御マップの濃さで、縁を不均一に残す。前景では明部の薄めと光源の陰色を使う。

個体の色の4成分目を−6にすると照明済みの背景、−7で光を受ける背景、−8で
接地の陰を受ける面を指定できる。−8は奥と紙の端で薄くなる。遠さの基準は
遠側切断面。ほかの個体は紙の端でも塗りを保つ。乾いた細部と濃い顔料は
透明な層と同じ指定を使う。追加の画像や履歴は不要。

### 同じ紙に異なる濃さの背景を描く

反射率を選んだ後に `with_backdrop(darkness, spread, edge)` を指定すると、
カメラの `settings.paper` を下地にする。上の塗り残しと同じ個体指定を使い、
強さは1。ほかの薄め方と排他で、`with_reserves(0., [0.; 3])` で解除できる。

全入力は0〜1。暗さが増すほど中央に濃い層を残し、周囲に残る顔料の厚さで
透過率を累乗する。広さを増すと乾く縁が外へ移る。照明済みの背景は元の色相、
光を受ける背景と接地面、平面反射の受け面は線形RGBの透過率 `edge` が薄い
層の色を決める。縁は画面の紙に固定され、通常の前景には適用しない。
暗さは6ビット、広さは5ビット、透過率は平方根を各4ビットで記録する。
既存の定数を使うため追加の画像・描画パスはない。

### 全体を一枚の紙に仕上げる

背景だけを薄くする代わりに、合成後の絵に一つの縁を描ける。反射率を指定した後に
`with_open_wash(darkness)` で、外側の境界を作らずに下地と明部を調節する。
暗さは0〜1。各描画の色を保ったまま、最後に次の手順で一度だけ仕上げる。

1. `SheetFinish::import` で検査済みの仕上げ用プログラムを読み込む。
   使用する大きさごとに `reserve` を呼ぶ。
2. 半透明の効果を合成した線形のRGBA8画像、寸法、幅、紙の線形RGBを
   `record` に渡す。幅は短辺に対して0.001〜0.25、紙は各成分0〜1。
3. 返されたRGBA8画像に文字などを重ね、表示用の色変換を行う。

乾いた縁は画面に固定される。透過率を最大成分と色成分に分け、厚さに応じて
別々に累乗する。中心の色は変わらない。使用時だけ全画面の描画1回と
RGBA8中間画像1枚、256バイトの定数領域が増える。履歴は使わない。

仕上げのプログラムに `with_edges(variation, breaks)` を指定すると、短辺に対する
幅とは別に、縁の出入りと乾いた線の切れ目を調整できる。各0〜1で初期値は0。
値を増すと上下左右それぞれに紙が深く入り込む場所が生まれ、にじむ帯の長さも変わる。

`with_feathering(fraction)` は濃い塗りの位置を保ったまま、外側の余白のうち
薄い顔料の層が届く距離の割合を指定する。0で従来の縁、最大は1。丸い濃淡の
むらや乾いた紙の部分を残すため、場所によって届く距離は前後する。

紙の起伏を使う場合は記録の前に `set_relief(relief, deposits)` を呼ぶ。
値は各0〜1、初期値はともに0。前者は短辺を基準とする紙の陰影で、
明るい反射ほど弱まる。後者は薄い層の中で凹凸に応じた顔料の偏りを作る。
画面座標だけを使うため連続する描画で紙は動かない。追加の画像やパスは不要。
`with_open_wash` の塗り残しにも同じ色を使うにはカメラの紙色と
仕上げの引数をそろえる。仕上げは合成済みの色を扱うため、明るさにかかわらず
特定の要素を厳密に保護する必要がある場合は仕上げ後に重ねる。
