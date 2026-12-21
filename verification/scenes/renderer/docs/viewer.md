# 標準ビューアーとシーンの作成

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

`cargo sashiko --project verification/scenes/renderer cook` の `materials`、`bistro`、`lucy` は、各プロファイルで選んだシェーダーも生成します。直接実行する描画デモや `shader package` でローカルの標準シェーダーを使う手順では、先に [`cargo xtask shaders cook`](../../../../docs/development/shaders.md#sample-cook) を実行してください。

<a id="material-inventory"></a>

## 材質のシェーダーを用意する

[シーンのレシピ](../../../../docs/design/asset-pipeline.md#gltf材質テクスチャのクック設定)からシーンを作成し、
共通パスと材質をまとめてクックします。`cargo sashiko` のシーンクック後は承認値の照合に進みます。
`$scene` はクック済みのシーンディレクトリ、`$profile` はアプリのシェーダープロファイルです。

```powershell
cargo build --locked -p sashiko-asset-cook
$tool = "target/debug/sashiko-asset-cook.exe"
foreach ($api in "vulkan", "d3d12") {
    & $tool shader material-plan --profile $profile --scene $scene --backend $api
    & $tool shader cook --profile $profile --scene $scene --backend $api --output "$scene/shaders"
}
```

[プログラムの照合](../../../../docs/development/shaders.md#合成材質をコンパイルする)が済んだら、
クックが表示した審査済み一覧の SHA-256 を小文字の 16 進数で、ビルド時の
`SASHIKO_MATERIALS_VULKAN_SHA256` と `SASHIKO_MATERIALS_D3D12_SHA256` に設定して
`scene-viewer` をビルドします。対象 API だけ設定できます。配布した実行ファイルはこの値と
一致する一覧に記載されたシェーダーを個別に照合します。実行時に環境変数を変更しても許可対象は変わりません。
プロファイルに材質の構造や描画設定を追加したときは、再クックして一覧を更新します。

<a id="material-lod-gallery"></a>
## 六つの材質を比較する

上段は打ち出した銅、塗装の剝げた金属、布、下段は水滴のある塗膜、地表、切り抜いた葉です。
[六つの入力](../assets/materials/)と[生成手順](../pipeline/materials/prepare.py)から、
各 API 用に同じシーンを作れます。Python の NumPy、Pillow と
[固定版 DXC と検証ツール](../../../../docs/development/shaders.md)を使います。

```powershell
$project = "verification/scenes/renderer"
foreach ($api in "vulkan", "d3d12") {
    cargo sashiko --project $project --json cook --target materials --profile $api --output "$taskRun/studio-$api"
    Get-Content "$taskRun/studio-$api/material-report.json"
}
```

`material-report.json` の `lod` を見ると、銅は無効、塗装は手動、布・地表・葉は自動で遠景版を採用し、
水滴のある塗膜は誤差超過で元の材質を保ちます。`programs` は使う版の順に元の材質、遠景版です。
[自動判定の条件](../../../../docs/design/materials.md#material-lod)を参照してください。

この例の `shader-profiles/materials.json` と上の入力について確認したプログラム一覧は
Vulkan と D3D12 で各 56 モジュール、WebGPU で 39 モジュールです。次のハッシュはこの組に限ります。一致しない場合は
[照合手順](#material-inventory)に戻り、生成器、各ステージ、引数、バイナリを再確認します。
配布物から読んだ値を自動でビルドに渡さないでください。

```powershell
$env:SASHIKO_MATERIALS_WEBGPU_SHA256 = "cc76468b039bdec496baef8aae2c524a9f4e351bc5f4b681951a38c16f877850"
$env:SASHIKO_MATERIALS_VULKAN_SHA256 = "a76b7949a0d2b557a28266977a0db8ded7f6e5eb81cc8102b123491a2aa3bad1"
$env:SASHIKO_MATERIALS_D3D12_SHA256 = "213227f74455ecd752ddeae7eed61f5276e8bacc7ca3f53c2ba55f0a0e96cb00"
cargo build --locked --release -p renderer-scenes --bin scene-viewer --features d3d12,memory-profiling
$viewer = "target/release/scene-viewer.exe"
& $viewer --api d3d12 --technique visibility-buffer --material-lod auto "$taskRun/studio-d3d12" materials --capture-1080p "$taskRun/materials.png"
```

視点は近景の `materials`、切り替えを観察する `transition`、遠景の `distant`。
`--material-lod auto` が既定です。`full` で元の材質、`distant` で採用済みの遠景版を強制できます。
同じ指定をウィンドウ表示や経路の計測にも使えます。

### 同じ画素と負荷を比べる

次のコマンドは[実機を排他利用](../../../../docs/development/gpu-tests.md)して実行します。
`--meter` は解像度と出力先の後ろに方式を指定します。`--lod-cycle` には正の 3 の倍数を指定します。

```powershell
& $viewer --api vulkan "$taskRun/studio-vulkan" transition --meter 1920 1080 "$taskRun/levels.rgba16f" visibility-buffer 90 --lod-cycle
python verification/benchmarks/renderer/material_lod.py --viewer $viewer --vulkan "$taskRun/studio-vulkan" --d3d12 "$taskRun/studio-d3d12" --output "$taskRun/measured"
```

単体の計測では 6 枚の準備後、`full`、`distant`、`auto` を交互に実行します。
最後の 3 枚をこの順で、ヘッダーなしの線形 RGBA16F で連結して保存します。
通常の `--meter` では最後の 1 枚です。標準出力の JSON に各フレームの時間、
描画数、配置数と、計測区間の資源操作、準備済みのパイプライン数を記録します。

[一括比較](../../../benchmarks/renderer/material_lod.py)では両方式と 3 視点で
同じ計測を繰り返し、`summary.json` にフレーム時間と画素差をまとめます。
`--views transition --samples 9` で遷移だけを短く検査できます。開発検証版の
ビルドでは `--features` に `development-validation` を追加します。
[結果と制約](../../../../docs/verification/renderer.md#material-lod-measurements)も参照してください。

<a id="standard-daylight"></a>

## 標準ビューアーで Bistro と Sponza を歩く

Namaqualand と同じクッカーと `scene-viewer` で、太陽 VSM、表面ライトマップ、L2 照度プローブ、局所反射、FXAA を使う昼光シーンを作る。表示は Blender AgX Base sRGB と自動露出。クック時に Blender 4.5 の固定 LUT を取得する。オフラインでは環境変数 `SASHIKO_AGX_CUBE` に原本の絶対パスを指定する。Bistro の店先と通り、Sponza の回廊と中庭を撮影した。[4 視点の画像と測定結果](../../../../docs/verification/scenes.md#standard-daylight)

Bistro の既定の起動設定は Vulkan、店先の視点です。リポジトリ直下で [作業用の出力先](../../../../docs/development/workflow.md#task-outputs) を設定します。

```powershell
$out = $taskRun
cargo sashiko --project verification/scenes/renderer cook --output "$out/bistro-ready"
cargo sashiko --project verification/scenes/renderer run --assets "$out/bistro-ready"
```

### Sponza と複数の描画 API を比較する

Sponza の入力取得と複数 API 向けのシェーダー生成は個別レシピで指定します。

Windows では次のように準備する。Python に NumPy が必要。Bistro は変換済みの屋外素材を Git LFS から取得する。Sponza は指定リビジョンの `Models/Sponza/glTF` を使う。[Bistro の出典とライセンス](../assets/bistro/README.md)・[Sponza の出典とライセンス](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/4995a638c96dbc94376d3d6164e70fee3ac7f7a2/Models/Sponza)

```powershell

$out = $taskRun

git lfs pull --include="verification/scenes/renderer/assets/bistro/converted/**"
git clone --filter=blob:none --sparse https://github.com/KhronosGroup/glTF-Sample-Assets.git "$out/khronos"
git -C "$out/khronos" sparse-checkout set Models/Sponza/glTF
git -C "$out/khronos" checkout 4995a638c96dbc94376d3d6164e70fee3ac7f7a2
cargo build --locked --release -p sashiko-asset-cook --features bake-vulkan
cargo build --locked --release -p renderer-scenes --features scene-viewer,d3d12 --bin scene-viewer
$cook = "target/release/sashiko-asset-cook.exe"
python -B verification/scenes/renderer/pipeline/prepare_standard.py bistro "$out/bistro" --cook $cook
python -B verification/scenes/renderer/pipeline/prepare_standard.py sponza "$out/sponza" --sponza-source "$out/khronos/Models/Sponza/glTF" --cook $cook --backend d3d12 --backend vulkan
```

ベイク前のクックだけを反復・計測するには次のコマンドを使う。[Bistro の初回・照明変更時の所要時間と圧縮画質](../../../../docs/verification/assets.md#bistro-scene-cook)

```powershell
python -B verification/scenes/renderer/pipeline/prepare_standard.py bistro "$out/bistro" --scene-only --cook $cook --timings "$out/bistro/timings.json"
```

次回も同じ出力先を使うと、`scene-cache/` からメッシュ・材質・画像を再利用する。`--cache DIR` で別の保存先を指定できる。配布するのは `scene/`。プロジェクト起動では clone の共有変換ストアを使うので、照明を変更して別の作業ツリーでシーンを組み直す際にも利用できる。

シーンの BC1・BC3・BC5 圧縮には既定で GPU を使う。GPU を利用できない環境や圧縮に失敗した場合は CPU に切り替える。画像の並列数はプロセスが利用可能な論理 CPU 数に合わせ、画像数を上限にする。`--image-workers N` でメモリ使用量や並列数を調整できる。GPU 使用時もデコードとミップ生成は CPU で並列実行する。CPU 固定は環境変数 `SASHIKO_TEXTURE_ENCODER=cpu`、GPU 必須は `gpu`、自動選択は `auto`。クッカーの `scene-texture-encoder` コマンドで選択結果を確認できる。

`--gpu-batch-mib N` で、1回の GPU 送信にまとめる画像の作業量を MiB で指定する（既定 128）。入力の全ミップ、圧縮出力、読み戻しを合算し、準備済みの画像から残容量に収まる組み合わせを選ぶ。追加の枚数上限は `--gpu-batch-images N` で指定でき、`1` で画像別送信と比較できる。キャッシュが空のときの実際の送信回数・枚数分布は計測 JSON の `gpu_batches.submissions` と `images_per_submission` に記録する。`peak_working_bytes` は最大バッチの推定作業バイト数、`readback_wait_s` は送信後の読み戻し待ちの合計秒数、`image_wall_s` はキャッシュ処理を含む画像工程の経過秒数。[Bistro のバッチ別計測](../../../../docs/verification/assets.md#bistro-gpu-batches)

`timings.json` の `texture_encoder` は実際に使ったエンコーダー、`fallback_reason` は CPU への切り替え理由。`gltf_to_publish_s` は glTF 読み込みからシーン公開までの経過秒数、`stages_s` は工程別の作業秒数で、画像処理ではワーカー間の合計。画像変換 `image` の内訳は `decode`、`mips`、`bc_compress`。変換と再利用の件数は `conversions` に保存する。キャッシュ照合には変換器・入力内容・変換条件を使い、ヒット時に格納済みオブジェクトの内容ハッシュを検証する。

`stages_s.mesh_material_placements_wall` は画像工程が終わってからメッシュ・材質・配置を組み立てる区間の経過秒数。glTF の `scene` に `--timings` と `--cache` を指定すると、`serial_cache_s` にメッシュ・材質別の内訳も出力する。`prepare_inputs` はメッシュ属性・インデックスなどの入力ハッシュ生成を含む。`cache_object_publish`、`recipe_publish`、`output_object_publish` は保存先別の経過秒数で、`write_all`、`sync_all`、`rename` はその内数。実行されなかった操作のキーは省略する。[Bistro の実測](../../../../docs/verification/assets.md#bistro-serial-cook)

太陽に正対した面の照度は両シーンとも **100,000 lx**。晴天モデルは Hošek–Wilkie 1.4a、大気混濁度 3、地表反射率 0.2。元の太陽方向を保つため、Sponza の太陽高度は約 69°、Bistro は約 29° になる。円盤の分光放射輝度を CIE 1931 の等色関数で積分し、直射が指定照度になるよう太陽と空の両方に同じ校正倍率を掛ける。下半球は太陽と空に照らされた水平な拡散地面として扱う。背景にだけ太陽円盤を入れ、照明・反射の環境マップには円盤周辺の明るい空を残す。アセットには半精度の格納倍率を記録し、描画・ベイク時に物理単位へ戻す。

通常のクックには同梱のモデル係数を使う。再生成する場合は pbrt-v4 の `20e41fd83789f12550e2c31b2047898c9e20e46c` をチェックアウトし、Clang と NumPy が使える環境で `python verification/scenes/renderer/pipeline/fit_daylight.py PBRT_CHECKOUT` を実行する。クック後に `python verification/scenes/renderer/pipeline/verify_daylight.py sponza PACKAGE`（または `bistro`）で背景円盤の直射法線照度と照明マップの水平面天空照度を再測定できる。[モデルの原典](https://cgg.mff.cuni.cz/projects/SkylightModelling/)・[モデルのライセンス](../pipeline/daylight-LICENSE.txt)

各出力の `scene` を開く。Bistro の視点名は `bistro-corner` と `street`、Sponza は `gallery` と `renderer`。静止画は 1920×1080 で、同名の `.display.json` に撮影時の露出が残る。

Bistro と Sponza のネイティブ版は Forward+ と [Visibility Buffer](../../../../docs/design/materials.md#visibility-buffer) を宣言する。共通 Web ビューアーはForward+ を使う。Namaqualand の Windows 配布では、配布シーンの FXAA・仮想影・表示カーブをプロファイルに反映する。AgX を使う配布物には LUT も同梱する。[ビューアーのプロファイル](../shader-profiles)・[アプリ用シェーダの cook](../../../../docs/development/rendering.md#shader-profiles)

ネイティブのウィンドウ、経路の歩行、ベンチマーク、静止画と RGBA 連番では、
`--api vulkan` または `--api d3d12` の後、パッケージの前に
`--technique forward-plus|visibility-buffer` を指定できる。
`--meter`、`--timing-route`、`--display-route` は各コマンドの位置引数で同じ方式を選ぶ。
`--visibility` は可視性の診断。描画方式の切り替えには使わない。

既存のシーンを再ベイクせずに Vulkan シェーダを生成して配置する例。

```powershell
$profile = "verification/scenes/renderer/shader-profiles/bistro.json"
& $cook shader plan --profile $profile --backend vulkan
& $cook shader cook --profile $profile --scene "$out/bistro/scene" --backend vulkan --output "$out/bistro/scene/shaders"
```
出力した一覧を[照合](#material-inventory)し、対象パッケージと API ごとの承認値を指定してビューアーをビルドする。

```powershell
$viewer = "target/release/scene-viewer.exe"
& $viewer --api vulkan "$out/bistro/scene" bistro-corner
& $viewer --api d3d12 "$out/sponza/scene" gallery
& $viewer --api vulkan "$out/sponza/scene" renderer --display-capture "$out/sponza/courtyard.png"
```

表面積分の `samples` は既定で 1024。`texels_per_metre` は基準密度で、標準ベイクでは補間誤差を使って実際の密度を選ぶ。

ライトマップの密度、照度プローブ、反射プローブは個別に設定する。マスク材質は照度プローブで受光する。Bistro は昼光用に元のローカルライトを外す。変換元の ORM の R が全域で黒いため、Bistro の照明プロファイルに従いマテリアル AO の強度を 0 にして G の粗さと B の金属度を使用する。Sponza は接線が退化した 4 プリミティブの接線を MikkTSpace で再生成する。プレビューの配置別検査は `coverage.json` に保存する。

Lucy、Bistro、Sponza、Namaqualand は同じ自動配置を使う。既定の拡散・反射プローブの合計予算は保存32 MiB、GPU常駐ピーク64 MiB。変更する場合は通常のレシピの `lighting_bake.probe_budget`、面積予算ベイカーのレシピでは直下の `probe_budget` に、たとえば `{"stored_bytes": 16777216, "resident_bytes": 33554432}` を設定する。必要なプローブ数はシーンから求め、反射は描画時に最大32個を常駐させ、各地点で最大4個を混ぜる。

既存の表面ページを保ってプローブを更新するには、元の `lighting-inputs` を持つパッケージで `sashiko-asset-cook bake-probes <package> <lighting-recipe>` を実行する。プローブで受光する不透明物を含むシーンでは、通常のクック時と同じ `probe_primitives` を渡す。初回のログには保存量、GPUペイロード、キャプチャ数と常駐枠数が出る。照明・形状・材質・予算を保って表面設定やカメラだけを変更すると `joint probes: reused` で再利用できる。

`supported` で `repair` を有効にすると、登録視点から見える材質の鏡面反射も評価し、同じ個数予算の中で候補を入れ替える。暗い客席やひさしを重視する場合は、そこが見える視点をシーンに登録して再ベイクする。[反射プローブの自動配置と受光点の補正](../../../../docs/verification/lighting.md#reflection-placement-repair)

<a id="vt-inspect"></a>

## 同じ経路で固定常駐、Mip 配信、仮想テクスチャを比較する

[vt-inspect](../src/bin/vt-inspect/main.rs) は画面を開かず、
3 方式で同じカメラを動かしてから、水平の向きを一度に 180 度変えます。
`terrain` は 512 m 四方の固有画像、`shared` は同じ地形を 144 区画に分けて
同じ画像を繰り返す例です。`charts` は 16 枚の UV2 照度マップを同じ地形に割り当てます。
この 3 つと後述の `wide` は外部データ不要です。Windows での実行例です。

```powershell
$out = $taskRun
cargo build --locked --release -p renderer-scenes --features scene-stream-metrics,d3d12,memory-profiling --bin vt-inspect
$vt = "target/release/vt-inspect.exe"
& $vt --scene terrain --backend vulkan --frames 300 --repeats 3 --output "$out/terrain-vk"
& $vt --scene shared --backend d3d12 --frames 300 --capture --output "$out/shared-dx"
& $vt --scene charts --backend vulkan --repeats 3 --profile --output "$out/charts-pool"
& $vt --scene charts --backend vulkan --repeats 3 --profile --separate-charts --output "$out/charts-each"
```

Bistro の照度マップを調べる場合は、[標準シーンの手順](#standard-daylight)で
ベイクまで済ませます。以下では `$package` が生成先の `bistro/scene` を指します。
Vulkan だけの環境では上のビルドから `d3d12` を外します。Windows で D3D12 だけを組み込む場合は `--no-default-features` を加えます。`--backend` を省略すると Vulkan が優先され、D3D12 単独構成では D3D12 が選ばれます。

```powershell
& $vt --scene bistro --package $package --backend vulkan --capture --output "$out/bistro-vk"
```

- 出力には新しいディレクトリを指定します。`wide` 以外では各方式で使う原本からページを切り出し、
  画像ごとに `texture-N.vt` を作ります。Bistro は 1 回あたり約 2.5 GB の空きが必要です。
- `--budget-mib` は要求用の画像を含むテクスチャの上限です。既定は地形 16、共有 10、
  照度 24、Bistro 192、広域 256 MiB。
  `--transfer-kib` は 1 更新の転送上限で、既定は 2,048 KiB です。
  `--separate-charts` で `charts` と Bistro の物理枠を各照度マップに固定配分できます。
- `results.json` の `results` は試行と方式ごとに、フレーム別の要求と供給、占有枠、転送量、
  所要時間、集計値を記録します。`recovery_95` は 3 フレーム連続で要求の 95% 以上を満たした
  最初のフレームまでの枚数と処理時間の和です。旋回直後から達成なら 0、
  未到達または経路に旋回もジャンプもない場合は `null` です。
- `--capture` は最終試行の旋回直前・直後・最終フレームで描画結果と `*.coverage.png` を保存します。
  緑は要求を満たした場所、黄は粗い表示、赤は VT の最粗ページによる代替です。
  VT では `*.requested.png` と `*.supplied.png` で要求と表示の Mip を比較できます。
  `*.residency.png` は常駐が緑、処理中が青、更新待ちが紫、未常駐が赤です。
  速度比較用の実行では `--capture` を省き、追加の読み戻しを避けてください。

### 広域の負荷と要求の遅れを測る

`wide` は 1 m あたり 120 texel で 4、16、32 km 四方を扱う VT 専用の試験です。
CPU の手続き生成器が必要なページだけを作ります。地形の幾何と材質は比較用に簡略化しています。
次の例は両 API の測定後に [集計ツール](../vt_report.py) で予算と Mip 分布、充足率を検算し、
新しいディレクトリに `index.html`、`summary.csv`、`summary.json` を作ります。
Python 3.10 以降の標準ライブラリだけで実行できます。

```powershell
$runs = @()
foreach ($api in 'vulkan','d3d12') {
    foreach ($km in 4,16,32) {
        $dir = "$out/wide-$km-$api"
        & $vt --scene wide --km $km --backend $api --async --profile --width 1920 --budget-mib 128 --transfer-kib 2048 --frames 300 --repeats 3 --output $dir
        if ($LASTEXITCODE) { throw $dir }
        $runs += $dir
    }
}
python -B verification/scenes/renderer/vt_report.py --output "$out/report" @runs
```

- `--route tour` が既定です。前進後に水平 180 度旋回します。`jump` は中央フレームで
  一辺の 88% を移動します。`walk`、`dash`、`drive`、`flight` は 1.6、6.2、40、100 m/s です。
  高度を変える飛行を含め、カメラの移動量は仮想の 60 fps で固定します。
- `drive` と `flight` に `--prefetch-frames 3` を付けると、現在の要求を進行方向に
  3 フレーム分移したページも候補にします。設定範囲は 0～12 で既定は 0 です。
  要求点を 4 点ごとに取り、連続した重複を省き、各 Mip のページ単位に丸めます。
  運動は等速と仮定し、未来の要求画像は使いません。図表の `+3f` はこの先読みを示します。
- `--queue` は同時処理できるページ数です。1～128 で既定は 32 です。例えば RGBA8 の
  128 角を一度に 8 MiB まで送る比較では `--transfer-kib 8192 --queue 128` とします。
  表の更新や未完了の処理がある場合、上限まで転送できるとは限りません。
- `--page-side 128` または `256` を選びます。ページの端の余白は各 4 texel です。
  `--divisor 4`、`8`（既定）、`16` で要求画像の幅と高さをそれぞれ割ります。
  `--width` は 1280（既定）または 1920。縦横比は 16 対 9 です。
- 分母を変えると評価に使う点も変わります。同じ点で比べる場合は `--reference-grid` を加えます。
  同じカメラの要求を縦横 1/4 で一度記録し、本測定では各描画の表を保存しておいて、
  終了後に照合します。配信の決定には当該フレームで測った要求だけを使います。
  集計ツールは同じ API・経路・寸法に対して保存済みの要求列の SHA-256 を照合します。
  画面 1920×1080 で 300 枚の要求列だけで約 297 MiB、別に各時点の表が必要です。
  対象は `wide --async`、300 枚以下、256 MiB 以下、撮影なしです。
  さらに `--pace-60` を付けると、投入開始を毎秒 60 回に合わせてワーカーに時間を与えます。
  画面は開かず、遅れたときは追いつくために連続投入しません。実際の間隔は `cadence_us` で確認します。
- `--vt-only` で通常方式の再生を省きます。`--async` は VT だけを対象に次の描画を先に投入します。
  描画時点の表を保存し、完了後の要求と照合します。`us` は投入とそのフレームの回収の和で待ちを含み、
  `cadence_us` は診断集計も含めた完了間隔です。両方とも画面表示の速度ではありません。
- `--profile` では各描画の `gpu_us` に要求と不透明パスを含め、転送は
  `transfer_gpu_us` に Graph ごとに記録します。CPU の `worker_us` は別スレッドの累計です。
  一覧では条件ごとに各試行の値の中央値を取り、個々の試行も選べます。
  計測には開発検証を外し、検査には `development-validation` を加えてください。
  別構成でテストした後は、計測直前に上の `cargo build` を再実行します。
  同じ出力先の実行ファイルがテスト時の構成に替わることがあります。
  起動時に開発検証・メモリ計数・GPU 時刻の有効状態を表示します。
  時間とメモリの集計前に `results.json` の `validation` が `false` で、
  各試行の `allocations` に計数値があることを確認します。

[配信方式の選択と入力のクック](../../../../docs/design/asset-pipeline.md#virtual-textures)・[各方式の測定結果と適用範囲](../../../../docs/verification/assets.md#vt-evaluation)

## PBRT v4 をシーンパッケージに変換する

PBRT の静的な透視カメラ、RGB film、画像付き infinite light、Include、Attribute/Object スコープ、ObjectInstance、変換行列・平行移動・回転・拡縮、ReverseOrientation、名前付き材質、PNG imagemap、バイナリ little-endian 三角形 PLY に対応します。PLY は位置のみ、または位置・法線・UV の順の入力に対応します。共有形状は配置ごとに複製せず、glTF と同じ頂点・接線・材質・画像の形式に変換します。出力先と同階層の `.sashiko-pbrt-cache` に、入力・変換器・縮尺・面向きから識別したメッシュを保存します。再利用時に出力のハッシュを照合します。

同梱のテスト素材からシーンパッケージを生成する例です。出力の `scene.json` に配置を、`objects/` に共有するメッシュと材質を保存します。

```powershell
target/release/sashiko-asset-cook.exe scene tools/sashiko-asset-cook/tests/fixtures/pbrt/postcards.pbrt tools/sashiko-asset-cook/tests/fixtures/comparison-view.json "$taskRun/cards"
```
