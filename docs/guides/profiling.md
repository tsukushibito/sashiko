# ゲームの性能を調べる

フレームの提示間隔や CPU・GPU の処理時間を調べます。

保存済みの収録は、収録ディレクトリを `RUN` に指定して `cargo sashiko profile summary RUN` で読めます。ゲームの起動やプロジェクト指定は不要です。

描画機能を単独で測る場合は、`cargo sashiko list --verification` で[同じ動作を反復する小さなシーン](examples.md#frame-scene)を選べます。ゲームの素材は不要です。ゲーム全体の負荷や実際のプレイに依存する問題は、対象ゲームで計測します。

新しく収録する場合は、[プロジェクト一覧](projects.md)で `profile` に対応するプロジェクトを確認します。
`DIR` はプロジェクトのパス、`GAME` はそのゲーム用に準備した素材ディレクトリ、`OUT` は新しい出力先です。
`NAME` には、`list --json` が返す `project.presets` から選んだプリセット名を指定します。

```sh
cargo sashiko --project DIR profile list --json
cargo sashiko --project DIR profile doctor NAME --assets GAME
cargo sashiko --project DIR profile run NAME --assets GAME --output OUT
```

`project.modes` は対応する計測モードです。ゲームが出力した FrameReport は `cargo sashiko profile index --help` で取り込み方法を確認できます。

以下は「残響の谷」の計測例です。[素材の準備](assets.md)で得た `$game` と[新しい出力先](getting-started.md#出力を分ける)を使います。初めに通常走行のフレーム時間を測り、遅い区間に絞って CPU や GPU の内訳を調べます。

```powershell
$project = "examples/echoes-of-the-valley"
cargo sashiko --project $project profile list
cargo sashiko --project $project profile doctor valley-tour --assets $game
cargo sashiko --project $project profile run valley-tour --assets $game --output "$taskRun/frames" --api d3d12 --warmup 60 --frames 240 --json
cargo sashiko profile summary "$taskRun/frames" --json
cargo sashiko profile slow "$taskRun/frames" --top 3 --json
```

計測中は負荷の大きなビルドや別のゲームを止めます。フレーム数、ウォームアップ、API、ゲームの設定と素材の識別子を記録し、同じ条件で複数回測ります。比較時は `profile compare` の `conditions_changed` を最初に確認します。実機を共有する場合は [GPU を使う試験](../development/testing.md#shared-gpu)も確認します。

<a id="frame-profiling"></a>

## CLI でフレームの時間軸を調べる

Windows で通常権限のまま、[残響の谷の起動用データ](../../examples/echoes-of-the-valley/docs/play.md#echoes-of-the-valley)と実 GPU を使う。
デスクトップセッションでゲームが自動走行・終了する。ホストでの GUI 操作や ETW 収集は不要。
Python 3.11、Rust MSVC と、画像を作る場合は Pillow と日本語フォント（メイリオなど）を使う。
[素材の変換](assets.md#残響の谷)で `$game/package.json` を用意し、`doctor` で準備状態を確認する。
[広域森林の高速飛行](../../examples/echoes-of-the-valley/docs/rendering.md#forest-trial)には、配布データとは別に `forest-trial.sfr` が必要。下の例では、未生成なら同じゲームの素材から用意する。
[計測プリセット](../../examples/echoes-of-the-valley/profile/)が引数と追加の入力を宣言する。`profile doctor forest-flight --assets DIR` は必須ファイルが欠けている場合に失敗する。森林飛行では `inputs.input_sha256` に森林ファイルの SHA-256 が入る。比較時は素材、追加の入力、起動引数も照合する。
各計測に別の新しいディレクトリを指定し、返された JSON の `run` を解析に使う。

```powershell
$profileGame = { cargo sashiko --project examples/echoes-of-the-valley --json profile @args }
& $profileGame list
if (!(Test-Path "$game/forest-trial.sfr")) {
    cargo run --locked --release -p echoes-of-the-valley --features review-cli --bin valley-forest -- $game
    if ($LASTEXITCODE) { throw "Forest preparation failed" }
}
$env:SASHIKO_PROFILE_ASSETS = $game
& $profileGame doctor forest-flight
if ($LASTEXITCODE) { throw "Check the game and forest data" }
$opts = @("forest-flight", "--api", "d3d12")
$base = & $profileGame run @opts --mode baseline --output "$taskRun/forest-base" | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Baseline failed" }
$live = & $profileGame run @opts --output "$taskRun/forest-frames" | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Frame capture failed" }
$before = $base.run
$run = $live.run
& $profileGame compare $before $run
```

- `profile run valley-tour` は通常の谷、`valley-visibility` は同じ経路の [Visibility Buffer](../design/materials.md#visibility-buffer)、`forest-flight` は広域森林の高速飛行。`--api` は `d3d12` または `vulkan`。既定は 1920×1080、等倍 TAA、VSync 有効、無音、1 枚につき 1 tick。新規のプレイヤー保存先を使う。
- `--present-mode fifo|immediate|mailbox` で提示モードを指定する。既定は `fifo`。`--no-vsync` は `--present-mode immediate` の短縮指定で、両方は指定できない。`mailbox` は対応する Vulkan 環境だけで選べる。
- `--max-fps N` で更新の開始頻度に上限を設ける。N は 1～65535 の整数で、計測時に省略すると上限なし。例えば `--api vulkan --present-mode immediate --max-fps 75`。再試行の間隔には影響しない。意図した待ちから次のイベント処理までを `frame_pacing` として集計する。待ちには早い起床までの複数の区間が含まれることがある。
- `profile index` でもモードと上限を指定できる。`summary` と `compare` では `present_mode` と `max_fps` を確認する。同期の有無だけでは `fifo` と `mailbox` を識別できない。[ホストからの設定方法](../design/game-engine.md#frame-pacing)も参照。
- Forward+ の[二段階 Hi-Z 判定](../design/rendergraph.md#two-pass-occlusion)だけを止めるには、通常の谷では `valley-no-occlusion`、森林では `forest-no-occlusion` を使う。比較結果ではプリセットと起動引数の差を確認する。深度プリパスはどちらでも有効。GPU 時間には `occlusion_*` と `scene_depth_recovered` の費用も含める。
- `--cpu system`（既定）、`--cpu high-qos`、`--cpu cpu-sets` は[ゲームの主スレッド設定](../design/game-engine.md#frame-thread)。ゲームの `--tour --frame-thread 値` へ渡す。`--cpu performance-cores` はプロセス全体を高速コアに固定して HighQoS を指定する比較実験。ゲーム内の CPU Sets とは範囲が違う。
- 谷の描画準備は `--render-threads auto` または主スレッドを含む正の整数で比較できる。`render_threads` に要求値と適用したチームの上限人数を保存し、指定時にゲームからの報告がなければ収録を失敗にする。自動設定では入力が 4,096 個未満のビューを主スレッドで判定する。`scene_objects` と `jobs.published_total` の増分で実行状況を確認できる。`render_preparation_ms` は warmup 後、同じフレームの `scene`、`graph_build`、`compile` がそろった分だけを合計してから集計する。主スレッドの合流待ちを含み、内部のジョブ時間は重ねて足さない。`cpu_time_ms_per_frame.process` はプロセス全体で消費した CPU 時間である。
- `--frames 960 --warmup 120` なら 1 始まりの 121～960 枚を集計する。`--repeat 3` は個別の出力先を `runs` に返す。`--output` は新規ディレクトリを指定する。`--exe` を省くとモードに応じて release ビルドを作成する。指定した EXE は SHA-256 を記録するが、収録時の Git リビジョンだけではビルド元を保証できない。
- `baseline` は `capture` で提示間隔と CPU 使用時間だけを採る比較用。既定の `frame` は `capture,frame-profiling`、Tracy 収録は `capture,frame-profiling,tracy` を使う。Windows のゲーム起動と収録は CLI が明示的に選択する。`--memory` は割り当てを調べる別収録に使い、正の warmup を指定する。定常区間は manifest の `memory_snapshot` で確認できる。`--stall-at 65` は 65 枚目の更新に 40 ms の試験遅延を入れるテスト専用。
- `manifest.json` に起動コマンド、入力ハッシュ、アダプター、CPU 設定、時計の対応点を残す。`frames.ndjson` はヘッダーと提示成功ごとの原記録、`frames.sqlite` はフレーム検索用。`summary.json` は全区間の統計。比較前に `conditions_changed` を確認する。収録と画像生成は別プロセスで、同じ収録を繰り返し調べられる。

### 遅いフレームを調べて会話用の図にする

`$run` は返された `run` のパス。画像は既定で同じディレクトリに 1920×1080 の PNG として保存し、JSON に絶対パスを返す。
`timeline` は番号を省略すると集計区間で最も遅いフレームを選ぶ。

```powershell
& $profileGame summary $run --full
& $profileGame slow $run --top 5
& $profileGame frame $run 405 --around 1
& $profileGame timeline $run --frame 405 --around 2
& $profileGame overview $run
& $profileGame breakdown $run
& $profileGame compare $before $run --output "$run/compare.png"
```

提示間隔はアプリの提示成功間の時間。ディスプレイの走査完了時刻は含まない。
`over_budget` は 1/60 秒を厳密に超えた枚数。VSync の微小な揺れでも増えるため p95・p99・25 ms 超の枚数も見る。
`cpu_time_ms_per_frame` は計測区間の両端で得た Windows のカーネル時間とユーザー時間の差を枚数で割った値。スケジューラの計数粒度があるので長い区間を複数回比較する。
`thread` はウィンドウを動かすスレッド、`process` は他スレッドも含む。
`frame_thread` の `requested` と `applied`、`fallback`（見送った理由）、`cores`（CPU Sets の選択内容）を確認する。
manifest 直下の `applied` は起動元が変更したプロセスの設定。新規収録はゲームからの設定報告が必要で、未対応の `--exe` はエラーになる。
`processor_samples` は更新開始と提示成功直後の論理 CPU ごとの回数、`window_focus` は更新時のフォーカス有無の枚数。
各フレームでは `cpu.update`、`cpu.presented`（グループ番号 × 64 ＋ グループ内番号）、`window.focused`（0 または 1）を見る。
両端の番号が同じでも途中の移動や中断は分からない。番号から性能クラスや周波数を決めつけない。
`cpu_ms` は待ちや中断を含む経過時間。親子を足さない。内訳は各区間が現れたフレームを母数にする。
再試行の薄い帯は最初から最後までの範囲で、区間の合計と回数は `frame --full` で確認する。
`unclassified_ms` は入力・更新・描画と提示・実行権譲渡で説明できなかった提示間隔。
`*_total` のジョブ値は累積値。隣り合う記録の差を見る。

D3D12 はキューの `GetClockCalibration`、Vulkan は利用できる KHR または EXT calibrated timestamps の DEVICE と QPC を使う。
開始、約 60 枚ごと、最終回収後に対応点を取る。GPU 開始 tick を挟む 2 点で補間し、カウンター幅の半周以上、時刻のずれと誤差見積もりの和が 250 µs 超、または対応点不足なら同期を見送る。
D3D12 では API 呼び出し時間を誤差の目安に使う。これは絶対精度の保証ではない。
`aligned` は同期できた描画グラフの数。図の範囲内で描画・提示のどれかを同期できない場合は GPU 時刻を配置せず、所要時間を示す。
GPU 描画は描画グラフのコマンド区間。提示用の GPU 処理を分離し、未計測の処理もあり得る空白をそのまま残す。
時間軸の重なりだけで待ちの原因やハードウェア全体の稼働率を決めない。

<a id="material-diagnostics"></a>

### 不透明描画の材質と受光を切り分ける

Vulkan と D3D12 の Forward+ で、同じ材質グラフから処理を一部省いた比較版を作れます。
通常の `scene_opaque` と比較し、どの処理を詳しく調べるか判断します。
不透明・マスク材質の共通 PBR フラグメントが対象です。半透明、深度、影生成、モーション、画質検査用のプログラム、
Visibility Buffer の計算シェーダーと専用の草の描画は変更しません。

| 指定 | 比較版で変わる処理 |
|---|---|
| `flat` | 材質を一定色・粗さ 0.65 の誘電体に置換し、照明を計算 |
| `no-cover` | 地表被覆レイヤーを省き、下地を使用 |
| `no-normal` | 材質の法線マップと地表被覆の凹凸による法線の変化を省略 |
| `unlit` | 材質を評価し、照明の代わりに色・遮蔽・発光・法線・粗さ・反射率を合成 |
| `no-ddgi` | 受光時の DDGI の拡散光と方向性反射の参照を省略。プローブ更新は継続 |
| `no-directional` | DDGI の方向性反射を省き、拡散光からの近似を使用 |
| `no-shadow` | 太陽の影の参照を省略。影の生成は継続 |
| `minimal` | 一定色を出力。被覆判定と付随する出力形式は維持 |

#### Terrain Lab での例

[立体草の作例](terrain-runtime.md#ノシバとチガヤを配置する)から作業用に用意した素材を使います。
`$assets` は計測専用にコピーした `$meadow/.sashiko/assets` です。通常の素材や出荷パッケージは上書きしません。
[固定 SDK](../development/shaders.md#sample-cook) と [共有 GPU の排他](../development/testing.md#shared-gpu)を使います。

```powershell
$mode = "no-cover"
foreach ($api in "vulkan", "d3d12") {
    cargo run --locked -p sashiko-asset-cook -- shader material --profile verification/scenes/terrain/materials.json --backend $api --diagnostic $mode --output "$assets/shaders/diagnostics/$mode"
}
cargo build --locked --release -p terrain-lab --features material-diagnostics,memory-profiling
$options = @("--source","$meadow/terrain.json","--assets",$assets,"--scene","terrain-rain-gi","--without-grass","--terrain-only","--grass-route","--width","1920","--mute","--no-vsync","--frames","541","--profile-warmup","60","--memory-start","60","--frame-thread","high-qos")
try {
    $env:SASHIKO_MATERIAL_DIAGNOSTIC = $null
    & target/release/terrain-lab.exe @options --frame-profile "$taskRun/base.json" --cpu-times "$taskRun/base-cpu.json"
    $env:SASHIKO_MATERIAL_DIAGNOSTIC = $mode
    & target/release/terrain-lab.exe @options --frame-profile "$taskRun/$mode.json" --cpu-times "$taskRun/$mode-cpu.json"
} finally {
    $env:SASHIKO_MATERIAL_DIAGNOSTIC = $null
}
```

Vulkan では両方に `--vulkan` を追加し、出力先を変えます。初めの 60 枚を除き、同じ視点で描画数と深度パスを照合します。
診断名と API は保存先に残してください。比較で変わるのはコンパイラーの最適化や後続の画素の内容も含みます。
差は処理を省いた場合の実測値であり、個別の命令の所要時間として足し合わせることはできません。

地表被覆の GPU 合成を使う場合は [Terrain Lab の VT 比較](../../verification/scenes/terrain/README.md#ground-pages)を使います。
ページ生成と転送の GPU 時間は表示用の Graph と別に記録されます。
最後の投入まで回収し、フレームごとに表示処理も含めて合計してから分位点を求めてください。
被覆を省く `no-cover` の対照群では `--ground-vt` を外し、参照されないページの生成を避けます。

地表のシェーダーを変更したときは [作例の承認一覧](../../crates/sashiko/src/landscape/render/diagnostics.sha256) の
全行を次のように再検査できます。差が出た行は内容を審査してから更新します。

```powershell
cargo build --locked -p sashiko-asset-cook
foreach ($line in Get-Content crates/sashiko/src/landscape/render/diagnostics.sha256) {
    $mode, $api, $expected = $line.Split(' ')
    $dir = "$taskRun/check/$mode"
    & target/debug/sashiko-asset-cook.exe shader material --profile verification/scenes/terrain/materials.json --backend $api --diagnostic $mode --output $dir
    if ($LASTEXITCODE) { throw "$mode $api" }
    if ((Get-FileHash "$dir/materials-$api.review").Hash -ne $expected) { Write-Warning "$mode $api" }
}
```

#### ゲームへの組み込み

1. ゲーム用の `shader material` と同じプロファイル、必要なら `--material` や `--scene` を使い、比較ごとに別のディレクトリへ生成します。
2. [通常と同じ審査](../development/shaders.md#material-cook)を行い、各 `materials-<api>.review` の SHA-256 を
   `no-cover vulkan <sha256>` のように比較名、API、ハッシュの順で 1 行ずつアプリに組み込みます。
   [Terrain Lab の承認一覧](../../crates/sashiko/src/landscape/render/diagnostics.sha256)はこの作例専用です。
   省略対象を使わない材質では通常版と同じコードになることがあります。通常版の一覧との差分を確認してください。
3. `sashiko-renderer-pbr/frame-profiling` を有効にした計測ビルドで、起動時に
   `PbrShaderAssets::from_reviewed_diagnostic(format, shader_root, mode, pins)` を使います。
   `pins` は審査したファイルを `include_str!` で渡し、実行時の素材から取得しません。
   通常は従来の `from_reviewed_directory` を使います。環境変数による選択は作例の実装です。
   比較版は `shader_root/diagnostics/<比較名>` にだけ配置して、出荷用の素材からは除きます。

<a id="vulkan-pass-split"></a>

### Vulkan のパス内の追加計測

Terrain Lab とフレーム検証シーンで、通常の `--vulkan --frames N --frame-profile FILE --cpu-times CPU_FILE`
に `--vulkan-split-pass scene_opaque` を加える。時間方向の合成なら `--vulkan-split-pass "Temporal resolve"` を使う。
アプリからは `FrameProfiler::start_with_split(&mut renderer, frames, Some("scene_opaque"))` で指定できる。
各 Graph で指定名に完全一致した最初の実行パスを測る。フレームごとの JSON 行の
`submissions[]` に追加される `pass_split` を読む。対象が実行されなかったときや通常収録ではこの項目はない。

- `index` は同じ投入の `passes` を引く 0 始まりの番号。名前は `passes[index][0]` で確認する。
- `before_commands.ns` は前の境界から先頭バリア直後まで、`commands.ns` はそこから操作の終了境界まで。
  両者は丸め誤差を除いて `passes[index][1].ns` に含まれる。合計時間に加算しない。
  `missing` は未測定として扱う。

境界は GPU 上のタイムスタンプで、処理の重なりや後続ステージでの待ちもある。
バリアの費用やシェーダ単体の実行時間を直接示す値ではない。追加点も実行順に影響し得るため、
同じ入力の通常収録と比較する。[Terrain Lab の測定例](../verification/world.md#vulkan-pass-split)

### Tracy と共通 API

`& $profileGame setup` は[固定版 Tracy](../development/diagnostics.md#tracy-profiling)の ZIP とバイナリを検証してメインチェックアウトの `.tools` に配置する。
通常と同じ起動手順に `--mode tracy --frames 240 --warmup 60` を付ける。localhost の 8086 番と既存の非管理者用制御処理を使い、個別の収録 ID とフレーム数を照合する。
記録量と解析負荷が大きいので短い再現区間から始める。`native/` にトレース、CSV エクスポートと解析用 DB が残る。
`zones RUN N` は主スレッドの自己時間順。`--thread all` またはスレッド ID でフレーム区間内に完結した呼び出しを調べる。
`callers RUN valley.draw` は全収録の呼び出し関係を返す。Tracy はフレーム番号で対応付ける。未計装コード、待ちや中断も自己時間に含み得る。

Sashiko の Windows アプリで `presentation` と描画 API を選んだ上で `frame-profiling` を追加し、描画・提示が空で他のパス収集器のない境界で
`sashiko::profiling::FrameProfiler::start(&mut renderer, frames)` を呼ぶ。
`WindowHost` の更新・描画・提示に、任意の `zone("name")` と `count("name", value)` を追加できる。
同じウィンドウスレッドで各描画試行の直後に `poll(&mut renderer, presented)` を呼び、返った GPU 区間を動的解像度にも渡す。
受理した描画の ID、グラフ ID と提示の対応を保存し、再試行中も維持する。フレームごとの完了待ちは加えない。
最後に `finish(&mut renderer)?.write(path)?` で回収して書き出す。自作ゲームの出力も `cargo sashiko profile index frames.ndjson --api d3d12 --label MyGame --warmup 120 --output $newDir` で取り込み、同じ検索・画像化コマンドを使える。`--gpu-passes` による直列計測とは併用しない。
1 スレッド 1 ウィンドウ、最大 36,000 枚、各フレーム 32 区間名・40 カウンター名、全体で予定枚数に加え 32 件の再描画、1 グラフの基本枠は 128 パス・名前合計 4,096 バイト。`WindowRenderer::create_pass_profiler` は Visibility Buffer の場合に画素分類と材質グループの上限に応じた計測枠を追加する。枠は測定開始時に全フレーム分を用意する。超過や対応漏れはエラーになる。
[実機での確認範囲](../verification/runtime.md#frame-profiling)も参照。
