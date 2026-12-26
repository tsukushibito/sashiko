# CPU と GPU の詳細な調査

<a id="tracy-profiling"></a>

## Tracyの非管理者CPU zone調査

`tracy` featureは、Graph構築・解析と両backendのprepare/record等へ明示的なCPU zoneを追加する。
既定offで、通常構成にはTracyの呼出し・専用zone名/source location・依存を含めない。
手動で置いた区間の経過時間を調べる機能であり、WPRのCPU samplingやscheduler収集とは別である。

[フレーム計測](../guides/profiling.md#frame-profiling)の `setup` で Tracy 0.14.1 を用意する。
`run --mode tracy` は [共通の収録処理](../../tools/sashiko-profile/tracy/controller.py) で通常権限と接続先の PID を確認し、
READY と DONE の両方で収録 ID を照合する。対象の正常終了とコレクターの保存完了を待つ。
`zones` の自己時間には待ちや中断も含まれる。計装の費用は同条件の通常実行と分けて記録する。

<a id="cpu-profiling"></a>

## WindowsのCPUプロファイル

[CPU調査CLI](../../tools/sashiko-profile/cpu_profile/capture.py)は、保存したEXE/PDBの確認、
WPRによる所有セッションの収集、WPA/xperfのCLI出力、PIDと計測窓による集計を分けて行う。
GUI操作は必要ない。CPUサンプリング、schedulerのRunning／Ready／Waiting、
Rendererのphase経過時間とGPU timestampは異なる指標である。
手順とツールの準備だけでは実サンプルの帰属を確認したことにならず、
実行済み範囲・権限による未実行項目は[最新の検証結果](../verification/current.md)へ記録する。

### 環境とEXE/PDBの保存

Windows x64/MSVCの通常ビルド環境、Python 3.11以降、Windows Performance Toolkitの
WPR・WPA exporter・xperf、行解決にはLLVMの`llvm-symbolizer.exe`を用意する。
収集には管理者としてのCPU/ETW記録権限が必要である。CLIはUAC昇格、権限の付与、
sampling intervalやregistry設定の変更を行わない。
通常のbuild・CPU試験にこの収集権限やWPTを要求しない。

既定のWPRは`C:/Windows/System32/wpr.exe`、WPTは
`C:/Program Files (x86)/Windows Kits/10/Windows Performance Toolkit/`、
LLVMは`C:/Program Files/LLVM/bin/llvm-symbolizer.exe`を使う。
異なる配置には各CLIの`--wpr`、`--wpt`、`--symbolizer`を明示する。
WPRの`-help advanced`／`-help tracing`、WPA exporterとLLVMのhelpで、
使用版のinstance指定、marker、CSVとJSON形式を確認する。

[課題の出力先](workflow.md#task-outputs)で `$mainCheckout` と `$taskRun` を設定します。

```powershell
$issue = Split-Path -Leaf $taskRun
$profileRun = $taskRun
$previousTarget = $env:CARGO_TARGET_DIR
try {
    $env:CARGO_TARGET_DIR = Join-Path $mainCheckout "target/isolated/$issue"
    python -B tools/sashiko-profile/cpu_profile/build.py --profile profiling --example profile_workload --features vulkan,d3d12 --output "$profileRun/cpu-profile/builds/workload-profiling"
    python -B tools/sashiko-profile/cpu_profile/build.py --profile release --example profile_workload --features vulkan,d3d12 --output "$profileRun/cpu-profile/builds/workload-release"
} finally {
    $env:CARGO_TARGET_DIR = $previousTarget
}
```

出力先は新規または空のディレクトリとする。`profiling`はreleaseの最適化を引き継ぎ、
full debug情報とstripなしだけを変更する。`release`は通常構成との費用比較用で、
PDBが存在しても行情報を得られるとは限らない。両構成を同条件で測り、debug情報を加えた差も記録する。
helperは専用のCargo出力領域を作り、実行ファイル、対応するPDB、`manifest.json`を保存する。
manifestにはCargoパッケージとexample、source/lock/toolchain、要求・実効feature、観測したCargo profile、EXE/PDBのhashとGUID/ageを含める。
`--package sashiko-renderer-pbr`を選ぶと両crateのソースを記録する。
`scene-viewer` は、`renderer-scenes`と依存パッケージ（Renderer、Pipeline、サンプル補助）のソースをビルド記録に含める。
BistroのRustレシピと固定条件`verification/scenes/renderer/assets/bistro/conditions.json`もsource hashの対象になる。
capture/export/行解決は保存したbytesを再検証し、後のCargo buildで置換される`target/`のEXEを直接使わない。

既定のパッケージは`sashiko-renderer-core`、exampleは`windowed`、featuresは`vulkan,d3d12,presentation`であるため、
上のヘッドレス用指定を省略しない。変更中のsourceは既定で拒否し、
調査上必要なときだけ`--allow-dirty`で実際のhashを記録する。
profile/rustflags/compilerの環境・Cargo設定による上書き、
`development-validation`、backend/Graph diagnostics、`memory-profiling`の混入は拒否する。
正しさ・メモリの受入は[別構成の実GPU実行](performance.md#cpu-profile-workload)を使う。

### 計画と収集

`plan`は対象を起動せず、再検証したartifact、引数、出力先、上限、一意なWPR instanceと実行予定コマンドをJSONで表示する。
次は4資源のupload/copy/readback負荷である。256資源との比較では`--resources 256`とし、
API、seed、poll方針、warmup、durationを揃える。各runに新しい`--run-id`を使う。

```powershell
python -B tools/sashiko-profile/cpu_profile/capture.py plan --output-root "$profileRun/cpu-profile" --manifest "$profileRun/cpu-profile/builds/workload-profiling/manifest.json" --run-id vulkan-4-yield --handshake --timeout-seconds 90 --max-output-mib 2048 -- --api vulkan --resources 4 --seed 1 --warmup-ms 500 --duration-ms 3000 --poll yield
python -B tools/sashiko-profile/cpu_profile/capture.py capture --output-root "$profileRun/cpu-profile" --manifest "$profileRun/cpu-profile/builds/workload-profiling/manifest.json" --run-id vulkan-4-yield --handshake --timeout-seconds 90 --max-output-mib 2048 -- --api vulkan --resources 4 --seed 1 --warmup-ms 500 --duration-ms 3000 --poll yield
```

実収集のコマンドだけを、CPU記録権限のあるPowerShellで実行する。
管理者PowerShellを一度開けば、そのprocessで複数のcaptureを続けて実行でき、各runで再昇格しない。
新しい管理者processを作るときのUAC操作と、既存process内でのcaptureを区別する。
`--handshake`は対象へ`--capture-handshake`を追加し、次の順序で進める。

1. 対象が準備・warmupを終え、PID/QPC情報付き`PROFILE_WORKLOAD_READY`を出す。
2. helperが自分のWPR instanceを開始し、外部begin markerを送り、stdinへ`GO`を渡す。
3. 対象が計測を終えて`PROFILE_WORKLOAD_DONE`を出したら、helperがend markerを送り、WPRを保存停止する。
4. helperが`END`を渡し、対象がnative teardown後の`PROFILE_WORKLOAD_REPORT`を出して終了する。

READY後のGO待ちは30秒、DONE後のEND待ちは180秒で失敗する。
markerはこの窓の外側を囲むため、IPCやmarkerコマンド自体の時間を含み、
DONEのQPC計測窓と同一ではない。markerへ`-flush`を付けない。
markerコマンド失敗は収集成功にせず、実ETL内のmarker存在とQPC/ETL時刻の対応は別途確認する。

表示例や既存の実行ファイルを起動から収集する場合は`--handshake`を省く。
例えば`--example windowed --features vulkan,d3d12,presentation`で別archiveを作り、
対象引数を`--api vulkan --measure --frames 4096 --warmup 24 --vsync off`へ置き換える。
この場合はstartup/warmup/終了も含む。`--measure`のnative計測を有効にした費用と、
headless負荷のnative metrics無効を区別する。

既定は`CPU.Verbose`のfile modeで、SampledProfile・CSwitch・ReadyThreadのstackを収集する。
追加providerが必要な調査だけ`--wpr-profile 'path/to/custom.wprp!Profile.Verbose'`を指定し、
必要なkeyword/stackが維持されていることを確認する。独自marker providerや毎frameのspanは必須にしない。
`--cwd`で対象の作業場所、`--output-root`で出力の親を変更できる。

この例の出力は`$profileRun/cpu-profile/<run-id>/`にある`capture.etl`、`capture.json`、
対象stdout/stderrと各WPRコマンドのログである。
PID、起動/終了UTC、実行引数、上限、所有instance、成功したstartとcleanup結果を保持する。
全session操作で`-instancename`を最後に置き、stop/cancelは自分のstartが成功した場合だけ実行する。
start失敗後に別セッションの停止・一括cancelで復旧しない。
cleanup失敗時は`capture.json`のinstanceとコマンドログを確認し、同じ所有instanceだけを調査する。

`--timeout-seconds`は0超〜3600秒、`--max-output-mib`は16〜65536 MiB。
対象/通常コマンドを残時間で監視し、通常WPRコマンドは各30秒、stop/cancelは各120秒までとする。
容量上限は実行中のpolling guardで、OSのhard quotaではない。file modeのstop/merge中は一時的に上限を超え得るため、
開始時に指定上限の2倍の空き容量を要求し、最終出力が上限を超えたrunも失敗にする。
target・marker・status・quotaが正常でも、`capture_valid`はstack/symbolやイベント欠落の受入を意味しない。

### CLIでの出力と集計

```powershell
python -B tools/sashiko-profile/cpu_profile/capture.py export --capture "$profileRun/cpu-profile/vulkan-4-yield/capture.json"
Get-ChildItem "$profileRun/cpu-profile/vulkan-4-yield/export" -Filter *.csv
```

exportは保存したmanifest/EXE/PDB/ETLのhashを照合し、installed AppLaunch profileのCPU定義から
重複metricを除き、`KeyColumnCount=0`でleaf-event出力を要求するprofileを生成する。
対象の正確な`name (PID)`でSampled/Preciseをfilterし、preciseにはOld/Newの両process/thread identityを残す。
installed WpaRuleMatchExporter profileのImages/Processesも同じ対象へ絞り、実load baseとimage/processの生存期間を出力する。
Imagesの`Start Address`は実load addressであり、`Default Start Address`やmanifestのpreferred baseと区別する。
filter後もanalyzerで対象PIDと窓を確認する。

既定ではxperfのtrace統計、sampling頻度、sampled関数、CSwitch、nanosecond単位のmarksと
raw-QPC/ETL時刻付きのheader限定dumpを保存する。marks/raw-headerの各コマンドはstdoutとstderrの合算を
8 MiBまでに制限し、上限超過では保持したprefixとstage失敗を残す。CSVや他のraw分析全体のhard quotaではない。
`export.json`に各stageの開始/終了、timeout/失敗、exit code、profile/CSV hash、観測できたloss fieldを残す。
生成profile、CSVヘッダー・単位・stack表現は使用WPT版の最初のETLで確認する。
未検証のprofileやfixture試験だけを実収集の受入にしない。
`--wpa-profile`で入力となるvendor profile、`--output`で新規出力先、
`--timeout-seconds`で各分析コマンドの上限（既定300秒、最大3600秒）を変更できる。

Ready Thread StackはWPA preciseのCSVを使う。追加のxperf `readythread -stacks`は
`--ready-stacks-fallback`を指定した場合だけ実行する。
一部のWPT版で実際に`0xc0000005`終了と大量のstdoutが発生したため、通常exportには含めない。
この追加分析の失敗を成功に置き換えず、rawログとstage結果を確認する。

symbol検索はmatching archiveとrun内のsymcacheを使う。`--microsoft-symbols`を明示したときだけ
Microsoft symbol serverを追加する。raw ETLには対象以外のsystem/process情報、path、stack等が含まれ得る。
ETL、PDB、cache、ログは`.tools/`にローカル保存し、自動uploadやGit追加は行わない。
共有時は含まれる情報と共有範囲を確認する。

CSVの実ファイル名を確認して`$sampledCsv`と`$preciseCsv`へ設定する。
handshakeを使った`profile_workload`では、[clock変換CLI](../../tools/sashiko-profile/cpu_profile/trace_clock.py)で
測定QPC窓をETL相対秒へ変換する。次はexportが保存したtext証拠を使い、ETLのhashを再検証する。
native分析コマンドは再実行しない。

```powershell
python -B tools/sashiko-profile/cpu_profile/trace_clock.py --capture "$profileRun/cpu-profile/vulkan-4-yield/capture.json" --header "$profileRun/cpu-profile/vulkan-4-yield/export/raw-header.stdout.txt" --statistics "$profileRun/cpu-profile/vulkan-4-yield/export/trace-statistics.stdout.txt" --marks "$profileRun/cpu-profile/vulkan-4-yield/export/markers.stdout.txt" --output "$profileRun/cpu-profile/vulkan-4-yield/clock.json"
$traceClock = Get-Content "$profileRun/cpu-profile/vulkan-4-yield/clock.json" -Raw | ConvertFrom-Json
$roiStartSeconds = $traceClock.roi.start_seconds
$roiEndSeconds = $traceClock.roi.end_seconds
```

同じimmutable ETLから生成したtext証拠を渡す。helperはcaptureの所有/成功状態、PID/QPC frequency、ETL hash、
header/statisticsのTrace Name、単一traceの明示的な`PerfCounter` clockを要求する。
raw QPCとETL nanosecondのpairを2種類以上の時刻で照合し、全pairが同じ起点を正確に示すことと、
QPC窓が観測したheader時刻の最小〜最大内にあることを確認する。
全TraceLengthへの包含を代用せず、clockや丸めでpairが一致しない場合も許容誤差で吸収しない。
起点と窓のexact rational fieldを正本にし、上の数値秒はanalyzerへ渡す近似値として扱う。

`--marks`を渡すと、この所有instanceのBEGIN/ENDがETL内に各1件だけあり、順序とQPC窓の外囲を満たすことも確認する。
省略時は実marker存在が未確認のままで、markerコマンドの終了codeから存在を推定しない。
出力は親の存在する新規JSONファイルとし、入力textのhashとloss情報を保持する。
欠けたloss fieldはunknownのままで、このclock変換だけではlossゼロやstack/symbolの網羅を受け入れない。
textのhash/Trace Nameは渡した証拠のidentityを残すもので、同じETLから生成した来歴はrun記録でも保つ。

このhelperはhandshake/QPC情報のある負荷だけを扱う。
`windowed`等の通常captureはstartup/warmup/teardownを含むため、Processes/Imagesの生存期間を確認し、
対象PIDの範囲内で選んだETL相対秒を`$roiStartSeconds`と`$roiEndSeconds`へ明示する。
起動/終了UTCや、QPC絶対tickを単に秒へ割った値からROIを推定しない。

```powershell
python -B tools/sashiko-profile/cpu_profile/capture.py analyze --capture "$profileRun/cpu-profile/vulkan-4-yield/capture.json" --sampled $sampledCsv --precise $preciseCsv --start-s $roiStartSeconds --end-s $roiEndSeconds --output "$profileRun/cpu-profile/vulkan-4-yield/summary.json"
```

analyzerはtarget PIDを抽出し、Count=1のleafイベント、明示的な単位、0x付きの実IPを要求する。
集約/subtotal、重複header/event、非有限数、逆転時刻、同じTIDの重複状態区間を拒否する。
使用版のbare timestamp列の単位を確かめた場合だけ`--timestamp-unit s|ms|us|ns`で指定する。
bare durationの単位を推測せず、sample weightは`Weight (ms)`または正規化した`weight_ms`を使う。
stackは明示したroot-to-leafの`stack_json`、または確認済みの`--stack-separator`でのみinclusive frame集計を行う。
vendor出力の表現がこの契約に合わなければ拒否原因とraw CSVを保持し、実出力を確認してadapterを更新する。

正規化CSVで使う必須列は次のとおり。`*_s`は秒、`weight_ms`はms、`count`は1とする。

| 表 | 正規化列 |
|---|---|
| sampled | `pid,tid,cpu,time_s,ip,module,function,count,weight_ms`。任意の`stack_json`はroot-to-leafの文字列配列 |
| precise | `pid,tid,cpu,count,last_switch_out_s,ready_time_s,switch_in_s,next_switch_out_s,previous_state,wait_reason,wait_stack,ready_stack`。任意の`old_pid,old_tid`はself-switchの識別用 |

sampleのCountは関数呼び出し回数ではなく標本数、Weightは実行中CPU時間の推定である。
selfはmoduleとfunctionを組にし、未知symbol/IPの費用も残す。
inclusiveは入力frame文字列への帰属で、recursive frameは一標本につき一度だけ加算する。
inclusive値の合計をCPU総時間にしない。標本timestampによる窓選択には境界の近似と短い処理の見落としがある。
preciseはRunning、実行可能だが未割当のReady、イベント待ちのWaitingを別々に窓へclipする。
Waitingはlast switch-out→readyをblocked、ready→switch-inをreadyとする。
Ready/Standby/DeferredReadyはlast switch-out→switch-inをreadyとし、過去のwakeに由来するReady Timeでblockedを作らない。
Old/Newのprocessとthreadが同一と明示されたself-switchだけは、そのeventのoff-CPUを0とする。
近接したtimestampだけから同一identityやself-switchを推定しない。
Waitingの待機理由/New Thread Stack、起床させた側のReady Thread Stack、runnable側のNew Thread Stackを分ける。
stackは状況の手掛かりであり、遅延原因を単独で証明しない。
不足した端点/状態は`unclassified_off_cpu_ms`やmissing-startとして残し、ゼロで埋めない。
coverage完了fieldは観測できた区間の分類であり、trace境界外や欠けた開始点まで計測済みとはしない。
TID再利用はそのIDの合計として残す。
複数threadの合計はwall timeを超え得る。通常のsleep/pacingもWaitingになり、長い待機だけでは欠陥と断定しない。

### 実IPからソース行を確認する

対象PIDと時刻に対応するImage_Loadの実ASLR baseを`$capturedImageBase`へ設定する。
manifestのPE preferred baseや、decoded関数の先頭アドレスで置き換えない。

```powershell
python -B tools/sashiko-profile/cpu_profile/symbolize.py --manifest "$profileRun/cpu-profile/builds/workload-profiling/manifest.json" --image-base $capturedImageBase --summary "$profileRun/cpu-profile/vulkan-4-yield/summary.json" --top 50 --output "$profileRun/cpu-profile/vulkan-4-yield/source.json"
```

matching EXE/PDBを再検証し、実sample IPから実baseを引いたRVAをLLVMへ渡す。
IP/RVA、sample weight、inline chain、filename/line、対象EXE外と未解決を分けて残す。
このhelperは指定したEXEだけを解決し、driver/DLL等の行情報を同じbaseへ結び付けない。
最適化やinlineにより行の意味は曖昧になり得る。既知RVAのoffline行解決はtoolの確認であり、
実サンプルで同じsource帰属が成立した証拠は実ETLから別途得る。

採用する測定では、status/trace統計のlost events/buffers、sample/stack数、symbol・行の解決率、
対象PID/生存期間/ROI、WPRmarkerとQPC窓の差を確認する。欠落fieldは未確認のまま残す。
`-tle`や`-tti`で欠落・時刻逆転を許可して正確な集計を主張しない。
ETW付き/なし、profiling/release、二API、4/256資源、poll方針を変えた比較は逐次実行し、
raw結果と測定条件、揺れ、未実行項目を[検証結果](../verification/current.md)へ記す。

CLI契約のCPU試験は実ETW/GPUを起動しない。

```powershell
python -B -m unittest discover -s tools/sashiko-profile/cpu_profile -p "test_*.py"
```

一次資料は[WPR CLI](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/wpr-command-line-options)、
[CPU分析](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/cpu-analysis)、
[WPA exporter](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/exporter)、
[LLVM symbolizer](https://llvm.org/docs/CommandGuide/llvm-symbolizer.html)を参照する。

## RenderDoc

採用版は**1.47 x64**。この環境では[公式portable ZIP](https://renderdoc.org/stable/1.47/RenderDoc_1.47_64.zip)を
`.tools/renderdoc/RenderDoc_1.47_64/`へ展開している。
版を更新するときは[公式リリース](https://github.com/baldurk/renderdoc/releases/tag/v1.47)と
[公式配布ページ](https://renderdoc.org/builds)から配布物と署名を取得する。

```powershell
& ./.tools/renderdoc/RenderDoc_1.47_64/renderdoccmd.exe version
```

このportable配置のcapture layerはregistryへ登録していない。
確認済みのVulkan Loader 1.4.341では、通常権限で起動するRenderDocへ
`VK_ADD_IMPLICIT_LAYER_PATH`を渡してmanifestを発見させる。
次の例は既存値を保ち、RenderDoc終了後に元へ戻す。

```powershell
if ($env:VK_IMPLICIT_LAYER_PATH) {
    throw 'VK_IMPLICIT_LAYER_PATH overrides the additional layer path; review the current loader settings.'
}
$rendererCapturePath = (Resolve-Path -LiteralPath './.tools/renderdoc/RenderDoc_1.47_64').Path
$rendererPreviousLayerPath = $env:VK_ADD_IMPLICIT_LAYER_PATH
try {
    $rendererLayerPaths = @($rendererCapturePath, $rendererPreviousLayerPath) |
        Where-Object { -not [string]::IsNullOrWhiteSpace($_) }
    $env:VK_ADD_IMPLICIT_LAYER_PATH = $rendererLayerPaths -join [IO.Path]::PathSeparator
    & (Join-Path $rendererCapturePath 'qrenderdoc.exe')
} finally {
    $env:VK_ADD_IMPLICIT_LAYER_PATH = $rendererPreviousLayerPath
}
```

RenderDocが対象プロセスへcapture有効化の環境変数を渡すため、
共通の開発環境へ`ENABLE_VULKAN_RENDERDOC_CAPTURE`を設定しない。
管理者権限のアプリでは環境変数によるmanifest指定が無視される。
この動作は[使用中のloaderの仕様](https://raw.githubusercontent.com/KhronosGroup/Vulkan-Loader/v1.4.341/docs/LoaderLayerInterface.md)を参照する。

qrenderdocから対象の描画・Compute実行ファイルを起動して捕捉し、
コマンド列、pipelineやbinding、buffer／imageの内容を確認する。
Presentを行わないoffscreenプログラムは、通常のPresent基準の捕捉トリガーでは範囲を決められない。
明示APIで捕捉する場合は`StartFrameCapture`／`EndFrameCapture`で対象区間を挟む。

[公式APIの推奨](https://raw.githubusercontent.com/baldurk/renderdoc/v1.47/docs/in_application_api.rst)に従い、
RenderDocから起動されたときに読み込まれたAPIを利用する。
通常実行や公開Renderer APIへRenderDocを必須依存として持ち込まない。
導入確認ではCLIとDLLのAPI取得に加え、子プロセスでinstance／deviceのcapture layer挿入を確認した。
実際のGPUキャプチャはまだ行っていない。
