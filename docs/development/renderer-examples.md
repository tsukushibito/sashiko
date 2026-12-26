# 描画 API のサンプルと専用ビルド

物体の移動、カメラカット、LOD、影を画像や計測結果で追うときは[機能別の検証](../guides/examples.md#frame-scene)を使えます。

<a id="effects-scenes"></a>

## ポスト処理とエフェクトを単独で試す

`effects-scenes` は入力を実行時に生成します。ゲームやビューアー用のアセットの取得・変換は不要です。[共通シェーダー](shaders.md#sample-cook)を事前に準備してください。[課題別の出力先](workflow.md#task-outputs)を設定し、対象を一つ選んで実行します。下の例は Vulkan 用です。Windows で D3D12 を使う場合は feature に `d3d12` を加え、`--` の後に `--d3d12` を追加します。

```powershell
cargo run --locked --release -p effects-scenes --features post-scene --bin post -- --shot "$taskRun/post.png"
cargo run --locked --release -p effects-scenes --features vfx-scene --bin vfx -- --shot "$taskRun/vfx.png"
```

- `post` は奇数寸法のチャートに明るい点、移動する縞、平面を描きます。`--off` は未処理、`--sky` は太陽の遮蔽を外した状態です。PNG は確認用に輝度を圧縮します。実機テストは変換前の半精度画素を検査します。
- `vfx` は正射影の壁、動くリボン、粒子を描きます。`--particles` は 1～100,000、`--screen` は画面座標の演出だけを選びます。先頭 120 フレームを除いた 240 フレームを計測します。メモリ量の比較では `memory-profiling` を追加し、画像の読み戻し領域を省くため `--shot` を外します。

Windows で共通シェーダーを両 API 向けに用意した後、変更に応じて次の実機試験を選べます。

```powershell
cargo xtask test --release -p effects-scenes --features post-scene,d3d12,development-validation --bin post -- --ignored --test-threads=1
cargo xtask test --release -p sashiko-renderer-pbr --features vulkan,d3d12,development-validation --test camera_exposure -- --ignored --test-threads=1
```

[CPU 計測用のビルド](../../tools/sashiko-profile/cpu_profile/build.py)では `--package effects-scenes` と `--bin post` または `--bin vfx` を指定します。対応する feature が自動で有効になります。

## メッシュと材質からビューを描く

標準描画の例は、初回とシェーダー更新時に[使用する API のシェーダーをクック](shaders.md#sample-cook)してから起動する。

```powershell
cargo xtask shaders cook --backend vulkan
cargo xtask shaders materials --project renderer --backend vulkan
cargo run --locked --release -p sashiko-renderer-pbr --features vulkan --example textured_view -- vulkan
```

| 例 | エンジンに取り込める処理 |
| --- | --- |
| `textured_view` | チェッカーテクスチャを使う材質の作成、64×64から32×32へのリサイズ、メッシュと材質の更新 |
| `two_views` | 一度バインドしたシーンを複数のカメラから描画し、別々の画像に出力 |
| `toon_views` | 外部クレートでも実装できる `ViewPipeline` でメッシュと材質を利用 |
| `mixed_post` | PBR、Unlit、独自材質、半透明を含むシーンのHDRにBloomとSDR出力を追加 |

コマンドの `--example` の値を表の名前に替えて実行できる。WindowsのD3D12ではfeatureと末尾の引数をともに `d3d12` に替える。
`toon_views` と `mixed_post` は、選んだ API 用の `toon.frag` を
`crates/sashiko-renderer-pbr/tests/fixtures/shaders` から読み込む。配布時は `SASHIKO_EXAMPLE_SHADER_ROOT` に
アセットのルートを指定できる。`mixed_post` では同じルートに使用する Bloom のモジュールも含める。
ヘッドレスの各例は描画結果を読み戻して確認する。エンジン側のイベントループへ組み込む際の起動・更新・解放は[ビューとアセットの手順](rendering.md#scene-materials)、
実際のフレーム処理は[共通のサンプルコード](../../crates/sashiko-renderer-pbr/examples/support/views.rs)を参照。

<a id="independent-toon"></a>

## 水彩で静物を描く

[Watercolor Lab](../guides/watercolor.md) ではスキニングした花を撮影し、同じ姿勢と視点から PBR と比較できる。
`watercolor-lab` の `pbr-compare` を外すと水彩だけで動作する。

## PBR を使わず Toon で描く

[`independent_toon`](../../crates/sashiko-renderer/examples/independent_toon.rs) は
`sashiko-renderer` だけで [独自の方式](../design/renderer-pipelines.md) を組み立てる例。
カメラを 2 台登録し、メッシュと個体を保持したまま `MaterialTable<ToonMaterial>` の色を変更する。
12 フレームの色と被覆画素数を照合する。`memory-profiling` を有効にすると最後の
8 フレームで記録から回収までのヒープ操作とネイティブ資源の作成・破棄も検査する。

```powershell
cargo xtask shaders cook --backend vulkan
cargo run --locked --release -p sashiko-renderer --no-default-features --features vulkan,memory-profiling --example independent_toon -- vulkan crates/sashiko-renderer-pbr/tests/fixtures/shaders
```

クックだけは標準のシェーダーと共通の手順を使う。実行時に読むファイルは指定したルートの
`vulkan/toon.frag.spv` だけで、独立したディレクトリにこのファイルだけを配置してもよい。
Windows で `vulkan` を `d3d12` に替えた場合は `d3d12/toon.frag.dxil` を使う。
ルート引数を省く場合は `SASHIKO_EXAMPLE_SHADER_ROOT` を指定する。
`cargo tree --locked -p sashiko-renderer --no-default-features --features vulkan,memory-profiling`
で、サンプルのビルドにも `sashiko-renderer-pbr` と `sashiko-material` が入らないことを確認できる。

## 最初に動かす

**Graphの合成をCPUだけで確認する**

`graph_composition`は公開Graph APIで利用側のRasterパスをつなぎます。
`rust_pipeline`は`sashiko-renderer`の標準レシピと独自パスを合成します。どちらもCPUでGraphをcompileします。

```sh
cargo run --locked -p sashiko-renderer-core --no-default-features --example graph_composition
cargo run --locked -p sashiko-renderer --no-default-features --example rust_pipeline
```

<a id="pbr-forward-example"></a>

**標準 PBR を小さなシーンで確認する**

`pbr_forward`はサンプル内で用意した小さなシーンを、公開レシピでオフスクリーン描画します。
型付きPBR頂点を使い、テクスチャを省略した材質を太陽光で照らします。
同じシーンを `--technique forward-plus`（既定）と
[`visibility-buffer`](../design/materials.md#visibility-buffer) で描き分けられます。
両方式とも同じ点光源を 1 灯追加します。Forward+ は 1×／4×、Visibility Buffer は 1× で使えます。

[低水準の初期化](../../crates/sashiko-renderer-pbr/examples/support/pbr_runtime.rs)では、
準備した描画と後処理に合わせて `Preparation::runtime_limits` と
`RuntimeConfig::fit_preparation` の両方を呼びます。D3D12 は画素リスト、グループ表、
間接命令もバッファの予約に含めます。上限を超えると、必要なバッファ数またはバイト数を
`RuntimeCapacityError` で確認できます。
色と1×の深度を読み戻し、`--output`を指定するとSDRをPPMに保存します。
`--msaa 4`はカラーをリゾルブしてから出力し、`--msaa 1`は既定の1×を選びます。
`--bloom`は明るい三角形に標準のBloomを適用します。`--reuse-shadows`は連続する2フレームを投入して、
初回の描画と次フレームの全カスケード再利用を表示します。
`--copy-hdr`はシーン描画と出力の間にアプリ独自のコピーパスを追加します。

```sh
cargo run --locked -p sashiko-renderer-pbr --no-default-features --features vulkan --example pbr_forward -- --api vulkan
cargo run --locked -p sashiko-renderer-pbr --no-default-features --features d3d12 --example pbr_forward -- --api d3d12 --technique visibility-buffer
cargo run --locked -p sashiko-renderer-pbr --no-default-features --features d3d12 --example pbr_forward -- --api d3d12 --technique forward-plus --msaa 4 --bloom --reuse-shadows --output pbr-forward-plus.ppm
```

D3D12はWindowsで実行できます。準備とパスの接続は[PBRレシピの使い方](rendering.md#pbr-forward-recipe)を参照してください。

**Vulkanで画像に描画する**

`headless`はウィンドウを作らず、indexed mesh、深度、Compute、readbackを通してPPMを保存します。
次の構成はValidation Layerを使い、Graphの診断を表示します。

```powershell
New-Item -ItemType Directory -Force .tools | Out-Null
cargo run --locked -p sashiko-renderer-core --no-default-features --features vulkan,development-validation,graph-diagnostics --example headless -- .tools/headless.ppm
```

**Windowsで描画する**

`windowed`は標準Graphと独自Graphを切り替えられます。WASDとQ/Eで移動し、右ボタンを押して視点を操作します。
Windowsでは `Runtime::for_window` に `HasWindowHandle` を実装するウィンドウ所有者を渡し、`WindowPresenter` を受け取ります。
この例はwinitを使います。エンジン独自のウィンドウとイベントループからも呼べます。
同じデバイスに追加のウィンドウを接続するときは `Runtime::create_presenter` を使います。
画面操作と検証手順は[Windows表示](gpu-tests.md#windows-presentation)を参照してください。

```powershell
cargo run --locked -p sashiko-renderer-core --no-default-features --features vulkan,presentation --example windowed -- --api vulkan
cargo run --locked -p sashiko-renderer-core --no-default-features --features d3d12,presentation --example windowed -- --api d3d12
```

## Windows版に含めるバックエンドを選ぶ

配布ビルドでは、アプリのCargo featureで利用できるバックエンドを指定します。
`windowed`をVulkan専用、D3D12専用、両対応でビルドする例です。
`--target-dir`で各構成の出力を個別に保持します。

[課題の出力先](workflow.md#task-outputs)で `$mainCheckout` と `$taskRun` を設定します。

```powershell
$issue = Split-Path -Leaf $taskRun
$isolated = Join-Path $mainCheckout "target/isolated/$issue"
cargo build --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,presentation --example windowed --target-dir "$isolated/dist-vulkan"
cargo build --locked --release -p sashiko-renderer-core --no-default-features --features d3d12,presentation --example windowed --target-dir "$isolated/dist-d3d12"
cargo build --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation --example windowed --target-dir "$isolated/dist-dual"

& "$isolated/dist-dual/release/examples/windowed.exe" --api vulkan
& "$isolated/dist-dual/release/examples/windowed.exe" --api d3d12
```

単独版は対応形式のシェーダーを埋め込みます。両対応版は同じ実行ファイルで起動時にAPIを選びます。
`--api`を省略するとVulkanが利用可能なビルドではVulkanを、D3D12専用ビルドではD3D12を選びます。
ここでの利用可否はビルド構成に基づき、実機への適合は起動時に確認します。

## ターゲット一覧

| ターゲット | 確認できること | 実行条件 |
| --- | --- | --- |
| `graph_composition` | 利用側のRasterパスの合成と不要分岐の除去 | CPU。追加feature不要 |
| `rust_pipeline` | [準備APIとパス合成](rendering.md#rust-pipeline)、標準レシピへの独自パスの接続 | CPU。追加feature不要 |
| `pbr_forward` | [PBR Forward+](rendering.md#pbr-forward-recipe)で型付き頂点・画像なしの合成材質・1×／4×・Bloom・シャドウ再利用・独自HDRパスの接続を確認 | `vulkan`またはWindowsの`d3d12` |
| `headless` | offscreen描画とPPMへの書き出し | `vulkan` |
| `windowed` | Windowsの表示ループ、標準／独自Graph、カメラ操作 | Windows、`presentation` と `vulkan` または `d3d12` |
| `scene-viewer` | パッケージ済みシーンの表示と撮影 | Vulkan または Windows の D3D12 |
| `frame_loop` | [フレーム進行、履歴、アセット更新](gpu-tests.md#frame-loop) | `vulkan`。計測モードはrelease |
| `engine_workloads` | [大メッシュ、マルチView、アセット差し替え](performance.md#engine-workloads) | `vulkan`。計測モードはrelease |
| `profile_workload` | [CPUプロファイル用のヘッドレス転送負荷](performance.md#cpu-profile-workload) | Windows、`vulkan` または `d3d12` |
| `frame_memory` | [フレーム全体のallocationとnative資源イベントの計測](performance.md#frame-memory) | release、`memory-profiling`。GPUモードは対象backendも指定 |
| `raster_draw_scaling` | [indexed draw数に対するCPU/GPUスケーリング](performance.md#raster-draw-scaling) | Windows、release、`vulkan,d3d12` |
| `raster_batches` | 順序付きRaster batchと複数color attachment | Windows、release、`vulkan,d3d12` |
| `indexed_indirect` | GPUで生成したindexed draw引数と可視性判定 | Windows、release、`vulkan,d3d12` |
| `indexed_instancing` | 共有index bufferの部分範囲とinstance入力 | Windows、release、`vulkan,d3d12` |
| `msaa` | 同じGraphの1×と4× MSAAの比較 | Windows、release、`vulkan,d3d12` |

Bistroの全シーン以外の実行には、リポジトリに含まれる小さな入力を使います。
二APIの受入条件と測定コマンドは[開発手順](workflow.md)に、
実行済みの結果は[検証状況](../verification/current.md)に置いています。

通常のCIでは、小さなCPU fixtureで準備APIとGraph構築を検証します。
`scene-viewer` は Linux の Vulkan 構成と Windows の Vulkan・D3D12 構成でビルドします。
ほかの入口は`crates/sashiko-renderer-core/examples/`にあり、試験や計測と共用するfixtureのRustコードは`crates/sashiko-renderer-core/fixtures/`にあります。

`renderer-scenes` の既定は `scene-viewer,vulkan` です。Windows では `--features d3d12` で両 API を組み込み、`--api` で選べます。D3D12 だけを使う場合は次のようにします。

```powershell
cargo build --locked --release -p renderer-scenes --bin scene-viewer --no-default-features --features scene-viewer,d3d12
```

`scene-film` が追加するレイトレーシング撮影には Vulkan が必要です。
[固定カメラの可視性試験](../../verification/scenes/renderer/tests/visibility.rs)は `SASHIKO_VISIBILITY_PACKAGE` にクック済みシーンのディレクトリを指定して実行します。
`view-0` の 3840 × 2160 画像から左上 (930, 1340) の 128 × 128 領域を使います。
画面外から影を落とす配置と、描画から除ける配置の両方があるシーンを選んでください。
Sponza の回廊を使う場合は試験用コピーの `scene.json` で
`settings.views.gallery` と同じカメラを `settings.views.view-0` にも設定します。確認時の `shadow_resolution` は 1024 です。

```powershell
cargo xtask test --release -p renderer-scenes --no-default-features --features scene-viewer,vulkan,development-validation --test visibility -- --ignored --test-threads=1
```

<a id="camera-display"></a>

## ゲームカメラの露出

シーンビューアの既定の 3D ウィンドウは、自動露出、補正 0 EV、Khronos PBR Neutral で起動する。シーンビューアの `E` は現在の露出を固定・解除し、`[` と `]` は補正を 1/3 EV ずつ変える。`F12` で画像と同名の `.display.json` を保存する。撮影時の測光方式・固定状態・補正・実効倍率と、同じ露出を再現する固定 EV が入る。

PBR 材質はシーン色を RGBA16F に格納する前に露出を掛ける。自動露出の範囲は −24〜+4 EV。線形フィルムの撮影・測光は格納倍率 1 で描画する。既存のシーンパッケージを使う場合は、標準シェーダーを更新してから開く。

パッケージ直下の `display.json` でプロジェクトの表示を指定できる。次の例は AgX で自動測光する。固定するときは `"fixed_ev": 1.0` のように倍率の対数を指定する。+1 EV は倍率 2 に相当する。エンジンからはカメラの `StandardConfig.display` に `CameraDisplay` を渡す。

```json
{"curve":"agx","compensation_ev":0}
```

AgX の参照は Blender 4.5 の AgX Base sRGB、追加 Look なし。AgX の原案は Troy Sobotka、Blender の構成は Zijun Eary Zhou らによる。原本 LUT はプロジェクトの素材として指定する。Blender の配布データにある `AgX_Base_sRGB.cube` を次のように変換する。パッカーが原本、レンダラーが生成物の SHA-256 を確認する。読み込みは初期化時に一度だけ行う。原本に独立した再配布ライセンスを確認できなかったため、このリポジトリはパッカーとシェーダーを配布する。[固定した Blender の設定](https://github.com/blender/blender/blob/v4.5.0/release/datafiles/colormanagement/config.ocio)・[対応する LUT](https://github.com/blender/blender/blob/v4.5.0/release/datafiles/colormanagement/luts/AgX_Base_sRGB.cube)

```powershell
python tools/sashiko-asset-cook/shaders/pack_agx.py AgX_Base_sRGB.cube PACKAGE/agx-base.rgba16f
scene-viewer PACKAGE a --display-capture game.png
scene-viewer PACKAGE a --display-capture game.display.json reproduced.png
```

線形 RGBA16F の測光画像は `scene-viewer --api vulkan PACKAGE VIEW --meter WIDTH HEIGHT OUTPUT forward-plus|visibility-buffer [TIMED_FRAMES [DISPLAY_RECIPE.json]]` で保存できます。
比較撮影には`--capture`、物理量には `--film` または `scene-viewer` の `--meter` を使える。歩行中の露出と GPU 時間は `--display-route route.json fps forward-plus|visibility-buffer recipe.json report.json` で採取できる。GPU 時間だけを比較するときは同じ引数の `--timing-route` を使い、フレーム別の露出レポートを省く。`--display-route-rgba route.json fps` は同じ経路のゲーム表示を動画エンコーダーに渡す。各フレームの時刻と順応の経過時間は指定した fps で決まる。[実機検証](../verification/renderer.md#camera-display)
