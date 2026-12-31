# シェーダーと D3D12 バインディングの保守

<a id="sample-cook"></a>

## サンプルと描画試験の事前クック

材質や受光の GPU 負荷を比較するときは、[材質診断の手順](../guides/profiling.md#material-diagnostics)で
通常版と別の出力先に `shader material --diagnostic` の比較版を生成します。

[水彩のクック](../guides/watercolor.md#watercolor-cook)には `cargo xtask shaders watercolor` を使います。
`--with-output` を付けると Lab が使う共通の SDR 出力も入ります。

ソースから標準描画サンプルを起動するときは、初回とシェーダー更新後に対象のチェックアウトでクックします。
Windows x64 の Vulkan SDK 1.4.341.1 と Python 3.11 を用意します。SDK の場所は `VULKAN_SDK` または `--sdk` で指定できます。

```powershell
$env:VULKAN_SDK = "C:/VulkanSDK/1.4.341.1"
cargo xtask shaders cook
cargo xtask shaders materials
```

両コマンドとも既定で Vulkan と D3D12 を用意します。片方だけを使う場合はそれぞれに
`--backend vulkan` または `--backend d3d12` を付けます。

- `shaders cook` は共通のシェーダーを作ります。`--jobs N` で並列数を指定でき、承認された SHA-256 と
  一致するファイルは再利用します。WebGPU の変換器はクックツールに含まれます。
  `--backend webgpu` で WGSL を、`--backend all` で全形式を作ります。
- `shaders materials` は各アプリのプロファイルに登録した構造をクックします。
  `--project frame`（機能別の検証）、`--project terrain`（[Terrain Lab](../guides/terrain-lab.md)）、
  `--project renderer`（描画試験・デモ）、
  `--project vegetation`（植生ツール）で対象を絞れます。
  `--verify` はコンパイラーを起動せず、現在の計画、アプリの承認値とローカルの全ファイルを照合します。
  共有 HLSL を変更してもモジュール名が同じなら、変更前の承認値と生成物の組でもこの照合を通ります。
  共通の照明や頂点処理を変更したときは、影響するプロファイルと[試験用の合成材質](#合成材質をコンパイルする)を
  改めてクックし、変更した段と ABI を確認してから各承認値を更新します。
  実行時ディレクトリを入れ替える場合、API ごとの `materials/` と
  ルートの `materials-<api>.review` も一緒に配置します。
- 材質用の VSM 頂点シェーダーもタイル境界でクリップする場合、[Terrain Lab の例](../../verification/scenes/terrain/materials.json)
  のようにプロファイル直下に `"virtual_shadow_clip_distance": true` を指定します。Vulkan の対象に
  `caster_clipped.vert` と、メッシュレット使用時には `meshlet_clipped.vert` を追加します。
  通常版も同梱し、[有効なデバイス機能](../design/vulkan.md#vsm-meshlets)に応じて選びます。
  既定値は無効です。追加した版も同じ手順で承認・照合します。

- `standard-shaders/`、`material-shaders/`、`canvas-shaders/`、`quality-shaders/` と試験用バイナリ・反射情報はローカルに生成します。Git や LFS に追加しません。
- `quality-capture` 付きでビルドする場合は、先に有効なネイティブ API の分をクックします。
- `renderer-scenes` の `bistro`、`lucy`、`materials` は `cargo sashiko … cook` がプロファイルの選択分を直接生成します。別途この手順を実行する必要はありません。
- 配布物には使用するクック済みファイルを同梱します。利用者の環境や通常の Cargo ビルドでシェーダーコンパイラーは起動しません。

通常の CPU 検査は `cargo xtask check` で実行できます。ネイティブ両形式をクックした後は、次のコマンドでバイナリ、反射情報、実ファイルの取り込みと再パッケージを検査できます。

```powershell
cargo xtask shaders verify
cargo xtask shaders abi
cargo test --locked -p sashiko-renderer-pbr -p sashiko-asset-cook --features sashiko-renderer-pbr/vulkan --lib --bins --test shader_profile cooked_shader_ -- --ignored
```

## SPIR-Vの検証

Vulkan SDK **1.4.341.1**の`glslc`と`spirv-val`を使う。
シェーダーの生成・変換後に、[検証スクリプト](../../xtask/shaders/validate-spirv.ps1)へ
検証対象のファイルを明示して渡す。

```powershell
& C:/VulkanSDK/1.4.341.1/Bin/glslc.exe --target-env=vulkan1.3 --target-spv=spv1.3 -fshader-stage=compute example.comp -o target/example.spv
& ./xtask/shaders/validate-spirv.ps1 -Path target/example.spv -Validator C:/VulkanSDK/1.4.341.1/Bin/spirv-val.exe
```

複数ファイルには`-Path @('target/a.spv', 'target/b.spv')`を指定する。
スクリプトは`--target-env vulkan1.3`で検証し、緩和オプションを使わない。
ファイル・toolの不足、ディレクトリの指定、validatorの失敗は非ゼロで終了する。
ビルド処理から呼ぶ場合は、その終了コードでビルドも失敗させる。

`-Validator`を省略すると、`VULKAN_SDK`、既存のWindows固定SDK、PATHの順に選ぶ。
明示したtoolや`VULKAN_SDK`が無効な場合は、その原因を報告して失敗する。
複数SDKが入っている環境では、上の例のように版の分かるパスを渡す。

管理下のShaderと生成済みSPIR-Vは`crates/sashiko-renderer-core/shaders/`にある。
固定compilerでの再生成・validator・binary一致確認は[開発手順](gpu-tests.md#rendergraphとヘッドレス描画)を参照する。
通常のCPU試験やCPUだけのCriterion測定にVulkan SDKを要求しない。
SDKの構成は[固定版のSPIR-V toolchain](https://vulkan.lunarg.com/doc/view/1.4.341.1/windows/spirv_toolchain.html)を参照する。

## WebGPU 用 WGSL の生成と検証

標準パスの WGSL はアプリの cook で選択し、描画の準備時に配布マニフェストから読み込む。共有の Web ビューアーは、開いたシーンと選択した描画方式の PBR ステージを取得する。
[sashiko-wgsl](../../tools/crates/sashiko-wgsl/) が Naga 30.0.2 を Rust ライブラリとして使用する。
新規クックには固定版 Vulkan SDK 1.4.341.1 を用意する。WGSL 変換ツールの個別インストールは不要。
クック済みの共通ステージと Core の検証だけなら SDK も不要。

```sh
cargo xtask shaders cook --backend all
cargo xtask shaders webgpu --validate-packaged
```

共通ステージと合成材質には DXC の SPIR-V を使う。DDGI は従来どおり GLSL から
`DDGI_WGSL` を指定してコンパイルし、変換後にワークグループの一様性と浮動小数点定数を補正する。
WebGPU 用のコピーだけで深度画像型、有限値判定、書き込み専用バッファ、プッシュ定数を調整する。
ワールド空間のデカールは座標の微分を条件分岐の前に移す。調整後は `spirv-val` を通す。
頂点の Y は Naga が一度変換し、UV の粗い勾配は `dpdxCoarse` と `dpdyCoarse` に対応する。

WGSL を再解析して SPIR-V に戻し、元のステージ、バインディング座標、ワークグループ寸法と照合する。
共通ステージは[クック先](../../tools/sashiko-asset-cook/shaders/sample-layout.json)の `webgpu/` に置く。
`--validate-packaged` では変換入力と出力の[承認ハッシュ](../../crates/sashiko-renderer-pbr/src/shader_assets/webgpu-manifest.json)も検証する。

[水彩の25段](../guides/watercolor.md#watercolor-cook)は `cargo xtask shaders watercolor --backend webgpu --with-output`
で個別にクックする。水彩の承認済み SPIR-V に共通の変換器を適用し、入力と出力を
[水彩の承認一覧](../../crates/sashiko-renderer-watercolor/shaders.sha256)で照合する。
Lab で使う SDR 出力とスキニング用の `skin.comp` は共通の承認一覧で照合する。
同じコマンドに `--verify` を付ければ
SDK や WGSL 変換器を呼ばずに配布ファイルを確認できる。
ラスターパラメータは group 0・binding 255 の uniform に格納する。
深度テクスチャの手動比較には、unfilterable-float と nearest sampler を組み合わせる。

## 合成材質をコンパイルする

[型付きサーフェス](../design/materials.md)の入力はプログラムごとの HLSL を含まない。
登録したグラフと対象パスの組み合わせを計画し、同じ構造は共有する。値や画像ごとに
プログラムを用意する必要はない。実行中に使う構造はアセットまたはプロファイルに含める。
次の例で `$out` には当該作業の出力ディレクトリを指定する。複数の材質は `--material` を繰り返す。

```powershell
$dir = "crates/sashiko-renderer-pbr/tests/material_graph"
$inputs = @("--profile", "$dir/profile.json", "--material", "$dir/paint.material.json",
            "--material", "$dir/plain.material.json")
cargo build --locked -p sashiko-asset-cook
foreach ($api in "vulkan", "d3d12", "webgpu") {
    target/debug/sashiko-asset-cook shader material-plan @inputs --backend $api
    target/debug/sashiko-asset-cook shader material @inputs --backend $api --output $out
}
```

共通シェーダーのパッケージと同じルートに置く。クックは固定版 SDK の DXC に
`-HV 2021` と `-WX` を渡し、SPIR-V は spirv-val と SPIRV-Cross、DXIL は内部検証器と
`-dumpbin` で検査する。WebGPU は同じグラフから生成した HLSL と検証済み SPIR-V を使い、
[共通の変換器](#webgpu-用-wgsl-の生成と検証)で WGSL を生成し、変換後のバインドを検証する。
レビュー対象は生成器、パスの HLSL、入力グラフ、リフレクション結果、
出力した `materials-<api>.review` のプログラム名と SHA-256。配布先でレビュー結果を更新しない。
審査後にアプリ側に保存したリストだけを `include_str!` で取り込み、`ReviewedMaterials::new` の
安全契約を満たす。[実行例](../../crates/sashiko-renderer-pbr/tests/material_graph.rs)はチェックイン済みの一覧と
実行時に読む全モジュールの照合を初期化時に行う。

<a id="decal-shaders"></a>

### マテリアルデカールの投影を確認する

[地形のプロファイル](../../verification/scenes/terrain/materials.json)では `decal_receivers` に受け側の材質名を列挙する。
元のグラフに加え、同名に `_decals` を付けた投影版をクックする。地表は全域 VT 版を使う。
任意の材質には [層を含む JSON](../../crates/sashiko-renderer-pbr/tests/material_graph/decal.material.json)を直接渡せる。
いずれも [受け側の制約](../design/materials.md#material-decals)がある。

独立した実機試験では、共通シェーダーを準備してから次を実行する。`$decalOut` には
上記の合成材質の出力先 `$out` とは別の、作業専用の空のディレクトリを指定する。
生成した一覧を両 API の `decals-<api>.review` と照合する。生成器の変更時は承認前に上記の審査も行う。

```powershell
$dir = "crates/sashiko-renderer-pbr/tests/material_graph"
cargo build --locked -p sashiko-asset-cook
foreach ($api in "vulkan", "d3d12") {
    target/debug/sashiko-asset-cook shader material --profile "$dir/profile.json" --material "$dir/decal.material.json" --backend $api --output $decalOut
    if ((Get-FileHash "$decalOut/materials-$api.review").Hash -ne (Get-FileHash "$dir/decals-$api.review").Hash) { throw $api }
}
$env:SASHIKO_DECAL_FIXTURE = (Resolve-Path $decalOut).Path
foreach ($extra in "", ",development-validation") {
    cargo xtask test --release -p sashiko-renderer-pbr --no-default-features --features "vulkan,d3d12,memory-profiling$extra" --test material_graph decals:: -- --ignored --nocapture --test-threads=1
}
```

合成材質の試験もまとめて実行するには `$env:SASHIKO_MATERIAL_FIXTURE = (Resolve-Path $out).Path`
も設定し、テスト名の指定 `decals::` を外す。

<a id="material-cook"></a>
### 材質資産とシェーダーの生成順

1. 単体で使う場合は `sashiko-asset-cook material <file.material.json> <画像ルート> <file.rmat>`
   で材質を先にクックする。グラフから参照する画像はルート以下の `RIMAG001` または
   `.rgba`。後者は幅、高さ、mip 数の 32 ビット符号なし整数 3 個をリトルエンディアンで置き、
   大きいレベルから順に RGBA8 画素を続ける。色の解釈は入力ポートに従う。
2. `shader material-plan` と `shader material` の双方に `--material <file.rmat>` を渡す。
   `shader cook` に同じ引数を渡すと共通ステージと材質の両方を生成する。
   `--material <file.material.json>` も使えるが、画像を評価できないのでテクスチャを使う
   自動 LOD は生成しない。
3. glTF の `scene` クックでは画像の変換と材質の判定が含まれる。
   `sashiko-asset-cook material-report <シーンディレクトリ>` で各プリミティブの
   判定理由、コスト、誤差、マップの対応、採用した版のキーを JSON で確認できる。
   このレポートにシェーダーを承認する効力はない。

クック済みのシーンでは `--scene <ディレクトリ>` を指定する。近景と採用した遠景の両方が対象になる。
プロシージャルな材質はプロファイルの `materials` に名前とグラフを定義する。
`targets[].materials` に名前の配列を指定すると、その設定で使う構造に絞れる。省略すると同じファイルの
全構造を対象にする。[植生ツールの例](../../tools/sashiko-vegetation-studio/materials.json)のように、
実行側も `MaterialGraph::named_from_json` と `PbrShaderAssets::register_graphs` で同じ入力を登録できる。
WebGPU の画像数が上限を超える場合は[内訳](../design/materials.md#描画方式とプログラム選択)に従い、
画像をまとめるか減らし、もう一度計画を確認する。

出力の `materials-<api>.review` を配布する場合は、審査済みのファイル全体の SHA-256 を
アプリに組み込み、`ReviewedMaterials::pinned` で読み込み時に照合する。
[標準ビューアーの手順](../../verification/scenes/renderer/docs/viewer.md#material-inventory)を参照。

材質の実機試験は 64×32 の専用シーンを使う。塗膜、切り抜き、UV1、点光源と矩形光源を
同じ視点の静止画で検査する。クックした一覧を照合してから次を[専有実行](testing.md#shared-gpu)する。

```powershell
$env:SASHIKO_MATERIAL_FIXTURE = $out
cargo xtask test --release -p sashiko-renderer-pbr --no-default-features --features vulkan,d3d12,memory-profiling,development-validation --test material_graph _still -- --ignored --test-threads=1
cargo xtask verify webgpu --channel chrome --development-validation --material-fixture $out
```

Chrome の試験は WebGPU の共通ステージも事前にクックする。ローカルライトなしの Forward+ で
画像差し替えと塗膜の値を変えた 2 状態を描き、色と深度を CPU と比較する。
製品構成では `development-validation` を外す。ネイティブの方式間の比較では
`_still` を `_material` に替え、同じシーンを各方式と仮想影で確認する。
全画素を比較する場合は `SASHIKO_MATERIAL_CAPTURE` に作成済みの課題専用ディレクトリを指定する。
各条件の色（RGBA16F）と深度（D32F）は左上から行順のリトルエンディアンで、
`Dxil-ForwardPlus-0.rgba16`、`SpirV-ForwardPlus-0.d32` のような名前で保存される。

<a id="material-shader-build"></a>

## パステンプレートと材質関数をビルドする

パスの頂点・fragmentテンプレートと材質型のHLSL includeをアセット側で用意する。
テンプレートはパス固有の`main`と入出力を定義し、必要なステージで`#include RENDERER_MATERIAL_INCLUDE`を使って材質関数を呼ぶ。
ビルド入力はJSONで、`schema_version: 1`、名前付きの`templates`と`materials`、コンパイルする組を並べた`programs`を指定する。
ソースと任意の`include_dirs`は入力ファイルからの相対パスで指定できる。

Python 3.11以降と固定版Vulkan SDKを使い、たとえば[Bistroのビルド入力](../../verification/scenes/renderer/assets/bistro/material-programs.json)を次のようにビルドする。
出力先には新しいディレクトリを指定する。SDKの場所は`VULKAN_SDK`または`--sdk-root`で指定できる。

```powershell
python -B xtask/shaders/build_material_programs.py --manifest verification/scenes/renderer/assets/bistro/material-programs.json --output .tools/bistro-material-programs
```

`manifest.json`はテンプレート・材質型の組と、各ステージのSPIR-V／DXIL、反射情報とhashを結ぶ。
テンプレートや材質の変更時は該当する組をビルドし直す。実行時のresolverはその組のバイナリと、レビュー済みの
頂点・定数・リソースのABIおよびアクセス契約を[既存の取込境界](rendering.md#runtime-shader-import)で照合してProgramを返す。

標準シェーダの HLSL は `crates/sashiko-renderer-pbr/shaders/` の描画機能別ディレクトリに置く。共有する頂点・材質・照明処理は `geometry/`、`material/`、`lighting/` に、仮想影は `shadow/virtual/`、最終出力と関連ライセンスは `post/output/` にある。
[クック定義](../../tools/sashiko-asset-cook/shaders/standard-programs.json) が論理モジュール名をソース・コンパイル条件に対応付け、[照合データ](../../crates/sashiko-renderer-pbr/src/shader_assets/standard-reviewed.json) がソースと生成物のハッシュを記録する。クック時はアプリのプロファイルで選択したバリアントだけを処理する。配布用のバックエンド別ディレクトリには、論理名とパスの `manifest.json`、ファイルごとの SHA-256 を記録した `digests.json` が入る。

描画品質を収録する `qa_` バリアントは、同じ HLSL を `SASHIKO_QUALITY=1` でコンパイルする。Vulkan と D3D12 のモジュールを `crates/sashiko-renderer-pbr/quality-shaders/` に置き、[ビルド時](../../crates/sashiko-renderer-pbr/build.rs)に `quality-capture` 付きのレンダラーに組み込む。ゲームは通常の素材とシェーダーを読み込む。追加する画像と画素の意味は [描画品質の観測](../design/live-inspector.md#visual-qa)を参照。

標準シェーダーの実装や生成方法を変更し、承認内容を更新するときだけ、次の順で再生成する。ソース、ツールチェーン、ABI と出力差分を確認し、照合データの変更をレビューする。

```powershell
cargo xtask shaders standard
cargo xtask shaders webgpu
```

ネイティブ専用の変更も WebGPU の入力ハッシュに含まれる。Rust 用の照合コードは [build.rs](../../crates/sashiko-renderer-pbr/build.rs) が二つの承認データから Cargo の `OUT_DIR` に生成する。エンジンが直接組み込むシェーダーと承認データは Git で管理する。固定 SDK の出力は次のコマンドで照合する。

```powershell
cargo xtask shaders standard --sdk C:/VulkanSDK/1.4.341.1 --verify
```

<a id="bake-shaders"></a>

プローブ・反射・フィルム用の HLSL と生成物は `tools/crates/sashiko-lighting/shaders/` の `transport/` と `film/` に分ける。表面積分のシェーダーは [sashiko-lightmap-bake](../../tools/crates/sashiko-lightmap-bake/README.md) が管理する。
ベイクを変更したときは次のコマンドで再生成して照合する。描画用とベイク用の生成スクリプトは固定版 DXC と SPIR-V 検証器を共有する。

```powershell
& ./xtask/shaders/regenerate_bake.ps1 -SdkRoot C:/VulkanSDK/1.4.341.1
& ./xtask/shaders/regenerate_bake.ps1 -SdkRoot C:/VulkanSDK/1.4.341.1 -Verify
```

`-Verify`は一時directoryで再生成し、checkoutを書き換えずbinary・reflection・manifestを照合する。
CI の `python -B xtask/shaders/verify_pipeline_manifest.py --sources-only` は SDK なしで HLSL、ライセンス、include、ツールチェーン定義、組み込みシェーダーと承認データを照合する。Windows では全形式のクック後に同じスクリプトを引数なしで実行し、ネイティブバイナリと反射情報も検査する。
UTF-8/BOMなし・LFへ揃えたHLSLとincludeを両ターゲットで使い、同じbyte列をhashへ使う。
両形式のentry pointは`main`、標準のshader modelは6.0、HLSLは2021、最適化は`-O3`。
表面ベイクの Vulkan ray query 版は shader model 6.5、Vulkan 1.2 ターゲットと `SPV_KHR_ray_query` を指定して SPIR-V 1.5 を生成する。
`BISTRO_LOCAL_LIGHTS`と`BISTRO_INSTANCING`でバリアントを選ぶ。SPIR-V 1.3の出力に
`-spirv -fspv-target-env=vulkan1.1`を指定し、`spirv-val --target-env vulkan1.3`で実行環境の契約を確認する。
SPIRV-CrossはSPIR-Vのreflectionに使い、DXILはDXCの内部validatorと`-dumpbin`を使う。
PBR の色・深度パスの頂点clip変換は明示したFP32演算順序と`NoContraction`を保ち、DXILのfast演算やFMA等への
縮約・再結合を生成時に拒否する。camera/ABIやfragment最適化を変えず、対象をclip演算へ限定した
[採用理由とリスク](../design/implementation-policy.md#bistro-runtime-cook)に従う。
更新時はshaderとRust descriptorのABI、footprintと安全性契約をレビューする。
hash/reflectionの一致だけで未信頼shaderを安全とみなさない。

`compare_runtime.py`はrunnerの`report.json`とHDR/SDR/depthを読み、固定profileと全画素・ROIの誤差を集計する。
captureは実体解決後もreport directory内にあることを要求する。Windowsの通常/拡張長pathは
比較用表現を正規化し、実際の読込pathを保持したまま同じ包含条件で検査する。device/volume namespaceは受け付けない。
並行build/cook/重い試験/GPU/性能収集には`xtask/verify/exclusive_work.ps1`の共有lockを使い、
`FileMode.CreateNew`で取得した自分のtokenだけをfinallyで解放する。他者lockを消さない。
プロファイルとハッシュ、二 API の照合結果は[シェーダーの検証](../verification/renderer.md#material-shader-verification)へまとめる。

## D3D12 bindingsの生成

`d3d12` featureはWindows限定のprivate bindingsを使う。公開Graph／Engineへnative型を出さず、
通常ビルドは[生成済みRust](../../crates/sashiko-renderer-core/src/backends/d3d12/bindings.rs)を使う。
Device・単一DIRECT queue・buffer Graph実行もこのprivate生成型を使う。
COM参照やnative handleを公開runtime／Graph APIへ露出させない。

[生成tool](../../xtask/d3d12-bindings/Cargo.toml)は独立したCargo workspaceとlockfileを持ち、
`windows-bindgen`、`windows-default`、間接依存の`windows-metadata`を0.100.0へ固定する。
runtimeの`windows-core`も0.100.0。各crateのMSRVは1.95で、リポジトリのRust 1.99.0を使う。
入力は固定`windows-default`の`Windows.Win32.winmd`、
API一覧は[filters.txt](../../xtask/d3d12-bindings/filters.txt)を正とする。
固定crateのchecksumは二つのlockfileに保存し、生成コードのMIT／Apache-2.0ライセンスをtoolディレクトリへ同梱する。

```powershell
& ./xtask/d3d12-bindings/regenerate.ps1
& ./xtask/d3d12-bindings/regenerate.ps1 -Verify
```

`-Verify`は一時ファイルへ再生成し、固定Rustのrustfmt適用後に全byteのSHA-256一致を確認する。
生成toolの取得・実行にはRustと初回のネットワーク接続が必要だが、Windows SDKは不要である。
DXCのnative loaderは使わず、固定shaderの生成は次節のCLIを使う。
Device・診断に加えてcommand allocator／list、Fence、buffer copy・barrier・待機に必要なAPIを
filtersへ明示し、再生成・compile・検証を繰り返す。

通常workspaceとは別に、生成toolの依存も監査する。

```powershell
& ./.tools/cargo-deny/bin/cargo-deny.exe --locked --manifest-path xtask/d3d12-bindings/Cargo.toml --config deny.toml check
cargo fmt --manifest-path xtask/d3d12-bindings/Cargo.toml -- --check
```

`windows-link` 0.100.0と既存Vulkanの依存が使う0.2は、各crateの要求版が異なるため併存する。
COM ABIが同じでも、他の`windows` crateの型とprivate生成型のRust型互換性は保証しない。
初期のcommitted-resource基準と所有条件は[設計方針](../design/implementation-policy.md#161-第二バックエンドの選定と準備条件)を参照する。

## D3D12の固定shader生成

標準shaderとfixtureのうちtoolchain定義に列挙した管理下GLSL／SPIR-Vから、SPIRV-CrossでHLSL、DXCでDXILを生成する。
標準PBRとBistroのshaderは[HLSLからの直接生成](#material-shader-build)を使う。
入力のSPIR-Vは既存のVulkan基準を維持し、この手順では書き換えない。
通常のRustビルドは管理下のbinaryを利用し、shader compilerやSDKを要求しない。

```powershell
& ./xtask/shaders/core/regenerate-dxil.ps1 -SdkRoot C:/VulkanSDK/1.4.341.1
& ./xtask/shaders/core/regenerate-dxil.ps1 -SdkRoot C:/VulkanSDK/1.4.341.1 -Verify
```

`-Verify`は生成済みファイルを変更せず、不足・差分・tool不一致・変換失敗をエラーにする。
先に`regenerate.ps1 -Verify`で対象SPIR-Vの再生成一致と`spirv-val`を確認する。
[toolchain定義](../../tools/sashiko-asset-cook/shaders/dxil-toolchain.json)でWindows x64 SDKの
glslc・spirv-val・SPIRV-Cross・DXC・dxcompiler.dllのSHA-256と、変換引数を固定する。
SPIRV-Crossは`vulkan-sdk-1.4.341.0`、DXCは`1.9.0.5180 (e35541826)`である。
DXCの`-WX`と通常の内部validatorを使い、`-Vd`は使わない。
採用版は外部`dxil.dll`を探索せず、常に内部validatorを使う変更後の版である。
[DXCのvalidator変更](https://github.com/microsoft/DirectXShaderCompiler/releases/tag/v1.8.2505)と
[CLI・reflectionの公式説明](https://github.com/microsoft/DirectXShaderCompiler/wiki/Using-dxc.exe-and-dxcompiler.dll)を参照する。

[core の内蔵シェーダ](../../crates/sashiko-renderer-core/shaders/)は画面提示・ラスタ・コンピュートの機能ごとにソースとバックエンド別生成物を持つ。テストが読む反射情報と中間 HLSL はテスト用 fixture に、再生成結果のハッシュは [core の照合データ](../../xtask/shaders/core/reviewed.json) に置く。
shader modelは6.0、entry pointは`main`、HLSLは2021、最適化は`-O3`、debug情報・include・macroはない。
GLSLの入力hashだけはGitの改行設定に依存しないUTF-8／LFへ正規化し、binaryは全byteを比較する。
HLSL・reflection・manifestの改行は管理下の`.gitattributes`でLFへ固定し、reflectionの行末空白は除く。

[固定ABIの契約](../../crates/sashiko-renderer-core/tests/fixtures/shaders/dxil-contracts.json)には次を記録する。

- Computeは8×8×1で、RGBA8 sourceは`u0`、destinationは`u1`、modeのu32は`b0`のoffset 0、4 byte。
  読み取り専用のstorage imageも既定変換ではUAVになるため、D3D12側はRGBA8 typed UAV load/store能力を照会する。
  型の扱いに注意が必要な`--hlsl-nonwritable-uav-texture-as-srv`は使わない。
- Meshは28-byte頂点、MVPはoffset 0の64 byte、tintはoffset 64の16 byte。
  HLSLの`row_major`と`mul(position, matrix)`が組になるため、CPUのcolumn-major行列bytesは転置しない。
  cbufferの`b0`はDXCが割り当てた実reflectionで確認し、明示register指定と混同しない。
- 両vertex shaderへ`--flip-vert-y`を指定し、Vulkanの正のviewport高さとの向きを揃える。
  深度は両APIで0〜1のためclip-space Z補正は行わず、culling無効・通常Z・linear RGBA8を前提にする。
- Compositeのcombined samplerはHLSLで`t0`と`s0`へ分かれるが、`texelFetch`は`Texture2D.Load`になる。
  DXCは未使用の`s0`を除去し、実reflectionのactive bindingは`t0`だけである。
- `uniform.comp`はlocal size 1×1×1、`std140`の`uvec4`をset 0/binding 0から読み、
  Storageのset 1/binding 0へ書く。両blockはmember offset 0、16 byteである。
  HLSL/DXILでは`b0/space0`と`RWByteAddressBuffer u0/space1`へ対応する。
  `managed-abi.ps1`がSPIRV-CrossのJSON reflectionとDXC reflectionを契約へ照合し、
  slot/type/count/offset/size/local sizeや余分な資源の不一致を生成前の検証で拒否する。
  SDK不要の`test-managed-abi.ps1`は改変したreflection/契約が拒否されることも確認し、CIで実行する。
  Rustのmanifest binding表も通常CPU試験で生成reflectionへ照合し、runtimeでの再reflectionを避ける。
- `storage_read.comp`は同じlocal sizeと16-byte出力を使い、入力をreadonly `std430 uvec4`の
  set0/binding0へ置き換える。HLSL/DXILはraw `ByteAddressBuffer t0/space0`の先頭16 byteを読み、
  `RWByteAddressBuffer u0/space1`へ書く。共通buffer-copy ABI checkerを使い、
  既存Uniformの照合を維持しながらreadonly/SRV register/raw read-only typeの差分を確認する。

- `sampled.comp`はlocal size 1×1×1、separate texture2Dのset0/binding0、samplerのset0/binding1、
  writeonly Storageのset1/binding0を使う。DXILでも`t0/space0`と`s1/space0`をactiveに保ち、
  `SampleLevel`でnearest/clampを実行する。出力は`u0/space1`の16 byteで、
  4 sampleをRGBA8へpackする。
  生成manifest schema3は共通verifierのhashと新assetのsource/SPIR-V/HLSL/DXIL/両reflectionを保持する。
- `sampled_float.comp`は同じimage/sampler slotとlocal sizeを使い、各sampleの全RGBAを
  `floatBitsToUint`/`asuint`で4個のuvec4へ返す。writeonly出力はoffset 0、array stride 16、
  block size 64で、DXILは`u0/space1`へoffset 0/16/32/48の`Store4`を行う。
  half格納のRGBA16FをFP32で読み、16-bit shader演算型を要求しない。
  `managed-abi.ps1`とSDK不要の改変回帰は4本のmanaged assetを確認する。

利用側のCompute受入shaderは`crates/sashiko-renderer-core/tests/support/shaders/`へ置く。
`compute_hdr_sampled.comp`はsampled画像・samplerと16-byte UniformからRGBA16F storage画像へ書き、
`compute_hdr_storage.comp`はreadonly storage画像と16-byte StorageRead bufferから別のRGBA16F storage画像へ書く。
両方local sizeは4×4×1で、端数invocationをguardする。既存の再生成scriptはこれらの外部配置も列挙し、
同じ固定tool・ABI照合・hash・全件成功後の公開を使う。通常のRendererビルドへfixtureやcompiler依存を加えない。
SPIRV-Crossの既定変換ではreadonly storage画像もUAVであり、StorageRead bufferのSRVとは区別する。
typed画像format、mutability、group/register、local sizeとuniform/storageのbyte範囲をreflectionへ照合する。
利用側の不変descriptorからProgramを作るunsafe取込の保証は、生成物一致だけで代替できない。

変換optionの意味は[採用版SPIRV-Cross CLI](https://github.com/KhronosGroup/SPIRV-Cross/blob/vulkan-sdk-1.4.341.0/main.cpp)を参照する。
この生成確認は静的ABI・再現性の証拠であり、それ自体では実GPUの内容一致を証明しない。
uniformの二API buffer内容照合は[現在の検証状況](../verification/backends.md#managed-uniform)へ分けて記録する。
sampled fixtureの二API内容照合は同じ[検証状況](../verification/backends.md#managed-uniform)へ記録する。
一般Graph画像、非identity camera、geometry／深度、Compute／合成の二API照合は、
生成と実機での確認を分け、[検証結果](../verification/renderer.md#material-shader-verification)へ記録する。
4／80 byteの従来論理定数ABIや、B2のcamera／材質ABIと、runtimeのroot constants／CBVの配置・range要件を区別する。
