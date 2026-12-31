# GPU と表示の受け入れ試験

<a id="管理下uniform-programの作成と受入"></a>

## 管理下資源Programの作成と受入

Graphのowned構成は、SDKやGPUを使わず次の例で確認できる。

```powershell
cargo run --locked -p sashiko-renderer-core --example graph_composition
cargo xtask test -p sashiko-renderer-core --test graph_shader_bindings
cargo xtask test -p sashiko-renderer-core --example graph_composition
```

例は利用側の関数に二段のsampled Rasterと中間画像を隠し、出力handleだけを返す。
短命draw/binding配列をGraphが所有し、用途とVertex/Fragment stageを実Programから導く。
これはCPU計画の例で、一般native graphics/dispatch実行やBloom処理の受入ではない。
現在の範囲と保証境界は[Graph設計](../design/rendergraph.md#program由来bindingとshader-stageのowned計画)を参照する。

native実行は`Graph::dispatch`と、実行前のCompute Program準備を使う。
`uniform_readback`と`storage_readback`は16-byte範囲、`sampled_readback`はRGBA8のnearest/clamp、
`sampled_float_readback`はRGBA16FとD32のFP32出力を確認できる。
資源の初期化はGraph上のupload、clear、またはProgramが保証する書き込みで行う。

レンダラーの GPU 試験と ABI 契約の回帰試験には[事前クック](shaders.md#sample-cook)したネイティブ両形式を使う。生成条件を更新した場合は[shader再生成](tooling.md)も実行する。

```powershell
cargo xtask shaders cook
cargo xtask shaders materials --project renderer
./xtask/shaders/core/test-managed-abi.ps1
./xtask/shaders/core/regenerate-dxil.ps1 -SdkRoot C:/VulkanSDK/1.4.341.1 -Verify
./xtask/d3d12-bindings/regenerate.ps1 -Verify
```

厳格構成と製品構成の実GPU受入は[owned Computeの二API手順](#owned-compute-acceptance)を使う。
結果・限界は[現在の検証状況](../verification/backends.md#managed-uniform)へ記録する。

<a id="runtime-capacity"></a>

## 準備容量と不足時の回復

`runtime::Runtime::new`またはWindows用の`Runtime::for_window`に、バックエンドを選ぶ
`RuntimeConfig`、共通の`RuntimeLimits`、資源とProgramの`WorkingSet`を渡します。
初期化の後も、登録済み資源のキーを保持したまま`Runtime::prepare_working_set`で作業セットを交換できます。
新しい作業セットの準備が成功した時点で、選ばれなかった未登録・使用終了済みの資源を解放します。
`FrameSubmission`の破棄はGPUを待機せず、受理済み作業は`poll_frame`または明示的な`wait_frame`で完了を確認します。
特定の投入結果は`wait_for_frame`で取得できます。他のフレームの結果は引き続き取得できます。
表示時は`WindowPresenter::prepare`の`Ready { extent, .. }`を使ってGraphを構築します。

通常frameでは準備済み容量を再利用します。`GraphPool`の`GraphCapacity`が宣言時の各上限を適用します。
`RuntimeLimits::graph`には同じ値を渡し、バックエンドの実行領域の準備に使います。
Vulkanの共有stagingとD3D12の転送領域はそれぞれ
`runtime::VulkanConfig`と`runtime::D3D12Config`で指定します。異なるサイズのbufferは、サイズごとに`ResourceClass::Buffer`として予約します。
buffer/画像classのcountはglobalな物理準備数で、execution数による自動乗算はありません。
`capacity.buffers`は各executionのlogical buffer operand数、`buffer_bytes`は最大logical sizeです。
同時保持数には記録中・GPU実行中だけでなく、未読CPU結果、export、import snapshotも含めます。
余裕を増やす操作は初期化・ロード・resize等の変更境界で行い、通常のsubmitに増設やwaitを隠しません。

Graphの`GraphError::capacity()`は不足した項目と`limit`／`required`を返します。
`runtime::ExecutionError`および両native runtimeのエラーも`capacity()`で共通の`capacity::RuntimeCapacityError`を返し、
`resource`と`recovery`を文字列照合なしで確認できます。byte容量の値はbyte、slot類は個数です。
値が判明しない場合や必要数がoverflowする場合は`None`であり、ゼロや確保成功の保証ではありません。

| `CapacityRecovery` | 次に行う操作 |
|---|---|
| `Prepare` | 不足しているworking setやProgramを、対応する明示準備APIで用意する |
| `Reconfigure` | 要求または設定上限を見直して再準備する。同じ要求のpollだけでは回復しない |
| `Poll` | 受理済みGPU／表示処理をpollし、完了した作業ownerを返してから再試行する |
| `ReleaseResults` | 未読readbackや計測結果を消費・返却する。GPU完了だけではその領域は戻らない |
| `ReleaseOwners` | 保持しているexport、snapshot、記録中資源等を返す。GPU側のownerは完了観測で退役させる |
| `Recreate` | 採番等の継続できない状態を持つ該当資源／Runtimeを明示的に再作成する |
| `RestartProcess` | process全体の採番を使い切ったため、処理を終了してprocessを再起動する |

回復方法は次のpollの成功や、必要なownerが自動的に返ることを約束しません。
特に`CapacityExhausted`を一律に再試行するloopは、未準備Programや固定byte上限超過で進行しなくなります。
必要な内容を消費してからownerを返し、同じ要求が上限を超える場合は明確なエラーとして扱います。
D3D12のbuffer／transfer byte上限はRuntime作成時の設定なので、画像working setだけの再準備では変わりません。

<a id="d3d12-tests"></a>

## M4のD3D12準備と実GPU受入経路

M4の実GPU受入は、現在利用できるWindows x64機（Core i5-14600KF、RTX 3060）で
VulkanとD3D12を逐次実行するローカル手順を採用します。
機材・実行の担当はリポジトリ管理者の `tsukushibito` です。
各実行では選択adapterとdriverを記録し、二APIが同じhardwareを使うことをLUIDで確認します。
現在のGitHub Actionsはbuild・Clippy・CPU試験を担当し、実GPU runnerは用意していません。
外部runnerの契約や常設サービスの導入は必要ありません。

`d3d12`はDevice・単一DIRECT queueと、共通Graphのtransient buffer upload・copy・readbackを提供します。
現在の画像、import／export、資源pool等の対応範囲と、process内で固定するnative診断設定の制約は
[D3D12 runtimeの設計](../design/implementation-policy.md#d3d12-runtime)を参照してください。

準備試験には通常のRust／MSVC環境に加えて、D3D12ランタイム、Windows Graphics Toolsの
Debug LayerとGPU-based validation（GBV）、Vulkan 1.3の実行環境とValidation Layerが必要です。
shader再生成の確認にはVulkan SDK **1.4.341.1**の固定toolを使います。
bindingsとshaderの生成手順・固定入力は[ツールガイド](tooling.md)を参照してください。
通常のRustビルドは管理下の生成物を使い、生成toolやSDKを要求しません。

Windowsの`d3d12`と`vulkan,d3d12`構成にも、実GPUを起動しない品質確認を実行します。

```powershell
cargo clippy --locked --workspace --all-targets --no-default-features --features d3d12 -- -D warnings
cargo xtask test --workspace --no-default-features --features d3d12
cargo clippy --locked --workspace --all-targets --no-default-features --features vulkan,d3d12 -- -D warnings
cargo xtask test --workspace --no-default-features --features vulkan,d3d12
```

両backend構成について、`development-validation,graph-diagnostics`を追加した構成も確認します。
CIはD3D12単独／Vulkan併用のrelease CPU試験、および独立したnative診断featureのcheckも実行します。
CPU試験・build CIの成功は実GPUの内容・同期確認と分けて扱います。

### 準備probe

実GPUの準備probeはignored試験として分離します。次のスクリプトはshader再生成一致を確認し、
対象のignored試験が存在することを検査してから、同じprobeを既定3回、同時実行せずに実行します。
64-bitのWindows PowerShell 5.1またはpwshで、リポジトリのルートから呼び出します。

```powershell
cargo xtask verify m4-preparation -SdkRoot C:/VulkanSDK/1.4.341.1 -Runs 3 -OutputDirectory "$taskRun/m4-preparation"
```

出力先は[課題の `$taskRun`](workflow.md#task-outputs) 配下で、新しいディレクトリを明示します。
`-OutputDirectory` を省く場合は `SASHIKO_ISSUE` を設定します。主作業ツリーの `task-runs/<課題ID>/m4-preparation-<実行ID>/` に記録します。既存ディレクトリへの上書きは拒否します。
`summary.json`にcommit・worktree差分の有無・OS／CPU・Rust／Cargo・実行者・tool引数・
Cargo.lockとshader生成物のSHA-256・関連するValidation環境変数を記録します。
`shader-verification.log`、`probe-inventory.log`、各回の`probe-NN.log`と`probe-NN.json`を保持し、
失敗した回もログと失敗理由を残します。実行の経過時間は準備手順の壁時計時間です。

probeの単独実行コマンドは次のとおりです。レポートを保存するときは
`RENDERER_M4_PREPARATION_REPORT`へ新しいJSON出力先を指定します。
反復スクリプトはこの環境変数を各回へ渡し、終了時に元の値へ戻します。

```powershell
cargo xtask test -p sashiko-renderer-core --lib --no-default-features --features vulkan,d3d12,development-validation ::d3d12_preparation_ -- --ignored --nocapture --test-threads=1
```

準備段階では実hardware adapterの照合、Device作成前のDebug Layer／GBV要求と診断interface、
最小のallocation作成、およびnative資源の終了までの診断を確認します。
検証設定の要求・成功したinterface照会・実際に取得できる設定情報は区別してレポートへ残し、
取得できない実効設定を推測で確認済みにしません。
GBVの実効は起動message ID1016の有効報告で確認し、原文をJSONへ保存します。
InfoQueueの既定storage filterも実際に取得し、INFO／MESSAGEだけを抑制することを検査してから解除します。
元のfilterと抑制数は保存し、追加抑制・メッセージ破棄・callback失敗をゼロとします。
filterを無視するcallbackはprocess寿命の同期済みログを使い、最終Device Releaseまで登録を維持します。
DXGIのglobal queueも全native所有者の解放後まで保持して確認します。
warning／error／corruptionはゼロを要求し、Vulkan側も終了後まで既存の厳格な診断条件を適用します。
tool・Debug Layer・実GPUの不足、LUID照合不能、probeの不在、JSON欠落を成功やskipへ置き換えません。

この準備probeはGraphの実行や二APIの画像等価性の受入には数えません。
buffer byteの受入は次節、新しい画像・寿命契約はB1〜B5の各実装段階で、
同じ入力・解像度・期待値と寿命／失敗条件を二APIで反復確認します。
各段階でraw byte／画像・差分、Graph条件、終了後の検証ログを同じ実行IDへ保存します。
CPU／GPU時間とメモリ比較は診断なしの別のrelease実行とし、GBV等を有効にした正しさ試験の時間を
性能値へ流用しません。両APIの対応する負荷と計測経路が揃うまで、性能比較は未実行として記録します。
実GPU試験・計測を並行実行せず、機材を使えない場合は受入未完了として理由を残します。

<a id="d3d12-buffer-acceptance"></a>

### D3D12のbuffer Graph実行

[公開APIの二API試験](../../crates/sashiko-renderer-core/tests/d3d12_graph.rs)は、一度compileした同じGraphを
実際のVulkan／D3D12 Deviceで逐次実行します。vendor／device IDと有効なLUIDを照合し、
部分範囲・複数copy・同一bufferの非重複copyを含むreadbackの全byteを期待値と両API間で比較します。
この段階はbufferの受入であり、画像・shaderのGBV実行や性能の優位を確認したとは扱いません。

厳格検証と製品構成の内容照合は、設定を切り替える同一processに混ぜず、別processで実行します。
D3D12のDebug Layer／GBV設定は最初のDevice作成前に固定する必要があります。
厳格検証ではD3D12のDebug Layer／GBVとVulkan Core＋SyncValの実効を確認し、
試験が所有する全native参照の解放後までwarning／error、corruption、callback失敗等がゼロであることを要求します。
前提不足、LUID照合不能、診断の実効未確認、試験・レポート不在は失敗です。

```powershell
cargo xtask test -p sashiko-renderer-core --release --test d3d12_graph --no-default-features --features vulkan,d3d12,development-validation m4_buffer_shared_graph_strict -- --exact --ignored --nocapture --test-threads=1
cargo xtask test -p sashiko-renderer-core --release --test d3d12_graph --no-default-features --features vulkan,d3d12 m4_buffer_shared_graph_shipping -- --exact --ignored --nocapture --test-threads=1
```

製品構成は追加検証・両native診断featureをコンパイル除外し、native検証の要求は`Disabled`です。
offのmonitorは診断を収集しないため、件数0を外部のLayer注入がなかった証明には使いません。
strictとshippingのどちらも最適化された通常のprepare／submit／wait／readbackを通します。

[反復スクリプト](../../xtask/verify/m4-buffer.ps1)は両構成のignored試験が存在することを確認し、
既定3回、strictとshippingを逐次実行します。buffer copyにはshader生成がないためSDKの引数は不要です。

```powershell
cargo xtask verify m4-buffer -Runs 3 -OutputDirectory "$taskRun/m4-buffer"
```

[課題の `$taskRun`](workflow.md#task-outputs) 配下で新しい保存先を指定します。
`-OutputDirectory` を省く場合は `SASHIKO_ISSUE` を設定します。主作業ツリーの `task-runs/<課題ID>/m4-buffer-<実行ID>/` に記録します。既存の証拠への上書きは拒否します。
`summary.json`、ignored試験のinventory・featureログ、各回の`strict-NN.json`／`.log`と
`shipping-NN.json`／`.log`に、source・差分状態・環境、実adapterと検証設定、全byte照合と終了後の診断を保存します。
単独実行時は`RENDERER_M4_BUFFER_REPORT`に新しいJSON出力先を指定できます。
レポートはログにも`M4_BUFFER_REPORT=`で出力します。

backend内の試験では未投入キャンセル・作成失敗の後始末、Fence完了と資源保持も確認します。
長時間耐久・VRAM飽和や性能閾値を、このbuffer機能の受入条件へ追加しません。
性能改善を主張するときの比較測定は、正しさの受入と別に実施します。

<a id="owned-raster-acceptance"></a>

### owned Rasterの二API受入

[公開API試験](../../crates/sashiko-renderer-core/tests/raster_graph.rs)は同じowned Graphの複数draw、color-only、
depth付きcolor、depth-only、draw別Uniform/画像/samplerとRGBA16Fを二APIで逐次実行します。
公開標準パスによる同geometry prepass後のLoad／等深度描画／depth非更新と、
非照明の forwardの0 draw clear・二段画像copyのpost・HDR出力copyも同じfixtureで確認します。
さらに[標準構成fixture](../../crates/sashiko-renderer-core/fixtures/standard_fixture.rs)で、
非照明の forward直接、identity post、利用側多段Computeのpost、標準パスと同じComputeの直接合成を比較します。
3×7のRGBA16Fに既存の利用側sampled乗算／storage加算shaderを接続し、
無効・乗算→加算・加算→乗算・追加加算、draw数0／1／4／2と定数を変えます。
同じ入力のrecipeと直接合成は同じ全画素byteを要求し、使わないpost枝は通常のcullingへ任せます。
vendor/device IDとLUIDを照合し、全readback byteを独立期待値とAPI間で比較します。
Runtime/公開planの破棄後もcompletion/readbackの所有連鎖を維持し、D3D12のprepare/cancel、
後半drawの不正index拒否後の再利用、保持中tokenによるbackpressureも確認します。
tiny fixtureでhostから完了を観測する前に破棄する試験であり、破棄時点でGPUが実行中だったという主張はしません。

D3D12のindex内容追跡は`D3D12FrameCapacity::provenance_segments_per_resource`（既定64）で、
操作数・draw数と独立して予約します。buffer-onlyと完全な不変mesh要約だけなら0を指定でき、
任意upload/copyのslice数が容量を超える場合は`CapacityExhausted`です。上限変更は明示準備境界で行います。
backend内の`d3d12_shared_buffer_scopes_preserve_clear_results`と
`d3d12_index_provenance_capacity_rejects_and_recovers`は、共有Vertex/Index/Uniformの用途合成と次passへの分離、
容量0/1での拒否・cancel・再試行・Graph pin返却を確認するignored実GPU回帰です。
以下の二API受入と同じstrict／shippingのfeature集合で`--lib <試験名> -- --ignored --nocapture --test-threads=1`を使い、
設定ごとに別processで実行します。

```powershell
cargo xtask test --release -p sashiko-renderer-core --test raster_graph --no-default-features --features vulkan,d3d12,development-validation,graph-diagnostics owned_raster_common_graph_strict -- --exact --ignored --nocapture --test-threads=1
cargo xtask test --release -p sashiko-renderer-core --test raster_graph --no-default-features --features vulkan,d3d12 owned_raster_common_graph_shipping -- --exact --ignored --nocapture --test-threads=1
```

`RASTER_GRAPH_REPORT`に条件・内容・実効native検証と最終解放後の診断を出力します。
strictはCore＋SyncVal／Debug Layer＋GBV、shippingはRenderer追加検証と専用診断を除外しnative `Disabled`を要求します。
設定は別processで切り替え、前提不足をskipしません。診断なしの件数0は外部Layer注入不在の証明には使いません。

全画面描画は、頂点資源なしのProgramをindexed描画と同一パスに混ぜ、7×5の全画素と描画順を両APIで照合します。
テストのvertex shaderを更新する場合は、固定SDKの生成手順に`-Fullscreen`を指定します。

```powershell
./crates/sashiko-renderer-core/tests/support/shaders/custom_raster-regenerate.ps1 -Fullscreen -SdkRoot C:/VulkanSDK/1.4.341.1 -Verify
cargo xtask test --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,development-validation --test fullscreen -- --ignored --nocapture --test-threads=1
cargo xtask test --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12 --test fullscreen -- --ignored --nocapture --test-threads=1
```

独自Rasterの公開契約は[`custom_raster`](../../crates/sashiko-renderer-core/tests/custom_raster.rs)と
[利用側fixture](../../crates/sashiko-renderer-core/fixtures/custom_raster_fixture.rs)で確認します。
この試験は`RasterProgramDescriptor`の静的取込を使います。外部ファイルから読み込む場合は
[実行時の取込手順](rendering.md#runtime-shader-import)を参照してください。
24-byte頂点、32-byteのVS／FS inline定数、三groupの疎なUniform／StorageRead／画像／sampler bindingを使い、
非照明の forward直接・postの独自Raster交換・標準opaque＋独自半透明＋標準出力copyを同じ入力で比較します。
straight／premultiplied alpha・加算・置換、draw順、depth testとwriteなしを独立の全画素期待値で照合します。
標準meshの定数は`RasterParameters::new(...).unwrap().into()`、独自定数は
`RasterConstants::new(&words)`を使います。後者は有限値の意味検証を行わず、trusted shaderは全許容word値で範囲安全である必要があります。

外部ファイルのRasterとComputeを実GPUで確認するには、次のテストを両構成で逐次実行します。

```powershell
cargo xtask test --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,development-validation,graph-diagnostics --test fullscreen --test compute_graph runtime_loaded_ -- --ignored --test-threads=1
cargo xtask test --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12 --test fullscreen --test compute_graph runtime_loaded_ -- --ignored --test-threads=1
```

通常ビルドはチェックイン済みartifactを使い、shader compilerを要求しません。
shader変更時は[固定SDKの生成手順](tooling.md)に加え、利用側fixtureの全artifactを再生成・照合します。

```powershell
./crates/sashiko-renderer-core/tests/support/shaders/custom_raster-regenerate.ps1 -SdkRoot C:/VulkanSDK/1.4.341.1 -Verify
```

```powershell
cargo xtask test --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,development-validation --test custom_raster -- --ignored --nocapture --test-threads=1
cargo xtask test --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12 --test custom_raster -- --ignored --nocapture --test-threads=1
```

同fixtureの変動frame全体を独立processで計測するときは、次のmodeを使います。
24 warm-up＋24測定frame、3 pendingと3保持結果を使い、readback・poll／退役・全slotの返却まで測ります。
診断ありbaselineはfeatureへ`development-validation,graph-diagnostics`を追加し、`--baseline`を渡した別processで実行します。
初期化／明示Program集合の変更時のpipeline・descriptor準備は通常frameと分けます。

```powershell
cargo xtask bench -p sashiko-renderer-core --no-default-features --features vulkan,memory-profiling --bench frame_memory -- vulkan-custom-raster
cargo xtask bench -p sashiko-renderer-core --no-default-features --features d3d12,memory-profiling --bench frame_memory -- d3d12-custom-raster
```

通常フレームのヒープ/native作成・破棄はlibtest外の独立processで別に測定します。
`frame_memory`の`vulkan-raster`/`d3d12-raster`は明示準備後に入力・draw数・Program・attachmentを変え、
Graph構築からreadback消費・全token返却までを連続窓に含めます。診断ありは
`development-validation,graph-diagnostics`を追加した別buildへ`--baseline`を指定して別計測します。
`--baseline`だけで診断featureを有効化するものではありません。

```powershell
cargo xtask bench -p sashiko-renderer-core --no-default-features --features vulkan,memory-profiling --bench frame_memory -- vulkan-raster
cargo xtask bench -p sashiko-renderer-core --no-default-features --features d3d12,memory-profiling --bench frame_memory -- d3d12-raster
```

<a id="general-resource-acceptance"></a>

### 一般資源・履歴の二API受入

[`general_resources`](../../crates/sashiko-renderer-core/tests/general_resources.rs)は、同じ利用側のowned Computeと
標準opaqueパスをVulkan／D3D12で逐次実行する。初回／reset／resize、3未完了Graphの履歴chain、
一般buffer・HDR画像の更新／delete、重複import、read-only snapshotの再利用、古いrevisionの拒否、
importしたvertex/indexとattachment Loadを全画素照合する。D3D12はprepare後の更新拒否、未投入cancel、
二つ目のexport range token取得失敗後の回復も確認する。
`support/general_working_set.rs`は、返却済みの変更境界で登録buffer／画像をdeleteせず、
resizeとProgram追加を同じ利用側処理で両APIへ実行する。新classから省いた登録画像のstorage read/write、
以前compileしたread-only plan、index provenance、6-entry上限での反復変更と準備失敗後の内容を照合する。
export付きsubmissionを保持したときの交換拒否、buffer snapshotの最後のcloneを保持したままの交換と通常返却時の確保／解放ゼロも確認する。

```powershell
cargo xtask test --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,development-validation,memory-profiling --test general_resources general_resources_strict -- --exact --ignored --nocapture --test-threads=1
cargo xtask test --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,memory-profiling --test general_resources general_resources_shipping -- --exact --ignored --nocapture --test-threads=1
```

`GENERAL_RESOURCE_REPORT`はadapter/LUID、履歴9出力の全byteと最終native解放後の診断をJSONで出す。
shippingの`GENERAL_RESOURCE_MEMORY`は各APIの24 warm-up＋24変動frameで、build/compile/prepare/record/submit、
Fence完了、readback、delete、plan/result/metadata返却を測る。履歴値と不要枝を変更し、固定plan再生を条件にしない。
libtest内の専用逐次窓で測るため、下記の独立processによる混合描画／Computeメモリゲートも保持する。
timeout／Signal失敗と部分native作成失敗は既存CPU注入／実GPU寿命回帰を併用し、
実OOM・Device removalを意図的に発生させた証拠とは区別する。

<a id="owned-compute-acceptance"></a>

### owned Compute・画像copyの二API受入

[公開API試験](../../crates/sashiko-renderer-core/tests/compute_graph.rs)は利用側のレビュー済みshaderを
`ComputeProgramDescriptor`のunsafe境界で取り込み、同じowned Graphを二APIで逐次実行する。
3×7のRGBA16F入力にsampled画像＋Uniformの乗算、storage画像＋GPU生成StorageRead bufferの加算を
1/2/3段で接続し、画像copy、FP32 sample、buffer dispatchとcopyの計4出力・416 byteを
独立期待値とAPI間で全byte照合する。4×4 local sizeの端数guardを含み、effect列挙は増やさない。
固定sampleの座標がtexel境界に当たらない寸法を選び、画像の許容差を広げて通さない。

```powershell
cargo xtask test --release -p sashiko-renderer-core --test compute_graph --no-default-features --features vulkan,d3d12,development-validation,graph-diagnostics native::owned_compute_common_graph_strict -- --exact --ignored --nocapture --test-threads=1
cargo xtask test --release -p sashiko-renderer-core --test compute_graph --no-default-features --features vulkan,d3d12 native::owned_compute_common_graph_shipping -- --exact --ignored --nocapture --test-threads=1
```

`COMPUTE_GRAPH_REPORT`へ実adapter/LUID、入力条件、全readback byte、実効検証と最終native解放後の診断を出す。
strictとshippingは別processで実行する。未準備Programと画像class不足を独立に拒否し、
明示準備・容量変更後のcancel/再試行、公開plan/runtimeの先行破棄と結果消費までの保持も確認する。
CPU試験は未初期化storage read、重複subresource、短いABI、不正dispatch/format/extentと構築失敗後の再試行を扱う。
shader自体の安全性はunsafe取込のレビュー責務であり、reflectionだけで証明しない。

定常メモリはlibtest外の独立processで測定する。明示準備後に24 warm-up＋24変動frame、
3 in-flightと3保持結果、入力値・Uniform offset・storage dispatch数・ping-pong bindingを変える。
Graph構築から全readback消費・poll/retire・全plan/result/Graph slot返却までを連続窓に含める。

```powershell
cargo xtask bench -p sashiko-renderer-core --no-default-features --features vulkan,memory-profiling --bench frame_memory -- vulkan-compute
cargo xtask bench -p sashiko-renderer-core --no-default-features --features d3d12,memory-profiling --bench frame_memory -- d3d12-compute
```

標準構成の混合Raster／Computeを計測するときは、同じフレーム全体の計測基盤へ
上記の標準構成fixtureを接続した次のmodeを使います。各APIの24 warm-up＋24 frameで、
4出力・672 byte／frameを照合し、3 pendingと3保持結果、全slotの返却まで含めます。
Raster用draw／attachment、vertex/index bufferとprovenance、画像classと両種のProgramは準備境界で予約します。

```powershell
cargo xtask bench -p sashiko-renderer-core --no-default-features --features vulkan,memory-profiling --bench frame_memory -- vulkan-standard
cargo xtask bench -p sashiko-renderer-core --no-default-features --features d3d12,memory-profiling --bench frame_memory -- d3d12-standard
```

診断baselineは各backendのfeatureへ`development-validation,graph-diagnostics`を追加した別buildで、
同じmodeへ`--baseline`を渡す。製品／診断の各API計4 processを逐次実行し、startup/shutdownの正の対照と
`FRAME_MEMORY_REPORT`を保存する。確保回数とbyte、native作成/破棄・descriptor確保解放とresetを区別する。
時間計測の拡張、import/export、表示、Bistro/Bloomアルゴリズムをこの受入へ含めない。

<a id="vulkan-tests"></a>

## 実Vulkan試験

実 Vulkan 試験は `#[ignore]` で分離し、明示実行します。
実行時の前提が不足しているときは失敗させます。実機を使えず試験を実行できなかった場合は、その理由と未確認の範囲を記録します。
`--features vulkan`はビルド対象を増やす指定で、GPU試験の実行指定とは別です。
正しさ試験をまとめて実行する場合は、関数名の`::vulkan_`で絞ります。
後述の性能試験はこのfilterに含まれません。

```sh
cargo xtask test -p sashiko-renderer-core --no-default-features --features vulkan,development-validation,graph-diagnostics ::vulkan_ -- --ignored --nocapture --test-threads=1
```

一部だけを確認するときは、上の`::vulkan_`を次のfilterへ置き換えます。

| 対象 | filter |
|---|---|
| Instance初期化・診断・部分失敗 | `backends::vulkan::instance::tests::vulkan_instance_` |
| Device・単一キュー | `backends::vulkan::device::tests::vulkan_device_` |
| VMA buffer・CPUアクセス | `backends::vulkan::buffer::tests::vulkan_buffer_` |
| buffer転送・完了待ち | `backends::vulkan::transfer::tests::vulkan_transfer_` |
| VMA imageの作成・所有 | `backends::vulkan::image::tests::vulkan_image_` |
| 画像転送・再利用 | `backends::vulkan::transfer::image::tests::vulkan_image_transfer_` |
| 実行資源の再利用 | `::vulkan_execution_pool_smoke` |
| 共有staging・転送バッチ | `::vulkan_batch_smoke` |

### RenderGraphとヘッドレス描画

Graphの宣言・解析と公開APIのintegration testは既定のCPU構成で実行できます。
producer・不要パス除去・Attachment・import/exportの契約は
[RenderGraphの設計](../design/rendergraph.md)を参照してください。
Vulkan環境では、ウィンドウなしで次の例を実行できます。

```powershell
cargo run --locked -p sashiko-renderer-core --features vulkan,development-validation,graph-diagnostics --example headless -- "$taskRun/m2.ppm"
```

出力先の親ディレクトリは事前に用意します。
例は近い赤い三角形と遠い緑の三角形を描き、invertと赤青入れ替えの2つのComputeを経て、
同じ形式の最終画像へコピーします。中央が黄色、背景が白であることを確認してPPMへ保存します。
PPMは表示用のsRGB変換をしていないlinear RGBのデータであり、画面出力の色管理は含みません。
資源の作成・投入は明示的で、CPUの完了待ちは最後のreadback境界にあります。

<a id="frame-loop"></a>

### フレーム進行・エンジン入力

持続的なフレームループには`VulkanRuntime::submit_frame`と`poll_frame`を使います。
容量回復やreadbackを明示的に待つ場合は`wait_frame(timeout)`で一件の完了結果を受け取ります。
返された`FrameSubmission`はメタデータで、dropしても待機しません。
Runtimeが未完了処理を所有し、容量不足なら利用側がpollや明示待機を選びます。
readback結果は`FrameCompletion::result`から消費でき、未読結果の保持中にも完了済みnative資源を再利用できます。
終了時の`drain_frames(timeout)`は結果を破棄するため、必要な結果を先に受け取ります。

`geometry::MeshRegistry`はGPUなしでメッシュの版を管理し、UnlitのView・Drawは `sashiko_renderer_pbr::techniques::unlit` で捕捉します。
`VulkanEngine`は外部で作ったsnapshotを上限付きGPU mesh cacheと通常のGraphへ接続します。
`MeshCacheConfig`で常駐件数・論理byte数・未回収upload数を指定します。
`prepare_snapshot(snapshot, non_mesh_resources)`／`poll_uploads`で分割転送を進め、必要なら`wait_uploads(timeout)`で明示的に待ちます。
第二引数はmesh以外に残す登録容量で、buffer-onlyでは0、現行の標準color/depth構成では2を指定します。
`Ready`は全uploadの受理済みを表し、GPU完了を待たずにbuild、compile、submitへ進めます。
`unload_mesh`はCPU assetを削除せずGPU常駐を解除します。準備済みframeと未完了GPU参照は保護します。
利用側が構成する場合は`begin_graph()` → 必要な`connect_snapshot()` → 公開Graph操作 →
`compile()` → `submit_graph()`を使います。snapshotなし、複数View、任意の画像/buffer出力も同じ入口です。
一画像の出力と解放をまとめる場合は構成後に`select_output(image, readback)`を選び、`submit_frame`へ渡します。
`Graph::raster`で描画先とLoad/Storeを指定し、クロージャ内で接続済みのdraw列を登録します。
次の例では、接続leaseを構築後に返せます。

```rust,ignore
graph.raster("opaque", attachments, |raster| {
    raster.draw(&program, inputs.draws())
})?;
```

mesh inputは読み取り専用で直接exportできません。必要な変更・exportは独立bufferへのcopy後に行います。
`sashiko_renderer_pbr::techniques::unlit::forward`の出力を標準または独自の後処理へ直接つなげます。
`sashiko_renderer_pbr::passes`のopaqueやdepth prepassを直接組み合わせることもできます。
出力handleから必要な消費方法を選び、同formatの別画像に保存する場合は`Graph::copy_image`を使います。
API例・Load/Store・任意depth・色／深度規約は[標準部品の契約](../design/rendergraph.md#公開標準パスと標準グラフ)を参照してください。
同geometry prepass後には`OpaqueDepth::Prepassed`とdepth Loadを使い、`mesh_prepassed`／`mesh_hdr_prepassed`も明示準備します。
`sashiko_renderer_pbr::techniques::unlit::snapshot::build_vulkan`も公開の非照明用 forwardを呼び、
custom passは描画後の同寸linear RGBA8画像にGraph操作を追加する構築時の拡張です。
返した画像を直接exportし、無変換の全画面copyを追加しません。
出力はconsumer投入後に`release_output`で解放します。callerがimportした出力の登録は維持します。
任意shaderや生CommandBufferを受け取るAPIではありません。
詳細は[Graphの契約](../design/rendergraph.md#エンジン入力と標準描画)を参照してください。

入力接続・任意出力の実GPU受入は、snapshotなしCompute、同mesh旧新版の複数View、HDR全画素、
cancel、readonly、出力解放権限を通常経路とCore/SyncVal有効経路で確認します。

```powershell
cargo xtask test --release -p sashiko-renderer-core --test engine_graph --no-default-features --features vulkan,development-validation,graph-diagnostics caller_composed_engine_graph_strict -- --exact --ignored --nocapture --test-threads=1
cargo xtask test --release -p sashiko-renderer-core --test engine_graph --no-default-features --features vulkan caller_composed_engine_graph_shipping -- --exact --ignored --nocapture --test-threads=1
```

次の例は標準描画、外部custom処理、1×1の履歴chainを同じGraphで動かします。
`frame_loop`と`engine_workloads`の構築例は、`begin_graph`／`connect_snapshot`から
公開`graphs::forward`を呼び、合成後の`select_output`へ接続します。
入力leaseを構築後に返し、compile・submit・履歴・結果回収は同じ公開経路を使います。
`--churn`はCPU入力の更新・削除も行い、各frameの画像と履歴を照合します。
完了済みreadbackを一件遅らせて消費し、3件まで未回収frameを保持します。

```powershell
cargo run --locked -p sashiko-renderer-core --no-default-features --features vulkan,development-validation --example frame_loop -- --verify "$taskRun/frame-verify.json" --churn --ppm "$taskRun/frame.ppm"
```

JSONには終了後のValidation件数とCore／SyncValの実効設定を含めます。
情報が認識できない場合も成功扱いにしません。PPMはlinear RGBです。

<a id="windows-presentation"></a>

### Windows表示

`presentation`はWindow依存だけを追加します。Vulkan／D3D12も明示的に選び、両方をビルドした場合は
`--api vulkan|d3d12`で選択します。既定はコンパイル済みのVulkan、VulkanがなければD3D12です。
指定したAPIが未コンパイルなら失敗し、別APIへ黙ってfallbackしません。
winitのevent loop・camera・入力は例側が所有し、ライブラリは`Arc<Window>`をnative表示所有者とともに保持します。

```powershell
cargo run --locked -p sashiko-renderer-core --no-default-features --features vulkan,presentation --example windowed -- --api vulkan
cargo run --locked -p sashiko-renderer-core --no-default-features --features d3d12,presentation --example windowed -- --api d3d12
cargo run --locked -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation --example windowed -- --api d3d12 --vsync off --graph custom
```

Vulkanには同一Graphics＋Compute＋present queue、EXT swapchain maintenance1等の依存extension／feature、
SRGB_NONLINEARのRGBA8／BGRA8_SRGBとOPAQUE合成が必要です。D3D12はDIRECT queueとDXGIのflip-discardを使い、
RGBA8_UNORMのbackbufferへSRGB RTVを作成します。
必要な機能がなければ理由を示して停止します。別のキューを使ったり、WSI の拡張や色変換を省いたりはしません。

どちらもウィンドウと同寸法の表示リニア画像を読み取ります。入力は単一サンプル、1 ミップ、1 レイヤーです。
`windowed` では RGBA8 を使います。[表示直前の画像の試験](../../crates/sashiko-renderer-pbr/tests/window_capture.rs)では
RGBA16F も使い、暗部の階調、FXAA、深度の同時取得、サイズ変更後の読み戻しを確認します。

VSyncは既定ON。`--vsync on|off`で起動時に選び、Vキーで変更します。
OFFにはVulkanのIMMEDIATE、DXGIのtearing capabilityが必要で、未対応要求は既存設定を維持して失敗します。
タイトルの要求設定と、prepare後に反映されるnative状態、実際のcompositor／driverの表示挙動は区別します。

同じ常駐cube meshと入力行列から、`--graph standard`は`sashiko_renderer_pbr::techniques::unlit::forward`、
`--graph custom`は利用側のRasterと明示的な出力copyを使います。backendごとにGraphを実装し直しません。
操作はWASDで前後左右、Q／Eで上下、Shiftで加速、右mouseで視点操作、Tで固定巡回、Escで終了です。
focusを失うと押下状態とmouse操作を解除し、復帰直後の長いdeltaを移動へそのまま適用しません。
`--tour`は受理frame番号を基準に固定巡回します。CPU実行速度やVSyncが違っても同じ番号に同じcameraを渡せます。

```powershell
cargo run --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation,development-validation,graph-diagnostics --example windowed -- --api vulkan --smoke
cargo run --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation,development-validation,graph-diagnostics --example windowed -- --api d3d12 --smoke
cargo run --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation --example windowed -- --api vulkan --tour --verify --frames 24
cargo run --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation --example windowed -- --api d3d12 --tour --verify --frames 24
cargo xtask test --release -p sashiko-renderer-pbr --features vulkan,d3d12,presentation,development-validation,graph-diagnostics,memory-profiling,quality-capture --test window_capture -- --include-ignored --test-threads=1 --nocapture
```

`--smoke`は最初の5 frameで共通入力controllerへ移動・相対mouse・右ボタン解放・focus lossを再生し、
そのcameraを実際のGraphへ渡します。移動／視点変更によるreadback digest変化と、
右ボタン解放後の移動継続・focus loss後の停止を`input_replay`欄で確認します。
続いて固定巡回、連続resize、VSync往復、最小化・復帰、pending所有を残した終了を有限回で実行します。
入力再生中は周囲のdesktop入力をcontrollerへ混在させません。OSへの入力注入やWindowsからwinitへの配送を検証する試験ではありません。
`--verify`はsource画像のreadback、独立したpalette／geometry条件とframeごとのdigestを記録します。
両APIへ同じextent・camera番号・Graph構成を渡して比較し、画面上のscanoutの全byte照合とは区別します。
受入時だけreadbackを追加するため、通常利用や時間測定へ無条件のreadbackを強制しません。
D3D12のこの例は1結果あたり16 MiBのreadback領域をRuntime作成時に準備します。
resize後のRGBA8画像が生byte数だけでこの上限を超える場合は、GPU作業の準備前に
要求byte／上限byte付きで失敗します。native row pitchの整列による超過も恒久的な上限不足として扱い、
同じ要求の再試行を続けません。大きな検証画像を使う場合は明示した準備容量を変更します。
終了後の`WINDOWED_ACCEPTANCE` JSONに設定、frame入力、内容digestとnative診断の実効状態を記録します。

表示前は`prepare`を進め、readyな`extent`でGraphを構築します。
`NotReady`ではpoll後に再試行します。容量不足は[回復方法](#runtime-capacity)を確認し、
この例がpoll・結果消費・owner返却で回復できるbackpressureだけを再試行します。
未準備や固定上限超過は理由を出して失敗し、通常経路にwait／増設を加えません。
`Suspended`はゼロextentからの復帰を待ちます。`RecreateRequired`は変更予約、`Recreated`は変更完了です。
表示submit受理後はsource登録を解除でき、native側がGPU使用終了まで所有します。
`NotReady`でも先のfullscreen submitがpendingの場合があり、未投入rollbackを推定しません。

Vulkanの旧世代はGPUとpresent fenceの両方で退役させ、明示した保守境界で回収します。
DXGIは同じHWNDの一つのchainを、GPU完了とbackbuffer参照解放後にresizeします。
DXGIのqueue markerやVulkanのpresent fenceを画面への表示完了とは数えません。
正常終了ではGraph結果・exportを返し、Presenterを明示closeし、最終native所有者を破棄してからmonitorを確認します。
strictはCore＋SyncVal／Debug Layer＋GBVの実効とwarning／error／corruption／callback失敗ゼロを要求します。
製品相当は追加診断をコンパイル除外し、native Disabledのreleaseを別processで実行します。

共通 API の複数ウィンドウ試験では、エンジン所有の HWND 二枚に同じ登録済み画像を表示します。
最初のウィンドウを閉じた後も、残りの Presenter と資源登録を使用できることを確認します。

```powershell
cargo xtask test --release -p sashiko-renderer-core --test host_windows --no-default-features --features vulkan,d3d12,presentation,development-validation -- --ignored --test-threads=1
cargo xtask test --release -p sashiko-renderer-core --test host_windows --no-default-features --features vulkan,d3d12,presentation -- --ignored --test-threads=1
```

提示間隔の試験は同じコマンドの `--test host_windows` を `--test frame_pacing` に替え、`--ignored` の後に `--nocapture` を加えます。
描画 2 枠のまま、既定・待ち時間ゼロ・期限付きの順に切り替え、再試行中の画像の保持と各 GPU 提出の一度だけの回収を確認します。
DXGI が非表示の窓への提示を受理しない場合も、未受理の要求を取り消して回収を検査します。表示可能なデスクトップでは各 API の `presents accepted` も全件であることを確認します。

既存のVulkan WSI受入も保持します。同じsourceの再present、取得後取消、旧世代の保持、
複数pendingと保持readback、全owner返却を通常frameのメモリ窓まで確認する試験です。

```powershell
cargo xtask test --release -p sashiko-renderer-core --lib --no-default-features --features vulkan,presentation,development-validation,graph-diagnostics vulkan_presentation_graph_resize_cancel_and_pending_shutdown -- --ignored --nocapture --test-threads=1
cargo xtask test --release -p sashiko-renderer-core --lib --no-default-features --features vulkan,presentation vulkan_presentation_graph_resize_cancel_and_pending_shutdown -- --ignored --nocapture --test-threads=1
```

D3D12の独立した実Window試験も、同じstrict／shippingの区別で実行します。
resize／VSync／最小化復帰／取得後cancel／pending終了と、18 source・36 presentの全lifecycleを扱います。
`memory-profiling`付きでは通常窓のRust確保・再確保・解放とnative作成・破棄を検査します。
各Window試験は独立processで起動します。winitは一processで複数event loopを作成できないため、両APIの試験を一つのfilterへまとめません。

```powershell
cargo xtask test --release -p sashiko-renderer-core --lib --no-default-features --features d3d12,presentation,development-validation,graph-diagnostics,memory-profiling d3d12_windowed_resize_cancel_pending_shutdown_and_frame_memory -- --ignored --nocapture --test-threads=1
cargo xtask test --release -p sashiko-renderer-core --lib --no-default-features --features d3d12,presentation,memory-profiling d3d12_windowed_resize_cancel_pending_shutdown_and_frame_memory -- --ignored --nocapture --test-threads=1
```

共通の契約は[Graphの表示接続](../design/rendergraph.md#windows-presentation)、nativeの根拠は
[Vulkan](../design/vulkan.md#windows-presentation)と[D3D12](../design/implementation-policy.md#d3d12-presentation)を参照します。

## 診断ログと生成物

ライブラリは`tracing`へログを発行し、global subscriberや出力先を設定しません。
実Vulkan試験の既定filterは`renderer=info,sashiko_renderer_core::vulkan::validation=warn`です。
`--nocapture`で成功時も表示できます。詳細な転送ログは`debug`で有効になります。

```powershell
$rendererPreviousRustLog = $env:RUST_LOG
try {
    $env:RUST_LOG = 'renderer=trace'
    cargo xtask test -p sashiko-renderer-core --no-default-features --features vulkan,development-validation,graph-diagnostics ::vulkan_ -- --ignored --nocapture --test-threads=1
} finally {
    $env:RUST_LOG = $rendererPreviousRustLog
}
```

表示filterにかかわらず診断の全重要度を受信・集計します。
問題メッセージはID・本文・対象操作とともに確認し、終了中の診断も含めて判定します。
callbackから呼ばれるsubscriberはVulkan APIへ再入してはいけません。
保持上限やエラー時の所有契約は[Vulkan基盤の設計](../design/vulkan.md)を参照してください。

`target/` と外部ツールのローカル配置先 `.tools/` は Git 管理対象外です。
現在の設定・結果は対応する文書を更新し、過去版の記録はGit履歴から参照します。
