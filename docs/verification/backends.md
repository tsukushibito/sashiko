# Vulkan・D3D12 の実行と表示の検証

[Windows の表示](#windows-display)、[一般資源の更新・退役](#resource-update)、[Compute と画像コピー](#native-compute)、[Raster と画像転送](#native-raster)は各機能の導入時の確認範囲を示す。
[クレート間の実機試験](runtime.md#crate-integration)では、複数の機能を組み合わせた経路も確認した。

<a id="windows-display"></a>

## 二APIのWindows表示・自由カメラ・通常frame計測

`sashiko-7ft.2.6`。共通の`PresentationConfig`／`PresentOutcome`とアプリ所有のevent loopを使い、
同じ公開標準forwardまたは独自GraphをVulkan WSI／D3D12 DXGIへ接続した。
`presentation`はAPI選択と独立し、D3D12単独の表示にもVulkanを要求しない。
契約と選択理由は[表示の独立性](../design/implementation-policy.md#122-presentationの独立性)、
再実行は[Windows表示](../development/gpu-tests.md#windows表示)を参照する。

Windows x64、Rust 1.99.0、RTX 3060／driver 610.88、同一LUID。
GPU作業は逐次実行し、時間計測の最終runはビルド・他の検証を並行させずに実行した。

| 確認 | 結果 |
|---|---|
| 同じ入力・二構成 | 標準forward／独自Raster＋標準outputを、両API・strict／shippingで各24 frame実行。全画素のdigest、既知palette、左上clear画素、可視geometryを照合し、8経路が完全一致 |
| 自由camera入力 | 共通controllerへ5段の移動・相対mouse・右ボタン解放・focus lossを再生し、変更したcameraで実GPU描画。両API・両構成で移動／視点変更のdigest変化、mouse解放後の移動継続、focus loss後の停止を確認 |
| Window寿命 | 両API・両構成の24 frame smokeで3回resize、VSync往復、最小化・復帰、最終present直後の終了を実行。native fixtureでは取得後cancel、再present、未回収のpresent所有、runtime先行破棄と最終closeを確認 |
| strict／shipping | release＋Core/SyncVal／Debug Layer＋GBVと、追加検証・専用診断をコンパイル除外したnative Disabledを独立processで実行。strictは最終native解放後もwarning／error／corruption／callback失敗ゼロ |
| 通常frameメモリ | 各API・各構成の独立WSI fixtureで18変動source・36 present。shippingはbuild／compileからGPU・present退役、readback、結果・slot返却までRust alloc／alloc_zeroed／realloc／dealloc、VMA host、native作成／破棄が全0。resetは別計上 |
| 時間計測 | 640×480・3 draw、API×VSync ON/OFF×各3 process。24 warm-up＋96計測frameを各runで実行。CPU build／compile／prepare／record／submit／poll／retire／結果返却、Graph GPU、表示用GPU、acquire／present API、retryとframe間隔を別記録。計測runにreadbackとmemory counterを含めない |
| 既存回帰・品質 | 独自Raster／一般資源履歴／混合Graphのstrict・shipping各3件、D3D12 query寿命のstrict・shipping各1件が成功。release CPU全feature334件、二API表示＋memory製品321件、CPUのみ166件、windowed例10件が成功。全target Clippy、warnings拒否Rustdoc、fmt、固定bindings／既存shader再生成照合も成功 |

D3D12は一つのflip-model Swapchainを維持し、当該PresenterのGPU使用とcommand参照が戻った後、
明示変更境界で`ResizeBuffers`を行う。Vulkanはmaintenance1 present fenceと通常GPU参照の両方を待つ。
両APIともゼロextentを保留し、通常の不足・未準備時は暗黙waitや増設を行わない。
表示拒否後も受理済みGPUのsource・命令・descriptorを保持し、別出力への切替を利用側へ制限しない。
内容revisionは読み取り表示で変更せず、実資源とsnapshotを投入境界で照合する。

計測は明示opt-inとし、query・結果領域を固定容量で準備する。
無効化は以後の投入だけに適用し、pending sampleは完了・消費まで保持する。
表示sampleはGPU投入ごとに一件で、表示要求が拒否された投入も含む。accepted frameとの一対一対応は主張しない。
外側CPU合計とnative phaseは重複するため加算しない。測定末尾も通常の非blocking poll・結果返却を完了してからcloseする。
明示capacity blocking waitは各runで0、event loopのretry間隔1msはframe間隔へ含まれる。

最終3 runの中央値は、VSync OFFの要求間隔がVulkan **1.531–1.543ms**、D3D12 **1.531–1.553ms**、
ONはそれぞれ **15.146–16.725ms**／**16.634–16.802ms**。
Graph GPU区間はOFFで **6.400–6.464µs**／**9.216µs**、ONで **7.360–7.424µs**／**9.216µs**。
小さい表示負荷と明示retryの基準値であり、最大FPS、shader占有時間、Bistro性能、APIの普遍的な優劣には読み替えない。
VulkanのTOP_OF_PIPE／BOTTOM_OF_PIPEとD3D12のBOPというnative timestampの違いも保持する。

strictではD3D12 InfoQueueのinfo文字列保持が通常epochへ非同期に到着する場合があり、
初回は16 alloc／1249 byteを観測した。診断baselineとして別記録し、製品のゼロ保証を診断費用で代替しない。
時間の初期試行では他の検証との並行実行によるばらつきもあったため、上表は逐次測定した最終3 runを用いた。
Window受入はwinitの一process一event loop制約に従い、APIごとの独立processで実行する。

一回のVulkan shipping WSI試験は3分以上停滞して停止した。段階ログを加えた直後の試験と、
最終の独立3 processは各約1秒で成功し、原因と停滞箇所は特定できていない。
追加した計測の有限性・lock範囲は監査したが、native／winit内部の停止かどうかも未確定である。
未再現の留保として`sashiko-1ji`に記録し、既存のstartup crash課題と同一原因とは扱わない。

実際のキーとマウスが OS から winit に届くまでの経路は未検証。
present受理・maintenance fence・D3D12 queue markerを実画面の表示完了とせず、PresentMon等のscanout測定も行っていない。
この小規模WSI受入では、他GPU／driver、Linux実GPU、実OOM／Device loss、一般拡縮・HDR表示、Bistro PBR／影／tone mapping／Bloomを実行していない。
Bistro PBR の確認は [二 API の描画試験](runtime.md#crate-integration)を参照する。
新しいvendor最適化、通常CIへの実GPU必須化や時間閾値は追加していない。

<a id="custom-raster"></a>

## 利用側Raster shaderとblend・depthの二API実行

`sashiko-7ft.2.8`。staticなtrusted Raster descriptorから頂点属性・inline定数・
読み取りbinding・blend／depthを具体化し、標準Programと利用側Programを同じGraph経路へ接続した。
契約と選択理由は[RenderGraph](../design/rendergraph.md#program由来bindingとshader-stageのowned計画)、
再実行は[開発手順](../development/gpu-tests.md#owned-raster-acceptance)を参照する。

Windows x64、Rust 1.99.0、RTX 3060／driver 610.88。同じLUIDの両APIを逐次実行した。

| 確認 | 結果 |
|---|---|
| 利用側shaderと三構成経路 | 24-byte頂点、32-byte VS／FS定数、三groupの疎なUniform／StorageRead／画像／samplerを使用。標準forward直接、postの独自Raster交換、標準opaque＋独自半透明＋標準出力copyを同じ公開APIで実行 |
| 内容・順序・depth | 8ケース×2周期、4出力・588 byte／frame、計9408 byte／API／runを独立期待値とAPI間で完全一致。straight／premultiplied alpha・加算・置換、逆draw順、depthで遮蔽されるdrawとdepth非更新、0／1／複数drawを確認 |
| 変更・寿命・失敗 | 記録／pending／結果ハンドル保持中の再準備拒否、65個の異なる資産の容量拒否後も旧集合で描画、集合交換後の旧plan拒否（bindingなしも含む）と再準備による復帰、cancel／記録枠不足、pending中Uniform／画像の更新とdelete、公開plan／runtime破棄後の結果消費を確認 |
| strict／shipping | 追加検証＋Core/SyncVal／Debug Layer＋GBVと、追加検証・専用診断を除外したnative Disabledを別processで各3回成功。strictは最終native解放後もwarning／error／corruption／callback失敗ゼロ |
| 通常frameメモリ | 各API・各構成の独立processで24 warm-up＋24変動frame、3 pending＋3保持結果を測定。build／compile／prepare／record／submit／完了／readback／poll・退役／全slot返却まで、Rust alloc／alloc_zeroed／realloc／dealloc、VMA host alloc／realloc／free、native作成／破棄・descriptor確保解放は全0。resetはVulkan48／D3D12 96として別計上 |

<a id="resource-update"></a>

## 一般資源のimport・更新・履歴と退役

`sashiko-7ft.2.5`。D3D12のbuffer／画像を共有物理registryへ移し、一般Graphのimport/export、
owner・世代・内容revision、refresh/deleteと実GPU完了までの保持を接続した。
Vulkanの既存canonical状態・一般binding・provenanceを同じ利用側fixtureで受け入れた。
二APIのkeyが偶然一致しないよう、runtime ownerはGraphと共通のprocess内採番を使う。
現行契約は[RenderGraph](../design/rendergraph.md#d3d12-buffer-lifetime)、
再実行は[一般資源の受入](../development/gpu-tests.md#general-resource-acceptance)を参照する。

Windows x64、Rust 1.99.0、RTX 3060／driver 610.88。同一LUIDを確認し、GPU作業は逐次実行した。

| 確認 | 結果 |
|---|---|
| 共通履歴fixture | 初回／reset／3×7→2×2 resize、CPU待機なしの3段Storage画像＋buffer加算を実行。履歴9出力・1104 byte／API／回を独立期待値と二API間で完全一致。各APIの48変動frameも全画素一致 |
| importと更新 | 画像／bufferの重複import、read-only consumerの複数投入、pending中の両資源更新とdelete、古いsnapshot拒否とrefresh、別backendのkey拒否を確認。importしたvertex/indexとattachment Loadを標準opaqueで描き、両APIで全21 pixelが白 |
| D3D12記録境界 | prepare後の内容更新をsubmitで拒否。未投入cancel、二つ目のexport token取得失敗後の参照・token返却と再投入成功、最終readbackを確認 |
| strict／shipping | Renderer追加検証＋Core/SyncVal／Debug Layer＋GBVと、追加検証・専用native診断を除外したnative Disabled構成を別processで各3回成功。strictは最終native解放後までwarning／error／corruption／callback失敗ゼロ |
| 一般履歴メモリ | 各APIの24 warm-up＋24変動frame。構築／compile／prepare／record／submitからFence完了、readback、旧履歴deleteと全plan/result/metadata返却までRust alloc／alloc_zeroed／realloc／dealloc、VMA host alloc／realloc／free、native作成／破棄は全て0。reset各48回は別計上 |

<a id="native-compute"></a>

## 利用側Compute・多段HDRと画像copyの二API実行

利用側が提供する静的な Compute の記述を、
明示したunsafe境界で取り込み、owned dispatchをVulkan/D3D12の通常実行へ接続した。
Uniform/Storage buffer、sampled画像/sampler、typed storage画像のbindingからアクセスを導出する。
固定dispatchと出力extent由来の2D dispatch、buffer実byte footprintと全域画像writeの保証を分ける。
Graph構築でslot/範囲/format/extent/dispatch/重複subresourceを保証し、不変operandを引き継ぐ。
GPU書込は対象buffer範囲のCPU index provenanceを失効させる。

Vulkanは`prepare_compute_programs`、D3D12は`prepare_graph_working_set`でpipeline/root layoutと
descriptor/native画像の容量を明示準備する。通常frameの作成・増設・暗黙waitを追加しない。
typed format/usage能力、実Device上限、pass間依存、descriptor排他、Device共通sampler上限、
実Fence完了と不明完了時の保持、native失敗処理は製品構成にも残す。
shader本体の範囲外アクセス・race・全域writeの安全性はunsafe取込のレビュー責務であり、
reflection/hashだけの保証へ読み替えない。現行ABIと未対応事項は[設計](../design/vulkan.md#managed-uniform)を参照する。

Windows x64、Rust1.99.0、`CARGO_INCREMENTAL=0`、NVIDIA RTX3060／Vulkan driver610.88。
vendor/device IDとLUIDを照合し、全GPU作業を逐次実行した。
[実行手順](../development/gpu-tests.md#owned-compute-acceptance)を参照する。

| 確認 | 結果 |
|---|---|
| 共通CPU／二API release製品／release追加検証＋診断 | 143／292／305件＋Rustdoc各1件成功 |
| all-target Clippy | CPU、presentation＋D3D12＋memory-profilingの製品／診断、およびD3D12単独で警告ゼロ |
| 新CPU回帰 | 未初期化storage read、重複View、ABI不足、dispatch/format/extent不一致と容量付き構築のrollback成功 |
| 同じ公開Graphのstrict／shipping | 各1件成功。各API3回、各回4 readback・416 byteを全て独立期待値とAPI間で照合 |

<a id="native-raster"></a>

## owned Raster・画像転送の二API実行

Graph 内に命令を保持し、複数 draw の順序、color-only、
depth付きcolor、depth-only、RGBA16Fとdraw別Uniform/画像/samplerをVulkan/D3D12へ実行する。
レビュー済みProgramとattachment構成のPSO、画像/View、descriptorを明示準備し、通常frameでは保持・再利用する。
一般dispatch/画像copy、MRT、native複数mip/layer、D3D12 import/exportと表示はこの受入に含めない。

Windows x64、Rust1.99.0、`CARGO_INCREMENTAL=0`、NVIDIA RTX3060／Vulkan driver610.88。
同じadapterのvendor/device IDとLUIDを照合し、GPU実行を直列に行った。
[実行手順](../development/gpu-tests.md#owned-raster-acceptance)を参照する。

| 確認 | 結果 |
|---|---|
| 3×5の可変clear | strict／shipping各1件成功。depth0.25→0.75、0/1、color/depthのLoad保持を全画素照合 |

<a id="managed-uniform"></a>

## 管理下Programと資源bindingの二API実装

Windows x64、RTX 3060、Vulkan と D3D12 で管理下のシェーダーとバインディングを検査した。入力の転送中や完了待ちの解放、キャンセル、完了後の再利用を確認し、読み戻し位置をバイト単位で照合した。

| 入力 | 検査範囲 | 結果 |
|---|---|---|
| 非対称の 2×2 RGBA8 | nearest、clamp でサンプル。272 バイトの出力のオフセット 256 から 16 バイト | 期待値と一致 |
| 2×2 RGBA16F | 16 成分とその逆順。320 バイトの出力のオフセット 256 から 64 バイト | 独立に指定した FP32 のビット列と一致 |

[プログラムの作成と受け入れ](../development/gpu-tests.md#管理下uniform-programの作成と受入)で同じ構成を選ぶ。実機で未再現の起動時クラッシュ（`sashiko-0pb`）の原因は未特定。
