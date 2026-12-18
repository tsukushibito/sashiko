# 谷の描画と計測

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

[起動手順](play.md#echoes-of-the-valley)の `$run` と、その中の `game` を使います。以下は描画設定の切り分けと専用ビルドでの比較です。

### 標準描画の方式を選ぶ

通常の表示、ツアー、ワールド比較には `--technique forward`、`forward-plus`（既定）、
`deferred`、[`visibility-buffer`](../../../docs/design/materials.md#visibility-buffer) を使えます。
Visibility Buffer は D3D12 と Vulkan の 1× 専用です。API、描画方式、出力先を変えて別々に記録します。

```powershell
$project = "examples/echoes-of-the-valley"
cargo sashiko --project $project run --assets "$run/game" -- --technique visibility-buffer
cargo sashiko --project $project profile run valley-visibility --assets "$run/game" --api vulkan --frames 480 --warmup 120 --memory --output "$taskRun/visibility-vk"
```

`valley-visibility` は `valley-tour` と同じ歩行、同じストライドです。描画方式が違うので比較時に
プリセットの差を確認してください。一般の間接描画は同じ深度への Forward 合成を使います。
森林の GPU 配置カードは専用の可視面記録と計算シェーダーで処理します。

<a id="boulder-material"></a>
### 岩の材質を距離で切り替える

[岩の材質](../materials/boulder.material.json)はクック時に、岩肌の細かい法線を粗さにまとめる
[自動 LOD](../../../docs/design/materials.md#material-lod)の誤差を調べます。
判定を含む `boulder.rmat` はゲームのパッケージに入ります。配置した岩、地形に沿って生成する岩と遠くの稜線が
同じ組を使います。投影した長辺が大きければ遠くにあっても近景版を保ちます。

`--material-lod auto`（既定）、`full`、`distant` で自動選択、近景固定、遠景固定を切り替えます。
メッシュの LOD とは独立です。次の例は材質だけを変えて比較します。

```powershell
foreach ($preset in "valley-visibility-full", "valley-visibility") {
    cargo sashiko --project $project profile run $preset --assets "$run/game" --api d3d12 --mode frame --frames 480 --warmup 120 --memory --output "$taskRun/$preset-d3d12"
}
```

`boulder_full_draws` と `boulder_distant_draws` はカメラと影の可視判定前の描画数です。
遷移中は両方に数える場合があります。[実機での切り替え頻度と所要時間](../../../docs/verification/renderer.md#material-lod-measurements)

<a id="camera-occlusion"></a>

### Forward+ で遮蔽物の奥の描画を省く

通常の Forward+ は地形、建物、岩、樹木、草花、キャラクターなど、視錐台に残ったシーン全体の不透明面とアルファマスク面に[二段階の Hi-Z 判定](../../../docs/design/rendergraph.md#two-pass-occlusion)を使います。前回の深度で隠れた候補をいったん保留し、今回の深度で再判定します。物陰から現れた面はそのフレームで描画します。半透明面、影を落とす物体、追加の草のレイヤーはそれぞれの可視条件を使います。

同じカメラと深度プリパスで比較するには `--no-occlusion` を使います。[プロファイル](../../../docs/guides/profiling.md)の `valley-tour` と `valley-no-occlusion` もこの一項目だけを切り替えます。画質と除外した件数は [QA の再生](../../../docs/guides/visual-qa.md#camera-occlusion)で確認できます。[実機での測定結果](../../../docs/verification/renderer.md#two-pass-occlusion)

<a id="world-drawing"></a>

### 「残響の谷」で植生の描画と区画転送を比べる

`cook` は[樹木](../../../crates/sashiko-vegetation/catalog.json)・[草花](../../../crates/sashiko-vegetation/herbs.json)の原型、標準・比較用シェーダーとワールドを一緒に更新します。取得済みの原本を使う場合は `cook --output $run -- --offline` を指定します。

標準では[草花 5 種](../../../docs/development/production-tools.md#ground-cover)と[樹木](../../../docs/design/open-world-action.md#vegetation)に共通の PBR 描画を使います。`--world` の比較モードでは各区画で先頭の最大 51 か所のイネ科だけを[比較用の草](../src/desktop/scene/grove.rs)に置き換え、同じ位置での二重描画を防ぎます。形と密度も変わります。`hiz` はこの比較用の草だけに効きます。

| 引数 | イネ科の描画 |
|---|---|
| `--world off`（標準） | すべての草花に生成した株と群落を使います。 |
| `--world gpu` | GPU で表示範囲、LOD、密度を判定し、材質と LOD ごとにまとめて間接描画します。 |
| `--world cpu` | 同じ草と描画方式で表示判定を CPU に移します。 |
| `--world hiz` | GPU 判定に現在の深度による遮蔽を追加します。 |

```powershell
$run = Join-Path $taskRun "valley"
cargo sashiko --project examples/echoes-of-the-valley cook --output $run
cargo build --release --locked -p echoes-of-the-valley --features capture,editor
foreach ($mode in "cpu","gpu","hiz","off") {
    ./target/release/echoes-of-the-valley.exe --assets "$run/game" --user "$run/player" --mute --tour --stride 2 --frames 360 --gpu-profile --world $mode
}
```

Vulkan では起動引数に `--vulkan` を加えます。配布構成（`--features desktop`）で高速移動を比べるには `--tour --stride 16 --mute`、等速には `--tour --stride 1 --mute` を使います。提示枠の既定値は Vulkan で 1、D3D12 で 2 です。同じ API と解像度で `--present-frames 1` と `--present-frames 2` を切り替え、提示間隔の p95、p99、25 ms を超えた回数を比べてください。描画・転送用の Graph は常に 2 枠です。[実機での比較](../../../docs/verification/world.md#valley-pacing)

Windows の配布構成はコンソールを開きません。上の手順で準備した素材を使い、次のように標準出力を受け取ると、各走行が終わるたびに結果を読めます。

```powershell
cargo build --release --locked -p echoes-of-the-valley --features desktop
foreach ($slots in 2,1) {
    Write-Output "Vulkan --present-frames $slots"
    python -B -c "import subprocess, sys; print(subprocess.check_output(sys.argv[1:]).decode())" ./target/release/echoes-of-the-valley.exe --assets "$run/game" --user "$run/player" --vulkan --tour --stride 16 --mute --present-frames $slots
}
```

アプリは、前の提示要求が受理されてから次の要求が受理されるまでの時間を測ります。`--gpu-profile` は提示ごとに GPU を待つため、通常の提示間隔の測定では外します。`capture` では最初の 120 フレームを除いた最長フレームについて、ゲーム更新、シーン・音、描画・提示の時間を表示します。メモリを調べる場合は `memory-profiling` を追加し、`--memory-start 480 --frames 720` のように読み込み後の区間を指定します。

`capture` 付きのビルドでは次の比較用引数を組み合わせられます。同じワールドとリプレイで引数を一つずつ変えます。[森林密度と GPU 時間の比較](../../../docs/verification/vegetation.md#forest-density)

| 引数 | 変わる処理 |
| --- | --- |
| `--no-occlusion` | Forward+ の二段階判定を止め、通常の深度プリパスを残します。`--world hiz` の草の設定は独立です。 |
| `--no-depth-prepass` | 二段階判定も止め、標準の不透明面とアルファマスク面の深度を色と一緒に書き込みます。深度テストは継続します。 |
| `--no-z-sort` | 不透明面の距離帯ごとの並べ替えを省きます。半透明の順序は変わりません。 |
| `--no-instance-batching` | 可視判定後に隣り合う同形状・同材質のモデルをまとめる処理を省きます。 |

<a id="camera-post"></a>

<a id="gpu-passes"></a>

#### RenderGraph のパス別 GPU 時間を測る

上の `--gpu-profile` を `--gpu-passes` に替えます。通常の `capture` ビルドでは `--frames` も指定します。
終了後の標準出力に従来の `gpu_ns` 行と、各フレームの `gpu_detail` に続く JSON が出ます。
`passes_ns` は実行順の `[名前, ns]` の配列です。同名パスは複数回現れます。
`tail_ns` は最後のパス以降、`present_ns` は別途提出した全画面描画の GPU 時間です。
`prepare_ns`、`record_ns`、`submit_ns`、`retire_ns` は Runtime の CPU 時間です。
詳細計測では各フレームに 128 パス、名前は合計 4,096 バイトを事前に確保します。
Visibility Buffer ではさらにシーンの描画上限と草木に対応する材質ごとのパス、ID 記録、
画素分類、出力の書き戻しに必要な枠を追加します。長い計測では履歴の保存容量も増えます。

`review` ビルドでは `--review-session` と組み合わせて、画像を読み戻さずに
[スギ林のカメラ経路](../profile/sugi-poses.json)を再生できます。
PowerShell 7 でリポジトリのルートから実行します。`$run/game` は生成済みのゲーム資産を指します。
計測では `output` に書き込まないため、同じ経路ファイルをそのまま再利用できます。
静止画を保存するときは `output` に未作成のフォルダーを指定し、撮影ごとに名前を変えます。

```powershell
cargo build --release --locked -p echoes-of-the-valley --features review --bin echoes-of-the-valley
$poses = Get-Content -Raw examples/echoes-of-the-valley/profile/sugi-poses.json | ConvertFrom-Json
$shots = foreach ($p in $poses) {
    $view = @{eye=$p[0..2]; yaw=$p[3]; pitch=$p[4]; tick=$p[5]; fov_y=58; extent=@(1920,1080); terrain_only=$false}
    @{viewpoint=$view; after=$false}
}
@{base="$run/game/world"; output="$run/replay"; viewpoint=$shots[0].viewpoint; shots=$shots} |
    ConvertTo-Json -Depth 8 -Compress | Set-Content "$run/route.json" -Encoding utf8NoBOM
./target/release/echoes-of-the-valley.exe --assets "$run/game" --review-session "$run/route.json" --gpu-passes
```

標準は D3D12 です。Vulkan は `--vulkan` を追加します。変更案のないレビューで
`shots` に 1 件以上の視点を渡し、先頭で読み込みが安定してから 16 回更新した後、
1 視点につき 1 フレームを計測します。全体のみを測る場合は `--gpu-profile` に替えます。
どちらも提示ごとに完了を待つため、通常の FPS 測定とは分けます。
[両 API での測定値と読み方](../../../docs/verification/vegetation.md#sugi-gpu)

[草花の比較](../../../docs/verification/vegetation.md#ground-cover)では、上の `$poses` を次に置き換え、`$shots` 以降を実行します。`$path` は林床が `floor`、草原が `meadow` です。比較ごとに `output` を分けてください。

```powershell
$path = "floor"
$poses = foreach ($i in 0..239) {
    $t = $i / 239.0
    if ($path -eq "floor") {
        $x = -164.2 - 3*$t
        $z = 124 + 6*$t
        $yaw = -2.55 + 1.3*$t
        $pitch = -0.41 + 0.13*[math]::Sin(5*$t)
        $height = 1.27 - 0.45*$t
    } else {
        $x = -35 - 8*$t
        $z = 110 + 2*$t
        $yaw = 2.4 + $t
        $pitch = -0.29 - 0.19*[math]::Sin(4*$t)
        $height = 1.28 - 0.8*$t
    }
    $y = 3.6*[math]::Sin(0.041*$x)*[math]::Cos(0.035*$z) + 0.75*[math]::Cos(0.09*$x+0.04*$z) + $height
    $coords = @($x,$y,$z,$yaw,$pitch) | ForEach-Object { [math]::Round([double]$_,5) }
    ,($coords + (240 + [int][math]::Floor(600*$t)))
}
```

提示の滑らかさは `--gpu-passes` を `--review-timing` に替えて測ります。
2 視点以上が必要です。各フレームの完了待ちを省き、最初の提示から最後の提示までの間隔を集計します。
`--no-vsync` を併用すると垂直同期を解除するよう要求します。
ディスプレイやウィンドウシステムによる上限が残る場合があります。
ビルドの feature に `memory-profiling` を加えると同区間の確保・解放も出力します。

<a id="valley-froxel"></a>

#### 体積霧と木漏れ日を比較する

Windows 版の「残響の谷」は通常プレイと `--forest-tour` で `--froxel balanced` を使います。樹冠や地形がつくる影を霧の中の直射光にも反映し、[DDGI](play.md#valley-ddgi) が有効なら霧への間接光もプローブから求めます。非対応機や `--no-ddgi` では環境マップを使います。対応する描画方式は Vulkan・D3D12 の標準 Forward、Forward+、Deferred です。

`--froxel off` で従来の高さに応じた大気と雲に戻ります。表面の DDGI には影響しません。[林内の撮影例](play.md#valley-ddgi)の `forest.png` と `forest-height.png` で[木陰の霧の違い](../../../docs/verification/world.md#valley-fog)を確認できます。レビュー用の `--review-session` と広域の森林負荷試験（`--world forest`、`--world forest-faults`）では、体積霧を明示的に指定したときだけ有効にします。表面光を切り分ける `--ddgi-view` では大気と雲も外します。

| 起動オプション | 1920×1080 の格子 | 用途 |
|---|---|---|
| `--froxel performance` | 120×68×32 | 追加負荷とメモリを抑える |
| `--froxel balanced` | 160×90×48 | 通常プレイの既定 |
| `--froxel high` | 240×135×64 | 細い筋や輪郭の比較 |

```powershell
./target/release/echoes-of-the-valley.exe --assets "$run/game" --froxel balanced
foreach ($quality in 'off', 'performance', 'balanced', 'high') {
    ./target/release/echoes-of-the-valley.exe --assets "$run/game" --review-session "$run/route.json" --froxel $quality --vulkan --gpu-passes
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
```

- ワールドレビューの GUI では `valley-review gui` にも `--froxel balanced` など、上表の品質または `off` を指定できます。静止画の撮影では、霧の履歴を使うときに地形の安定後 16 フレーム待ちます。
- ゲームと `--review-session` では、品質に `--froxel-no-history` を加えると格子内の標本位置が固定されます。画面全体の時間的 AA の選択とは独立です。
- `--vsm` と併用した場合、霧による追加の粗いページは既定で最大 120 枚です。`--froxel-pages 0` は表面が要求したページだけを共有します。指定範囲は 0～961 枚です。CSM ではページを使いません。

スギ林の同じ場所で樹冠を通る光の筋を比べるには、次の例で 2 枚の静止画を撮影します。
画像は `$pair/off/0000/color.png` と `$pair/balanced/0000/color.png` です。
計測用のオプションを外すと、色と同じ視点の選択用データも保存されます。

```powershell
$pair = New-Item -ItemType Directory -Path (Join-Path $run ("canopy-" + (New-Guid)))
$view = @{eye=@(-192,4.912526109248857,112); yaw=0.914; pitch=0.48; tick=240; fov_y=58; extent=@(1920,1080); terrain_only=$false}
foreach ($quality in 'off', 'balanced') {
    $path = Join-Path $pair.FullName "$quality.json"
    @{base="$run/game/world"; output=(Join-Path $pair.FullName $quality); viewpoint=$view; shots=@(@{viewpoint=$view; after=$false})} |
        ConvertTo-Json -Depth 8 -Compress | Set-Content $path -Encoding utf8NoBOM
    ./target/release/echoes-of-the-valley.exe --assets "$run/game" --review-session $path --froxel $quality --vulkan
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
```

[標準 Renderer への組み込み](../../../docs/development/rendering.md#froxel)・[格子と照明の設計](../../../docs/design/open-world-action.md#froxel)・[GPU 時間と画質の比較](../../../docs/verification/vegetation.md#froxel)

#### 同じ経路で太陽の影を切り替える

通常プレイとレビューでは、生成木の幹・枝・葉を最大 512 三角形の不透明な影用メッシュにまとめます。
スキャン木は元の影を使います。次の比較設定は表示用の木を変えません。

| オプション | 影に使う形状と描画順 |
| --- | --- |
| `--tree-shadow proxy`（既定） | 全距離で影用メッシュを使います。 |
| `--tree-shadow hybrid` | LOD 0 が影を担当する近景だけ元の幹・枝と葉のマスクを使います。 |
| `--tree-shadow original` | 各距離で表示用メッシュを使い、葉を α テストします。 |
| `--shadow-sort` | 光源に近い順に 24 m の帯に分けて描きます。既定は無効です。 |

通常プレイと `--review-session` では、標準の 4 段カスケード（CSM）を `--vsm` で仮想シャドウマップ（VSM）に切り替えられます。
上の手順で作った経路の出力先だけを変更し、同じ視点で比較します。

```powershell
$route = Get-Content -Raw "$run/route.json" | ConvertFrom-Json
$route.output = "$run/replay-vsm"
$route | ConvertTo-Json -Depth 8 -Compress | Set-Content "$run/vsm.json" -Encoding utf8NoBOM
./target/release/echoes-of-the-valley.exe --assets "$run/game" --review-session "$run/vsm.json" --gpu-passes --vsm
```

- VSM で樹木と地形をページ単位で絞り込むには、`--vsm-meshlets cull --vsm-meshlet-target both` を追加します。Vulkan では `multiDrawIndirect` が必要です。追加指定のない VSM はメッシュ単位で判定します。
- `--vsm-meshlets` は `split`（分割のみ）、`sort`（分割内の光源順）、`cull`（ページ除外）、`both`（順序と除外の併用）を選べます。`--vsm-meshlet-target` の対象は `trees`（既定）、`terrain`、`both` です。
- 影の細かさを調整する場合は `--vsm-lod-bias 1` などを追加します。範囲は整数 −7～7、既定は 0 です。正の値では近い位置から粗いページを選択します。
- 画質を確認するときは `--gpu-passes` を外し、`shots` を必要な視点だけに絞ります。通常のレビュー撮影では視点ごとに表示の安定を待つので、動画の移動中とキャッシュの状態が異なります。
- この切り替えはゲーム実行ファイルのレビュー用です。通常プレイとスタジオの標準設定は CSM です。
  [スギ林での比較と計測区間](../../../docs/verification/vegetation.md#sugi-vsm)

### 同じ場面でカメラの効果を比較する

[設定ファイル](../postprocess.json)は起動時にゲームのデータフォルダーから読みます。ソースから起動した場合は `$run/game/postprocess.json`、配布版は `valley/postprocess.json` を編集します。F6 で数値を再読込し、F7 で効果を切り替えます。読み込みエラーや起動時に予約していない処理の追加では元の設定を維持します。新しい処理を使うときは再起動します。

| 起動引数 | 「残響の谷」の設定 |
|---|---|
| `--post-quality low` | FXAA、1 段のブルーム、色調、自動露出 |
| `--post-quality balanced`（既定） | 時間的 AA、3 段のブルーム、色調、自動露出、GTAO、シャープニング。タイトルと遺物の発見時にだけ被写界深度を使う |
| `--post-quality high` | 標準に加え、5 段のブルーム、遮蔽の標本数増加、画面空間反射と弱い物体ブラー |
| `--no-post` | 追加パスと補助面を準備せず固定露出。大気、通常の AA と表示変換は維持 |

F7 は固定露出に戻して比較できます。準備済みの描画先は保持するため、負荷比較には起動引数を使います。`--fxaa` は時間的 AA を空間フィルターに切り替えます。速度が必要な場合は FXAA と物体ブラーも併用できます。ゲーム中にカメラが揺れて見づらくなるのを避け、`camera_blur` は全設定で 0 にしています。`sun_flare`、`grain`、`chromatic_pixels`、`vignette` も初期値は 0 です。たとえば夕景だけ少し周辺を暗くしたい場合は、使用中の設定に `"vignette": 0.16` を追加して起動します。画面上のメニュー、字幕や HUD は後から描くため影響を受けません。

`renderer-scenes` の `post` は外部素材のいらない比較用チャートです。明るい点、移動する縞と平面を奇数寸法で入力し、`--sky` で太陽の遮蔽を外します。`--off` で未処理、Windows で `--d3d12` を付けると D3D12 です。PNG は確認用に輝度を圧縮します。実機テストは変換前の半精度画素を検査します。

```powershell
cargo run --release --locked -p renderer-scenes --no-default-features --features post-scene,d3d12 --bin post -- --sky --shot "$run/post.png"
cargo xtask test --release -p renderer-scenes --no-default-features --features post-scene,d3d12,development-validation --bin post -- --ignored --test-threads=1
cargo xtask test --release -p sashiko-renderer --features vulkan,d3d12,development-validation --test camera_exposure -- --ignored --test-threads=1
```

[ゲームへの組み込み](../../../docs/design/game-engine.md#camera-post)・[実機検証と処理時間](../../../docs/verification/renderer.md#camera-post)

<a id="forest-trial"></a>

### 広域の森林を試す

通常の準備で、ゲーム用のワールドと一緒に[森林の階層](../../../docs/design/forest.md)も生成されます。木の配置を変更して公開すると、影響を受ける区画とその上位のページが更新されます。

次の操作は[負荷試験](../../../docs/verification/forest.md)専用です。準備済みの素材から、一辺 2 km、102,400 本の独立した `forest-trial.sfr` を作ります。配布用の配置とセーブは使いません。

```powershell
cargo run --locked --release -p echoes-of-the-valley --features review-cli --bin valley-forest -- "$run/game"
cargo run --locked --release -p echoes-of-the-valley --features capture --bin echoes-of-the-valley -- --assets "$run/game" --user "$run/forest-user" --world forest --tour --stride 1 --mute --frames 960
```

`--world forest` は初期視点を準備してから出発します。`--world forest-faults` は開始視点を知らせずに上位階層から開始し、最初の非同期読み込みを 200 ms 遅らせて失敗させた後も周期的に読み込みを遅らせます。どちらも往路の終端で視点を反転します。既定で 960 フレームの 1 往復です。飛行中は風と空の時刻を進め、谷の探索と地形の配信は進めません。記録・リプレイやエディターとは別に、環境光で実行します。Vulkan では `--vulkan` を追加します。

### 区画の読み込みと解放を測る

Windows の `memory-profiling` ビルドでは `--memory-start 370 --frames 450` のように指定すると、370 枚目の提示後から最終提示までの CPU 確保とネイティブ操作を数えます。終了時の `renderer memory` は、計測区間が終わってからリソース解放前に取得する 1 回の集計です。Vulkan の `vma_allocation_bytes` は割り当て分、`vma_block_bytes` は未使用領域も含む VMA のブロック合計です。

Windows の `capture` ビルドでは `--stream-report ファイル名` で、予約のピークと終了時残量、資産別の要求・公開・取消・退役、推定ファイル量、受理済みの転送量、待ち時間、提示間隔を JSON に保存できます。検証時は専用の `--user` を指定してください。環境音の検証には使用可能な出力デバイスが必要です。`--mute` はミキサーと環境音の読み込みを省きます。

次の例は既に用意した `$run/game` の素材を使います。`--stream-stress` はタイトルからキャンプ、対岸、花畑の間で再開を 8 回繰り返し、旅の保存データには書き込みません。最後の再開は 432 フレーム目です。障害を入れる例では各ファイルワーカーの仕事を 200 ms 遅らせ、描画区画、花、環境音で最初の要求を 1 回ずつ中断します。遅延は 0〜1,000 ms で指定できます。`--stream-tight` は再開試験中の共通上限を CPU 100 MiB、GPU は描画 8 区画と野花 1 組の合計（14,467,144 B）に絞り、予算で受付を延期できたか確認します。通常の[見積もりと上限](../../../docs/design/open-world-action.md#stream-memory)は別に設定しています。

```powershell
cargo build --release --locked -p echoes-of-the-valley --features capture,editor,memory-profiling
$game = "target/release/echoes-of-the-valley.exe"
& $game --assets "$run/game" --user "$run/profile" --small --vulkan --stream-stress --stream-delay-ms 200 --stream-fail-once --frames 840 --check-camp --stream-report "$run/delay.json"
& $game --assets "$run/game" --user "$run/profile" --small --stream-stress --stream-tight --frames 760 --check-camp --stream-report "$run/tight.json"
```

Windows で `psutil` と `pywin32` が使える場合、[計測スクリプト](../pipeline/measure.py)で同じプロセスのプライベートバイト、ワーキングセット、専用 GPU メモリも約 250 ms ごとに採取できます。出力先には新しいディレクトリ名を指定します。計測専用のセーブでゲーム内音量を 0 にし、環境音の再生と解放は実行します。配布用の `desktop` ビルドを測るときはスクリプトの `--capture` を外してください。

```powershell
python -B examples/echoes-of-the-valley/pipeline/measure.py --capture $game "$run/game" "$run/west-vulkan" --tour --vulkan --stride 16
```

`game.log` はゲームの出力、`memory.json` はプロセス全体の観測値、`stream.json` は `--capture` を指定したときの予約と配信の記録です。[両 API の比較結果](../../../docs/verification/world.md#stream-memory)も参照してください。

地形ワーカーの費用は次の隔離試験で測ります。物理ワールドの明示的な拡張と拡張後の再利用を測り、別に固定容量のワールドで 25 区画の生成と登録を集計します。通常は生成物 1 個分を追加し、`review-cli` も指定すると密林の配置数で測ります。プロセス全体の確保カウンターを使うため、同じテスト実行ファイル内では他の試験を並行させません。

```powershell
cargo xtask test --release -p echoes-of-the-valley --features desktop,memory-profiling --lib profile_collision_loads -- --ignored --nocapture --test-threads=1
```

<a id="game-vfx"></a>

## GPU パーティクル・軌跡・デカールを試す

「残響の谷」のデスクトップ版は標準で VFX を表示します。歩くと砂埃と足跡が残り、回避中は残光が伸びます。紋章の近くで共鳴すると光が広がり、取得すると HUD にも光が走ります。同じ入力で比較するには起動時に `--no-vfx` を付けます。従来の共鳴範囲と操作案内はどちらでも表示します。

色や粒子数を調整するには準備済みの `game/vfx.json` を編集して再起動します。再配布する値は[元の定義](../vfx.json)に保存してください。定義を変更した場合は `cargo sashiko --project examples/echoes-of-the-valley cook --output $run -- --offline --ui-only` で定義、アトラスとシェーダーを更新します。アトラスは[準備ツール](../pipeline/prepare.py)が手続き的に生成します。

[検証シーン](../../../verification/scenes/renderer/src/bin/vfx.rs)は外部のゲーム素材なしで起動できます。以下は Windows での例です。出力先の `$run` は既存の作業用ディレクトリに合わせてください。

```powershell
cargo run --locked --release -p renderer-scenes --no-default-features --features vfx-scene,d3d12,memory-profiling --bin vfx -- --particles 10000 --shot "$run/vfx.png"
cargo run --locked --release -p renderer-scenes --no-default-features --features vfx-scene,d3d12,memory-profiling --bin vfx -- --screen --d3d12 --shot "$run/ui.png"
```

既定は Vulkan です。正射影の壁への投影、移動するリボン、粒子群を描きます。`--screen` は 3D シーンを用意せず、画面座標の演出だけを描きます。発生数は 1～100,000 の範囲で変更できます。計測は先頭 120 フレームを除いた 240 フレームです。メモリ量を比較するときは画像保存用の読み戻し領域を省くため `--shot` を外してください。

[ゲームに組み込む](../../../docs/design/game-engine.md#game-vfx)・[性能と検証範囲](../../../docs/verification/renderer.md#game-vfx)

<a id="gui-hud-terminal"></a>

## HUD と壁の操作端末

HUD または壁の端末で「回復」を押すと、両方の HP 表示がすぐに更新され、背景が緑から 320 ms で通常色へ戻る。

I またはパッド Y を押すと、インベントリが右から入り、もう一度押すと右へ戻る。全幅の移動は 320 ms。移動中も同じ操作で現在位置から反転できる。項目の操作は開き切ると有効になり、閉じ切ると元の画面にフォーカスが戻る。移動方向・時間・イージングはゲームサンプルが指定する。[HUD と端末の動作検証](../../../docs/verification/gameplay.md#gui-hud-terminal)

Esc またはパッド B で持ち上げ・ドラッグを取り消し、もう一度押すと元の画面とフォーカスに戻る。通常 HUD での Esc は終了。暗い空き枠にもアイテムを移せる。編集時に256文字、表示容量、フォントの制約で入力を適用できない場合、Windows のタイトルバーに理由を表示する。

| 操作 | ゲーム画面での動作 |
|---|---|
| I / パッド Y | 1万個のインベントリを開閉。ホイール、Page Up / Down、右端のスクロールバーで移動。G で 6 列と 4 列を切り替える。 |
| 矢印 / 十字キー、Enter / A | インベントリで移動し、決定で持ち上げ、もう一度決定して入れ替える。マウスでは同じ画面内でドラッグして入れ替える。 |
| S / パッド Start | 設定を開閉。上下で項目を選び、左右で壁、列数、アイテム色の強度を変更する。 |
| F2 | テキスト編集を開く。Shift＋左右で選択し、Ctrl＋A/C/X/V、改行、日本語 IME が使える。F2 または Esc で閉じる。サンプルのフォント・アトラスまたは64描画の容量を超える変更は直前の表示を保持する。 |
| F3 | HUD の移動モードを切り替える。HUD をドラッグすると描画位置と入力領域が一緒に移動する。 |

Windows で次を実行すると、左上の HUD と、室内の斜め向きの端末が同じ HP を表示する。どちらの「回復」ボタンでも HP が 1 増える。10 に達するとボタンが無効になる。Space で端末の前の壁を切り替え、R で HP を 3 に戻し、Esc で終了する。

```powershell
cargo run --release -p sashiko-ui-renderer --features vulkan,presentation --example gui-hud-terminal -- vulkan --window
```

D3D12 では機能名と引数の `vulkan` をともに `d3d12` にする。`--window` を省くと、固定座標の押下、共有 HP、両画面のラベル変化、遮蔽と満タンを実機で検査する。`--capture-dir <保存先>` を付けると初期画面、HUD 操作後、端末操作後、遮蔽時の PNG を保存する。初版の API と検証範囲は[GUI 設計](../../../docs/design/gui-framework.md)・[実機結果](../../../docs/verification/gameplay.md#gui-hud-terminal)を参照。
