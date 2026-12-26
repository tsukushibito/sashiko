# シーンのライトマップとプローブ

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

<a id="budget-scene"></a>

## Lucy と実シーンのライトマップ

表面ベイカーは既定で表面照度の各ページに BC6H 圧縮を試す。RGBA32F で比較する場合は `"bc6h": false` を指定する。`max_surface_bytes` を省略すると表面全体の容量上限はなく、必須の `texels_per_metre` と受光面積からページを決める。Namaqualand は 232,755,648 B を上限に指定している。この上限は余白・配置表を含む非圧縮ページの見積もりと、実際に格納する全ページの両方に適用し、超過するとベイクを終了する。アトラスの一時ファイル、描画メッシュ、拡散・反射プローブは別会計。詳細な受光面に使う素材UVは自動判定される。[32 texels/m の容量](../../../../docs/verification/lightmaps.md#scaled-lightmap-pages)・[8 texels/m での3視点の画質](../../../../docs/verification/lightmaps.md#compact-namaqualand)

標準ベイクには Vulkan Ray Query 対応 GPU、Python 3 と NumPy、Intel Open Image Denoise 2 のランタイムが必要。OIDN をシステムのライブラリ検索パスにインストールするか、共有ライブラリの絶対パスを `OIDN_LIBRARY` に指定する。Windows の公式 2.3.0 配布物なら `bin/OpenImageDenoise.dll`。任意で `OIDN_DEFAULT_DEVICE` に `cpu` や `cuda` を指定できる。標準ではチャートごとに OIDN RTLightmap を適用し、余白を再構築してから共有辺の照度を補正する。比較用にレシピで `"denoise": false` を指定すると共有辺の補正だけを使う。デノイズに必要な範囲情報は `bake-budget` で生成する。以前の中間アトラスを使う場合はこの段階から再生成する。

Lucy は同梱の Cycles 用 OBJ と室内定義から生成する。`room` 視点で表示できる。ほかのシーンと同様に AgX LUT の入力を用意してから実行する。

```powershell

$out = $taskRun
cargo sashiko --project verification/scenes/renderer cook --target lucy --profile vulkan --output "$out/lucy"

```

既存の Sponza・Bistro・Namaqualand の cook 済みパッケージでは評価用コピーを用意する。再ベイク用の元マニフェストを指すパッケージでは、その `lighting-inputs` もコピーする。`$atlas` には新しい出力ディレクトリ、`$recipe` には `verification/scenes/renderer/assets/<scene>/budget.json` を指定する。次のレシピは Sponza と Bistro の設定。Namaqualand のレシピにはプローブで受光する植生のプリミティブ番号も含まれる。`evaluate` を有効にすると、各ページで別シードの4,096サンプル参照を計測する。

```json
{"samples": 1024, "texels_per_metre": 4, "evaluate": true}
```

```powershell
cargo build --locked --release -p sashiko-asset-cook --features bake-vulkan
$cook = "target/release/sashiko-asset-cook.exe"

& $cook bake-budget $package $recipe $atlas
& $cook attach-budget $package $atlas
python verification/references/lightmap/scene_quality.py $atlas --output "$out/surface-quality.json"
```

4シーンの標準ベイクは1,024サンプルで、間接光と静的直接光の補間誤差をそれぞれ10%まで許容してチャート密度を選ぶ。面積に応じて測定点を追加し、密度決定後に独立系列で再測定する。チャートは90度回転を許してページに詰める。`texels_per_metre` は密度探索の起点で、既定は4 tex/m。標準設定は上記のレシピで有効になる。[Lucyの配置と画質](../../../../docs/verification/lightmaps.md#surface-chart-packing)

許容誤差を5%にするには `"surface_error_target": 0.05` を指定する。密度別面積、未達面積、実際に使った判定条件と計測秒数は `atlas.json` の `surface_error_target` に記録する。`max_surface_bytes` を超える場合は、本ベイク前に必要容量・格納見積もり・ページ寸法別の枚数を表示して終了する。[密度と容量の決定方法](../../../../docs/design/lightmap-baker.md#surface-error-target)

比較用に `surface_error_target` を省略し、`"adaptive": false` で面積比例、`"adaptive": true` でページ内探索を選べる。後者と明示的な誤差目標の併用は入力エラーになる。比較するときはシーン、視点、露出設定をそろえる。カメラ参照は Blender の Python で `verification/references/lightmap/scene_cycles.py <source.gltf> <package> <output> <view>` を実行する。生成した2枚の線形 EXR とビューアーの PNG を `verification/references/lightmap/scene_camera_quality.py <package> <capture.png> <seed17.exr> <seed41.exr> --control <previous.png>` に渡すと、共通の AgX 変換を使った前景 RGB の誤差が得られる。[4 シーンの実測値](../../../../docs/verification/lightmaps.md#receiver-coverage-2048)

表面誤差目標を使うベイクでは、配置完了時に総ページ数と寸法別の枚数を表示する。各ページの書き出し・評価後に表示する残り時間は、完了したページの面積と実時間から求めた表面ベイクの概算。取り込み・撮影は別工程。

PowerShell で `$env:SASHIKO_PROFILE_SURFACE_BAKE = '1'` を設定して `bake-budget` を起動すると、工程ごとの JSON を標準エラーとアトラスの `profile.jsonl` に書く。秒数は `_s`、ページ番号は0始まり。計測を終えたら `Remove-Item Env:SASHIKO_PROFILE_SURFACE_BAKE` で通常実行に戻せる。

| 行 | 計測区間 |
|---|---|
| `scene_setup` | シーン読込、材質・輸送ジオメトリの展開、GPU初期化 |
| `plan` | 誤差目標に基づく予備計測、チャートの配置とその合計。予備のGPU投入数と受光点数も記録する |
| `page` | `final_s` はページ生成全体。その内側でUV索引構築、三角形探索、受光点の補間・露出位置補正、輸送呼び出し、結果加算、ガードと符号化を測る。`write_s` はページ生成後のファイル出力 |
| `evaluation` | レシピで有効にした独立参照との比較 |
| `total` | レシピ読込前からマニフェスト書出しまでの実時間。受光メッシュの構築など上記以外の作業も含む |

ページの `index_build_s` は全チャートのUV索引を用意する実時間、`indexed_charts` は索引を構築したチャート数。`index_bytes` はページの索引配列と保持中のノード・面番号配列の確保容量をバイトで表し、構築時の一時領域は含まない。

複数の層を使う最終ベイクでは、次層のCPU準備と現層の光輸送が重なる。`triangle_lookup_s`、`receiver_setup_s`、`transport_wall_s` には並行した区間をそれぞれ含む。ページ生成全体の経過時間は `final_s` で確認する。

`transport` にはCPU上での入力の詰め替え・書込み、記録とsubmit、フェンス待ち、読戻し・復号を記録する。`gpu_s` はGPUタイムスタンプが利用可能なときの実行時間で、フェンス待ちと重なる。`fence_return_to_next_submit_s` は同じ工程内で前回の完了をCPUが確認してから次の投入を開始するまでの合計で、受光点準備や転送も含む。この値はベイカーの投入間隔を見る指標で、GPU全体のアイドル時間を直接測るものではない。三角形探索と補間・露出補正を分けるため、計測時のみ並列ループを二段に分ける。速度比較には計測を無効にした実時間も使う。

<a id="lighting-bake-volumes"></a>

### ライトマップを作成、更新する

`sashiko-lightmap-bake` の `SceneBaker` を使う。ビルドに `bake-vulkan`、実行に Vulkan Ray Query が必要。標準のデノイズには OIDN を使う。環境に用意していない場合はレシピに `"denoise": false` を指定できる。

```powershell
cargo build --release --locked -p sashiko-asset-cook --features bake-vulkan
$cook = "target/release/sashiko-asset-cook.exe"
& $cook bake-lighting "$taskRun/sponza/scene" verification/scenes/renderer/assets/sponza/bake.json
```

上の例は既存の Sponza パッケージを再ベイクする。入力は照明設定だけを記した JSON か、それを `lighting_bake` に入れた JSON とする。カメラ・空・太陽も変更する場合は、シーン設定内の `lighting_bake` に同じ設定を入れ、`scene` で元のデータから cook する。

```json
{"lighting_bake":{"samples":1024,"texels_per_metre":4,"surface_error_target":0.1,"rough_reflection_lightmaps":true}}
```

`max_surface_bytes` で表面の出力容量に上限を設けられる。`probe_primitives` はプローブで受光する不透明なプリミティブの番号。`rough_reflection_lightmaps` は既定で有効で、粗い鏡面反射の補正に表面の間接照度を使う。

アトラスを公開前に確認する場合は、設定を直下に置いた `budget.json` を使って `bake-budget PACKAGE budget.json NEW_ATLAS` を実行する。`atlas.json` と生成ページを確認した後、`attach-budget PACKAGE NEW_ATLAS` で公開する。

表面ベイクに `SASHIKO_BAKE_BACKEND=cpu` は指定できない。照度・反射だけを再計算する `bake-probes` は CPU も利用できる。次はプローブ専用レシピの例で、表面設定とは分けて保存する。

```json
{"lighting_bake":{"irradiance_probes":{"spacing_metres":0.75,"max_depth":5,"sh_order":"l2"},"reflection_probes":{"method":"supported","spacing_metres":4,"max_probes":16}}}
```

<a id="bistro-baked-lighting"></a>

## ライトマップと照度プローブを使う

静的配置には面に沿った拡散間接照度を、移動・スキニングする物体にはワールド空間の照度プローブを使います。メッシュには、材質の UV0 と独立したライトマップ用 UV を一度だけ用意します。同じメッシュと材質を複数の場所に置けます。照度のアドレスは静的配置の ID が決めます。

実行時とベイクには同じ光源記述を使います。太陽は lx、点光源は cd または lm、矩形光源は lm、環境と発光材質は cd/m² で指定できます。[ライトの測光単位](../../../../docs/development/rendering.md#photometric-units)

表面ライトマップとプローブを同じパッケージに保存するには、[クッカーのベイクコマンド](#lighting-bake-volumes)を使います。独自のアセットビルドでは `sashiko_lightmap_bake::SceneBaker` で表面を計算し、`sashiko_lighting::BakeScene` でプローブと反射を生成します。標準 cook は固定照明の 1 条件を保存します。以下は読み込みと描画の例です。

```rust
// メッシュのロード時。uvs は頂点と同じ順序の正規化 UV。
let mesh = meshes.create(MeshData::surface(&vertices, &indices)?.with_lightmap_uvs(&uvs)?)?;
let index = SurfaceLightmapIndex::from_bytes(&level_index_bytes)?;
let baked = index.load(visible_pages, Some(&probe_bytes), read_blob)?;
let lighting = renderer.load_surface_lighting(&baked, Some(&reflections))?;

let mut curtain = RenderObject::new(mesh, cloth);
curtain.transform = gallery_transform;
let objects = [curtain.with_lightmap(curtain_placement_id), actor];
let input = SceneInput::new(&meshes, &materials, &objects)
    .with_baked_lighting(&lighting, time_of_day);
```

`visible_pages` はロードする GPU ページ番号の列です。`read_blob` は指定ハッシュのバイト列を返します。索引は読み込んだページとプローブを照合し、GPU 用のバイト列を保持します。静的な表面だけが必要なら `probe_bytes` の引数に `None` を渡せます。

`with_lightmap` は呼び出し時のメッシュと変換を記録します。配置を動かしたとき、別メッシュの LOD に切り替えたとき、またはスキンポーズを指定したときは照度プローブを参照します。変形や遮蔽物、照明、材質の変更を静的 GI に取り込むには再ベイクが必要です。プローブのみなら `scene.bake_probes(day, settings)?` と `renderer.load_probe_lighting(...)?` を使えます。鏡面プローブは独立して `scene.bake_reflection_probes(&boxes, day)?` で生成します。

拡散照明には 1～16 条件を渡せます。係数は全区間で 0～1 です。この 3 条件の例では 0.5 が独立してベイクした午後、0.75 が午後と夕方の中間です。キーは等間隔です。鏡面プローブには固定条件または両端の 2 条件を渡します。太陽の方位・色、背景、時計の進行はアプリ側で更新します。ベイクは線形の拡散照度を供給し、直接光の影と鏡面 IBL は通常の描画経路を使います。

### 局所反射プローブの初期配置を生成する

`BakeScene::place_reflection_probes` は Y-up、メートル単位の静的シーンから編集可能な配置候補を返します。探索範囲 `bounds` を指定すると、部屋や階ごとに間隔を変えて試せます。

```rust
let boxes = scene.place_reflection_probes(ReflectionPlacementSettings {
    spacing: 8.0,
    capture_height: 1.5,
    blend_distance: 0.5,
    bounds: None,
    ..Default::default()
})?;
// 必要に応じて位置・箱を編集し、空なら局所反射のベイクを省略する。
if !boxes.is_empty() {
    let reflections = scene.bake_reflection_probes(&boxes, day)?;
    reflections.write(writer)?;
}
```
