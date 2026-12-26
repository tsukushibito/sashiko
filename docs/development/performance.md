# 描画性能とメモリの測定

<a id="cpu-profile-workload"></a>

### CPUプロファイル用の固定負荷

[`profile_workload`](../../crates/sashiko-renderer-core/examples/profile_workload.rs)は、毎frameで変わる16 byteをuploadし、
`resources - 1`回のbuffer copyとreadback後に全16 byteを照合するWindowsのheadless例である。
1件のin-flightと準備済み容量を使い、build/compile/submit/poll/readback/返却を通す。
描画、present/VSync、GPU timestamp、native metricsは含まず、大きな転送帯域を測る負荷でもない。
`--api`は必須。`--resources`は1〜4096、`--warmup-ms`は0〜60000（0でも1 frame以上）、
`--duration-ms`は1〜60000で、時間指定では最後に開始したframeの完了まで待つ。
`--frames N`は指定件数すべてが期限内に完了しないと失敗する。

正しさ受入は物理GPUで次を逐次実行し、同じ指定の`--api d3d12`も別processで実行する。
Core/SyncValまたはDebug Layer/GBVの実効設定とwarning/errorゼロを、最終teardown後まで確認する。
4/256資源やpoll方針を比較する場合は同じ条件のshipping実行も確認する。

```powershell
cargo run --locked --profile profiling -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,development-validation,graph-diagnostics --example profile_workload -- --api vulkan --resources 4 --seed 1 --warmup-ms 500 --duration-ms 3000 --poll yield
cargo run --locked --profile profiling -p sashiko-renderer-core --no-default-features --features vulkan,d3d12 --example profile_workload -- --api vulkan --resources 4 --seed 1 --warmup-ms 500 --duration-ms 3000 --poll yield
```

受入には`PROFILE_WORKLOAD_REPORT`と終了code 0、内容照合、`retained_graph_slots=0`、
最終native検証結果を使い、途中のDONEだけを成功としない。
CPU契約試験は`cargo xtask test -p sashiko-renderer-core --no-default-features --example profile_workload`でGPUなしに実行できる。
`memory-profiling`を追加する場合は別runとし、通常窓のallocation/native判定とsetup/shutdownの正の対照を確認する。
これらの正しさ・メモリ試験の時間をshipping性能へ流用しない。

`--poll busy|yield|sleep`（既定yield）はcallerの待ち方であり、busyは即時再poll、
yieldは`yield_now()`、sleepは未完了poll後に1 ms休止する。
CPU時間、Ready/Waiting、poll回数とwall timeが変わるため、同じ方針同士で比較する。
`elapsed_ns`と`phase_elapsed_ns`はwall time、process/main-threadの`*_100ns`はCPU時間である。
後者をmsへ換算するときは10000で割り、process全threadとcaller threadを区別する。
QPC経過秒は`qpc_elapsed_ticks / qpc_frequency`であり、boundaryはQPC→process CPU→thread CPUの順で読む。
これらの窓は完全に同時ではない。phase合計はpayload生成やloop/timer周辺の全費用を含まず、frame別p95も保存しない。
digest比較にはseedと測定frame数を揃える。時間指定で件数が違うrunではdigestの一致を期待しない。

保存EXE/PDB、WPRの所有session、外部marker付きhandshake、CSV/ソース行の分析は
[CPUプロファイル手順](diagnostics.md#cpu-profiling)に従う。
外部markerは測定QPC窓の外側を囲む。handshake負荷では`trace_clock.py`でheaderの実QPC/ETL時刻との厳密な対応を確認してから、
Sampledの実行標本とPreciseのRunning/Ready/Waiting、および未分類coverageを分ける。
Ready/Standby/DeferredReadyとWaitingを混同せず、Old/Newの同じprocess/thread identityで確認したself-switchだけはoff-CPU 0とする。
通常のwindowed captureは生存期間表を基にETL相対ROIを明示し、UTCからQPC窓を推定しない。
実ETLの欠落、stack/symbol帰属、最適化構成の費用比較は実収集後の別受入とする。

<a id="frame-memory"></a>

### 通常フレームのメモリ計測

`memory-profiling`は追加検証から独立した計測featureで、offでは専用counter moduleを除外する。
計測用実行ファイルは`CountingAllocator<System>`をglobal allocatorに設定し、alloc/alloc_zeroed/realloc/deallocを別計測する。
library本体はアプリのglobal allocatorを強制しない。native作成/破棄、descriptor、VMAへ渡したhost callback要求は別eventで扱う。
host callbackはVulkanへ転送されることもあるため、VMA/driverの起源は区別しない。
Vulkan memory eventはVMAの成功通知、D3D12はcommitted resourceの暗黙heap要求であり、物理割当数として加算しない。
counterがゼロでも未接続のhookを覆った証拠にはならないため、実行した経路と観測範囲を報告する。

```powershell
$env:CARGO_INCREMENTAL='0'
cargo xtask bench -p sashiko-renderer-core --no-default-features --features memory-profiling --bench frame_memory -- cpu
cargo xtask bench -p sashiko-renderer-core --no-default-features --features d3d12,memory-profiling --bench frame_memory -- d3d12
cargo xtask bench -p sashiko-renderer-core --no-default-features --features vulkan,memory-profiling --bench frame_memory -- vulkan
cargo xtask bench -p sashiko-renderer-core --no-default-features --features vulkan,memory-profiling --bench frame_memory -- vulkan-image
cargo xtask test --release -p sashiko-renderer-core --lib --no-default-features --features vulkan,presentation,memory-profiling vulkan_presentation_graph_resize_cancel_and_pending_shutdown -- --ignored --nocapture --test-threads=1
```

末尾の`--baseline`は値を記録しゼロassertを省く観測モードで、ゼロ目標の受入には使わない。
省略時は観測した確保/再確保/解放のどれかが残れば失敗する。Resetだけは既存枠の再利用として許可する。
CPU caseはsnapshot/build/compileと全owner返却までを含み、
draw数0/1/4/2、追加compute pass0/1/2、入力値を変え、3frame分のCPU ownerを保持してから全て返却する。
capacity/busy拒否と未構築snapshot/未compile Graphの取消も窓内に含む。
同じCPU実行の`owned_compute`欄は管理下buffer dispatchの論理build/compile/返却を別窓で測る。
consumer数1/2/3、binding offset 0/16/32、入力値、culled枝を変え、32-byte descriptorと16-byte実footprintを区別する。
3plan保持、未compile dispatch取消、全owner返却と次のslot resetも窓内に含める。native dispatch実行の測定ではない。
`attachment_subresources`欄は3mip×2layerの画像でcolor-only/depth-only/MRT、Load/Store、入力clear値とViewを変え、
取消・culled枝・3plan保持・全返却/resetまで別窓で測る。native MRT/subresource実行の証拠にはしない。
`owned_raster`欄は公開のProgram＋draw sliceで0/1/4/2 draw、共有する2mesh、任意depth、定数/clear値を変え、
呼出元sliceの変更・未compile取消・不要write・3plan保持・全返却/resetまで測る。CPU窓とnative画像/WSI窓を区別する。
`shader_bindings`欄は1/2/3段のsampled Rasterを各2drawで構築し、Uniform offset 0/16/32、
3mip×2layerからのView、drawごとのbindingと入力値を変え、sampled Computeの64-byte出力へ接続する。
短命配列・取消・culled write・3plan保持・全返却/resetを含める。新しいshaderのnative実行の計測ではない。
buffer caseは3pending/3held結果、可変copyと自己copy、長さ不一致後のreadback再試行、未消費結果破棄まで含み、
D3D12では未投入取消とsubmission破棄後のruntime pollも通す。
image caseは通常の公開Engine APIでRaster→0/1/2段のInvert→Compositeを毎frame構築し、
3pending/3held結果とprepared/compiled取消から全出力・結果返却まで測る。固定のplan再生専用経路ではない。

WSIは18sourceを毎回build/compileし、36present・18readbackと最終GPU/present退役を一つの通常epochに含める。
D3D12のWindow試験も18source・36present、三つのpending Graphと保持結果、sourceの返却までを連続窓に含める。
プロセス全体、同期的なwinit/Window呼出し、Rendererのsetup/normal/shutdownを別rowへ記録する。
shipping RendererにRust workerがないこの独立fixtureでは、通常epoch全体からcallerのRust要求だけを除く。
native/host callbackはcaller呼出し中も含むepoch全体を数え、rowの合計が重複する場合がある。
資源変更・resize/VSync/suspend/acquire取消とそれに紐づく明示回収は別境界とし、通常frameの結果返却をそこへ移さない。
回収可能な旧Swapchainも通常epoch中は保持したままゼロを確認し、その後`collect_retired_swapchains`で明示回収する。

追加検証ありの正しさは別runで確認する。standaloneはfeatureへ`development-validation,graph-diagnostics`を加え、
`--baseline`で追加診断の費用を観測する。WSIも同featureを加えると診断baselineとなり、終了後までCore/SyncValを要求する。
旧meshの遅延退役回帰は`vulkan_engine_retired_pending_mesh_is_collected_only_at_maintenance`を同様に明示実行する。
準備/終了は通常窓外の正の対照として記録し、hook未接続のゼロを受理しない。
callbackに現れないdriver/OS/native内部確保は未観測。D3D12 bootstrap/CPU shader blobとテスト専用の経路はnative hook対象外で、
通常の準備済みframe経路で呼ばないことを別に監査する。時間性能や物理VRAMの改善率はこのevent計測から推定しない。
[現行結果と測定範囲](../verification/rendergraph.md#通常フレームのメモリ規約と実装)を参照する。

### 表示frameのCPU／GPU時間計測

`windowed --measure`は実際のWindowへ表示する同じworkloadを測ります。
既定は24 accepted frameのwarm-upと96 accepted frameの計測で、`--warmup N`／`--frames N`で変更できます。
`--measure`と`--smoke`は併用できません。通常の時間測定はreadbackなしで、明示的な`--verify`追加時だけ内容照合を含みます。
VSync OFFの処理時間とONのpacingを別process・同じAPI／Graph／camera条件で実行します。
strictの正しさ受入を別に行い、計装されたGPU実行を製品性能へ混ぜません。

```powershell
cargo run --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation --example windowed -- --api vulkan --tour --measure --vsync off
cargo run --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation --example windowed -- --api d3d12 --tour --measure --vsync off
cargo run --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation --example windowed -- --api vulkan --tour --measure --vsync on
cargo run --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation --example windowed -- --api d3d12 --tour --measure --vsync on
```

| 区間 | 測る対象 |
|---|---|
| CPU build／compile | 同じ公開Graphを可変camera定数で構築し、必要な依存・計画を生成する利用側の時間 |
| Graph CPU prepare／record／submit／retire | `SubmissionMetrics`。native具体化、命令記録、投入・受理処理、成功した完了回収を分ける |
| Graph GPU | Graph命令のtimestamp区間。表示用submitとpresentation engine／VSync／scanoutを含まない |
| 表示CPU acquire／prepare／record／submit／present／retire | `PresentationMetrics`。native acquire／present呼出しに含まれる費用を別値で記録する |
| 表示GPU | fullscreen sample・必要な資源遷移のtimestamp区間。画面への到達時間ではない |
| poll／結果返却／明示待機 | 利用側の反復poll、CPU消費・owner返却、capacity backpressureによる再試行や明示した待機の費用 |
| accepted Present間隔 | `Presented`を受理したCPU時刻の差。event loopとOS scheduling、VSync、待ちを含む |

runtimeとPresenterのprofilingは独立した`set_profiling(true)`で準備します。
Graph結果の`metrics()`とPresenterの`take_profile()`から値を受け取ります。
表示のpending＋未消費sample上限は`max_frames`で、未消費のまま埋めるとacquire前に容量不足になります。
表示submit済みsampleには、後続presentが拒否されたものも含まれます。sample数を成功Present数へ読み替えません。
queryは準備済み容量内で再利用し、実Fence完了後に結果を読むための毎frame waitを追加しません。
profilingなしでは専用query作成とphase timerを避けます。初期化・明示有効化・終了の費用は通常窓と分けます。
VulkanのmarkerはTOP_OF_PIPE／BOTTOM_OF_PIPE、D3D12はDIRECT queueのBOP timestampです。
いずれも記録命令の区間を測り、shaderだけの専有時間ではありません。
同じworkload／設定／markerを生sampleと中央値・個別sampleのp95に併記し、
小さいGPU区間の差だけから一般的なAPI性能の優劣を結論づけません。

出力は固定容量で収集し、終了時のJSONへ生sampleを記録します。
`samples[].graph`はGraphごとの値、`presentation_samples`は表示用GPU submitごとの独立した完了列です。
拒否されたPresentも後者へ含まれ得るため、両配列をframe番号で機械的に一対一対応させません。
`present_attempts`／`present_api_total_ns`はbackpressureを含む全ての外側present呼出しを数えます。
中央値・p95やrun間変動の集計は、この生sampleと測定窓を明示した比較記録に残します。
例のevent loopはbackpressure時のbusy loopを避ける有限の再試行間隔を持ち、そのfloorを報告します。
従ってaccepted Present間隔を、GPU単体の最大throughputや実画面のFPSとは説明しません。
瞬間値`1/dt`の単純平均や、GPU区間の逆数も表示FPSの代用にしません。
比較では解像度、warm-up／sample数、camera、構成、capacity、validation、driver、monitor条件とrun間変動を揃えます。
実行済みの値・未実行範囲は[検証状況](../verification/current.md)を参照します。

WindowsでOSが観測する表示まで調べる場合は[PresentMon](https://github.com/GameTechDev/PresentMon)を併用します。
[公式CSV定義](https://github.com/GameTechDev/PresentMon/blob/main/README-ConsoleApplication.md)の
`MsBetweenPresents`と`MsBetweenDisplayChange`／`DisplayedTime`を区別し、未表示frameも記録します。
RendererのGPU Fence／present fenceからscanout完了を推定せず、PresentMon未取得ならそのまま未確認とします。
headless測定は補助として維持し、upload／readback込みの小fixtureを実windowed通常frameの代表値へ読み替えません。
詳細は[Vulkan計測](../design/vulkan.md#graphの任意計測)と[D3D12表示・計測](../design/implementation-policy.md#d3d12-presentation)を参照します。

### 再現可能なフレーム基準測定

```powershell
cargo run --release --locked -p sashiko-renderer-core --no-default-features --features vulkan --example frame_loop -- --benchmark "$taskRun/frame-baseline.json"
```

既定は128×96、3 in-flight、warm-up 32 frame、測定128 frameを3 runです。
標準描画・custom処理・履歴と毎frameのreadbackを含むheadless workloadで、表示FPSではありません。
`--frames`、`--warmup`、`--runs`、`--no-history`、`--no-custom`で条件を変えられます。
固定負荷ではwarm-up後にnative作成数が増え続けないことも確認します。

性能modeはreleaseを要求し、Validationを明示的にDisabledへ設定して任意timestampを有効にします。
要求mode、観測したLayer起動状態、環境の上書きを記録し、起動報告の不在だけで外部Layerがないと断定しません。
CPU各phase、GPU Graph区間、明示的な完了待機、観測latency、各runの中央値／p95と生sample、
資源作成・再利用、stagingのhigh-water、VMA Allocation／blockをJSONへ保存します。
schema3の`completion_wait`は、pollと明示的なFence待機を含む壁時計時間です。
主指標の`cpu_active`はbuild開始からsubmit復帰までで、容量回復の待機を含みません。
CPU asset更新・snapshot・mesh upload準備とupload待機は別項目です。
`cpu_caller_active`はそれらのCPU処理と`cpu_active`を足し、明示待機を除いた利用側の費用を表します。
startup uploadは測定loopの前に完了させ、そのbyte数とCPU・待機時間を別に記録します。
以前のschema1にあるpoll費用の数値と、名前だけを合わせて比較しないでください。

<a id="engine-workloads"></a>

### 大メッシュ・アセット入れ替え・複数View

`engine_workloads`は400×400 cellのgrid（160,801頂点・960,000 index、約8.34 MB）と
256 KiBのstagingを使い、大きな単体meshと合計入力を分割転送します。
32個のCPU assetを保持した入れ替え、3 pending frame中の更新・削除、共有meshからの2 View先行build、
異なる行列・寸法・材質値とCompute、同一snapshotの独立rendererへの入力も確認します。
各画像は決定的な全RGBA期待値と照合し、検証modeはnative所有者の破棄後までCore／SyncValを要求します。

```powershell
cargo run --release --locked -p sashiko-renderer-core --no-default-features --features vulkan,development-validation --example engine_workloads -- --verify "$taskRun/engine-workloads-verify.json"
cargo run --release --locked -p sashiko-renderer-core --no-default-features --features vulkan --example engine_workloads -- --benchmark "$taskRun/engine-workloads-benchmark.json"
cargo xtask test -p sashiko-renderer-core --no-default-features --features vulkan,development-validation --test engine_workloads vulkan_ -- --ignored --nocapture --test-threads=1
```

性能modeはValidation無効を明示し、32 warm-up＋128測定frameを3 run実行します。
build／compile／prepare／record／submit／retire、GPU Graph区間、CPU中央値／p95と観測latency、
資源作成・staging・VMA統計を記録します。GPU時間はreadbackを含み、表示時間やFPSではありません。
性能測定とGPU試験は同時に実行しません。全resident vertex/index byte照合、upload受理直後の描画、
import出力の解放権限、少ない物理枠での常駐入れ替えは内部のignored GPU試験にも含めます。
メモリ量はprocess全体のVRAMやRAM使用量とは区別します。
通常submitの計測は既定無効で、`set_profiling(true)`を明示した場合だけ採取します。
正しさのverify runと性能runを分け、条件・commit・clock／負荷等の制約も比較時に揃えます。

<a id="raster-draw-scaling"></a>

### 描画数を変えた比較計測

`raster_draw_scaling`は同じWindows GPU上でVulkanとD3D12の直接描画を比較する。
512×512に1,024、10,000、50,000個の可視オブジェクトを配置し、1個につき1件のindexed drawを記録する。
`--words 0`は共有Uniformと常駐の頂点・インデックス範囲を使う。`--words 20`は標準Meshとオブジェクトごとの
変換・色を使い、事前生成した二つの入力を交互に描く。両条件とも2 in-flightで、既定は120 warmup＋600測定frame。

```powershell
cargo build --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12 --example raster_draw_scaling
target/release/examples/raster_draw_scaling.exe --api vulkan --draws 50000 --words 0 --report "$taskRun/raster-50000-vulkan.json"
target/release/examples/raster_draw_scaling.exe --api d3d12 --draws 50000 --words 20 --report "$taskRun/raster-50000-d3d12.json"
```

`active_ns`は枠が空いた後のGraph構築開始からsubmit復帰までを直接測る。`interval_ns`は回収を含むframe開始間隔で、
先頭の0を集計から外す。`wall_ns`は最後の回収も含む。`--profile`を付けた別runでnative prepare・recordとGPU時間も収集する。
画像比較は別runで`--warmup 0 --frames 0 --capture <stem>`を指定し、同じAPI・入力・出力番号のRGBAをバイト照合する。
実機検証には`development-validation`を有効にした実行物を使う。性能比較の実行物は同じfeatureで作り、
PコアとHighQoSを読戻した独立processを変更前後交互に起動する。build・画像照合・他のGPU試験が重ならないようにする。
[計測結果](../verification/runtime.md#raster-constant-storage)を参照する。

同じ総描画数で CPU のコマンド生成を比較するには `--passes`、`--batches-per-pass`、`--topology independent|chain`、`--workers` を指定する。各パスが専用の同寸法画像を描く。最大32パスで、2カラー出力・2フレーム分の画像データは128 MiBになる。`chain` は同じ GPU の描画内容にパス間の明示的な順序依存を加える。前の画像をサンプリングする GPU 処理は含まない。パス数を変えると画像数とクリア回数も変わるため、ジョブの効果はパス数・バッチ数が等しい条件で比較する。

`--workers 0` は Graph 所有者が直接 `RasterPass::draw` に入力を渡す。`1` は同じ描画列を予約済み領域に逐次生成し、`2` 以上はホストを含む指定人数でバッチごとに生成する。いずれも同じバッチ順に Graph へ登録し、バックエンドが通常の経路で記録・投入する。`packet_prepare_ns` は生成開始からジョブの合流までで、`build_ns` と `active_ns` に含まれる。単一パス・単一バッチでは参加人数を増やしても生成するジョブは1個である。

以下は全5万 draw で、単一パス、独立4パス、明示依存付き4パス、1パス×4バッチ、4パス×4バッチを測る例。出力には未使用のディレクトリ名を渡す。ランナーはプロセス単位で予熱し、反復ごとに参加人数の実行順を入れ替える。`summary.json` に最終回収までの完了フレーム/秒、フレーム開始間隔の p95・p99、各 CPU 区間と別走の GPU 計時を残す。

```powershell
python verification/benchmarks/renderer/raster_job_benchmark.py --exe target/release/examples/raster_draw_scaling.exe --output "$taskRun/raster-jobs" --draws 50000 --words 0 --workers 0 1 4 --warmup 120 --frames 600 --repeats 3 --profile both
```

`--conditions in-pass` でパス内4バッチに絞れる。`--profile off` は完了フレーム/秒を測る通常走、`--profile on` はネイティブ記録・GPU 時間を取得する診断走に使う。`build_excluding_packet_p50_ms` は各フレームの `build_ns` から命令の別配列への生成・合流にかかった `packet_prepare_ns` を差し引いて集計した値である。直接登録の値にはインラインの命令生成も含まれる。[5万描画の比較結果](../verification/runtime.md#raster-jobs)

ネイティブ記録を比較する場合は `--workers 0` で入力生成を固定し、`--native-workers 0 1 4` を変える。0 は元の直接記録、1 は同じ二次バッファ／バンドルを1人で記録、4 は呼び出し元を含む4人で記録する。一つの実行ファイルを使い、画像照合、通常の FPS、`--profile on` の記録・GPU 計時は別プロセスで測る。`memory-profiling` 付き実行ファイルでは `memory` に計測ループの Rust 確保・ゼロ初期化確保・再確保・解放、VMA host callback、native event の各累積差分も出る。配列の順序は `measurement::{RustEvent, HostEvent, NativeEvent}` に対応する。[ネイティブ記録の比較結果](../verification/runtime.md#native-raster-jobs)

```powershell
python verification/benchmarks/renderer/raster_job_benchmark.py --exe target/release/examples/raster_draw_scaling.exe --output "$taskRun/native-record" --workers 0 --native-workers 0 1 4 --conditions in-pass independent mixed --draws 50000 --words 0 20 --warmup 80 --frames 360 --repeats 3 --profile both
```

<a id="standard-renderer-jobs"></a>

**標準パイプライン・視錐台カリングを含む計測**。Windows上の物理GPUで、通常のRelease実行ファイルを使う。以下の各ランナーは空いている出力先を必要とする。1実行ごとにCPU affinityを設定して、同じカメラ軌道、材質、描画先、同時進行2フレームで最終GPU回収までを測る。

```powershell
cargo build --release --locked -p sashiko-renderer-pbr --features vulkan,d3d12,presentation --example standard_scene_scaling --example packed_visibility_scaling
python verification/benchmarks/renderer/standard_job_benchmark.py --exe target/release/examples/standard_scene_scaling.exe --output "$taskRun/standard-jobs" --objects 50000 --visible 10 50 100 --stages serial graph scene both native scene-graph-native auto --warmup 120 --frames 600 --repeats 3
python verification/benchmarks/renderer/standard_job_benchmark.py --exe target/release/examples/standard_scene_scaling.exe --output "$taskRun/standard-present" --present --extent 1920x1080 --objects 50000 --visible 50 --stages serial auto
python verification/benchmarks/renderer/packed_visibility_benchmark.py --exe target/release/examples/packed_visibility_scaling.exe --output "$taskRun/packed-jobs" --objects 50000 --visible 10 50 100 --moving 0 500 --groups 1 --variants cpu cpu-all4 ranges4 direct-all gpu
```

`--workloads textured blend shadow-static shadow-dynamic` で、テクスチャ付き複数材質、半透明混在、4カスケードの再利用・更新を選べる。`--capture` はGPU計測後に2フレームを再生し、SDR・HDR・深度と該当する影マップのハッシュを直列経路と突き合わせる。`development-validation` を有効にした別ビルドでは `--strict --capture`、`memory-profiling` ビルドでは `--memory` を使う。各ビルドの実行ファイルは別名で保持する。`scheduler-metrics` ビルドの `--profile` では、シーン・Graph・バックエンドの区間、GPUタイムスタンプ、合流時に実際に待機した時間を調べられる。時間が包含関係にある区間は加算しない。

同じ条件でステージを比較するには、上の `standard_job_benchmark.py` の出力を[集計スクリプト](../../verification/benchmarks/renderer/standard_job_evidence.py)に渡す。

```powershell
python verification/benchmarks/renderer/standard_job_evidence.py --output "$taskRun/comparison.json" "$taskRun/standard-jobs"
```

各ステージの反復番号を対応付け、FPS とフレーム間隔 p95 の中央値の変化率、FPS が向上した回数と比較回数を出力する。JSON の schema 2 では `passes_adoption_rule` を廃止した。[並列記録の採用時の条件](../verification/runtime.md#standard-renderer-jobs)は当時の実験に限る。

D3D12の影用ヒープを確認するときは、`standard_scene_scaling` を直接実行する。影を落とす物体は既定で10件に1件。
`--all-casters` は `shadow-static` と `shadow-dynamic` で全件を対象にする。各条件を別ファイルに保存する。

```powershell
cargo build --locked --release -p sashiko-renderer-pbr --features d3d12,memory-profiling --example standard_scene_scaling
target/release/examples/standard_scene_scaling.exe --api d3d12 --objects 50000 --visible 100 --workload shadow-dynamic --all-casters --warmup 3 --frames 4 --capture --report "$taskRun/shadow-dynamic-all-casters.json"
```

`memory.d3d12_slots` は回収後、画像照合前の各実行枠の予約数・直近の使用数とSRVキャッシュ配列の容量を示す。
`handle_increment` はハンドルの間隔で、物理VRAM量は示さない。別走で `--profile` を加えると `samples[].cascade_casters` で各段の件数を確認できる。
`memory-profiling` を `development-validation` に替えたReleaseでも同条件で実行し、`validation` と `capture` の全画像面を確認する。

同一シーンを備えた旧バイナリと比較するには、標準ランナーに `--serial-exe PATH --stages serial auto` を渡す。反復ごとに両実装の実行順を入れ替え、双方の実行物のSHA-256を記録する。

低レベルの `raster_job_benchmark.py` は `--graph-workers 0 1 4` で従来の登録、最終領域への1人の一括登録、4人の一括登録を比べられる。GPUカリングの比較では同じジオメトリと材質順を使い、個別のCPU直接描画に加え、可視の連続範囲をまとめる直接描画、グループ全体を一括描画できる場合の直接描画も含める。[実機の採用結果](../verification/runtime.md#standard-renderer-jobs)

`frame_loop`は`--draws 0..1024`、`--layout overlap|grid`、`--extent WIDTHxHEIGHT`、
`--mesh-layout shared|distinct`を受け付けます。
指定しなければ従来の1 draw・128×96・history/custom有効の負荷です。
`overlap`は同じ三角形を重ね、最初のdrawより後は深度で除外されるため、主にdraw管理の負担を調べます。
`grid`は共有meshを格子へ配置し、占有・空きcellの内部画素を検査します。
gridの各cellは検査に必要な8×8 pixel以上を要求します。
`shared`は一つのmeshを繰り返し使い、`distinct`は同じ三角形データを持つ独立mesh資源をdrawごとに使います。
distinctはasset churnと併用できません。meshは開始時に登録し、warm-upでuploadしてから計測します。
必要なasset容量と物理entry容量は実行前に計算してJSONへ記録し、実行中に無制限に増設しません。
history/customなしの1024 distinct drawでは、物理entry容量は2057です。

```powershell
cargo run --release --locked -p sashiko-renderer-core --no-default-features --features vulkan --example frame_loop -- --benchmark "$taskRun/draw-scaling.json" --draws 512 --layout grid --extent 512x512 --no-history --no-custom --rgba "$taskRun/draw-scaling.rgba"
cargo run --release --locked -p sashiko-renderer-core --no-default-features --features vulkan --example frame_loop -- --benchmark "$taskRun/distinct-scaling.json" --draws 512 --layout grid --extent 512x512 --mesh-layout distinct --no-history --no-custom --rgba "$taskRun/distinct-scaling.rgba"
```

比較するdraw数は0、1、8、32、128、512、1024、管理負担用はoverlap・64×64、
可視描画用はgrid・512×512、meshはshared/distinctを使います。asset churnを無効にし、永続mesh cacheを使って
毎frameのmesh uploadを測定へ混ぜません。入力draw list生成はframe計測の外です。
CPU activeは容量不足時のpollを済ませてから、build開始〜submit復帰を直接測ります。
phaseごとの中央値の合計ではありません。GPU値はreadbackを含むGraph全体で、Rasterだけの時間やFPSではありません。

正しさは`--verify`でCore/SyncValを有効にし、同じ負荷と`--rgba`で比較します。
`.rgba`はheaderなしのpacked RGBA8で、JSONの幅・高さと組にして全byteを照合します。
静的負荷では各frameの全RGBA byteも照合し、ファイル出力は計測loopの外で行います。
性能はrelease・明示Validation無効、3 in-flight、warm-up 32＋測定128 frameを3 runとし、
比較対象の実行順を交互にします。GPUを使う別の試験・計測を同時に走らせません。
run間の揺れ、p95、GPU時間、作成数、cacheとVMAの保持量を併記し、通常CIに壁時計の閾値を設けません。

### Graphのlowering診断

論理的な依存・用途は`graph-diagnostics`構成の`CompiledGraph::dump()`で確認します。
Vulkanで実際に記録する同期や物理資源との対応が必要な場合は、通常の`submit`の代わりに
次のAPIを使います。診断は要求した投入だけで生成され、通常経路には文字列構築を追加しません。

```rust,ignore
let (mut submission, lowering) = runtime.submit_with_diagnostics(&compiled)?;
eprintln!("{lowering}");
// 結果の利用・資源回収には、別途submissionの実完了を確認する。
```

出力は用途、物理keyと世代、native handle、importの初期予定状態、barrierの実際のscope／layout、
生成理由、最終予定状態を含みます。投入が失敗した場合は既存の型付きエラーを返します。
診断文字列をGPU完了や外部資源の所有権の証明には使いません。

Shaderのソースと生成済みbinaryは`crates/sashiko-renderer-core/shaders/`にあります。
通常のRustビルドはチェックイン済みSPIR-Vを使います。
Windowsでは固定SDKの同じcompiler・validatorを使って再生成できます。

```powershell
& xtask/shaders/core/regenerate.ps1 -SdkRoot C:/VulkanSDK/1.4.341.1 -Verify
```

`-Verify`は一時ファイルへコンパイルし、`spirv-val --target-env vulkan1.3`の成功と
チェックイン済みbinaryとのSHA-256一致を要求します。意図的なShader変更では
`-Verify`を外して再生成し、ソース・binary・ABI・GPU出力を一緒に確認します。
生成条件はshaderc v2026.1、SPIRV-Tools v2026.1、GLSL 450 core、entry point `main`、
`--target-env=vulkan1.3 --target-spv=spv1.3 -O -Werror`で、include・macro・debug情報はありません。
スクリプトはtoolのversionも検査します。ローカルLinuxでの同一生成は未確認です。

Deviceを使う試験にはGraphics＋Computeキュー、`timelineSemaphore`、
`synchronization2`、`dynamicRendering`が必要です。
image試験にはRGBA8_UNORMのoptimal 2D imageのtransfer source／destination対応も必要です。
必要条件の不足は理由を報告して失敗し、黙ってskipしません。
CPU型のソフトウェア実装は通常の候補になれますが、実GPU受入の成功には数えません。

<a id="resource-reuse-measurement"></a>

## 再利用する資源の探索

準備済みの探索と貸し出し、返却までの CPU 費用を調べます。GPU やドライバーは起動しません。他の測定やビルドが終わってから、一つずつ実行してください。

```sh
cargo xtask bench -p sashiko-renderer-core --no-default-features --bench vulkan_resource_cache
cargo xtask bench -p sashiko-renderer-core --no-default-features --bench d3d12_reuse
```

D3D12 は登録済み資源、多数の候補、複数のクラス、使用中の候補を区別します。各条件で 1,024 フレームかつ 100 ms 以上予熱します。既定は 256 回ずつの平均を 31 回集計した中央値と p95 です。定常区間では確保、ゼロ初期化確保、再確保、解放が各 0 回であることを確認します。

## CPU転送計画の性能測定（Criterion）

同じbufferへの多数の部分転送について、同期判定と初期化済み範囲の管理を測定します。
専用targetは本番のRustソースを組み込み、内部APIを公開せずGPUも初期化しません。
ビルドにはCriterionのC helper用コンパイラーが必要ですが、SDKやVMA用C++コンパイラーは不要です。

```sh
cargo xtask bench -p sashiko-renderer-core --no-default-features --bench transfer_planning
```

測定・統計解析をせず全caseを短く確認する場合は、末尾に`-- --test`を付けます。
比較用Vec実装と現行の順序付き範囲集合へ、同じ入力を渡します。
8・128・1,024・8,192件の隙間を持つ範囲を、順方向・逆方向・固定seedの並べ替え順で使います。
N件のwrite後にN件のreadを計画し、throughputは2N件のメタデータアクセスを表します。
入力生成、初期状態の構築、最終所有者の破棄は計測外です。
検索・挿入・依存判定と、それに伴う割り当て・追跡集合の破棄は計測に含めます。
buffer作成、stagingへのコピー、submit、GPU実行時間は含みません。
既定は30 samples、250 msのwarm-up、1秒のmeasurementで、CLIから変更できます。

同じ機材・負荷・設定で名前付き基準値を保存し、変更後に比較します。

```sh
cargo xtask bench -p sashiko-renderer-core --no-default-features --bench transfer_planning -- --save-baseline planning-main
cargo xtask bench -p sashiko-renderer-core --no-default-features --bench transfer_planning -- --baseline planning-main
```

保存先の既定はGit対象外の`target/criterion/`です。
[Cargo設定](../../.cargo/config.toml)がworkspace内の絶対パスを`CRITERION_HOME`で渡します。
既存の環境変数`CRITERION_HOME`があればそちらを優先します。
出力先を変える場合は`CRITERION_HOME`を指定してください。`CARGO_TARGET_DIR`とは独立した設定です。
名前付き基準値の実行間比較と、同一実行内の比較用実装との比較は区別します。
同じbenchmark IDの基準値がない場合、`--baseline`は失敗します。
詳細は[CriterionのCLI文書](https://criterion-rs.github.io/book/user_guide/command_line_options.html)を参照してください。

推定時間と信頼区間は個々の転送のp95とは異なります。
件数に対する増え方と小件数の管理コストを確認し、通常CIに壁時計時間の固定合否閾値を設けません。
機材・OS負荷による揺れも含め、結果は[最新の検証結果](../verification/current.md)で確認します。

## GPU転送の性能測定

製品でLayerを無効にする場合と性能試験では、`ValidationMode::Disabled`を明示指定します。
この転送性能試験はその設定を選びます。現行はdebug_utilsと診断経路を維持し、
releaseビルドだけで自動的に検証を外しません。内部検証除去とは別の設定です。
外部loader設定によるLayerの強制注入も確認してください。
VVLの起動状態を受信した場合は測定を失敗させ、ログ非表示だけを検証なしとは扱いません。

releaseと`RENDERER_RUN_PERFORMANCE=1`を指定します。

```powershell
$rendererPreviousPerformance = $env:RENDERER_RUN_PERFORMANCE
try {
    $env:RENDERER_RUN_PERFORMANCE = '1'
    cargo xtask test --release -p sashiko-renderer-core --no-default-features --features vulkan performance_transfer_measurements -- --ignored --nocapture --test-threads=1
} finally {
    $env:RENDERER_RUN_PERFORMANCE = $rendererPreviousPerformance
}
```

Linuxでは次のように実行します。

```sh
RENDERER_RUN_PERFORMANCE=1 cargo xtask test --release -p sashiko-renderer-core --no-default-features --features vulkan performance_transfer_measurements -- --ignored --nocapture --test-threads=1
```

固定負荷のwarm-up後、CPUのwrite・record・submit・wait（回収を含む）・readbackを分けて測定します。
中央値・p95、資源の作成・再利用回数を報告し、パターン生成と全byte照合は計測から外します。
GPU timestampはqueueの対応と精度を確認し、実Fence完了後に取得します。
非対応環境はGPU時間を未取得と報告します。

native資源の毎回作成と再利用の比較に加え、複数submitと単一バッチの比較があります。
後者も個別側の全件をsubmitしてから待ち、GPU時間は測定しません。
これらを複数フレームのthroughputや描画FPSの結果とは扱いません。
正しさ試験の検証有効結果と性能結果は別に記録します。
