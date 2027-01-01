# 素材の変換とパッケージ管理

<a id="equipment-cook"></a>

### glTF モデルの取込と配布

制作側は Rust の `sashiko-asset-cook` を使う。次の例では、制作ディレクトリ `source` に静的装備の `armor.gltf` と、それが参照するバッファ・PNG を置いている。

```powershell
cargo run --locked -p sashiko-asset-cook -- import source/armor.gltf
cargo run --locked -p sashiko-asset-cook -- cook source dist --cache .tools/armor-cache
```

`import` が作る `armor.gltf.meta.json` は原本と一緒に版管理する。改名時は両方を移動し、glTF 内の相対参照も維持する。新しい装備として複製するときは新しい原本に対して `import` を実行する。セーブはメタデータの装備 ID を保持するので、同じ装備の画像を編集して再 cook しても、セーブを書き換えずに新版を利用できる。

同じ手順で静的なモデル、複数のスキンやアニメーションを持つ `.gltf` と `.glb` を扱える。初回の ID 発行にはハードリンクを作れるファイルシステムを使う。複数のモデルで画像を共有するときは共通の制作ディレクトリを `cook` に渡す。バッファと PNG・JPEG は埋め込むか、制作ディレクトリ内の相対 URI で参照する。

`.meta.json` に必要な項目を追加してから再クックする。例えばセンチメートル単位の素材で歩行だけを繰り返す場合は `"scale": 0.01, "loops": ["Walk"]` とする。`scale` はメートルへの正の倍率で既定は 1。頂点、関節の位置、動作の移動量に共通で使う。`loops` は既定で空。ノードの移動・回転・拡縮を STEP、LINEAR、CUBICSPLINE から 60 Hz に標本化し、指定した動作は終端を重ねず、ほかは最終姿勢を残す。名前が見つからない場合は利用可能な名前をエラーに表示する。

- 既定のシーン（指定がなければ先頭）から三角形、ストリップ、ファンを読む。sparse accessor にも対応する。法線がなければ面法線を作り、必要な接線を MikkTSpace で補う。複数のウェイト列は同じ関節をまとめ、重い順に最大 4 本に絞って正規化する。1 回の描画に使う関節が 128 を超える場合は分割する。
- 基本色、金属度・粗さ、法線、遮蔽、発光、アルファと両面指定を [Sashiko の PBR](../design/asset-pipeline.md#gltf材質テクスチャのクック設定) に変換する。UV 変換、発光強度、屈折率、鏡面反射、クリアコート、布の光沢（sheen）を扱う。画像は用途に応じて mip を作り圧縮する。
- 出力 JSON の `notes` で、点・線、カメラ、ライト、頂点色、材質で使う 2 組を超えた UV、未対応の材質拡張などの省略と、重みの削減や属性の補完を確認する。モーフは基準時の重みで形状に反映し、重みのアニメーションは省く。Draco・meshopt が必須の入力は圧縮を外し、代替画像のない KTX2・WebP は PNG か JPEG にして再出力する。

モデルに収録した動作はカタログから直接再生できる。別の骨格から移す動作は [Animation Lab の変換手順](../../verification/scenes/animation/README.md#retarget) で同じ骨格に結び付ける。

ゲームには `dist` の内容を配布する。`objects/` の成果物と `catalogs/` の索引を先に転送し、最後に `current` を切り替える。ゲームが使用中の世代と復帰先の世代が参照するファイルは保持する。変換キャッシュは制作側に置き、空の状態からも同じ原本と設定で再生成できる。cook の JSON 出力で、各段階の再実行理由、入力・レシピ・成果物のハッシュ、生成量と配布先への新規書込量を確認できる。

LFS 管理の原本を制作ツールで編集するときは、その worktree で対象のパスを限定して `git lfs pull --include="編集する原本のパス" --exclude=""` を実行する。複数の原本が必要ならパスをカンマで区切る。展開したファイルはその worktree の編集用コピーになる。

休眠させる worktree のルートで、次の順に容量を確認・回収できる。最初のコマンドは、現在の選択世代と復旧用の一世代の保持を解いたとき、追加で回収できるカタログと成果物のファイル長をバイトで返す。実行中の読み手と別の worktree が必要とする分を差し引いている。`--apply` は保持を解き、`gc` はその時点で全体から回収した量を返す。変換が実行中なら終了後に再試行する。未コミットの原本は作業場所に残り、次回起動は残っている成果物、または Git・LFS の原本とその編集から復元する。

```powershell
$source = 'tools/sashiko-asset-cook/tests/equipment/source'
cargo run --locked --release -p sashiko-asset-cook -- release $source
cargo run --locked --release -p sashiko-asset-cook -- release $source --apply
cargo run --locked --release -p sashiko-asset-cook -- gc $source
```

共有ストアの読み込み時に内容ハッシュの不一致を検出したら、その世代を選択した worktree で同じ入力と同じバージョンの cooker を使い、`sashiko-asset-cook repair <source>` を実行する。修復は各レシピの成果物をハッシュで検査し、破損・欠落分だけを再変換して原子的に公開する。選択と読み手のリースを維持する。出力 JSON の `generation` と `published_bytes` で修復世代と書き込み量を確認できる。入力が変わっていた場合は元の入力を復元して再実行する。

`RendererSetup::standard` はカメラと初期シーンから [Forward+ の標準経路](../design/rendergraph.md#standard-depth)を準備する。不透明面とアルファマスク面は距離帯ごとに並べ、まとめられるモデルをインスタンス描画し、色の前に深度を描く。カメラには安定した `ViewId`、寸法、`ViewInput` を渡す。
`build` は参照されたメッシュと材質を転送し、初期化に使った投入の完了を回収して返る。

```rust
use sashiko_renderer_pbr::pipeline::{RendererSetup, SceneAssets, SceneInput};

let assets = SceneAssets::new(&mut meshes, &mut materials, &objects).with_lights(&lights);
let shaders = sashiko_renderer_pbr::passes::pbr::PbrShaderAssets::from_directory(
    backend.shader_format(), application_shader_root,
);
let mut renderer = RendererSetup::standard(camera, shaders).build(backend, assets)?;

// 毎フレーム。HDR の後に独自パスを追加できる。
let mut frame = renderer.begin_frame()?;
let scene = SceneInput::new(&meshes, &materials, &objects).with_sun(sun).with_lights(&lights);
let hdr = frame.draw_scene(&camera, scene)?.color;
let sdr = frame.write_output(camera.id, hdr, exposure, None)?;
sdr.display().expect("display output configured").export_for_display(frame.graph())?;
let receipt = frame.submit()?;
```

`frames_in_flight` の既定値は 1。`additional_objects` は追加の描画、材質、モデル変換、カスケードごとの
影描画に使える件数、`additional_lights` は追加の点光源数。初期シーンでは共有材質を一度だけ数える。
登録された PBR 個体はそれぞれ独立して移動できる。初期姿勢が同じ場合も初回移動のための余裕指定は不要である。
新しいサイズのメッシュ、独自シェーダーや追加の描画方式を使う際は、変更時にそれらの資源も予約する。

大量描画をジョブ化する場合は、初期化後、フレーム開始前にホストのチームを一度渡す。以下は呼び出し元と3ワーカーで実行する例。`Renderer`、`WindowRenderer`、`SceneRenderer` は同じ `prepare_jobs` を持つ。複数の利用者で共有する場合は `core::jobs::SharedJobs::new(team)` のクローンを渡す。アプリが所有する Graph を `begin_host_frame` に渡す場合は、その `GraphPool` の登録方針をホストが設定する。[ジョブの適用条件と実測](../verification/runtime.md#standard-renderer-jobs)

```rust
use sashiko_renderer_pbr::core::jobs::JobSystem;
use std::num::NonZeroUsize;

let team = JobSystem::new(NonZeroUsize::new(4).unwrap())?;
renderer.prepare_jobs(team)?;
```

シーンの CPU 処理に限って分担する場合は、同じ 3 種のレンダラーで `renderer.prepare_scene_jobs(team, NonZeroUsize::new(4096).unwrap())?` を呼ぶ。第 2 引数は各ビューで並列化を始める入力オブジェクト数。Graph とネイティブのコマンド記録設定は保ち、記録プールを追加しない。作業領域の再作成でも設定を引き継ぐ。後から `prepare_jobs` を呼ぶとシーンも共通の自動判定に戻る。[谷の分担と計測結果](../verification/runtime.md#valley-render-jobs)

同じ方式・寸法のカメラは `CameraGroup::add_view` で登録し、フレーム内で
`frame.bind_for_view(camera.id, scene)?` の戻り値を複数回の `draw_view` に使える。
寸法や方式の異なるカメラは `RendererSetup::add_group` で追加する。
`CameraGroup::standard` で描画方式、MSAA、影を、`group.output` で出力を設定する。
`CameraGroup::custom` のファクトリには寸法、シーンから求めた上限、使用中の独自材質定義が渡る。

**ホスト所有の Runtime と後処理。** ウィンドウや既存デバイスを使う場合、まず CPU 上でシーンの予約を求める。
他のサブシステムの資源と同時に使うパスもここで合算する。次の例ではホストがウィンドウと表示を管理する。

```rust
let mut plan = setup.prepare(SceneAssets::new(&mut meshes, &mut materials, &objects))?;
let kernels = BloomPrograms::import(Bloom::Tent, shader_format, read_shader_asset)?;
let bloom = kernels.prepare(plan.preparation_mut(), ImageDesc::rgba16_float(width, height))?;
plan.reserve_texture("albedo", texture_desc)?;
plan.fit_backend(&mut backend)?;
let (mut runtime, mut presenter) = Runtime::for_window(
    backend, plan.runtime_limits(base_limits)?, plan.preparation().working_set(), window, presentation_config,
)?;
let mut renderer = plan.begin_with_runtime(&mut runtime)?.wait()?;
```

描画時は `bloom.add_passes(frame.graph(), hdr)?` の出力を `write_output` に渡す。
表示する場合は受理票を `presenter.queue_frame(&mut receipt)?` に渡し、
`presenter.present_frame(renderer.runtime())?` を呼ぶ。`NotReady` のときは同じ Presenter で再試行する。
通常の GPU 完了と読み戻しはエンジンで回収する。`reserve_readback` は同時に読む画像ごとに一回呼ぶ。

**分割ロード。** `setup.begin_build(backend, assets)?` または `plan.begin_with_runtime(&mut runtime)?`
でローダーを作り、ロードループで `poll()?` を呼ぶ。`Poll::Ready(())` を受けたら `finish()?` で描画へ移る。
各 poll は GPU を待たず、メッシュ転送は `mesh_upload_bytes`（既定 1 MiB）ずつ進む。デバイス作成と
シェーダー準備は同期処理。容量が他の投入で埋まっている場合はホスト所有の完了や結果を返却して同じビルドを再試行する。
`cancel()?` は元のアセット版を復元する。返されたフレーム ID があればホストが完了を回収する。
未完のビルドを drop すると、復元に加えて自分の未回収の投入を待つ。

独自方式は `ViewPipeline` を実装する。`reserve` で共有資源とビュー別の作業領域を予約し、
`check_object` で対応材質・頂点レイアウトを確認する。`record` 内では `object.import_mesh(graph, scene.meshes)` で
そのオブジェクトの頂点・インデックス範囲を取り込む。一つのメッシュを材質ごとに分けて描くには
`RenderObject::with_index_range` を使う。戻り値は同寸の単一サンプルのシーンリニアRec.709 RGBA16Fと、任意の単一サンプルD32。
独自の処理はビューが返した HDR と必要な深度を入力にする。
[外部の Toon 実装](../../crates/sashiko-renderer-pbr/examples/support/toon_pipeline.rs)と
[共通の描画ループ](../../crates/sashiko-renderer-pbr/examples/support/views.rs)を参照。

半透明物はすべての材質をまとめてビュー奥行きで整列する。基準点はインデックスが参照する頂点の
境界箱の中心で、モデル変換も反映する。必要なら `RenderObject::sort_center` で変更できる。
Unlit は頂点色、材質色、オブジェクトの tint を乗算する。
標準 PBR の頂点は 48 バイト、頂点色 Unlit は 28 バイトで、独自メッシュには頂点属性と境界を指定する。

ビュー履歴は方式が所有する。GPU 投入前にフレームを破棄すれば更新候補も破棄される。
`ViewSubmitError::Rejected` は再構築できる。`Accepted` は投入済みで、
`renderer.finish_submission()` を再試行して残りの履歴を確定し、表示へ進む。
独自方式の `accept` は再試行に必要な状態を保持する。不要なカメラは `remove_view` で解放する。

**リサイズ・方式変更。** 同じレジストリと新しいカメラで `setup.prepare(assets)?` を呼び、
継続するエンジンのパスも予約に含める。未完の実行と結果・受理票を返却してから
`renderer.replace_working_set(plan)?` を呼ぶ。これは Runtime 全体の作業用資源とカメラの履歴を更新する。
同じ Runtime の常駐メッシュ、材質、テクスチャを再利用できる。デバイス作成時の上限を超える計画は
`CapacityRecovery::Reconfigure` を返す。ホストが独自に作業用資源を管理する場合は、
合算した予約をホストから準備した後に `begin_with_runtime` で接続する。
一部のカメラだけ移動して他の履歴を保つ場合は `parts_mut` から `ViewRenderer::reconfigure_view` を使う。

**アセットの更新。** 予約内の変更を公開するには、旧版を使う Graph を投入または破棄し、
`renderer.prepare_scene(SceneAssets::new(&mut meshes, &mut materials, &changed_objects))?` を呼ぶ。
大きなメッシュは `meshes.stream_gpu(&mut runtime, &mut pool, &selection, byte_budget)` で優先順と1回分の転送量を指定できる。
完全な新版が受理されるまで既存メッシュを描画できる。旧版を使うGraphと同サイズの更新が重なる場合は `plan.reserve_mesh_replacement(mesh)?` でバッファを追加予約する。
`Runtime::upload_texture(&mut pool, name, desc, bytes)` は画像を転送し、`(FrameId, ManagedImage)` を返す。
あらかじめ画像の資源クラスと転送容量を予約する。入力は `ImageDesc::texture_2d` と `with_mip_levels` で記述し、
最大mipから順に詰めた `desc.byte_len()` バイトを渡す。BC1・BC3・BC5・BC7は4×4ブロック単位で並べる。
同じRuntimeへの次の投入ではCPUで転送完了を待たず `ManagedImage::snapshot()` を使える。材質を使うGraphの投入まで画像所有者を保持する。
複数画像を同じGraphで転送するときは `graph.upload_texture_for_export` で画像ハンドルを受け取り、後続パスへそのまま渡せる。
旧版を参照するGraphを投入または破棄した後に、`meshes.collect_gpu` と `materials.collect_gpu` で旧版の登録を回収する。
終了時は `renderer.clear`、`meshes.release_gpu`、`materials.clear` で各所有者の登録を解放する。

独自の材質プログラムは 1× の indexed 描画で使う。Visibility Buffer のビューでは照明計算後に共通の深度へ描く。
影を描く定義には同じ頂点・材質入力を受け取る深度Programを指定する。テクスチャとサンプラーは `Parameter::Binding` で宣言する。
独自の定数ブロックには `Value::Uniform`、読み取り専用の構造化データには `Value::StorageRead` を使う。
GPU 常駐の PBR 係数とテクスチャを使う場合は `PbrMaterial::resident` で接続できる。
[独自 Toon の登録、描画、GPU 読み戻しの実例](../../crates/sashiko-renderer-pbr/tests/pbr_gpu/mixed.rs)

<a id="project-packages"></a>

## アプリのクック済みデータを worktree 間で共有する

開発には Git と Python 3.11 以降を使う。Git 共通ディレクトリを、通常ファイルのハードリンクと OS のファイルロックに対応するファイルシステムに置く。リンク元・リンク先は共通ストア内に作成する。各 worktree は別ボリュームにも置ける。パッケージのファイルに書くと、その世代を使う全 worktree のクック済みデータが変わる。編集はプロジェクトの制作入力に対して行う。[保存場所と寿命](../design/asset-pipeline.md#worktree-で共有するプロジェクトパッケージ)

独自の変換器を持つゲームの最小例。次のファイルをゲームのルートに `sashiko-assets.toml` として置く。

```toml
version = 1

[steps.dialogue]
command = ["{python}", "{input}/pipeline/cook_dialogue.py", "{input}/dialogue", "{out}/dialogue.bin"]
inputs = ["dialogue/**", "pipeline/cook_dialogue.py"]
toolchain = ["{python}", "--version"]
outputs = ["dialogue.bin"]

[targets.game]
files = { "text/dialogue.bin" = "dialogue:dialogue.bin" }
```

```sh
sashiko-asset-cook run --project sashiko-assets.toml --target game -- cargo run
sashiko-asset-cook export --project sashiko-assets.toml --target game --output dist/assets
sashiko-asset-cook gc --project sashiko-assets.toml
```

ゲームは起動時に `sashiko_asset::AssetPackage::from_env()?` を取得し、`package.open_file("text/dialogue.bin")?` で読む。配布版は `AssetPackage::open("dist/assets")?` で同じ API を使う。配布物の実行に Python・Git・クッカーは不要。開発起動時の子プロセスは呼び出し元の作業ディレクトリを引き継ぐ。

- `inputs` はマニフェスト基準の Git glob。モノレポでは同一 worktree 内を指す `input_root` を指定できる。スクリプト、設定、依存ロックも入力に含める。固定したローカル素材は `external = { "models/tree.bin" = { path = "/data/tree.bin", sha256 = "…" } }` の形でハッシュを指定できる。
- `command` はシェルを介さず実行する引数配列。`{python}` は使用中の Python、`{cook}` は呼び出したクッカー、`{profile}` は CLI の `--profile`（省略時 `default`）。プロファイルを参照する入力や引数が変わったステップだけ再評価する。
- `{conversion_cache}` は clone 内で共有する変換ストアのパス。`{cook} scene` の `--cache` に渡すと、ステップの入力が変わっても同じ変換済みオブジェクトを検証して再利用できる。[標準シーンの計測手順](../../verification/scenes/renderer/docs/viewer.md#standard-daylight)
- Bistro のシーンステップは `{cook} scene-texture-encoder` で圧縮器を識別し、環境変数 `SASHIKO_TEXTURE_ENCODER` と `WGPU_BACKEND` をステップキーに含める。実行途中で GPU 圧縮から CPU へ切り替わった場合は、その回の完成パッケージを利用できる。次回は改めて圧縮器を選択する。
- `dependencies = { base = "scene:package" }` は先行ステップのファイルまたはディレクトリを `{deps}/base` に配置する。`{out}` に作成した `outputs` だけを登録する。`targets.<name>.files` でゲーム側の相対パスへ割り当てる。ディレクトリ出力を `"."` に割り当てると、その中のファイルがパッケージのルートに並ぶ。
- ツールやライブラリの版は `toolchain` の出力で識別する。変換に必要な環境変数は `env = ["名前"]` で渡す。未固定のサービスや任意のローカル状態に依存する処理は `cache = false` とする。外部コマンドには信頼済みのプロジェクトのツールを使う。
- `run` と `export` は失敗を返す。対話用の `preview` は直前の選択を検証し、今回の変更が反映されていないことと原因を標準エラーに表示する。JSON の `executed_steps`、`lfs_materializations`、`object_bytes_written`、`manifest_bytes_written` で再変換、原本展開、実データと JSON 管理情報の書き込みを確認できる。
