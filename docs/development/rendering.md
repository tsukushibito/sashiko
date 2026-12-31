# 描画パイプラインと材質の組み込み

カメラやメッシュだけを共有する独自描画には `sashiko-renderer` を使う。標準描画は `sashiko-renderer-pbr` を使う。
[水彩](../guides/watercolor.md)は `sashiko-renderer-watercolor` を使い、個体の `MaterialSlot` ごとに水彩材質を登録する。
[クレートの選択と移行手順](../design/renderer-pipelines.md)に、異なる方式を一つの Graph に記録する方法を示す。

<a id="shader-profiles"></a>

## アプリが使う標準シェーダーを生成・配布する

アプリの `shader-profile.json` に対象バックエンドと、実行中に選べる描画設定を宣言する。たとえば Vulkan でトーンマップと FXAA のオン・オフを使うアプリの出力パスは次のプロファイルで準備できる。

```json
{"targets":[{"backends":["vulkan"],"settings":{"neutral_tone_map":true,"display_fxaa":[false,true]}}]}
```

```powershell
sashiko-asset-cook shader plan --profile shader-profile.json --backend vulkan
sashiko-asset-cook shader cook --profile shader-profile.json --backend vulkan --output dist/shaders
```

`plan` はモジュール名と相対パスの一覧を標準出力に返す。`cook` は Sashiko の HLSL と固定ツールチェーンから選択分を生成し、照合済みファイルと `dist/shaders/vulkan/manifest.json` を配置する。Python と Vulkan SDK を使う。SDK は `--sdk` で指定できる。WebGPU 変換はクックツールに含まれる。別の場所にインストールした cook ツールには、対応する Sashiko ソースツリーの `tools/sashiko-asset-cook/shaders/cook.py` を `SASHIKO_SHADER_COOK` で指定できる。

配布時に既存の生成物から取り込む場合は `shader package --profile shader-profile.json --backend vulkan --source cooked/shaders --output dist/shaders` を使う。`--source` はバックエンド別ディレクトリを含む親を指す。この操作はコンパイラ不要で、再配置時は同じバックエンドの旧マニフェストで管理していた不要ファイルを除去する。実行時はマニフェストのパスを `shader_assets::asset_path` で解決し、対象パスの `import` に内容を渡す。

材質を使う場合は `shader cook` に `--scene <クック済みのシーン>` または `--material <材質>` を追加する。
共通パスを `shader package` で収録する場合は `shader material` で材質のステージも作る。
`materials-<api>.review` と `<api>/materials/` を同じルートに置き、
[審査とハッシュの固定](shaders.md#合成材質をコンパイルする)を済ませてからアプリをビルドする。

複数のシーンやモードを配布する場合は `--profile` を繰り返す。各プロファイルの対応ターゲットから、到達可能なモジュールの和集合を作る。PBR では `geometry` に描画方式とトランスフォーム上限、ライト・ライトマップ・影・人物材質の使用条件を指定する。[配布対象の決定](../../tools/crates/sashiko-material-cook/src/shader_plan.rs)は `sashiko-asset-cook shader plan` が行う。Rust からは `sashiko-material-cook` の `shader-plan` を有効にして `shader_plan::resolve` を呼ぶ。描画側の `shader-inventory` feature は描画設定に対応するモジュールとレイアウトの照会を有効にする。[ビューアーと撮影ツールの設定例](../../verification/scenes/renderer/shader-profiles)

同じ描画方式でも、霧や補助出力で PBR のフラグメントが変わる。各 `settings` には一緒に準備する機能を記述し、霧あり・なしや GTAO・SSR を切り替えて再準備する場合は、組み合わせごとに `targets` を追加する。たとえば次の設定では Forward+ と Visibility Buffer の両方で、霧を合成する半透明材質と SSR 用の出力を準備する。

```json
{
  "targets": [{
    "backends": ["vulkan", "d3d12"],
    "settings": {
      "geometry": [{"techniques": ["forward_plus", "visibility_buffer"], "max_transforms": 32, "local_lights": true, "shadows": true}],
      "virtual_shadows": true,
      "virtual_shadow_meshlets": true,
      "froxel": {"page_budget": 0},
      "vfx": {"world": true},
      "world": {"motion": true},
      "temporal": {"mode": "resolve", "object_motion": true},
      "post": {"base": {"ssr": 0.5, "bloom": 0.2}},
      "neutral_tone_map": true,
      "display_curves": ["neutral"],
      "display_fxaa": [false]
    }
  }]
}
```

| `settings` の指定 | 実行時の選択 |
| --- | --- |
| `geometry` | `max_transforms` は準備する変換数に合わせ、0、1～64、65 以上の各範囲で別のプログラムを選ぶ。複数の範囲を使う場合は範囲ごとに行を用意する。矩形光源の影を使う場合は太陽の影がなくても `local_lights` と `shadows` を両方 `true` にする。 |
| `forward_passes` | `ForwardPass::import` を直接使う場合に指定する。たとえば `["instanced"]` は配置データをインラインで渡す単独のパスで、通常のシーンのインスタンス描画は `geometry` の `max_transforms` に従う。 |
| `froxel` | 省略で無効。`{}` は `FroxelSettings::default()` に従う。`page_budget` が 0 のときだけ追加のページ要求と予算配分を省く。 |
| `virtual_shadows` | `true` の場合、`virtual_shadow_meshlets` でメッシュレット、`virtual_shadow_inspect` で可視性の確認を追加できる。Froxel・仮想シャドウ・人物材質は Vulkan と D3D12 向け。 |
| `vfx`・`world` | `"vfx": {}` はオーバーレイ用。`"world": true` をその中に指定すると、Froxel 併用時にワールド用のα合成と加算も含む。独立した `"world": {}` は植生用で、`"motion": true` で速度描画を加える。 |
| `temporal` | `mode` は `atmosphere_only`（既定）、`resolve`、`supersampled` から選ぶ。`object_motion` でオブジェクトの速度描画を加える。 |
| `post` | `base` に `PostProcessSettings`、`volumes` に `PostProcessVolume` の配列を渡す。標準フレームでは表示カーブ、モーションブラーには `temporal` も指定する。人物材質と GTAO・SSR の補助出力は併用できない。 |
| 出力 | `OutputPrograms::import` には `"neutral_tone_map": true` と、出力先に応じた `display_fxaa` または `capture_fxaa` が必要。カメラ表示には `display_curves` に `neutral` や `agx`、フィルム合成には `"film": true` を追加する。 |
| `canvas` | `image` と `fill` は真偽値。`surface_fxaa` は UI 合成前のシーン転送で許可する FXAA の配列。例として `"canvas":{"surface_fxaa":[true]}` と `"display_fxaa":[false]` を組み合わせる。標準フレームの Surface では最終出力の FXAA を無効にする。カメラの `post` は描画解像度で完了し、シーンの転送、UI の合成、最終出力の順に処理する。 |
| その他 | 独立した `bloom` は `off`（既定）、`tent`、`box`。`picking`、`compute_skin`、`frustum_visibility`、`virtual_textures` は各パスの有効・無効を指定する。 |

配布の対象はアプリが読み込む標準モジュール。独自の材質や作例専用シェーダーはアプリで用意する。リポジトリ内の検証用バイナリは複数のクレートに分かれているため、一式を生成するときは `shader cook` を使う。`shader package` は指定した入力先のファイルだけを参照する。

機能追加時は、標準パス側で定義するモジュール名と選択条件を実行時の `import` と配布計画で共有する。準備時に差し替える前のモジュールも読み込む場合は配布に含める。確認時は対象設定で生成した `manifest.json` だけを経由して実際にパスを準備し、不足したモジュールを開発用ディレクトリから補わない。

<a id="runtime-shader-import"></a>

## 実行時に外部シェーダーを読み込む

アプリのアセット層で、選んだバックエンドのバイナリと、同じビルドで確認したABIを読み込む。
Vulkan 向けには little-endian SPIR-V 1.3 以下、D3D12 向けには DXIL SM6.0、
WebGPU 向けには UTF-8 の WGSL を使う。各ステージの entry は `main`。
WebGPU 用ラスタープログラムは `ShaderBinaries::webgpu(RasterShaderStages { vertex, fragment }, samplers)`
で作成する。`samplers` は nearest 専用サンプラの `(group, binding)` 配列。
テクスチャを直接 Load する処理や線形サンプラだけを使う処理には空配列を渡す。
次の例は頂点IDで全画面三角形を作り、RGBA8のcolor attachmentへ書くVulkan用のRaster Programを
読み込む。アプリ側でこの契約を満たすと確認したアセットを渡す。

```rust
use sashiko_renderer_core::{
    ImageFormat,
    program::{
        BlendState, DepthState, ManagedRasterProgram, RasterParameterLayout,
        RasterProgramDescriptor, RasterShaderStages, ShaderBinaries, ShaderStages,
    },
};
use std::{error::Error, fs, path::Path};

/// # Safety
/// The files must contain reviewed fullscreen shaders that match this
/// descriptor and all of ManagedRasterProgram's trusted shader requirements.
unsafe fn load_fullscreen(
    vertex_path: &Path,
    fragment_path: &Path,
) -> Result<ManagedRasterProgram, Box<dyn Error>> {
    let shaders = ShaderBinaries::vulkan(RasterShaderStages {
        vertex: fs::read(vertex_path)?,
        fragment: Some(fs::read(fragment_path)?),
    });
    // SAFETY: The caller establishes the complete shader and ABI contract.
    Ok(unsafe {
        ManagedRasterProgram::from_trusted_owned_descriptor(RasterProgramDescriptor {
            entry: "main",
            vertex_stride: 0,
            vertex_attributes: &[],
            parameters: RasterParameterLayout { size: 0, stages: ShaderStages::EMPTY },
            color_outputs: &[ImageFormat::Rgba8Unorm],
            bindings: &[],
            binding_bytes: &[],
            sampling_pairs: &[],
            blend: BlendState::Replace,
            depth: DepthState::Disabled,
            shaders,
        })?
    })
}
```

D3D12用Rasterでは`ShaderBinaries::d3d12(D3D12RasterShaders { stages, inline_constants })`を使う。
Computeでは`ManagedProgram::from_trusted_owned_descriptor`へ、該当バイナリを含む
`ComputeProgramDescriptor`と、そのシェーダーに対応する`DispatchContract`を渡す。
両APIのバイナリを一つのProgramで使う場合は、共通ABIを持つ両形式を`ShaderBinaries::both`へ渡す。
取込後に元のメタデータを手放せる。

埋め込みのプラグインには `sashiko_renderer_core::program::embedded_shader_binaries!(spirv, dxil)` を使える。
ホストアプリの `sashiko-renderer-core` で有効なバックエンドに応じて対応する式だけを展開する。GPU機能が無い構成ではABIだけを使ってGraphを構築できる。
パイプライン側はバックエンド別のCargo featureや条件コンパイルを用意せずに、同じ `ViewPipeline` を実装できる。

描画・dispatchの予約には以下の `Preparation` を使う。直接 `WorkingSet` を組む場合はRasterを `WorkingSet::raster`、
Computeを `WorkingSet::compute` に渡す。標準の表示プリセットは `sashiko_renderer_pbr::passes::output` が提供する。
アプリが選択した出力用バイナリを `OutputPrograms::import` で取り込み、単独で使う場合はその `tone_pipeline()` と `sdr_pipeline()` を予約する。フレーム API には `SceneAssets::with_output_programs` で渡す。
起動時の `Runtime::new` または変更時の `Runtime::prepare_working_set` がGPUパイプラインを準備する。
Graphでは同じProgramで `draw_fullscreen`、`draw`、`dispatch` する。差し替えた版を使うGraphは再構築する。

バイナリの検査は取込時に行う。コードの妥当性、ABIとの一致、範囲や出力初期化などの挙動は
アセットを渡す側が保証する。[取込と寿命の設計](../design/implementation-policy.md#external-shader-assets)を参照する。

<a id="rust-pipeline"></a>

## Rustで描画パイプラインを組み立てる

`sashiko-renderer-pbr`の標準レシピは、フレームの`Graph`にパスを追加し、後段へ渡す画像ハンドルを返す。
利用側は標準パスと独自のRaster、Compute、copyを同じGraphに登録する。
独自のShader Programは[外部取込](#runtime-shader-import)の契約に従って用意し、標準部品と同じように準備する。

1. 起動時に同時フレーム数で `Preparation` を作る。標準部品の `prepare` へ描画寸法・方式・最大入力数を渡すと、Programと一時資源が登録される。
2. 独自のRasterパスは `reserve_raster_pass` でアタッチメント、Programと最大描画数を宣言する。メッシュを取り込むなら `Meshes::reserve_imports` も呼ぶ。バインディング、定数、アクセス、ラベルの必要量はこれらの宣言から計算する。Computeには `reserve_dispatch`、コピーには `reserve_copy`、読み戻しには `reserve_readback` がある。
3. `preparation.runtime_limits(base)?` で得た値を `Runtime::new` に、同じ値の `.graph` を `GraphPool::new` に渡す。CPUでGraphだけを組み立てるときは `graph_capacity(base)?` を使う。追加アップロード、部分範囲の分割、同時に保持する読み戻し結果、バックエンドの転送領域にはアプリの上限を指定する。
4. 各フレームで `pool.begin()?` からGraphを受け取る。レシピから得たHDRを独自パスへ渡し、保存には `SdrOutput::capture(fxaa)` と `CaptureSdr::readback`、Windows 表示には `SdrOutput::display(fxaa)`（RGBA8）または `SdrOutput::display_f16(fxaa)`（RGBA16F）を使う。後者は暗部の精度を sRGB への変換まで保つ。描画先は `output.image_desc(extent)` で用意する。HDR だけを使う場合は SDR 出力を省ける。

たとえば独自のメッシュ描画パスに必要な容量は次のように申告できる。各ラベルには記録時と同じ名前を使う。

```rust
Meshes::reserve_imports(&mut preparation, max_meshes)?;
preparation.reserve_raster_pass("toon", samples, |pass| {
    pass.transient_attachment("toon color", color_desc)?;
    pass.draws(&program, max_draws)
})?;
```

分割画面やUIのクリップには `graph.raster` のコールバック内で `set_viewport(Some(rect))`、`set_scissor(Some(rect))` を呼ぶ。
矩形はアタッチメントの選択mip内の画素単位で、以後の描画に効く。`None` で全域に戻す。load・clear・store・resolveは引き続きアタッチメント全域が対象となる。

[`rust_pipeline`のソース](../../crates/sashiko-renderer/examples/rust_pipeline.rs)では、unlit Forwardと標準出力の間に
HDR画像のコピーパスを挟んだGraphをCPUで構築・compileする。

```sh
cargo run --locked -p sashiko-renderer --no-default-features --example rust_pipeline
```

### Cook 済みテクスチャを段階的に読み込む

`Renderer`、`WindowRenderer`、`SceneRenderer` は同じ手順で画像を準備できる。
最初に `check_texture_support(desc, linear_filtering)` で現在のデバイスが形式と用途を扱えるか確認し、
`prepare_texture(name, desc, simultaneous)` で同時に保持する画像の数を予約する。旧版を表示しながら
新版を作る場合は両方を数える。共有する一枚を材質ごとに予約する必要はない。

全レベルを一括で渡すには `upload_texture(name, desc, bytes)`、最初に粗いレベルだけを渡すには
`upload_texture_mips(name, desc, levels, bytes)` を使う。`levels` は終端を含まない範囲で、
データはその範囲の mip 番号順にパディングなしで並べる。どちらも `(FrameId, ManagedImage)` を返す。
`poll_texture_upload(id)` が `true` を返した時点で、その転送完了を回収できたことになる。
細かいレベルが届いたら `promote_texture(name, &previous, levels, bytes)` に渡す。
新しい画像は指定範囲以外の有効なレベルを旧版から GPU 上で引き継ぐため、以前のバイト列の再送は不要である。
現用の画像ハンドルは、新版の準備が終わり材質の参照を更新するまで保持できる。

<a id="scene-materials"></a>

### エンジンのシーンとカメラから描画する

シーンに `sashiko_renderer_pbr::material::Materials` を持たせる。
下の例は色をインスタンスごとに変えられる塗装を作る。あらかじめ同じ構造のグラフを
[クック](shaders.md#合成材質をコンパイルする)し、`SceneAssets::with_pbr_shaders` で登録する。
画像やパラメーターを持たない単色の面なら `graph::Material::dielectric().base_color([0.8, 0.04, 0.02])` でよい。
同じハンドルを複数の描画に渡すと、そのハンドルへの更新が次に構築する Graph から全描画に反映される。

```rust
use sashiko_renderer_pbr::material::{Materials, UnlitParams, graph};
use graph::{Color, Scope};

let mut materials = Materials::default();
let paint = graph::Material::dielectric()
    .base_color(Color::parameter("tint", Scope::Instance, [0.8, 0.04, 0.02]));
let red_paint = materials.create_pbr(paint, &[])?;
let marker = materials.create_unlit(UnlitParams { color: [1.0, 0.8, 0.1, 1.0] })?;

// このメッシュだけ青い塗装に変える。
let blue_paint = materials.duplicate(red_paint)?;
materials.set_parameter(blue_paint, Scope::Instance, "tint", &[0.03, 0.1, 0.8])?;
```

アプリケーションがシーン、階層、アニメーションを所有する。描画時には、メッシュと材質のハンドルと
ワールド変換を持つ `RenderObject` のスライスを渡す。同じスライスを複数のカメラから描画できる。

標準カメラを画面外で使う場合は `sashiko_renderer_pbr::Renderer::headless` で準備する。シーンと HUD は同じ Frame に記録する。
画面上の矩形とクリップは出力画素単位、画像と塗りの色は表示リニアの乗算済みアルファで渡す。

```rust,ignore
let mut renderer = Renderer::headless(backend, camera, assets)?;
let mut frame = renderer.begin_frame()?;
frame.draw_scene(scene_input, 1.0)?;
frame.draw_overlay(&hud_layers)?;
let capture = frame.capture()?;
let ready = renderer.read_capture(&capture, &mut rgba, timeout)?;
```

読み戻すバッファは幅 × 高さ × 4 バイトとし、`ready` が false の場合は同じ取得票で再試行できる。
不要になった取得票は破棄できる。次の `begin_frame` は放棄された読み戻しを待ち時間ゼロで確認し、
GPU が完了したものから枠を返す。全枠が使用中なら、イベントループで再試行する。
描画を休止中でも `poll_abandoned_captures()` で回収できる。保持中の別の取得票はそのまま読める。
Windows では `WindowRenderer::draw` のクロージャに同じ Frame を受け取り、シーンと HUD を記録する。
表示待ちの再試行では、すでに受理した画像を提示する。UI だけを描くフレームでは `draw_overlay` から開始できる。

`WindowRenderer::new_configured` の第 6 引数には `WindowRendererConfig::new(frames_in_flight)` を渡す。`frames_in_flight` は描画と転送で共有する Graph 枠数。`presentation.max_frames` は同時に保持できる提示要求の数で、希望するスワップチェーン画像数 `presentation.desired_images` とも独立している。[残響の谷の比較手順](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#world-drawing)

[内部解像度の自動切替](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/play.md#temporal-upscaling)のように描画区間だけを使う場合は `WindowRenderer::set_graph_profiling(true)` を指定し、完了した `take_graph_profile` の結果を回収する。提示用のクエリ枠を使わず、フレームごとの完了待ちも加えない。描画区間の GPU 時間には提示と CPU 処理を含まない。

ウィンドウの GPU 時間を調べるには準備後に `set_profiling(true)` を呼び、各 `draw` の試行と最後の `wait_idle` の後で `take_graph_profile` と `take_presentation_profile` を回収する。Graph と提示用コマンドの GPU 区間を分けて扱い、通常版の提示間隔は計測を無効にした別走で採る。

空からモデルを追加するときは、ロードの境界で `renderer.prepare_scene(SceneAssets::new(&mut meshes, &mut materials, scene.objects()))?` を呼ぶ。
標準 `Renderer` はこの一覧から独立に動かせる個体数と必要なシェーダーを求め、同じデバイス上で必要な分を準備する。読取中の画像が変更を妨げる場合は、`error.capacity().map(|c| c.recovery())` が `Some(sashiko_renderer_pbr::CapacityRecovery::ReleaseOwners)` なら、その結果を回収して再試行する。ホストが固定した GPU 予算を使う場合は `SceneRenderer::replace_working_set` で上限超過を受け取れる。
転送が完了したら同じビューで描画できる。準備した個体を動かすフレームは描画入力の変換だけを更新する。
画面内の端末のように自作のパスを組み込む場合は、`headless_with` または `WindowRenderer::new_with` でパスの資源を予約し、`frame.graph()` に記録する。
そこで描いた画像ビューはそのフレーム内の Canvas に渡せる。

同じモデルを複数の位置に置くときは、`model::Model` に部位ごとのメッシュ範囲、共有材質スロット、LOD の最小画素サイズをまとめる。
`instantiate` で作った個体には変換と材質の上書きを保持する。ロード時に `assets.add_model(&actor)` で全 LOD の資産を準備し、描画時に `draws(&camera)` でそのビューの部位を抽出する。
個体の `set_material(slot, Some(handle))` はその個体に効き、`None` は共有材質に戻す。共有材質自体の変更は `Materials::update_pbr` で行う。

スキニングを使うメッシュは、ロード時に `MeshData::skinned_surface` に頂点と各頂点の最大 4 関節分の重みを渡す。
個体ごとに `meshes.create_pose(mesh)` でポーズを作り、`actor.set_pose(mesh, Some(pose))` で結ぶ。
ゲーム側でアニメーションを評価したら、逆バインド変換を含むモデル空間の最終行列を `meshes.set_joint_transforms(pose, &palette)` に一度渡す。
既定の CPU 経路は、使用するポーズごとに変形済み頂点を転送する。Compute を選ぶにはメッシュ登録前に `MeshData::with_compute_skin()` を呼ぶ。バインド頂点は常駐し、各フレームはパレットだけを転送する。どちらも各材質スロット・カメラ・影がポーズの頂点を共有する。ポーズごとのカリング境界は Renderer が更新する。モデルの LOD 選択に渡す境界にはアニメーション全体を含める。[スキニングの容量と計測](../design/animation.md#gpu-スキニングとマルチパス)

既存エンジンのビューポートでは、ホストが用意した Graph と描画先をそのまま使える。次の例で `drawing` は初期化済みの `SceneRenderer`、`host_target` は同じ Graph に作った表示リニア RGBA8 ターゲットである。

```rust,ignore
let (mut frame, runtime) = drawing.begin_host_frame(host_graph)?;
let scene = frame.draw_scene(&camera, input)?;
frame.write_output(camera.id, scene.color, 1.0, Some(host_target))?;
let (mut graph, mut histories) = frame.finish_recording()?;
host_ui.record(&mut graph, host_target)?;
let receipt = runtime.submit(&graph.compile()?)?;
histories.publish(&receipt)?;
```

ホストは自分の受理票で表示・読み戻しを続ける。提出を取り消す場合は Graph と `histories` を破棄する。投入が受理された後でビュー履歴の確定が中断した場合は、その受理票で `histories.publish` を再試行できる。トークンを手放した後は `drawing.finish_host_submission(&receipt)` で残りを確定する。[ホスト提出と履歴の回復試験](../../crates/sashiko-renderer-pbr/tests/view_pipelines/publication.rs)

<a id="character-materials"></a>

### 標準シーンに肌と目を加える

頭部と左右の眼球をそれぞれインデックス付きの PBR メッシュとして登録する。`Materials` には `create_skin` と `create_eye` で材質を作成する。例えば、肌と左目の材質を作り、姿勢や瞳孔だけを描画ごとに変える場合は次のように書く。

```rust,ignore
use sashiko_renderer_pbr::{
    material::{CharacterControls, EyeParams, SkinParams},
    scene::RenderObject,
};

let skin = materials.create_skin(SkinParams {
    albedo: Some(albedo),
    normal_curvature: Some(normal_curvature),
    diffusion_lut: Some(diffusion_lut),
    transmission_specular: Some(transmission_specular),
    metres_per_uv: head_uv_scale,
    ..SkinParams::default()
})?;
let eye = materials.create_eye(EyeParams {
    sclera: Some(sclera),
    iris: Some(iris),
    normal: Some(eye_normal),
    contact: Some(left_contact),
    center: left_socket,
    metres_per_uv: eye_uv_scale,
    ..EyeParams::default()
})?;
let head = RenderObject::new(head_mesh, skin);
let mut left = RenderObject::new(eye_mesh, eye);
left.transform = world_transform_about_left_socket;
left.character = CharacterControls::default().with_eye(0.5, local_eye_rotation_xyzw)?;
```

`with_eye` の第1引数は 0 から 0.9 の瞳孔の拡大量。第2引数は頭部に対して眼球に加えた回転で、`transform` に適用するものと同じクォータニオンを渡す。両眼で一点を見る場合は眼球中心と目標点から左右別に計算する。[変換と注視の実例](../../verification/scenes/renderer/src/bin/character-rendering-lab/assets.rs)も参照。

`RendererSetup::prepare` に各メッシュと材質の組を含める。追加分は `SceneAssets::reserve_pbr_instances` で確保する。`StandardPipeline` の上限を手動で指定するときは `max_character_draws` と `max_transforms` を確保し、人物の描画も `max_draws` に含める。テクスチャや光学定数を変更するときは `update_skin` または `update_eye` の後に既存のアセット準備手順を通す。視線、瞳孔と効果の切り替えには材質更新は不要。

アプリケーションのシェーダープロファイルで `geometry` の対象構成に `"characters": true` と正の `max_transforms` を指定する。[人物サンプルの設定](../../verification/scenes/renderer/shader-profiles/character-rendering-lab.json)は Vulkan と D3D12 の 3 方式に対応する。人物を使わない構成ではこの指定を省略できる。[材質のデータと制約](../design/asset-pipeline.md#character-materials)・[比較サンプル](../../verification/scenes/renderer/docs/faceworks.md#character-rendering-lab)

<a id="pbr-forward-recipe"></a>

### PBRの標準レシピを使う

モデル空間のメッシュ1個は `Draw::model(geometry, transform_index)` で指定し、変換はフレームの表に登録する。
ワールド空間に変換済みの頂点には `WorldSpaceIndexed` または `WorldSpaceIndirect` を使う。
材質係数をフレーム間で共有するときは `ResidentMaterialUniform::import` で係数を接続し、
当該Graphのテクスチャ・サンプラーと合わせて `material::GraphMaterial` を組み立てる。

`GeometryPipeline::new(programs, config, scene_limits)` に選択した描画方式の `GeometryPrograms` を渡す。
局所光源を使う場合は `GeometryPrograms::import(technique, format, true, read)` でタイル選択のプログラムも読み込む。
描画寸法・出力条件と、同時フレーム・材質・描画・各カスケードのキャスターの上限を渡す。
描画方式とサンプル数の対応は[描画リストの表](#照明方式と描画リストを選ぶ)を参照。
標準のウィンドウと `GeometryPrograms::Standard` のビューでは
`StandardConfig::technique`（既定は `Technique::ForwardPlus`）を指定する。
[`Technique::VisibilityBuffer`](../design/materials.md#visibility-buffer) はネイティブの 1× で使える。
通常形状のカメラ深度を ID と同時に作るので、`depth_prepass` を追加する必要はない。

両方式で局所光源を使うには `SceneLimits::max_local_lights` にビュー当たりの上限を指定する。
フレームの光源は `techniques::PbrDrawInput::with_lights(&lights)` で渡す。複数のビューで共有する場合は `pbr::LocalLights::new(&lights)` を一度作って `frame.lights` に代入できる。上限0では局所光源の資源を予約せず、空の入力では転送やタイル判定を省く。

<a id="photometric-units"></a>

### ライトの測光単位

ワールド座標の 1 単位を 1 m とする。色は線形 Rec.709 RGB。色と強度を別々に渡すコンストラクターは、着色後の Y（0.2126 R + 0.7152 G + 0.0722 B）が指定した測光量になるよう正規化する。単色の青を選んでも指定光束は保たれる。

| 入力 | 指定する量 |
| --- | --- |
| `Sun::from_lux` | 光線に垂直な面の照度（lx）。方向は受光点から太陽へ向かう。校正済み RGB には `Sun::from_rgb_lux` を使う |
| `PointLight::from_candela` / `from_lumens` | 等方点光源の光度（cd）または全光束（lm）。1 cd は全方向で 4π lm |
| `RectLight::from_lumens` | 片面から出る全光束（lm）。面積 A の一様なランバート面の輝度は lm/(π A) |
| `EnvironmentMaps::nits_per_unit` | 元の環境画像の白 (1, 1, 1) に対応する輝度（cd/m²）。絶対輝度の HDRI は 1、相対 HDRI は撮影時の校正値を使う |
| `graph::Material::emission_nits` | 線形 RGB の輝度（cd/m²）。画像を使う場合は白に相当する値を乗数として指定する |

```rust
use sashiko_renderer_pbr::pbr::{LocalLight, PointLight, Sun};

let sun = Sun::from_lux([0., 1., 0.], [1.; 3], 20_000.)?;
let bulb = PointLight::from_lumens([0., 2., 0.], 12., [1., 0.8, 0.6], 800.)?;
let lights = [LocalLight::Point(bulb)];
let input = input.with_sun(sun).with_lights(&lights);

// オフラインで静的な電球からの反射光を焼く場合
bake_scene.set_point_lights(vec![bulb]);
let lighting = sashiko_lighting::Lighting::environment_map(sky_map, nits_per_unit).with_sun(sun);
```

点光源は正対面に I/r² lx を与える。ゲーム描画では 0.1 m 未満の発散を抑え、指定した到達距離まで滑らかに減衰させる。ベイカーにも同じ距離則が適用され、静的な遮蔽物は反射光に影を落とす。絶対値の入ったライトマップや局所プローブには HDRI の校正倍率を重ねない。露出とトーンマッピングはこれらの光を加算した後に適用する。Sponza と Bistro の標準昼光は直射法線照度 100,000 lx で校正し、空の方向分布と色は各シーンの太陽高度から求める。[標準昼光の設定](../../verification/scenes/renderer/docs/viewer.md#standard-daylight)

点光源と矩形光源を同じスライスに入れ、`SceneInput::with_lights` でビューに渡す。
初期化時に `SceneAssets::with_lights` へ同じスライスを渡すと、その件数が自動で予約される。
次は Sponza の中庭で使った下向きの面光源。長さの単位はメートルで、半辺の外積が発光面の表を向く。

```rust
use sashiko_renderer_pbr::pbr::{LocalLight, RectLight};

let panel = |x| RectLight::from_lumens(
    [x, 10.431109, -0.559192], [2.5, 0.0, 0.0], [0.0, 0.0, 0.5],
    [0.7557183, 0.8001526, 0.9096513], 300.0, 48.947266,
);
let panels = [panel(-4.739024)?, panel(2.899622)?];
let lights = panels.map(LocalLight::shadowed_rect);
let input = input.with_lights(&lights);

// 静的な光源を間接光に含める場合、オフラインの準備時に同じ形状と光束を渡す。
bake_scene.set_rect_lights(panels.to_vec());
```

各灯の面輝度は着色後の光束を面積と π で割って求める。到達距離は矩形上の最近点から測る。
直接光では面が占める立体角から拡散を積分し、GGX の鏡面反射には LTC 近似を使う。
`LocalLight::shadowed_rect` は中心から見た遮蔽を固定幅 3×3 PCF で求め、矩形の直接拡散・直接鏡面に適用する。
`LocalLight::Rect` で影を省略できる。太陽のカスケード設定とは独立して使える。
`RendererSetup::additional_shadowed_rect_lights` は初期登録後に増やしたい影付きの灯数。灯数とアトラスの両方を予約する。
初期化時は使用する光源を `SceneAssets::with_lights` に渡す。起動後に灯数や影付き灯数が増えるときも、同じ指定で `Renderer::prepare_scene` を呼べる。準備済みの範囲内での移動・調光・影の切り替えは、フレームの `SceneInput::with_lights` だけでよい。準備を超えた場合は `GraphError::capacity()` で `SceneLimits::LOCAL_LIGHTS` または `SHADOWED_RECT_LIGHTS` と必要数を判別できる。
標準パイプラインは画面外の `RenderObject::casts_shadow` も含めて、変換・スキン姿勢・メッシュ・材質・アルファマスクを追跡し、変更が重なる投影面を更新する。
低水準の `PbrDrawInput::new` は可視リストと別に共通のキャスター列を受け取る。太陽だけを個別にカリングする場合は `SunShadows::Cascades` を指定できる。矩形影をフレーム間で保持する場合は `GeometryPipeline::rect_shadow_history` で用意した履歴の `begin` に `frame.lights` と面ごとのキャスター版を渡し、`use_rect_shadow_history` で結び、`export` した更新を投入成功後に `accept` する。
ベイクでは静的な遮蔽物から矩形の発光面への可視性を評価する。
ベイクした拡散プローブ・ライトマップ・反射プローブには、矩形光が他の面で反射した寄与が入る。
矩形を変えた場合はそのデータを再ベイクする。ベイク中のシナリオ間で矩形光源のリストは共通となる。

準備済みレシピと必要な既定画像の要求を`Preparation`へ集約し、`Runtime`と`GraphPool`を作る。
追加パスの宣言、アップロード、表示やGPUの完了待ちまで保持する資源の容量もアプリの構成に沿って指定する。

```rust
use sashiko_renderer_core::capacity::Preparation;
use sashiko_renderer_pbr::techniques::{GeometryPipeline, GeometryPrograms};

let mut preparation = Preparation::new(scene_limits.frames_in_flight);
let defaults = config.defaults().prepare(&mut preparation)?;
let programs = GeometryPrograms::import(technique, format, scene_limits.max_local_lights > 0, read)?;
let recipe = GeometryPipeline::new(programs, config, scene_limits)?;
let requests = recipe.preparation();
preparation.add_requirements(requests.graph_requirements(), requests.working_set())?;
```

Runtime作成後に`defaults.initialize`を一度呼び、アプリのフレーム枠を使い切る構成では返された初期化IDを最初の描画前に回収する。
各Graphには`DefaultResources::import`で共有画像を取り込む。`Defaults::Unshadowed`は独自の材質と環境画像を用意する場合に、影を無効にした深度だけを登録する。
既定画像を使い終えたら`DefaultResources::clear`で登録を解除する。

低水準の描画でも [合成材質](../design/materials.md) のテンプレートを使う。
`config.shader_assets.register_templates(&templates)?` で準備前に構造を登録する。
インスタンスを `MaterialArguments::new(&instance)?` に渡し、`resolve` にテンプレートの
`maps()` と同じ順序で画像ビューを渡す。サンプラーはグラフで指定する。
マップのない面では空スライスを渡す。使用しないスロットの画像を用意する必要はない。
登録画像を使う場合は `PbrMaterial::bind` と `PbrShaderAssets::resolve_material` を使える。
[材質 LOD のあるペア](../design/materials.md#material-lod)は `Materials::create_lods` で登録する。

マスク材質の影も被覆の評価と同じサンプラーと mip 範囲でアルファを読む。部分常駐する登録画像は `MaterialTexture::new(snapshot, mips)` で初期化済みの連続範囲を指定し、昇格時に `rebind_mips` で更新する。
高水準のセットアップは選択した材質のサンプラーを準備する。ホストが Runtime を管理する場合は、登録材質なら `Materials::prepare_samplers`、Graph へ直接渡す設定なら `Preparation::reserve_sampler` をロード時や変更時に使う。
材質テンプレートのアルファ分類に従い、Opaque／Maskは不透明・影リストへ、Blendは奥から手前に並べた半透明リストへ入れる。
毎フレーム、アプリ側でカメラを更新し、最終的なビュー投影行列と視点・投影情報を`pbr::ViewInput`で渡す。
`prepare_view`でその入力と太陽光・シーンの範囲・環境照明を組み合わせ、`techniques::PbrDrawInput::new`に
Graph内の材質、不透明・半透明・影を落とす描画の各スライス、既定画像のビューを渡す。
フレームは準備済みビューの設定に従ってカスケードまたは共有の影なし深度を選ぶ。
カメラバッファは準備時に`CameraStorage`で選ぶ。
`External`では呼び出し側が渡したバッファへレシピが更新を書き込み、`PreUploaded`では可視判定などの前に
呼び出し側がビューのバイト列をアップロードする。
`add_scene_and_sdr_output(graph, frame, exposure)` は指定した露出でSDR出力まで追加し、
HDR・SDR と利用できるシーン深度を返す。
深度は 1× で単一サンプル D32、4× では `None` となる。4 カスケードのシャドウマップはどちらも単一サンプル D32 を使う。
HDRを加工したい場合は`draw_hdr`で照明済みのHDRを受け取り、同じGraphに独自パスを追加して、
その出力を`write_output`へ渡す。`output: None`で準備すればHDR専用になり、標準の出力画像とProgramを予約しない。
出力未準備や不正な露出は`add_scene_and_sdr_output`がGraphへの追記前に拒否する。
表示用の線形SDRはexportして受理済みフレームから表示し、保存用のsRGBはreadbackする。
Graphへのレシピ追加が途中で失敗した場合は、そのフレームのGraphを破棄して作り直す。

シャドウの既定経路では共通のキャスターリストから4枚のD32画像を描く。
アプリはカスケードごとにキャスターを変えたり、取り込んだ画像を`ShadowSource::Reuse`で渡したりできる。
`shadows: None`では共有のクリア済み1×1深度を取り込み、カスケードの投影・描画・履歴を省く。

<a id="froxel"></a>

#### 標準 Renderer で体積霧を使う

Vulkan と D3D12 の Forward+ と Visibility Buffer に共通の機能。透視投影・単一サンプルのビューを使う。
初期化時に [FroxelPrograms](../../crates/sashiko-renderer-pbr/src/passes/froxel/programs.rs) を取り込む。
`read` は実行 API の標準シェーダーをモジュール名から読む関数で、`assets` は通常の `SceneAssets`。
次の例では局所霧を最大 8 個、VSM を使うときの追加ページを最大 120 枚にする。

```rust
use sashiko_renderer_pbr::passes::{
    froxel::{FogVolume, FroxelPrograms, FroxelSettings, VolumeShape},
    temporal::Atmosphere,
};

let settings = FroxelSettings::default().with_capacity(8, 120)?;
let programs = FroxelPrograms::import(settings, backend.shader_format(), read)?;
let assets = assets.with_froxel_programs(programs);
```

ワールドの粒子やリボンを使う場合は、登録する `VfxPrograms` にも `with_froxel(format, read)?` を適用する。
標準の半透明材質は PBR のシェーダーライブラリから対応版を読む。
時間的 AA とモーションブラーを使わない場合、霧だけのために `TemporalPrograms` を追加する必要はない。
無効時は `with_froxel_programs` を省く。品質の切り替えはビューの準備時に行う。

高さ霧と局所霧は別々に指定できる。固定値はロード時に作り、メインビューの描画前に毎フレーム渡す。
高さ霧の引数は標高 0 m の消散係数（1/m）、密度が 1/e になる高さ（m）、散乱アルベド。
球の例では半径 4 m の外側でさらに 1 m かけて濃度が 0 になる。箱には `VolumeShape::Box { half_extent }` を使う。

```rust
let air = Atmosphere::new(0.003, 80., [0.94, 0.97, 1.])?;
let mist = FogVolume::new(
    [0., 1., 8.],
    VolumeShape::Sphere { radius: 4. },
    1., 0.08, [0.85, 0.92, 1.],
)?;

let mut frame = renderer.begin_frame()?;
frame.set_atmosphere(air);
frame.set_fog_volumes(&[mist])?;
frame.draw_scene(scene, exposure)?;
```

点・スポット光と間接光はシーンの照明を共有する。`SceneInput::with_ddgi` を使うと、霧の間接光にも同じフレームの[公開画像](../design/open-world-action.md#froxel-ddgi)を使う。発光する霧は `mist.with_emission(rgb)?` で指定する。
カメラの連続移動は `set_camera`、別の視点への切り替えは `cut_camera` を使う。
`with_history(false)` は再投影を切って格子内の標本位置を固定する。TAA の設定は独立。
[実行できるフレーム API の例](../../crates/sashiko-renderer-pbr/tests/froxel.rs)、
[散乱・合成の範囲と制限](../design/open-world-action.md#froxel)、
[谷の起動設定と品質](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#valley-froxel)を参照。

#### 標準 Bloom を追加する

`passes::bloom::Bloom::Tent`または`Bloom::Box`の`prepare`に、容量を集約する`Preparation`とシーンHDRの`ImageDesc`を渡す。
シェーダー、一時画像、Graph宣言の容量がこの準備で登録される。フレーム内では`draw_hdr`で得たHDRを
`PreparedBloom::add_passes`に渡し、同寸の結果を`write_output`へつなぐ。入出力は露出・トーンマッピング前の
単一サンプル・単一サブリソースのシーンリニアRec.709 RGBA16Fとする。`Bloom::Off`では入力画像をそのまま返す。
同じ部品を独自のシーン描画にも接続できる。

#### カスケードのシャドウを再利用する

ビューごとに`pbr::ShadowHistory`を準備する。標準レシピには`begin_view`でビューとキャスター入力の世代を渡す。
独自の影パスを組み立てる場合は`begin_frame`にカスケード行列と世代から作った`ShadowKey`を渡す。
キャスターの集合・形状・変換、アルファマスク、影の描画設定など、深度画像に効く入力が変わるときに世代を変える。
履歴は前の画像を取り込み、カスケードごとに再利用できるかを返す。`ShadowFrame::source`から
`PbrDrawInput::shadows`を作り、再描画するカスケードのキャスターを渡す。

描画を宣言した後、`ShadowFrame::export`で更新画像をexportする。Graphをcompileして`ShadowHistory::submit`に渡すと、
Runtimeが投入を受理した時点で履歴が反映される。アプリが複数ビューのGraphを直接投入する場合は、受理済みの
`FrameSubmission`と各ビューの更新をそれぞれ`ShadowHistory::accept`へ渡す。
先行フレームのGPU完了はRuntimeが管理する。影の解像度変更や終了時には`clear`で画像の登録を解除する。
キャッシュで保持する4枚の登録をRuntimeの容量に含める。

準備、入力アップロード、Bloom、シャドウ再利用は[`pbr_forward`のソース](../../crates/sashiko-renderer-pbr/examples/pbr_forward.rs)で確認できる。
実行方法は[小さなPBRシーン](renderer-examples.md#pbr-forward-example)を参照する。

#### 照明方式と描画リストを選ぶ

| 方式 | MSAA | 不透明・マスク | 影 | 半透明 |
| --- | --- | --- | --- | --- |
| Forward+ | 1×／4× | Indexed／Indirect／Instanced | Indexed／Instanced | Indexed／Instanced |
| Visibility Buffer | ネイティブ 1× | Indexed／Instanced、汎用 Indirect はラスタライズ | Indexed／Instanced | Indexed／Instanced |

- どちらも 16×16 画素のタイルごとに局所光源の候補を絞る。入力が空ならタイル選択を省略する。
  タイル数の上限は 65,536 で、タイルごとのマスク容量は準備した局所光源数に応じて増える。
- 両方式とも、`SceneLimits::max_transforms` を正の値にするとモデル空間の `Draw::Instanced` と
  `Draw::TransformedIndirect`を利用できる。通常のIndexedとIndirectはワールド空間のまま使える。
  変換数は構成時に予約する。64件以下は単一の小テーブル、それ以上は1,024件単位のページを使う。
  複数ページをまたぐインスタンス範囲は順序を保って分割する。直接レシピを使う場合は
  `pbr::Draw::command_count()` で `max_draws` と各カスケードの描画上限を見積もれる。
  標準ビューでは複数プリミティブで同一のモデル変換を共有できる。
  変換は有限かつ可逆で、負の行列式も受け付ける。鏡映は表裏判定と接線フレームへ反映する。
  半透明のインスタンスと描画は利用側の指定順に並べる。影を描く不透明・マスクの形状にはシーンと同じ変換を渡す。
  間接描画の一つのグループは一つの変換を使い、可視判定には変換済みのワールド空間の境界を渡す。

ライブラリに渡すレシピの組み合わせと実シーンでの使い方は[Bistroの描画パイプライン](../../verification/scenes/renderer/docs/bistro.md#bistro-pbr)を参照する。
