# 変更に応じた検証

<a id="verification-scope"></a>

## 変更に応じて検証を選ぶ

変更した振る舞いと影響を受ける利用側から、必要な確認を選びます。
複数のクレートを使う受入試験と独立した参照計算は [verification/](../../verification/README.md) にまとめています。
エンジンの変更は、対象の挙動を再現できる小さな試験から選びます。描画の時系列が必要なら [機能別のシーン](../guides/examples.md#frame-scene)を一つ選んで起動できます。ゲーム固有の素材、操作や組み合わせに依存する場合は、そのゲームで確認します。
同じ入力・構成を [CI](ci.md#ci-coverage) が検査する場合は、ローカルでは変更箇所の再現と CI が扱わない条件に集中できます。
各機能の受入条件は維持します。特に、CPU 試験やソフトウェア描画の成功だけでは実機の受入を判定できません。

| 変更対象 | 重点を置く確認 |
|---|---|
| コンテンツや見た目 | [対象箇所の変更前後を比較する](#image-regression)。 |
| 文書・操作例 | 変更したリンクの到達先、例と実際の操作の一致。章の移動や図の変更には [HTML の生成と検査](html-docs.md)を使います。`AGENTS.md` など文書外へのリンクは GitHub の URL に変換されるため、該当の見出しも直接確かめます。 |
| Rust の実装 | [対象パッケージのテストと Clippy](repository.md#rust-checks)。公開 API や feature の変更では、[依存する側](repository.md#crate-boundaries)の利用例・統合テストと該当構成も確認します。 |
| Graph・同期・資源寿命 | [容量・保証再利用・出力 API](#graph-review-gates)の該当条件と、影響を受ける [Vulkan](gpu-tests.md#vulkan-tests)・[D3D12](gpu-tests.md#d3d12-tests)・[WebGPU](#webgpu-tests) の実機試験。 |
| 製品版と開発用の検証経路 | [検証方針の受入条件](validation-policy.md#verification)に沿って[有効・無効の構成](#validation-settings)を最適化時も確認します。GPU 実行に影響する場合は、厳格な検証と製品経路の内容照合を実機で分けて行います。 |
| 性能・メモリ | 変更前後で入力、機材、構成、計測区間をそろえます。[通常フレームのメモリ計測](performance.md#frame-memory)では CPU ヒープとネイティブ資源を別々に確認します。 |
| CI ワークフローや実行スクリプト | [検証範囲と所要時間の比較](ci.md#ci-performance)。 |

<a id="shared-gpu"></a>

## 共有 GPU を使う試験

ほかの計測と重なるとフレーム時間やメモリ使用量が変わります。メインチェックアウトと各 worktree で実機を共有するときは、[課題の出力先](workflow.md#task-outputs)を設定してから次のように実行します。例では[カメラカットの準備](../guides/examples.md#frame-scene)で得た `$assets` を使います。

```powershell
$id = Split-Path -Leaf $taskRun
& ./xtask/verify/exclusive_work.ps1 -Issue $id -Work {
    cargo sashiko --project verification/scenes/frame qa run cut --assets $assets --output "$taskRun/cut" --json
}
```

`qa open` を使う場合は `qa close` までを一つの `-Work` に含めます。性能比較では同じ入力での両方の収録をまとめます。他の作業者がロックを持っている間は終了を待ちます。収録済みのデータの解析は別に実行できます。

<a id="testing-policy"></a>

## テストの置き方と選び方

- 単体テストは実装ファイル末尾の `#[cfg(test)] mod tests` に置く。読みやすくなる場合にテストや共有ヘルパーを切り出す。モジュールごとに対応するテストディレクトリを作る必要はない。
- 公開 API を使う統合テストは各クレートの `tests/` に置く。テストのためだけに内部 API を公開しない。
- 振る舞い、契約、不具合の再発を対象にする。件数・行数・カバレッジの一律の目標は置かず、実装の形や依存ライブラリ単体をなぞるテストは避ける。
- 同期、寿命、破棄、失敗からの回復を優先する。まれな異常系は起こり方と影響、準備や保守の費用から判断する。フェイクやモックは必要な外部境界に絞り、Vulkan API 全体の模倣に広げない。
- [実 Vulkan 試験](gpu-tests.md#vulkan-tests)は CPU 試験と分ける。[検証メッセージの判定](#validation-messages)はリソースの破棄後まで含める。

<a id="image-regression"></a>

## 見た目を変更するときの検証方針

**マテリアルの見た目**は、変更箇所が分かる小さな専用シーンを使い、カメラ、照明、解像度を固定して
変更前後の静止画を比較する。例えば UV 勾配なら、斜めに見た細かい模様、切り抜きの輪郭と影を確認する。
必要に応じて[深度や色の画素値](../../crates/sashiko-renderer-pbr/tests/material_graph.rs)も照合する。
材質の試験にサンプルゲームは使わない。動きや速度が検証対象なら、専用シーンで該当する試験を選ぶ。

### 時間方向の変化を調べる場合

変更のたびに確認するのは、**意図した変化が対象箇所に現れ、周囲や時間方向に意図しない破綻が生じていないか**である。比較の基準には同じ課題で撮った変更直前の記録を使う。ゲーム全体の見栄えに固定の合格点を設けたり、古い画像との完全一致を求めたりしない。

1. **変更前**に、変えるもの、維持するもの、影響しそうな境界を決める。対象がよく見える視点、移動、時刻を選び、[描画品質の検査](../guides/visual-qa.md)で必要な区間を記録する。コミット、素材の生成条件、API、描画設定、解像度、入力とカメラ、フレーム番号を残す。元データを上書きする前に、変更前の入力を再生成できるようにする。
2. **変更後**に同じ条件で操作列を再生する。フレーム、カメラ、ゲーム時刻、履歴の有無を照合し、意図して変えた条件を明記する。画像の差を手がかりに、対象とその周囲を前後のフレームまで調べる。比較条件が合わない箇所は未確認として残す。
3. **判定**では、非有限の画素値や履歴の不整合など、技術的な違反を修正対象とする。真っ黒な画面、物体の消失、ちらつき、残像、影のずれなどは、意図した演出や遮蔽も考慮して該当箇所を確認する。エージェントは根拠の数値、位置、再現条件と未確認の範囲を報告し、色調・密度・演出の良し悪しは制作者が判断する。

例えば木を増やす場合、追加した木やその影が差分に現れるのは想定内である。移動中に隣の木まで消える、幹が画面外に出た後も残像が続くといった変化は、配置 ID、LOD、影の可視率、TAA の重みを使って調べる。

### 検証範囲と保存量

- 普段の下見は 1 API・低解像度で、同じ移動から複数の観点を調べる。目安は 1 分程度。全フレームの指標と小さな画像を残し、詳細が必要な区間だけ 1080p などの対象解像度で撮り直す。解像度が変わると LOD や輪郭が変わり得るため、変更前後の比較は同じ解像度で行う。
- 対象が分かっていれば直接その箇所を調べる。固定経路の巡回、両 API の全区間収録、レンダラー全般の回帰試験を一律に行わない。追加の検査は発生箇所と原因の仮説から選ぶ。
- 検査自体や描画基盤を変えるときは、画素からの ID 取得、カット時の履歴破棄など、変更した契約の個別試験を選ぶ。GPU 実行・同期・資源寿命に影響する変更は[適用範囲の実機受入](validation-policy.md#verification)を行う。
- 大きな読み戻しは[課題の作業領域](workflow.md#task-outputs)内に限り、最後の照合が済んだ時点で回収する。結論、代表値、再現手順は[検証記録](workflow.md#verification-retention)に残す。

<a id="png-diff"></a>

### 許容差を指定した PNG の照合

現在のゲームの操作と再現には[入力インスペクタ](inspector.md#input-inspector)、性能調査には[フレーム計測](../guides/profiling.md#frame-profiling)を使う。
同じ条件で撮影した PNGを比較するときは、次のように新しい出力先を指定する。

```powershell
cargo sashiko qa diff before.png after.png "$taskRun/comparison"
```

既定はアルファを含む RGBA の完全一致。許容差が必要なら `--channel-tolerance`（8 bit の値）と
`--changed-fraction`（全画素に対する割合）を指定する。許容範囲を超えると終了コード 1 を返す。
`comparison.json` と失敗した画像、8 倍に強調した差分を確認する。

<a id="save-web"></a>

## セーブの置き換えを検証する

[セーブと設定](../design/game-engine.md#save)は次のコマンドで検証する。
[検証ページ](../../verification/hosts/save-web/index.html)には Rust の `wasm32-unknown-unknown` ターゲット、
`Cargo.lock` と同じ版の wasm-bindgen CLI、Python の Playwright、インストール済みの Chrome と Edge が必要。
[検証スクリプト](../../verification/hosts/save-web/verify.py)が一時ディレクトリからページを配信し、ブラウザーごとに新しいプロファイルで起動する。

```sh
cargo xtask test -p sashiko --no-default-features save::
python verification/hosts/save-web/verify.py
```

<a id="cpu-jobs"></a>

## CPU ジョブを検証する

`sashiko::EngineConfig` の `jobs.parallelism` ではホストを含む参加人数を指定する。ホスト側で `JobSystem` を一度作成し、共有チームをアニメーションや[物理ワールド](../design/physics.md#execution)に渡す。例えば 8 なら補助ワーカーは 7 人、1 なら呼び出し元だけで動く。物理側が追加の専用プールを起動することはない。

```json
{ "jobs": { "parallelism": 8 } }
```

Windows の主スレッドに設定する [`windows.frame_thread`](../design/game-engine.md#frame-thread) は、この参加人数と独立している。
[共通ジョブの契約](../design/game-engine.md#共通-cpu-ジョブ)と[物理の再生・ヒープ検査](../design/physics.md#acceptance)も参照する。

ネイティブのスコープ契約と定常時ヒープ、軽い加算の起床コスト、PoseBatch の連続実行・16 ms 休止後の p50 / p95 を確認する。PoseBatch は 16 / 64 関節、8 / 256 姿勢で最大並列度 1・2・4・8 を比較する。先頭 1/4 のみブレンドする条件も測る。カウンタ計測は別に実行する。

CPU と Web のサンプルは `sashiko-heap` の `CountingAllocator` をグローバルアロケータに設定し、ジョブが合流した境界で `HeapSnapshot` の差分を取る。GPU の作成・破棄と VMA のホスト割り当ても測る描画ホストは `memory-profiling` と `sashiko_renderer_pbr::core::measurement::Snapshot` を使う。外部の描画ホストでスケジューラを計測するには、依存する `sashiko-renderer-pbr` の `scheduler-metrics` feature を有効にすると `JobSystem::scheduler_counts` が使える。

```sh
cargo xtask test --release -p sashiko-jobs -p sashiko-animation
cargo run --locked --release -p sashiko-jobs --example frame_jobs
cargo run --locked --release -p sashiko-animation --example pose_jobs
cargo run --locked --release -p sashiko-animation --example pose_jobs -- --idle
cargo run --locked --release -p sashiko-animation --features scheduler-metrics --example pose_jobs
```

実験用 Rayon と既定ワーカーの契約を同じテストで比較する。フレーム計測の `--rayon` はホスト生成時にだけ作用する。成立した仕事の件数や CPU 時間はスケジューラ固有のカウンタから推定せず、同じ入力の結果とホストの経過時間を使う。

```sh
cargo xtask test --release -p sashiko-jobs -p sashiko-animation --features sashiko-animation/experimental-rayon
cargo run --locked --release -p sashiko-jobs --features experimental-rayon --example frame_jobs -- --rayon
cargo run --locked --release -p sashiko-animation --features experimental-rayon --example pose_jobs -- --rayon --idle
```

型消去した借用クロージャの受け渡しと panic 時の合流は `cargo +nightly-2026-11-15 miri test --locked --target x86_64-unknown-linux-gnu -p sashiko-jobs` で検証できる（同 nightly の miri と rust-src が必要）。

ゲームと物理が同じジョブシステムを使う場合は、状態ハッシュ、姿勢評価との重なり、ヒープ操作を別々に調べます。計測区間と出力の読み方は[物理の検証](../verification/physics.md#physics-jobs)を参照してください。

```sh
cargo run --locked --release -p sashiko-worker-budget --example rigid_bodies --features physics-heap -- 256 4 10 locked
cargo run --locked --release -p sashiko-worker-budget --example physics_overlap -- 4096 8 2048 crowd 10
```

ブラウザの検証ホストは同じ Rust 処理を二通りの Wasm にビルドする。共有メモリ版だけに固定 nightly と atomics 用の標準ライブラリを使う。リポジトリのルートで次を実行する。`wasm-bindgen-cli` は Cargo.lock の版に合わせる。

```sh
rustup target add wasm32-unknown-unknown
rustup toolchain install nightly-2026-11-15 --profile minimal --component rust-src --target wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.130
cargo sashiko --project verification/hosts/jobs-web package --output "$taskRun/jobs-web"
python -m pip install playwright==1.65.0
python -m playwright install chromium --no-shell
python -B verification/hosts/jobs-web/verify.py "$taskRun/jobs-web"
python -B verification/hosts/jobs-web/serve.py "$taskRun/jobs-web"
```

ブラウザで Rayon も検証するときは `package` の末尾に `-- --experimental-rayon` を、`verify.py` に `--experimental-rayon` を追加する。逐次版・既定の共有メモリ版に加え、検証用 Wasm で両バックエンドを明示的に選択し、姿勢行列、Worker 数、部分起動失敗、終了・再生成を検査する。

ローカル配信時は表示された URL を開き、Start host、Run batch を順に押す。ページの入力欄は計算中も編集できる。Stop host で親 Worker とその子 Worker を終了する。配信先では HTTPS（開発時は localhost）を使い、文書と Worker スクリプトに `Cross-Origin-Opener-Policy: same-origin` と `Cross-Origin-Embedder-Policy: require-corp` を付け、サンプル資産を同一オリジンで配信する。分離ヘッダーを付けない配信では逐次版を選ぶ。「Require parallel execution」を指定すると要件不足を初期化エラーとして表示する。

<a id="graph-review-gates"></a>

## Graphの容量・保証再利用・出力APIを変更したときの確認

Graphの上限は[容量の数え方](../design/rendergraph.md#capacity-planning)と公開Rustdocを確認する。
`GraphError::capacity()`で不足領域を識別し、予約量の変更はconsumerが返った明示境界で行う。
runtime側の`index_prefixes_per_resource`は、同じbuffer内容について利用する異なるindex-count数の上限である。
一般のprefix drawを使うときは必要数を予約する。管理下geometryの全countだけを描く経路やindexを使わない経路では0にできる。

pass内overlap/read圧縮を変更する場合は、`graph::accesses::tests`の生成したpairwise参照との一致、
writer数4/5の境界、元の宣言順の競合pair、全access容量、read属性/rangeの昇格とpass間resetを確認する。
その後も以下のnative受入と通常frameメモリ窓を実行する。
局所probeと通常release全Bistroは測定範囲を分け、前後で同じprofile・画質・計測境界・CPU条件を使う。
[現在のGraph構築比較](../verification/rendergraph.md#rendergraph-hotspot-optimization)はsource/EXE/PDBのidentity、
全独立process、個別sampleのp95、一般入力の交換条件、未実行範囲を記録している。

`FrameGraph`は確定済み出力を持つ。標準snapshotの拡張と出力選択は`sashiko_renderer_pbr::techniques::unlit::snapshot::build_graph`のcallback内で行い、
`output()`／`readback()`のhandleを保存してから`compile()`へ渡す。任意の構築を続ける場合は
`connect_graph`と通常のGraphを使い、確定済みの出力・所有情報を個別に変更しない。

CPUで追加検証の有無を確認した後、nativeに影響する修正は両構成でGPU試験を明示実行する。
以下のlib試験は省略時に成功扱いにせず、ログで各filterの試験数が1件であることも確認する。
Vulkan Core/SyncValとD3D12 Debug Layer/GBVの準備が必要で、通常ホストでGPU試験を逐次実行する。

```powershell
foreach ($features in @('vulkan,d3d12,memory-profiling', 'vulkan,d3d12,memory-profiling,development-validation,graph-diagnostics')) {
    cargo xtask test --workspace --release --no-default-features --features $features
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    foreach ($test in @('vulkan_owned_raster_descriptor_capacity_recovery', 'd3d12_raster_srv_reuse_preserves_views_cancel_and_pending_ownership', 'd3d12_index_provenance_capacity_rejects_and_recovers')) {
        cargo xtask test -p sashiko-renderer-core --release --lib --no-default-features --features $features $test -- --ignored --nocapture --test-threads=1
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
}
```

これらは共有descriptorの容量／取消／再利用、attachmentだけのRTV/DSV、一般prefixの容量拒否と
管理下meshへの回復を確認する。描画内容・寿命の全体には既存の[owned Raster受入](gpu-tests.md#owned-raster-acceptance)、
通常frameの確保／再確保／解放には[フレームメモリ試験](performance.md#frame-memory)を併用する。
build/cookを終えてからGPU受入を実行し、ログ・binary hash・source commit・featureと未実行範囲を保存する。
構造上の走査回数削減やCPU小負荷の比較を、通常Bistroの速度改善やGPU/FPSの結果へ読み替えない。

## フレーム管理

[標準のブラウザーホスト](../design/game-engine.md#browser-host)のイベント順は
`node --test crates/sashiko/web/browser-host.test.mjs` で検査する。
[描画の予約と回収](../design/renderer-pipelines.md#frames-in-flight)の単体試験は
`cargo xtask test -p sashiko-renderer --test frames` で実行する。
Windows で次の実機試験を行うと、ほかの提出と完了結果を取り違えないこと、
再利用中の Rust ヒープ操作がないことを両 API で確認できる。

```powershell
cargo xtask test --release -p sashiko-renderer --no-default-features --features vulkan,d3d12,memory-profiling --test frames -- --ignored --test-threads=1
```

<a id="webgpu-tests"></a>

## WebGPU のブラウザ実機試験

WebGPU を有効にした Chromium と対応する ChromeDriver を用意し、
`chromedriver` と Cargo.lock の `wasm-bindgen` に一致するバージョンの
`wasm-bindgen-test-runner` を PATH に追加する。次の試験はブラウザのデバイスを
使い、公開 Runtime の完了通知、リソースの世代、読み戻し、深度付きのテクスチャ描画を検査する。

```powershell
rustup target add wasm32-unknown-unknown
$env:CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER = "wasm-bindgen-test-runner"
cargo xtask test --release --target wasm32-unknown-unknown -p sashiko-renderer-core --features webgpu --test webgpu_runtime -- --include-ignored
```

WebDriver を使わずにインストール済みのブラウザで実行するには、同じコマンドに
`$env:NO_HEADLESS = "1"` を設定し、端末に表示された localhost の URL を開く。
Python の Playwright があれば、`cargo xtask verify webgpu --channel chrome`
でビルドから実機テストの判定まで自動化できる。Edge は `--channel msedge` を指定する。
水彩は [Watercolor Lab の手順](../guides/watercolor.md#watercolor-webgpu)で
実機の Canvas、自動更新と外部駆動、固定時刻の画像、表示変換前の画素、PBR との切り替えを確認する。
Windows の CI は Playwright に固定した Chromium を使い、`--channel chromium --software --development-validation` で同じテストを実行する。GPU を持たないランナーでは ANGLE の画面合成に WARP、WebGPU の描画に SwiftShader を使う。

<a id="as-test"></a>

### AS 管理とベイクの実機検証

ハードウェアの Ray Query と DXR に対応する Windows 環境で実行する。AS は開発検証ありと、定常区間のメモリ計測用に検証を外した構成の両方を確認する。単一 API の場合は対応する feature を選ぶ。

`acceleration` は通常の構築・圧縮・Refit、管理下の DDGI、4,096 配置の 3 シナリオを各 API で実行する。DDGI では TLAS 2 枠でのキャンセル後の再試行、更新を休んだ材質表、照明だけ見送ったときの履歴、追従格子の更新順、変形 2 件を 1 件ずつ構築したときの命中距離と法線を確認する。大規模配置の `record` は配置 1 件の変更から AS 記録まで、`frame` はレイ 1 本、読み戻し、完了待ちまで含む。`--nocapture` で各 12 回の暖機後の 64 回を表示する。

```powershell
cargo xtask test --release -p sashiko-renderer-pbr --features vulkan,d3d12,memory-profiling,development-validation --test acceleration -- --ignored --test-threads=1
cargo xtask test --release -p sashiko-renderer-pbr --features vulkan,d3d12,memory-profiling --test acceleration -- --ignored --test-threads=1 --nocapture
cargo xtask test --release -p sashiko-asset-cook --features bake-vulkan,sashiko-lighting/development-validation --test scene_lighting -- --include-ignored --test-threads=1
```

AS の時間を詳しく比較する場合は開発検証を外し、同じリリースビルドで次を実行する。

```powershell
$env:SASHIKO_AS_BENCH = '1'
try {
    cargo xtask test --release -p sashiko-renderer-pbr --features vulkan,d3d12,memory-profiling --test acceleration -- --ignored --test-threads=1 --nocapture --skip 'managed::'
} finally {
    Remove-Item Env:SASHIKO_AS_BENCH
}
```

各シナリオで計測用クエリを無効にした `plain` と有効にした `profile` を順に実行する。各 128 回の暖機後、512 回の p50・p95・p99 を µs で表示する。
`record` は配置やポーズの変更から AS 記録まで、`compile` は Graph コンパイル、`submit_accept` は投入と AS の受理、`wait_retire` は Runtime の完了待ちと回収を含む。
`profile` の `gpu` は同一キューの Graph 全体で、スキニングや転送、レイの追跡も含む。GPU と CPU の区間は重なる。分位点同士は加算しない。起動順を入れ替え、試行ごとの変動とタイムスタンプ無効時の `frame` を比較する。
Windows の D3D12 待機の回帰は `cargo xtask test --release -p sashiko-renderer-core --features d3d12,development-validation --lib d3d12_timed_out_event -- --ignored --test-threads=1` で実行できる。

<a id="ddgi-portable"></a>

### DDGI を Vulkan・D3D12・WebGPU で比較する

通常のビルドでは Git に登録したシェーダーを使う。再生成には Windows x64 の Vulkan SDK 1.4.341.1 の glslangValidator、spirv-val、SPIRV-Cross、DXC と共通の Rust 製 WGSL 変換器 を使う。`cargo xtask shaders ddgi` で共通 GLSL から再生成し、ハッシュを照合する。入力と出力をレビューして更新する場合に限り `--update-manifest` を指定し、`python -B xtask/shaders/verify_pipeline_manifest.py --sources-only` でも照合する。

次の実機テストは2枚の三角形で作った面、2段の追従格子、広域履歴、粗い鏡面反射を使う。Windows では Vulkan と D3D12 の双方で同じ GPU を使える構成を選ぶ。DXR 非対応機で SDF だけを試す場合はテスト名に `native_sdf` を指定する。ブラウザは上の WebGPU と同じ準備が必要。実行時にはハードウェアアダプターを確認する。

```powershell
cargo xtask test --release -p sashiko-lighting --features vulkan,d3d12,development-validation --test ddgi_portable -- --ignored --nocapture --test-threads=1
cargo xtask verify webgpu --ddgi
```

[Sponza の入力](../design/ddgi.md#ddgi-sdf)を使うときは `sponza_ddgi --cook-sdf` で作った `scene.sdf` と、同じ三角形順の `world.bin` を課題の出力先 `$fixture` に置く。次の例は Vulkan の SDF 公開テクスチャを保存し、ブラウザも同じデータと照合する。WebGPU だけを実行する場合にもこの参照が必要。別条件のファイルを混ぜない。ブラウザへはテストのローカル URL でこの3ファイルだけを渡す。

```powershell
$env:SASHIKO_DDGI_FIXTURE = (Resolve-Path -LiteralPath $fixture).Path
$env:SASHIKO_DDGI_REFERENCE = Join-Path $env:SASHIKO_DDGI_FIXTURE "published.bin"
$env:SASHIKO_DDGI_TIMING = "1"
cargo xtask test --release -p sashiko-lighting --features vulkan,d3d12 --test ddgi_portable -- --ignored --nocapture --test-threads=1
cargo xtask verify webgpu --ddgi-fixture $fixture --ddgi-timing
Remove-Item Env:SASHIKO_DDGI_TIMING, Env:SASHIKO_DDGI_FIXTURE, Env:SASHIKO_DDGI_REFERENCE
```

時間を測らない場合は `SASHIKO_DDGI_TIMING` と `--ddgi-timing` を省く。計測時は点灯前の2回と点灯後を含む8回の更新を対にして、実行順を毎組入れ替える。ネイティブは先に測る API も2組ごとに入れ替える。最初の4組を除き、残り16組で各組の時間差を6で割った値の中央値を使う。ネイティブは GPU と投入から完了までの実時間、ブラウザは実時間を記録する。[結果と比較条件](../verification/ddgi.md#ddgi-portable)

<a id="validation-settings"></a>

## 製品・開発用の検証設定

実装・レビューでは[製品版と開発用の検証方針](validation-policy.md)に従います。
保証済みの入力をdraw／submitごとに再走査せず、保証を取込・更新・Graph構築等の境界へ移します。
同期生成、GPU寿命・正常完了、容量とnative失敗の処理は製品でも維持します。
検証の切替を変更するときは、適用範囲の有効／無効両構成と最適化された通常経路を確認します。

既定featureは空です。最適化と独立した追加featureを使います。

| feature | 追加する処理 |
|---|---|
| `development-validation` | Graphの独立再検査・dead部分の循環診断。`vulkan-diagnostics`と`d3d12-diagnostics`も有効にする |
| `vulkan-diagnostics` | debug_utils、native callback・monitor、命名・label。単独でも選択可能 |
| `d3d12-diagnostics` | D3D12のDebug Layer／GBV要求、InfoQueue・callback・終了後monitor。単独でも選択可能 |
| `graph-diagnostics` | 論理Graph／Vulkan loweringのdumpと専用解析情報。検証とは独立 |

`development-validation`ありではnative検証の既定が`ValidationMode::Required`、なしでは`Disabled`です。
`ValidationMode`はnative Layer要求を選び、Renderer側の追加検証はCargo featureで選びます。
`vulkan-diagnostics`なしで`Required`を明示すると、検証できない要求として失敗します。
WindowsのD3D12も`D3D12ValidationMode`で同じ既定を選び、`d3d12-diagnostics`なしの明示`Required`は失敗します。
製品構成は`--release --no-default-features --features vulkan`で、診断拡張やLayerを要求しません。
任意Graph入力の保証、実行計画・同期・寿命・容量・native失敗の処理は両構成に残ります。

```sh
cargo xtask test --workspace --release --no-default-features --features vulkan
cargo xtask test --workspace --release --no-default-features --features vulkan,development-validation,graph-diagnostics
cargo tree --locked -p sashiko-renderer-core -e features --no-default-features --features vulkan
```

製品経路の実GPU内容・CPU保持の確認は、native受入と別runで実行します。

```sh
cargo xtask test -p sashiko-renderer-core --release --lib --no-default-features --features vulkan ::vulkan_shipping_ -- --ignored --nocapture --test-threads=1
```

これはnative検証なしの内容照合です。offのmonitorは診断を収集しないため、
件数0や起動報告の不在を外部Layer注入がなかった証明には使いません。

feature統合後の実構成を確認し、
最適化・Renderer内の追加検証・native検証・profilingをそれぞれ記録します。
`--all-features`だけでは検証無効構成の確認になりません。
コード・依存関係・生成物や走査／allocation／保持byte等から、除去を主張する費用を確認します。
実GPUの正しさ受入はCore＋SyncVal等を維持し、GPU-AV／GBVによる追加診断と製品相当の性能測定を分けます。
変更に応じた確認範囲は[検証方針の受入基準](validation-policy.md#verification)を参照してください。

<a id="operation-memory"></a>

## 処理ごとのメモリと実機性能を判定する

[共通規約](../design/memory.md)に従い、処理の開始・終了、準備量、上限、更新する入力、結果を返す時点を先に決めます。次の検査を変更範囲に合わせて選びます。

1. 専用のテスト実行ファイルで `CountingAllocator` の 4 種類の呼び出し回数を測ります。ワーカーや遅延回収が終わるまでを対象にし、準備済みの反復処理で一つでも増えれば不合格です。描画では[ネイティブ操作](performance.md#frame-memory)も照合します。空の区間、カウンターのあふれ、未観測の項目は未確認とします。
2. 上限ちょうど、単独でも収まらない要求、新旧の同時保持、失敗時の旧状態、拡張後の再利用を確認します。枯渇、回収、取消、再試行を起こし、入力と転送の二重実行、古い返信の採用、予約の残留を検査します。時刻に依存する判定には指定した残量や経過時間を渡します。通常の CI に実行時間の一律の合格値を置きません。
3. 初期化、構成変更、反復更新を別々に測り、プレイ中の変更はフレーム全体にも含めます。ヒープへの累積要求バイト、論理予約とそのピーク、プロセスの常駐量、GPU 使用量を別に報告します。
4. 実機ではゲームごとに場面、機材、ビルド、入力、予熱、計測窓を固定します。変更前に複数回走らせ、目標と許容幅を決めてから実行順を入れ替えて比較します。静止、区画移動、急反転、枯渇と回復を分け、提示間隔の p95・p99・最大値、しきい値超過件数と終了時の予約残量を照合します。単発の超過は記録して再測定し、許容幅を超える悪化が再現すれば受け入れを保留して調査します。

```sh
cargo xtask test --release -p sashiko-streaming --test capacity
cargo xtask test --release -p sashiko-streaming --features capacity-diagnostics --lib
cargo xtask test --release -p sashiko-ui --test heap -- --nocapture
cargo xtask test --release -p sashiko-vfx --lib
```

`capacity-diagnostics` による開発用の警告は製品側の比較では外します。`development-validation` で有効になる検査は[別に確認](validation-policy.md#verification)します。警告の有無で進行や変更の採否が変わってはいけません。[旧作での条件と結果](../verification/world.md#capacity-policy)

<a id="validation-messages"></a>

### Validationの判定条件

`development-validation`構成の正しさ受入は`ValidationMode::Required`で、`VK_LAYER_KHRONOS_validation`と
`VK_EXT_debug_utils`、`VK_EXT_layer_settings`を要求します。
`validate_sync=true`により通常のcore validationへSynchronization Validationを追加します。
外部設定はAPI指定を上書きできるため、起動INFOからSyncValとcore validationの実効状態も確認します。
設定の優先順位は[LunarGのレイヤー設定](https://vulkan.lunarg.com/doc/view/latest/windows/layer_configuration.html)を参照してください。

実Vulkan受入ではwarning／errorが一件でもあれば失敗です。
例外にできるのは確認済みの誤検出だけで、メッセージID・対象バージョン・発生条件・根拠を
個別に記録し、ログにも残します。現時点の例外はありません。
診断コールバック内部の失敗も含め、Device・Instanceの終了後まで集計します。
SyncValはhost memory accessを追跡しないため、CPUアクセスの寿命・失敗時の保持はCPU試験でも確認します。
CPU境界での失敗注入を、実ドライバーのOOM・Device loss・non-coherentメモリの確認とは扱いません。

fragment sampleからCompute sampleへ渡る画像の同期は、releaseの`--test vulkan_layout_dependency`を
`-- --ignored --test-threads=1`で実行します。厳格構成では専用の`vk_layer_settings.txt`に
`khronos_validation.syncval_shader_accesses_heuristic = true`を設定し、そのディレクトリを当該processの
`VK_LAYER_SETTINGS_PATH`に指定します。製品構成ではこの設定と診断featureを外して同じ画素を確認します。
