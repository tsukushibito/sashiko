# Vulkan・D3D12 の実行と表示の検証

[Windows の表示](#windows-display)、[一般資源の更新・退役](#resource-update)、[Compute と画像コピー](#native-compute)、[Raster と画像転送](#native-raster)は各機能の導入時の確認範囲を示す。
[Bistro の統合受入](bistro.md#bistro-b5-acceptance)と [クレート再配置後の実機試験](runtime.md#crate-integration)では、これらを組み合わせた経路も確認した。

<a id="windows-display"></a>

## 二APIのWindows表示・自由カメラ・通常frame計測

`sashiko-7ft.2.6`。共通の`PresentationConfig`／`PresentOutcome`とアプリ所有のevent loopを使い、
同じ公開標準forwardまたは独自GraphをVulkan WSI／D3D12 DXGIへ接続した。
`presentation`はAPI選択と独立し、D3D12単独の表示にもVulkanを要求しない。
契約と選択理由は[表示の独立性](../design/implementation-policy.md#122-presentationの独立性)、
再実行は[Windows表示](../guides/development.md#windows表示)を参照する。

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
raw sample・中央値・nearest-rank p95・source hashは[current-metrics.jsonの`windowed_presentation`](renderer/current-metrics.json)、
メモリの全epochと境界は[frame-memory.jsonの同名欄](renderer/frame-memory.json)に記録する。

strictではD3D12 InfoQueueのinfo文字列保持が通常epochへ非同期に到着する場合があり、
初回は16 alloc／1249 byteを観測した。診断baselineとして別記録し、製品のゼロ保証を診断費用で代替しない。
時間の初期試行では他の検証との並行実行によるばらつきもあったため、上表は逐次測定した最終3 runを用いた。
Window受入はwinitの一process一event loop制約に従い、APIごとの独立processで実行する。

一回のVulkan shipping WSI試験は3分以上停滞して停止した。段階ログを加えた直後の試験と、
最終の独立3 processは各約1秒で成功し、原因と停滞箇所は特定できていない。
追加した計測の有限性・lock範囲は監査したが、native／winit内部の停止かどうかも未確定である。
未再現の留保として`sashiko-1ji`に記録し、既存のstartup crash課題と同一原因とは扱わない。

OSからwinitへの実キー／マウス配送は未検証で、Computer Useによる追加確認はツールのアプリ利用が未承認のため未実施。
present受理・maintenance fence・D3D12 queue markerを実画面の表示完了とせず、PresentMon等のscanout測定も行っていない。
この小規模WSI受入では、他GPU／driver、Linux実GPU、実OOM／Device loss、一般拡縮・HDR表示、Bistro PBR／影／tone mapping／Bloomを実行していない。
Bistro PBR の確認は [二 API の実行結果](bistro.md#bistro-pbr)を参照する。
新しいvendor最適化、通常CIへの実GPU必須化や時間閾値は追加していない。

<a id="custom-raster"></a>

## 利用側Raster shaderとblend・depthの二API実行

`sashiko-7ft.2.8`。staticなtrusted Raster descriptorから頂点属性・inline定数・
読み取りbinding・blend／depthを具体化し、標準Programと利用側Programを同じGraph経路へ接続した。
契約と選択理由は[RenderGraph](../design/rendergraph.md#program由来bindingとshader-stageのowned計画)、
再実行は[開発手順](../guides/development.md#owned-raster-acceptance)、source hashと生reportは
[メモリ検証データ](renderer/frame-memory.json)の`custom_raster`を参照する。

Windows x64、Rust 1.99.0、RTX 3060／driver 610.88。同じLUIDの両APIを逐次実行した。

| 確認 | 結果 |
|---|---|
| 利用側shaderと三構成経路 | 24-byte頂点、32-byte VS／FS定数、三groupの疎なUniform／StorageRead／画像／samplerを使用。標準forward直接、postの独自Raster交換、標準opaque＋独自半透明＋標準出力copyを同じ公開APIで実行 |
| 内容・順序・depth | 8ケース×2周期、4出力・588 byte／frame、計9408 byte／API／runを独立期待値とAPI間で完全一致。straight／premultiplied alpha・加算・置換、逆draw順、depthで遮蔽されるdrawとdepth非更新、0／1／複数drawを確認 |
| 変更・寿命・失敗 | 記録／pending／結果ハンドル保持中の再準備拒否、65個の異なる資産の容量拒否後も旧集合で描画、集合交換後の旧plan拒否（bindingなしも含む）と再準備による復帰、cancel／記録枠不足、pending中Uniform／画像の更新とdelete、公開plan／runtime破棄後の結果消費を確認 |
| strict／shipping | 追加検証＋Core/SyncVal／Debug Layer＋GBVと、追加検証・専用診断を除外したnative Disabledを別processで各3回成功。strictは最終native解放後もwarning／error／corruption／callback失敗ゼロ |
| 通常frameメモリ | 各API・各構成の独立processで24 warm-up＋24変動frame、3 pending＋3保持結果を測定。build／compile／prepare／record／submit／完了／readback／poll・退役／全slot返却まで、Rust alloc／alloc_zeroed／realloc／dealloc、VMA host alloc／realloc／free、native作成／破棄・descriptor確保解放は全0。resetはVulkan48／D3D12 96として別計上 |
| 既存実GPU回帰 | 一般資源／履歴と既存混合Rasterのstrict／shippingが各成功。D3D12 native9件、Vulkan Raster native10件も厳格構成で成功 |
| CPU・品質 | release CPU166件、全feature331件、二API製品＋memory-profiling310件、D3D12単独製品194件／追加検証＋graph診断195件が成功（Rustdocを含む）。全targetの全feature・製品・D3D12単独診断構成Clippy、warnings拒否Rustdoc、fmt、shader再生成・bindings再生成照合が成功。HTML17 page・2050 local linkとMermaid32図のviewer／theme／mobile／printを確認 |

保証済みのABI・頂点属性・shader footprintはtrusted取込で確立し、実Device能力はpipeline準備で確認する。
safe Graphでは定数byte数、binding／資源範囲、attachment／depth条件を空drawも含めて保証する。
generic定数の任意word値を有限値保証と混同せず、D3D12 inlineの動的index禁止と
resource descriptor配列の非対応を取込契約へ明記した。
Vulkanの全Rasterで準備済みProgramを記録前に確認し、未準備のbindingなしProgramもpanicせず容量エラーにする。

Program集合は生涯累積でなく現在の集合に64資産までとし、準備成功後に交換する。
Vulkanのfresh owner／descriptor領域再作成は明示変更境界の費用であり、通常frameから移動した隠れた仕事ではない。
D3D12の結果返却anchorはnative readback枠の早期返却と分け、全消費後も結果ハンドルのDropまで変更を拒否する。
anchorはregistryに保持して通常の結果Dropで解放せず、idle公開前の取得で再準備との競合を防ぐ。
shader／descriptor／資源の所有、GPU完了、native失敗処理を検証cfgへ移していない。

新しいGPU時間比較、他GPU／driver、Linux実GPU、実OOM／Device loss、MRT／一般mip、
Bistro PBR／影／tone mapping／Bloomは、このRaster単体の受入では未実行である。
Vulkanの一般推奨に沿ってpipeline／descriptorを明示準備し、通常frameのnative作成を避けた。
新たなvendor最適化や測定なしの性能優位は主張せず、必須の実GPU CIや時間閾値も追加していない。
表示・自由カメラ・通常フレーム時間計測は [Windows の表示試験](#windows-display)（`sashiko-7ft.2.6`）を参照する。

<a id="resource-update"></a>

## 一般資源のimport・更新・履歴と退役

`sashiko-7ft.2.5`。D3D12のbuffer／画像を共有物理registryへ移し、一般Graphのimport/export、
owner・世代・内容revision、refresh/deleteと実GPU完了までの保持を接続した。
Vulkanの既存canonical状態・一般binding・provenanceを同じ利用側fixtureで受け入れた。
二APIのkeyが偶然一致しないよう、runtime ownerはGraphと共通のprocess内採番を使う。
現行契約は[RenderGraph](../design/rendergraph.md#d3d12-buffer-lifetime)、
再実行は[一般資源の受入](../guides/development.md#general-resource-acceptance)を参照する。

Windows x64、Rust 1.99.0、RTX 3060／driver 610.88。同一LUIDを確認し、GPU作業は逐次実行した。

| 確認 | 結果 |
|---|---|
| 共通履歴fixture | 初回／reset／3×7→2×2 resize、CPU待機なしの3段Storage画像＋buffer加算を実行。履歴9出力・1104 byte／API／回を独立期待値と二API間で完全一致。各APIの48変動frameも全画素一致 |
| importと更新 | 画像／bufferの重複import、read-only consumerの複数投入、pending中の両資源更新とdelete、古いsnapshot拒否とrefresh、別backendのkey拒否を確認。importしたvertex/indexとattachment Loadを標準opaqueで描き、両APIで全21 pixelが白 |
| D3D12記録境界 | prepare後の内容更新をsubmitで拒否。未投入cancel、二つ目のexport token取得失敗後の参照・token返却と再投入成功、最終readbackを確認 |
| strict／shipping | Renderer追加検証＋Core/SyncVal／Debug Layer＋GBVと、追加検証・専用native診断を除外したnative Disabled構成を別processで各3回成功。strictは最終native解放後までwarning／error／corruption／callback失敗ゼロ |
| 一般履歴メモリ | 各APIの24 warm-up＋24変動frame。構築／compile／prepare／record／submitからFence完了、readback、旧履歴deleteと全plan/result/metadata返却までRust alloc／alloc_zeroed／realloc／dealloc、VMA host alloc／realloc／free、native作成／破棄は全て0。reset各48回は別計上 |
| 既存回帰 | 二APIの混合Raster／Compute strict/shipping、独立processの両API Compute-only／標準混合メモリが成功。既存厳格nativeライブラリ回帰62件も成功 |
| CPU・品質 | 通常CPU160件、release全feature325件、release二API製品301件（各Rustdoc1件を含む）が成功。全feature／targetと二API製品構成のClippyがwarnings拒否で成功。D3D12単独も診断enabled/disabledのcheck・Clippy・debug/release CPUと独立診断featureを確認 |

一般履歴のメモリ窓はlibtest内で逐次測定し、既存の独立processメモリゲートと併用した。
実行コマンド・UTF-8 LF source hash・raw byteと診断・メモリ結果は
[検証データの`general_resources`](renderer/frame-memory.json)に記録する。
strict native回帰の一括指定には明示opt-in必須の性能専用試験も含まれ、環境変数未指定でその1件が拒否された。
正しさ回帰62件は成功しており、この課題で性能専用試験や新しい時間性能比較は行わない。
shippingのゼロ時間Fence待機はVulkan各57回、D3D12各55〜57回のtimeoutを実観測し、再wait後に内容を照合した。
待機失敗／Signal失敗の所有は既存CPU注入、部分native作成失敗とpending退役は既存実GPU回帰を併用する。
実OOM／Device loss/removalは発生させていない。shippingの診断件数0は外部Layer注入の不存在を証明しない。
D3D12は既存COMMON復帰を維持し、新たなvendor最適化・未計測の性能効果やVulkan/VMA推奨の例外は設けていない。
[一般 Raster シェーダー・ブレンド・深度](#custom-raster) と [二 API の表示・通常フレーム時間](#windows-display)は別に確認した。

レビュー修正`sashiko-7ft.2.5.1`で、D3D12も登録資源をdeleteせずworking setを変更できるようにした。
現行の変更境界では全実行・結果・export付きsubmissionの返却を確認し、新poolの準備成功後に
canonical registryを移す。登録buffer／画像のkey・内容・provenanceを維持し、新classにない登録画像のview枠も補う。
Graph color画像は初回からRT／UAV対応とし、後から追加したStorage Programも同じ画像を使える。
この固定用途の性能・memory効率は未比較で、理由と代案は[資源管理の契約](../design/rendergraph.md#d3d12-buffer-lifetime)に記す。

修正後の最終ソースでは、strict／shippingの二API受入と既存混合Raster回帰をそれぞれ1回再実行した。
登録3資源＋準備3資源の6-entry上限で2×2／3×2を6回交互に準備し、旧read-only plan、
新Storage Programによる旧HDR画像の読み書き、登録indexの描画と全画素を両APIで確認した。
既存D3D12 native回帰9件（pending寿命、部分作成失敗、provenance容量、graphics/compute/clear等）も成功した。
過剰容量・不正classの準備失敗後にも旧資源・構成を利用できた。
完了済みexport metadataを保持している間の交換拒否も確認した。
修正前は交換後の通常返却でRust deallocが4回376 byte発生したが、修正後の6返却窓は
alloc／alloc_zeroed／realloc／dealloc・VMA host・native作成破棄の全イベントが0だった。
通常履歴の24測定frameも両APIで確保／解放0を維持した。resize／Program準備自体は明示変更境界であり、このゼロ計測に含めない。

`sashiko-yp5`では、Vulkan／D3D12の最適化済みstrict・shipping構成で
`shared_runtime`、`general_resources`、`pbr_gpu`の`mixed_materials`を実行した。
登録bufferの同じsnapshotで13×7の画像class追加と準備失敗をまたぐreadbackが一致し、1枠のrange poolが増設されないことを確認した。
Bistroと同じ常駐資源の利用契約で、32×16から未予約の23×13へ変更して元のmeshとPBR材質を再利用し、中央のHDR値と背景を照合した。
一般資源の反復リサイズ、登録済み頂点・indexの描画、完了済みexport metadataの交換拒否も両構成で通過した。
D3D12では交換後に最後のbuffer snapshotを返してもRust確保／再確保／解放・VMA host・native資源イベントは各0だった。
検証有効時のnative警告・エラーは0。全量Bistroを使うリサイズ時間・VRAMの比較はこの試験の対象外である。
strictはCore／SyncValとDebug Layer／GBVを確認し、最終native解放後まで問題0。
release CPUは全feature325件、二API製品301件、D3D12単独の製品188件／追加検証189件が成功した。
全featureとD3D12単独enabled/disabled・二API製品のClippy、warnings拒否Rustdoc、HTMLの17page／2036linkと
32 diagramのviewer／theme／mobile／print確認が成功した。
最終ソース8件のhash・raw report・元の再現条件は
[検証データの`general_resources_review_fix`](renderer/frame-memory.json)に記録する。従来の`general_resources`は修正前commitの記録として保持する。
実GPUゲートは引き続き`#[ignore]`の明示実行で、CIへ実GPU依存や時間閾値の必須チェックは追加していない。

<a id="native-compute"></a>

## 利用側Compute・多段HDRと画像copyの二API実行

`sashiko-7ft.2.4`、統合実装確認点`adb51d1`。利用側の静的なtrusted Compute descriptorを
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
[実行手順](../guides/development.md#owned-compute-acceptance)、入力・実容量・counter・全52 source hashと26実行コマンド、
raw byteのlossless hex表現と4メモリ報告は[検証データの`owned_compute_native`](renderer/frame-memory.json)に記録する。

| 確認 | 結果 |
|---|---|
| 共通CPU／二API release製品／release追加検証＋診断 | 143／292／305件＋Rustdoc各1件成功 |
| all-target Clippy | CPU、presentation＋D3D12＋memory-profilingの製品／診断、およびD3D12単独で警告ゼロ |
| 新CPU回帰 | 未初期化storage read、重複View、ABI不足、dispatch/format/extent不一致と容量付き構築のrollback成功 |
| 同じ公開Graphのstrict／shipping | 各1件成功。各API3回、各回4 readback・416 byteを全て独立期待値とAPI間で照合 |
| 既存native回帰 | Vulkan54件、D3D12 8件、共通Raster/bufferのstrict/shipping各1件、engine公開負荷1件成功 |
| ABI・生成物 | SPIR-V/DXIL全13 assetとD3D12 bindings再生成一致、ABIの正例・意味的な改変拒否成功 |
| 文書 | HTML17ページ・1932ローカル参照、Mermaid32表示とviewer/theme/mobile/print検査成功 |

利用側shaderは4×4×1 local size、3×7入力に1×2×1 workgroupsを使う。
sampled画像＋Uniformの乗算から、storage画像＋GPU生成StorageRead bufferの加算を1/2/3段で接続し、
HDR画像copy、FP32 sampleとbuffer dispatch/copyを照合する。Rendererのeffect列挙は増やしていない。
未準備Programと画像class容量不足の拒否を独立に確認し、明示準備/容量変更後のcancel・再試行も成功した。
同じplanを2回使い、最後は同じ入力から別planを作り、公開plan/runtimeを完了観測前に破棄した。
結果消費までの所有保持を確認する試験であり、破棄時にGPUが実行中だったとは強制・断定しない。

strictはCore＋SyncVal／Debug Layer＋GBVの実効と最終native解放後までの診断ゼロを確認した。
shippingは追加検証・専用診断をコンパイル除外し、native `Disabled`を要求して同じ内容を照合した。
診断なしの件数0を、外部Layer注入がなかった証明には使わない。

メモリ窓は各APIの製品／診断baselineを別processで実行した。24 warm-up＋24変動frame、
3 in-flightと3保持結果、5 Program、dispatch総数5/6/7、入力値・Uniform offset・ping-pong bindingを変える。
Graph構築/compile、prepare/record/submit、完了/poll/retire、全readback消費・全plan/result/Graph slot返却までを含め、
全4窓でRust alloc/alloc_zeroed/realloc/deallocの回数と要求byte、native作成/破棄・memory/descriptor確保解放がゼロ。
VulkanのVMA host callbackもゼロ。native reset48／96は準備済み枠の再利用であり、native全呼出しゼロの意味ではない。
startup/shutdownの正の対照と全slot返却を確認した。driver/OS内部確保、時間性能や大規模sceneへ一般化しない。

独立レビューでCompute samplerのDevice共通quota迂回を検出し、既存helperと容量回帰へ統一した。
初回3×5入力ではHDR全画素は一致したが、既存sample shaderのUVがtexel境界へ当たるFP32 sample期待値が不一致だった。
境界依存oracleという推論に留め、driver不具合とは断定しない。3×7へ変えて0.2 texel以上の内部marginを取り、
許容差を広げず全byte照合を再受入した。初回ログも保持した。一般推奨からの新たな最適化例外はない。

この`.2.4`受入時点では、CPU/GPU時間計測の拡張は合意どおり`.2.6`の表示統合へ残す。実native OOM/Device loss、他GPU/driver、
Linux実GPU、D3D12 import/export、二API表示、Bistro/Bloomアルゴリズムは今回未実行である。
導入前の拒否経路については [CPU 計画の検証](rendergraph.md#program-binding)に当時の範囲を記録している。

## D3D12 Rasterの用途集約と追跡容量

`sashiko-68c`、実装確認点`33587ca`。`.2.3`レビューの3件を改善した。
各Raster/AttachmentPassのbuffer用途は該当passのaccess列だけで合成・消去し、全Graph bufferの初期化・走査を除去した。
index provenanceは`provenance_segments_per_resource`（既定64）で操作数から独立して予約し、
既定のsegment枠は208,896→3,264となった。buffer-onlyと完全な不変mesh要約は0を指定できる。
depth clear値はGraph構築で有限値・0〜1・subnormal拒否を保証し、backendでの同じ値の再検査を除去した。
native対応形式・Device適合・容量・同期・実完了・失敗処理は維持する。

Windows x64、Rust1.99.0、`CARGO_INCREMENTAL=0`、NVIDIA RTX3060。
入力・設定・source hash・実行コマンド・連続窓の結果は
[メモリ検証データの`owned_raster_review_fixes`](renderer/frame-memory.json)に記録する。

| 確認 | 結果 |
|---|---|
| 共通CPU／二API release製品／release追加検証＋診断 | 138／277／290件＋Rustdoc各1件成功 |
| all-target Clippy | presentation＋D3D12＋memory-profilingの製品／診断、およびD3D12単独で警告ゼロ |
| 新CPU回帰 | 同じbufferのVertex/Index/Uniform合成、一回の適用、次passのIndex-only、clear-onlyを確認 |
| 新実GPU回帰 | 共有bufferのdegenerate drawとclear内容、容量0/1の拒否・cancel・再試行・mesh要約・pin返却がstrict／shipping各成功 |
| 既存実GPU受入 | 共通Raster、3×5可変clear、共通bufferがstrict／shipping各成功。新回帰を含め10 test-config実行成功 |
| 文書 | HTML17ページ・1920ローカル参照とMermaid32表示、viewer/theme/mobile/printを確認 |

strictは最終native解放後までCore＋SyncVal／Debug Layer＋GBVの実効と診断ゼロを確認した。
shippingはRendererの追加検証・専用診断を除外しnative `Disabled`を要求して、同じ期待内容を照合した。
外部Layer注入の不在を診断なしの件数0から証明したとは扱わない。

D3D12のbuffer／Raster窓を製品／診断baselineの4別processで再計測した。
bufferはprovenance容量0、24warmup＋48変動frameと境界ケース、Rasterは容量16、24warmup＋24変動frameである。
Graph構築/compile、prepare/record/submit、GPU完了・poll/retire、readback消費とplan/result返却までを含め、
全4窓でRust alloc/alloc_zeroed/realloc/deallocの回数・要求byteとnative作成/破棄・memory/descriptor確保解放はゼロ。
native resetの198（buffer）／96（Raster）は準備済み枠の再利用である。startup/shutdownの正の対照も確認した。

segment予約枠の減少を常駐byte・時間性能の実測へ読み替えない。
access列の二回走査は追加の使用列metadataを避ける選択であり、密なbinding入力の時間改善は未計測である。
このclear受入では、CPU/GPU時間、可変clearの大解像度比較、他GPU/driver、実native OOM/Device lossは未実行。
Vulkan実装は変更せず、共通Raster/buffer受入を再実行した。以下の`.2.3`実装時のD3D12容量・計測記録は当時の確認点に従う。

<a id="native-raster"></a>

## owned Raster・画像転送の二API実行

`sashiko-7ft.2.3`、統合ソース確認点`ccd838e`。共通owned Graphから、複数draw順、color-only、
depth付きcolor、depth-only、RGBA16Fとdraw別Uniform/画像/samplerをVulkan/D3D12へ実行する。
レビュー済みProgramとattachment構成のPSO、画像/View、descriptorを明示準備し、通常frameでは保持・再利用する。
一般dispatch/画像copy、MRT、native複数mip/layer、D3D12 import/exportと表示はこの受入に含めない。

Windows x64、Rust1.99.0、`CARGO_INCREMENTAL=0`、NVIDIA RTX3060／Vulkan driver610.88。
同じadapterのvendor/device IDとLUIDを照合し、GPU実行を直列に行った。
[実行手順](../guides/development.md#owned-raster-acceptance)、入力・条件・counter・source hash・25コマンドは
[メモリ検証データの`owned_raster_native`](renderer/frame-memory.json)に記録する。

| 確認 | 結果 |
|---|---|
| 共通CPU、二API release製品、release追加検証＋診断 | 138／276／289件＋Rustdoc各1件成功 |
| all-target Clippy | presentation＋D3D12＋memory-profilingの製品／診断、およびD3D12単独で警告ゼロ |
| 同じ公開Graphのstrict／shipping | 各1件成功。各API3回、9 readback・704 byteを全て独立期待値とAPI間で照合 |
| 3×5の可変clear | strict／shipping各1件成功。depth0.25→0.75、0/1、color/depthのLoad保持を全画素照合 |
| 既存Vulkan Raster/Compute/composite回帰 | strict10件成功。draw順・index拒否・共有fetch・descriptor不足/再利用・pendingを含む |
| D3D12の部分作成失敗・cancel・pending所有 | strict1件成功 |
| 共通buffer Graph | strict／shipping各1件成功。画像準備不足と未対応dispatchの拒否後にも再利用可能 |
| ABI・生成物・文書 | 管理下SPIR-V/DXIL ABI、D3D12 bindings再生成一致、fmt/diff、HTML17ページとMermaid32表示の検査成功 |

strictは最終native解放後までCore＋SyncVal／Debug Layer＋GBVの実効と診断ゼロを確認した。
shippingは追加検証・専用診断をコンパイル除外しnative `Disabled`を要求して同じ内容を照合する。
外部Layer注入の不在を診断なし実行から証明したとは扱わない。
共有Graphは二回ずつ同じplanを使い、最後の所有試験だけ同一入力から別planを作る。
公開plan/runtimeを完了観測前に破棄し、結果取得まで所有が残ることを確認した。
GraphPoolのbackingは保持し、破棄時点でGPUが実行中だったとは強制・断定しない。

メモリ窓は各APIの製品／診断baselineを別processで実行した。16×16、24warmup＋24変動frame、
3in-flightと3個の保持結果、5Program、draw0/1/2/3、色形式・attachment形状・binding・入力値を変える。
depth clearも1と0.875を切り替え、native fast clearとshader clearを含む。
Graph構築/compile、prepare/record/submit、完了/poll/retire、全画素readback・結果/plan返却を連続窓へ含めた。
全4構成でRust alloc/alloc_zeroed/realloc/deallocの回数・要求byte、native作成/破棄・memory/descriptor確保解放がゼロ。
VulkanのVMA host callbackもゼロ。native resetの48／96は既存枠の再利用であり、native全呼出しゼロの主張ではない。
startup/shutdownの正の対照と全Graph slot返却を確認した。driver/OS内部の確保、時間性能、物理VRAMやWSIまでの保証へ一般化しない。

初回の内容照合は成功したが、D3D12のoptimized clear未指定による警告820/821で厳格受入が失敗した。
固定既定値はnative clear、他の値は準備済み全域triangle/PSOを使う形へ修正し、警告を除外せず再受入した。
追加draw/帯域の交換条件、代案とD32 subnormal clear拒否は[現行方針](../design/implementation-policy.md#d3d12-runtime)に記す。
不明なGPU完了時にもPSOとclear geometryを保持する修正は独立レビューで確認した。
実native OOM/Device loss、他GPU/driver、直接のD3D12 clear A/B、Bistroの影照明・tone mappingは未実行である。
[CPU 計画の検証](rendergraph.md#program-binding)にある native 実行の拒否は `.2.2` 当時の挙動で、この Raster・画像対応より前の記録である。

<a id="managed-uniform"></a>

## 管理下Programと資源bindingの二API実装

`sashiko-7ft.2.1.7`。Uniform/StorageとRGBA8/RGBA16F/D32画像/View/samplerの契約を維持し、
StorageRead bindingとreadonly storageの16-byte copyを両APIへ追加した。
`Binding`/`BindingResource`がbuffer/View/samplerを一つのcomplete collectionで扱い、
旧buffer専用binding APIを置換した。既存の固定ProgramKindは増やしていない。
この作成契約受入点では、親`sashiko-7ft.2.1`の作成契約はこの範囲で実証した。owned命令・初期化/hazard/subresource計画は
`.2.2`、graphicsのstage/vertex/attachment/PSOとRaster実行は`.2.3`へ残す。
[作成保証とVulkan所有](../design/vulkan.md#managed-uniform)、
[D3D12のroot/tableと保証](../design/implementation-policy.md#d3d12の管理下programとuniform)、
[再実行](../guides/development.md#管理下uniform-programの作成と受入)を参照する。

safeなshader入口はレビュー済みのuniform/storage-read/sample/sample-float readback 4本である。
新`storage_read.comp`はset0/binding0のreadonly SSBOの先頭16 byteを読み、
set1/binding0のwriteonly出力へ16 byteを書く。DXILのraw SRV `t0/space0`とUAV `u0/space1`、
SPIR-VのNonWritable/NonReadableを実dumpでも確認し、manifestとreflectionへ結び付けた。
両sampled assetはseparate texture2Dとsamplerを`textureLod`で実際に使い、
DXILでも`t0/space0`と`s1/space0`をactiveに保持する。`sampled_readback`はRGBA8へpackして16 byte書き、
`sampled_float.comp`は4 sampleの全RGBAをFP32 bit列の64 byteとしてStorageへ書く。
D32でもこの既存shaderを再利用する。
SPIR-VはShader capabilityと32-bit floatのみで、shaderFloat16や16-bit演算型を要求しない。
生成時のSPIR-V/DXIL reflection照合はslot/type/count/member offset/size/local sizeに加え、
float2D image、sampler、writeonly出力と余分な資源を確認する。
float出力のarray 4、literal count、stride 16、offset 0、block size 64も照合する。
固定SDKの全9本SPIR-V/DXIL再生成Verify、SDK不要の改変拒否（pwshとWindows PowerShell 5.1）、
D3D12 bindings Verifyが成功した。既存8shaderの43 source/binary/HLSL/reflectionファイルは比較元`35ae8f0`と不変である。
storage-read SPIR-Vは`10aa5b93fa3e89a5e9d7c4b32921e4edac215ddc64c1f33dd45cc08d446d4398`、
DXILは`4b249dc0d1728365f867e2219cc556ef1f57141ed1b99ae37d60cb3457a37c6a`。
当該管理下Programの作業点では生成bindingsへroot SRV記録に必要なAPIを追加し、固定generatorとのSHA-256一致
`fbb5d0a887223679910c3e2baa7d0abf7e3c82d52cacc298456d18a195d3564d`を確認した。

作成境界で全slotの欠落/重複/余剰、resource kind/用途、owner、論理buffer範囲とDevice alignment、
実format/usage/extent対応、View範囲を保証する。この作成契約受入時点の画像はmip/layer/sample各1、未初期化作成であり、
暗黙upload/submit/waitを持たない。Viewは画像を保持し、bindingはProgram、buffer/範囲、
View/Image、samplerとdescriptor heap/setを強保持する。不変なslotと資源metadataを記録時に再走査しない。
入力を直接参照するlazy slot解決を維持し、検査専用Vec、選択済みslotの再照合、別のslot再探索を増やしていない。
全入力検査に成功してからnative descriptorを一度具体化し、失敗時は途中の参照を解放する。
Vulkanのsampler生存数上限は全旧/新作成箇所でDevice単位予約/失敗返却/native破棄後返却へ揃えた。
D3D12のtexture/samplerはshader-visible SRV/SAMPLER heapのtable、bufferはroot CBV/SRV/UAVを使う。
native容量/失敗・同期・実Fence完了・GPU寿命は製品に残す。
公開Image/Storageの作成成功は内容初期化を意味せず、各shaderが書いた16または64 byteだけをreadbackする。
色のImageとViewは同じ実formatを使い、実DeviceのRGBA16F対応はRGBA8と区別して作成境界で保証する。
D32のVulkan Image/Viewは`D32_SFLOAT`とdepth aspect、D3D12は`R32_TYPELESS` Imageと
`D32_FLOAT` DSV/`R32_FLOAT` SRVを使い、attachmentとsampledの実能力を保証する。
View用途を作成時に固定し、色のdepth attachmentとattachment Viewのsampled bindingを拒否する。
`preferred_depth_clear`は後続clearの予定値であり、作成時の初期化ではない。D32の`None`は合法で、
色への`Some`、NaN/Inf、[0,1]外とsubnormalを共通作成境界で拒否する。
値の検査を記録へ重ねず、不変Image descriptorから実clear値を使う。

StorageReadは同じStorage用途のdescriptorであり、Vulkanはread/write双方をSTORAGE_BUFFER数へ合算する。
D3D12はraw root SRVの16-byte alignmentと論理範囲を作成時に保証する。
private prepareでproducer/consumerのexact asset、同じinput版・先頭offsetと実際の16-byte write/readを
一度結び付け、input/outputを各一度leaseする。descriptorのsize全域を初期化保証とは扱わない。
同bufferは別byte範囲でもprivate実行を拒否する。公開binding作成へalias全slot走査を追加しない。
Vulkanのproducer COMPUTE write→consumer COMPUTE read barrier、D3D12のUAV→NON_PIXEL transitionを使い、
2 dispatch間にCPU待機やcopy/readbackを挟まず、最後のconsumer outputだけをreadbackする。
再利用で前consumer read→次producer writeの実行順も保つ。
asset identity照合とproducer/canonical slotの追加metadataは試験専用であり、通常libraryへ追加しない。
D3D12の既存ManagedProgram保持は通常のlayout取得に必要であり、この除外の主張には含めない。

private upload/dispatch/readbackと入力色、Image/Storageの排他lease/stateは`cfg(test)`に限定する。
通常buildにCPU検査用画素payloadやprivate executor metadataを保持しない。
初回uploadした旧画像と別に作った新画像を保持し、旧画像再利用時は再uploadせず旧内容をsampleする。
VulkanはCOPY→sampled readとStorage write→copy→host依存、D3D12は実GetCopyableFootprintsの
row配置とCOMMON→COPY_DEST→NON_PIXEL_SHADER_RESOURCE→COMMONを確認した。
取消で未初期化を公開せず、pending中の競合を拒否し、不確定失敗では既存Retainedと所有連鎖を保持する。
Vulkan初回画像遷移の既存COPY execution対策も維持する。
D32は転送uploadせず、Vulkanのdepth-only Dynamic Rendering load CLEAR/store STORE、
D3D12のDSV clearで初期化する。Vulkanは両depth stageのwrite→compute sampled read依存と
layout遷移をrendering scope外で記録する。D3D12はCOMMON→DEPTH_WRITE→
NON_PIXEL_SHADER_RESOURCE→COMMONへ遷移する。attachment ViewとDSV heapもWork/Retainedに保持する。
先行D3D12 strict試験ではreadback一致後にclear値未指定の警告821を3件観測し受入失敗とした。
作成時のpreferred clear値をoptimized clear値へlowerして修正し、警告の例外扱いは追加していない。
この値指定の性能効果は測定していない。

Windows x64/Rust 1.99.0でfmt、CPUのみ/製品/開発の全target Clippy（`-D warnings`）が成功した。
CPUのみ通常71件、製品release通常191件、開発release通常202件と、各構成のRustdoc 1件が成功した。
Rustdocは両backendの公開Image/View/Sampler/binding作成例をコンパイルする。
共通契約、shader/ABIと両backendの作成/同期/所有の独立レビューで修正必須の未解決指摘はない。
境界値の組合せは共通CPUへまとめ、native試験での同じ拒否classのmatrixを形式ごとに複製しない。
共通CPU契約は既存test内へまとめた。UniformとStorageReadのbuffer-copy ABI checkerを共有し、
既存Uniformの改変拒否を維持したまま新negativeをreadonly/SRV register/raw read-only種別の4件へ絞った。

RTX 3060/driver 610.88でreleaseの実GPU試験を逐次実行した。
StorageReadは既存uniform producerから同Workで初期化した旧版/新版の16 byteを別Storageへcopyし、
非零offsetの全byte一致を確認した。producerなし、不一致input/offsetと同buffer別範囲を拒否し、
cancel/busy/pending/完了後reuse、両Program/Bindings/input/outputの最終解放を共有fixtureで確認した。
RGBA8は既存の2x2非対称入力をnearest/clampで読み、公開272-byte Storageのoffset256からの16 byteが一致した。
RGBA16Fの旧入力はrow-major成分 `[-2,-1,-0.5,-0.25,0,0.25,0.5,1,1.5,2,3,4,8,16,32,64]`、
新入力は成分の逆順で、各32 byteの正確なhalf格納である。両APIとも公開320-byte Storageの
offset256からの64 byteが独立に指定したFP32期待bit列と全byte一致した。
NaN/subnormal/負のゼロの追加契約は今回要求しない。境界外clamp、nearest対linearの違い、
画像の行/成分、逆順binding、型/owner拒否、未投入cancel、pending/busy、実完了後reuse、
runtime facade先drop、最終View/Image/sampler/heap/Device解放を確認した。
D32は旧版0.25/新版0.75を宣言・clearし、既存64-byte出力の4 texelのRを
`0x3e800000`/`0x3f400000`へ照合した。GBAの値は今回の受入保証に含めない。
旧版の再sampleは再clearせず旧値を維持する。attachment Viewの用途違い/別Image拒否、
clear取消後の未初期化read拒否と再clear、pending中の所有、最終解放を共通fixtureで確認した。
strictはVulkan Core/SyncValまたはD3D12 Debug Layer/GBVの実効を確認し、
最終native解放後までwarning/error/corruption/callback問題ゼロだった。
製品の追加検証/専用診断除外・native Requested Disabledでも同じbyte一致を別processで確認した。
この成功だけから外部Layer不存在やnative診断有効を主張しない。

今回の統合結果では既存StorageとRGBA8/RGBA16F/D32を含め、strict/製品の各Vulkan 5件、D3D12 2件、計14件が成功した。
D3D12のstorage 1件はuniform単独とStorageRead chainの両case、sampled 1件は3形式を実行する。
workerではGPUを実行せず、rootが統合結果を逐次実行した。正式ログは`.tools/b1-storage-read/gates/`に保存した。
変更範囲外のGraph/WSI全体の実GPU回帰は今回再実行していない。直近の全60件成功はGit履歴の`.2.1.4`の記録を参照する。

この管理下Program受入では、Linux実GPU、別GPU/driver、一般shader/owned Graph画像実行、comparison sampler/PCF、
性能・長時間耐久、実native OOM/Device lossは未実行である。性能優位や計算量の改善は主張しない。
既知の未再現起動crash `sashiko-0pb`の原因確定や解決も主張しない。

## 旧基盤の比較用データ

ここからは旧 M3・M4 の比較用に保存した記録。件数や未対応機能は各節の実行時点のもの。`.tools/` のパスは当時のローカル出力先を表す。

### 環境と対応範囲

以下の環境・品質ゲートは旧 M4（`2b15cd0`）での確認範囲。以降の [Bistro PBR](bistro.md#bistro-pbr) や [統合受入](bistro.md#bistro-b5-acceptance) はそれぞれ測定環境と条件を記録している。

| 項目 | 確認値 |
|---|---|
| OS / target | Windows x64 / `x86_64-pc-windows-msvc` |
| CPU | Intel Core i5-14600KF |
| Rust / Cargo | 1.99.0 / 1.99.0 |
| GPU / driver | NVIDIA GeForce RTX 3060 / NVIDIA 610.88 |
| Vulkan SDK / Loader | 1.4.341.1 / 1.4.341 |
| Instance / VMA要求API | Vulkan 1.3 |
| Queue | family 0、index 0、Graphics＋Compute、表示時は同じqueueのpresent対応も照会 |
| bindings / allocator | ash 0.38.0+1.3.281、vk-mem 0.5.0、同梱VMA 3.3.0 |
| Windows表示依存 | winit 0.30.13、ash-window 0.13.0、raw-window-handle 0.6.2 |
| D3D12 | Windows限定、private bindings 0.100.0、単一DIRECT queue、committed buffer、legacy barrier |

CPUのGraph・engine入力はGPU・windowなしで構築できる。
表示はWindows、EXT swapchain maintenance1と依存拡張・feature、
同一Graphics＋Compute＋present queue、SRGB_NONLINEARのRGBA8/BGRA8_SRGB、OPAQUE対応に限定する。
実機で必要能力を照会した。固定bindingsにあるEXT版を利用し、headlessの必要能力は増やしていない。
別queue、拡張なしfallback、透明Window、HDR、任意shaderは対応したと扱わない。

### 品質ゲート

| 確認 | 結果 |
|---|---|
| fmt | 成功 |
| CPU / Vulkan / Windows presentation / D3D12 / Vulkan＋D3D12の全target check・Clippy `-D warnings` | 各backendの製品／開発＋dump、計10構成成功 |
| CPUのみの通常試験 | 両構成とも単体53件＋公開API 9件＋負荷fixture 3件成功 |
| Vulkan featureの通常試験 | 製品145／開発157単体＋公開API 9件＋負荷fixture 4件成功、45／44 ignored |
| presentation featureの通常試験 | 製品150／開発162単体＋公開API 9件＋負荷fixture 4件成功、46／45 ignored |
| D3D12 featureの通常試験 | 製品63／開発62単体＋公開API 9件＋負荷fixture 3件成功、2／3 ignored |
| Vulkan＋D3D12 featureの通常試験 | 製品155／開発166単体＋公開API 9件＋負荷fixture 4件成功、各48 ignored（公開二API受入と負荷fixtureを含む） |
| 最適化・独立feature | releaseのVulkan／D3D12／併用、各製品・開発構成のCPU試験成功。各backendのnative診断だけ／Graph診断だけ／開発検証・dumpなしのcheck、受入workerの併用5構成Clippy成功 |
| native検証ありの明示GPU試験 | release、実Win32 Surfaceを含むVulkan 43件を再実行して成功、逐次実行 |
| 製品経路の明示GPU試験 | release・診断featureなし・native Disabledのmesh画素照合1件成功。CPU upload Arc解放・provenance保持0・index走査0も確認 |
| D3D12 runtime | releaseの厳格検証／製品構成各1件成功。共有所有、設定不一致拒否、終了と同一process内再作成を確認 |
| D3D12 buffer寿命 | release厳格検証1件成功。未投入キャンセル、作成途中の注入失敗、逆順待機、runtime先行終了、pending Drop、空Graphの最終解放順を確認 |
| 二API共通buffer Graph | clean `2b15cd0`でrelease厳格検証3回＋製品3回成功。同じ10-pass Graph・同じGPUで各308 byteが全一致 |
| D3D12準備の実機回帰 | 既存3回の準備受入に加え、clean `2b15cd0`で反復scriptを1回再実行して成功。固定shader再生成・同一GPU・厳格診断を確認 |
| Validation / SyncVal | 実効設定を確認し、native所有者の破棄後までwarning・error・callback失敗ゼロ |
| Shader再生成検証 | 固定SDKの5種類のSPIR-V検証・再生成一致に加え、HLSL・検証済みDXIL・reflection・manifestの再生成一致 |
| headless例／frame loop例 | 既存のPPM・24-frame照合結果を継承。今回CLI本体の再実行はなく、同じ操作・寿命はGPU試験と下記負荷でも確認 |
| engine負荷 | releaseの開発検証あり45画像／製品519画像が全RGBA一致。大mesh、47 chunk upload、更新・削除、複数View、3 in-flightを確認 |
| engine Windows表示例 | releaseの開発検証ありでVSync ON/OFF各起動、製品構成でも`windowed --smoke`成功。各12 Present要求、VSync往復・resize・最小化復帰・pending終了 |
| 表示例の引数検査 | VSync既定ON、ON/OFF指定、smoke併用、不正引数拒否のCPU試験1件成功 |
| exampleのCPU試験 | frame計測9件、大メッシュfixture・統計4件、windowed引数1件成功 |
| 依存監査 | 今回は依存追加・lockfile変更なし。cargo-denyの既存成功結果を継承し、CIでもworkspace・独立generatorを再確認する |
| Rustdoc | 製品／開発＋dump構成で`RUSTDOCFLAGS=-D warnings`成功 |
| 文書 | UTF-8、相対リンク・anchor、fenced block、差分空白を確認 |

実GPUはignored試験を明示実行し、前提不足を成功・skipへ置き換えていない。
CPU fallbackの成功で実GPU受入を代替しない。
今回のM4-03/04統合確認のソースは`2b15cd0bc7ca68892f433c1a67d5033278f7252f`、実行時のmainはcleanである。
品質確認の全コマンド・終了値は`.tools/m4/runtime-buffer/gates/summary.json`、
実GPUの逐次実行は同`gpu/summary.json`へ保存した。既存engine負荷・表示smokeの数値は各節の固定ソース結果を継承する。
入力拒否を確認するアプリケーションERRORログはValidationの異常とは区別する。
最終品質ゲートでは`CARGO_INCREMENTAL=0`を使い、初期の並行確認で見られた
hard-link不可というincremental cacheの環境warningをソース診断と区別した。

Windows / LinuxのCPU・Vulkan、およびWindows presentationのcheck・Clippy・CPU試験を
[GitHub Actions](https://github.com/tsukushibito/sashiko/actions/workflows/ci.yml)に設定している。
このローカル確認はLinux実行や実GPU CIの合格を意味しない。

#### 製品版と開発用の検証分離

ライブラリの最終確認点は`e96d270`、表示例の追補は`aa5f1eb`。
`sashiko-y7e`／`fa3`／`585`／`vmj`／`kyt`／`jp2`を統合した。
profileと独立した`development-validation`、`vulkan-diagnostics`、`graph-diagnostics`を実装した。
製品の既定native modeはDisabledで、診断なしのRequired要求は明示的に拒否する。

Graph構築が保証したowner・範囲・用途の独立再検査とdead部分だけの循環検出を開発用へ移した。
producer・初期化・culling・live hazard／循環・最終内容・import revisionの保証は維持する。
管理下meshは生成時の不変count／最大値をprivate uploadへ引き継ぎ、一般writeで失効する。
位置を保つ完全copyだけが継承し、証明できない部分範囲は拒否する。
任意Graphの部分byte更新には入力保証としてprovenanceを残す。
同count・交互の頂点数の32 drawで、一般入力の走査は旧32回から1回、管理下meshは0回となるCPU回帰を確認した。

native診断offのmonitor／内部handleはZSTで、診断専用Arc・callback・履歴・debug_utils・命名／label構築を持たない。
Graph診断offはdump API・専用依存／寿命metadata・culled名・未使用transient名を除外する。
live／export／importの運用エラー用の名前は残す。通常のreleaseライブラリを使う外部allocation probeで、
1024資源の保持量を447,488→352,256 byte（全culled）、899,072→774,144 byte（2048 live pass）と確認した。
開発検証のon/offでは変わらず、Graph診断だけが保持を追加する。各caseでplan破棄後の収支は0。
これはallocatorへの要求byteで、overhead・stack・process RSS・VRAMではない。

release LLVM IRでもlowering dump固有の4文字列が製品構成に存在せず、Graph診断ありのpositive controlには存在した。
operational log用のtracingは残る。同期・完了・容量・native失敗を検証用cfgへ移していない。
最適化＋検証あり／なしのCPUと実GPUの両経路を確認した。

trim_idle_resourcesは明示的なworking set境界で、登録中・pending・escaped leaseを保護する。
実GPUでidle画像2個を解放し、VMA allocationは7→5件、9,888→8,864 byte、cache論理byteは320→0。
登録中64 byteとretained 132 byteは維持し、全owner退役後はstagingの2件／8,192 byteへ戻った。
VMA blockは100,663,296 byteのままなので、process VRAM削減やbyte budgetの保証とはしない。
世代上限・古いkey・失敗後の空きslot再利用も確認し、hidden waitを追加していない。

Rasterは名前付きdraw／typed attachmentとClear(value)へ移行し、未使用clear入力を除去した。
解析専用declare_passの競合拒否は安全な構築境界に残し、共有O(A log A)の検査へ変更した。
全read 8192宣言は線形・一時allocationなしで、元のbuilderの最初の衝突pair／error contextを保つ。
資源所有・準備・記録を既存private moduleへ分離し、独立レビューでも契約の欠落は見つからなかった。

native検証ありのrelease GPU43件はCore／SyncValの実効を確認し、native破棄後までwarning・error・callback失敗ゼロ。
別runの製品mesh試験は画素とCPU upload Arcの解放、保持segment・走査ゼロを確認した。
製品monitorは収集しないため、件数0や起動報告の不在を外部Layer非注入の証明にしない。

#### VSyncと表示例

既定ONはFIFO、OFFは実Surface対応を確認したIMMEDIATEで、未対応要求はUnsupportedとなる。
同値変更、acquire／present、resize、最小化復帰、取消とpending終了を実Surface試験で再確認した。
表示例は開発構成のVSync ON/OFF各起動と製品構成の3回、releaseのsmokeが終了コード0。
開発構成はCore＋SyncValの実効と終了後の診断ゼロを要求し、製品構成はmonitor処理を持たない。
実際のVキー手動入力、別GPU／driver、driver／compositor設定、表示FPSやPresentMonは未確認である。

### 動作・寿命・異常経路

| 領域 | 確認した契約 |
|---|---|
| Graph解析 | byte範囲ごとのproducer、RAW/WAR/WAW、生存解析、循環、未初期化の穴、Attachment load/store/discard、dead宣言も含む検査、安定dump |
| native同期・内容 | upload/copy→vertex/index、color/depth→Compute→sampled composite→readback、端数dispatch、全byte/画素照合、用途別Programの保持、初回画像遷移の既存driver対策 |
| import/export | pending producerをCPU waitせずconsumerへ引継ぎ、owner/generation/内容revision、read-onlyと表示は内容revisionを維持、投入時の同期rebase、書き込み後の旧内容拒否、削除と再利用 |
| frame進行 | metadata Dropは非待機、Runtimeのbounded pending、投入前capacity拒否、単件poll／結果を返すwait、共有timeout、明示drain、native完了とreadbackのCPU寿命の分離 |
| 再利用 | 3 in-flight×4 roundで未読24 readback leaseを保持して再利用、warm-up後の作成数はresource 9 / execution 3 / descriptor arena 3で安定、結果byte不変 |
| 容量・削除 | pending中の削除と旧key拒否、別entry/世代、size切替、4096-byte readback容量の不足と結果消費後の回復、既存の未投入失敗回収 |
| history | 18 frameの連鎖＋read-only利用、初回・同extent reset・5×3へのresize、3件連続のhost未待機submit、pending consumer中reset、CPU参照との全byte照合 |
| engine入力 | owner/世代付きmesh/material CRUD、immutable snapshot、旧snapshotの独立利用、View/model/tintの画素変化、empty draw、実index上限、GPU pending中の更新・削除 |
| 準備と投入 | upload準備とbuildを分離、同一snapshotを独立rendererへ入力、2 View先行build、旧版と新版の独立常駐、foreign prepared Graphの拒否、pin中の退避保護 |
| custom pass | crate外のconsumerによる標準Graphへの処理追加、同寸linear RGBA8の契約、foreign handle/format/extent/未初期化の拒否、不要branchの除去 |
| 計測query | 通常off、pending lease保持、disable後の受理済みsample回収、完了後即再利用、readbackの遅延消費、有効bit幅・wrap・availability |
| WSI | 実Win32 Surfaceで18表示、各frameのheadless画素照合、resize/連続resize、ゼロextent/最小化復帰、取得後cancel、pending close、Windowの保持と解放 |
| 失敗状態 | CPU境界試験でsubmit OOMの状態不変、timeout/不確実失敗の保持、Device loss、presentのenqueue区分、SUBOPTIMAL、上限なし画像数等を確認 |

追加のupload境界試験では、Fence完了後の結果取得エラーだけなら退役済みentryを回収して次へ進み、
未完了Fenceエラー・timeoutでは所有を維持することを確認した。実driverへのquery OOM注入とは区別する。
presentの`OUT_OF_DATE`は`RecreateRequired`で、受理された`Presented`とは別にするCPU回帰を追加した。

未完了所有の保証は「GPUが遅いはず」という時間の推測に置かず、CPU状態試験と
実際の複数未待機submit・内容照合で分けて確認した。
WSI実試験は主に正常/resize/cancel経路であり、native OOM・Device loss・Surface lossを
実driverへ発生させた試験とは区別する。

frame/metrics、engine/custom、WSIを独立レビューした。
CPU retireにnative実行枠のreset費用が含まれない点、release失敗後の再release、
terminal pending残留による回収停止は修正し、最終差分を再確認した。
追加の確定した同期・早期解放問題は見つかっていない。これは未確認環境までの保証ではない。

push後のLinux CIで、Instance拡張名をpointerの値で整列する実装がOSごとに異なる順序を返し、
既存lifecycle試験が失敗した。C文字列の内容による整列・重複除去へ修正し、
別heapの同名文字列を使う回帰試験を追加した（`sashiko-u4h.14`）。
修正後のVulkan／presentation全target check・Clippy・CPU試験と実GPU26件を再実行して成功した。

### 採用した基準と制限

既存ExecutionPool・staging・画像/View・descriptorを活用し、frameごとの新設poolや
全面idleを導入していない。通常frameはpollで回収し、Dropの待機に依存しない。
単一queue、物理aliasingなし、通常descriptor set、管理下shaderという基準を維持する。

表示はGraphと同じqueueへの別submitとし、Graph解析にSwapchain所有を持ち込まない。
sourceのcanonical状態とGPU leaseを共有する。submit追加のCPU費用・latencyを最適化済みとは主張しない。
EXT maintenance1のpresent fenceと通常GPU参照の両方を回収根拠に使い、描画Fenceだけでpresent終了を推定しない。
旧Swapchain作成失敗、enqueue済みpresent error、取得後cancelの状態を区別する。
キャンセル等の例外回収には10秒のAPI待機予算があり、通常frameの待機とは分ける。
完了やrelease結果を証明できなければ停止し、依存するnative所有連鎖を保持する。

従来rasterのView ABIはcolumn-major MVP 64 byte＋linear tint 16 byteである。
現行の一般公開パスは、利用側がunsafe取込契約でshader動作の安全性を保証したtrusted descriptorを引き継ぐ。
pipeline所有、宣言されたABI／binding metadata／Graph宣言の整合を作成／Graph構築／準備境界で確認し、owned命令へ接続する。
B2もこの経路で別ABIのcamera／材質を扱い、[二APIの実GPU受入](bistro.md#bistro-pbr)を完了した。
旧M3のGraph構築拡張単独と、後続のProgram／native実行の検証範囲は分けている。

### 計測経路と基準値

以下の`752e785`は従来の128×96基準負荷の保存値で、現行APIの再計測値ではない。
現行schema3のCPU各phaseと待機の分離は開発ガイド、大メッシュの測定値は後述のエンジン負荷節を参照する。

`frame_loop --benchmark`にrelease・明示Validation設定・任意query・raw JSON保存を実装した。
対象は128×96、3 in-flight、標準描画・custom SwapRedBlue・1×1 history・毎frame readbackのheadless Graph。
warm-up 32 frame＋測定128 frameを3 run行う。表示/VSync/FPSの測定ではない。
CPU build/compile/prepare/record/submit/retire、GPU Graph区間、poll費用と観測latency、
論理byte、staging予約high-water、VMA Allocation/blockを分ける。
process VRAM/RAMやdriver/Swapchainの確保はこのVMA値に含めず、process budgetは未取得とする。

実装commit `752e7859cb55d50fd270dc7d74b67274d8c191a6`、worktree cleanで3 runを実行した。
後続の拡張名集約修正はcold初期化とCPU回帰試験だけを変更し、測定対象のframe経路・shaderは変更していない。
[計測JSON](renderer/current-metrics.json)に環境、要求/観測Validation、各runの統計、全384 sampleを保存する。
全sampleでGPU timestampは64 valid bits、1 ns/tick、availabilityを確認できた。
次の範囲は各runの中央値とnearest-rank p95の最小〜最大で、単位はµs。

| 区間 | runごとの中央値の範囲 | runごとのp95の範囲 |
|---|---:|---:|
| CPU build | 1.30–1.60 | 1.50–2.00 |
| CPU compile | 9.40–10.90 | 10.10–12.40 |
| CPU prepare | 2.40–2.90 | 2.60–3.80 |
| CPU record | 8.40–10.35 | 8.90–15.90 |
| CPU submit | 7.40–8.00 | 8.60–10.00 |
| CPU retire | 1.00–1.10 | 1.10–1.40 |
| 完了を返したpoll全体 | 1.50–1.70 | 1.70–2.10 |
| submit returnから完了観測 | 147.35–187.65 | 153.70–259.20 |
| GPU Graph区間 | 22.080–22.304 | 22.496–22.752 |

phase別中央値の和をframe全体の中央値として扱わない。観測latencyはpoll頻度と他frameのCPU作業にも依存する。
run 1にはCPU compile最大89.9 µs、record最大83.8 µsの外れ値があり、全sampleとrun間変動を残した。
測定loop時間はwarm-upのin-flight tail、最後の回収とCPU内容照合も含み、GPU区間とは異なる。
clock・affinity・外部負荷は固定しておらず、この小さな基準負荷を代表sceneの性能や表示FPSへ一般化しない。

3 runともwarm-up後のnative作成数はresource 18 / execution 3 / descriptor arena 3で増加なし。
各runの160 frameでresource再利用785回、execution/descriptor再利用各157回を確認した。
frame回収後・永続meshとhistoryをまだ登録している時点のメモリは次のとおり。

| 指標 | 3 runで共通の値 |
|---|---:|
| 登録済み論理byte | 100 |
| pending等で保持中の未登録論理byte | 0 |
| 再利用cacheの論理byte | 589,836 |
| VMA Allocation | 20件、9,177,200 byte |
| VMA確保block | 3件、100,663,296 byte（96 MiB） |
| upload予約high-water | 256 byte |
| readback予約high-water | 196,864 byte |
| 回収後upload / readbackのlive range | 両方0 |

正しさと同じbyte/画素照合を性能runでも実施し、native破棄後の診断件数はゼロだった。
正しさのRequired runではCore/SyncValの実効値と終了後診断を確認した。
性能用Disabled要求でLayer起動報告がない場合も、外部Layerが絶対にない証明とは扱わず、
要求・観測値・環境変数をJSONへ残した。今回の性能runは起動報告なし、実効値は未確認のnullである。

### RenderGraphのAPIとcache改善

`sashiko-lup`でowner検査付きの`Graph::image_desc`を追加し、custom処理の幅・高さの別渡しを除去した。
`sashiko-bcf`でGraphErrorの8分類、pass/resource・名前・範囲、実際の有向循環のcontextを追加した。
CPUのみで一時/import画像とdepth、foreign handle、未初期化の穴とexport、同名passと循環の後続tail、
構築前のpass名、customエラーを確認した。旧struct literalは`GraphError::custom`へ移行した。
互換性維持を既定の制約にしない方針は`AGENTS.md`に明記した。

`sashiko-vxf`は同じdescriptorの再利用を優先し、件数上限までは異なる条件も保持する。
上限時の退避は最古の受理serial・同値ならindex順で、登録中・pending lease・世代上限を保護する。
追加のstrict GPU回帰4件で、2×2/3×3画像の交互8回が**新規2・再利用6**になること、
容量圧力、世代、未観測pending、置換先の命名失敗後の旧allocation維持と再利用を確認した。
命名失敗はnative image/view作成後の部分失敗であり、実driverのOOM注入試験ではない。

cacheの性能比較は変更前`55f94ee`と、cache修正`27fbd83`相当のライブラリを静的に組み込んだ同じprobeで行った。
release・Disabled要求・1 execution slot・容量8、64×64固定／64×64と96×96交互、
warm-up 32＋測定128を各3 run。各submit後に明示Fence待機し、全byteを照合する制御されたcache試験で、
継続frameのthroughputとは異なる。CPU activeはbuild〜submit復帰で、Fence待機を含まない。
before→after順に測り、clock/affinity/電力/OS負荷は固定していない。

| 交互サイズの指標 | 変更前 | 変更後 |
|---|---:|---:|
| CPU activeのrun中央値 | 25.90–26.80 µs | 15.00–16.10 µs |
| CPU prepareのrun中央値 | 5.90–6.25 µs | 1.70–1.80 µs |
| warm-upを含む160回の新規作成／再利用 | 160 / 0 | 2 / 158 |
| 終了時cacheの論理byte | 36,864 | 53,248 |
| VMA Allocation件数／byte | 3 / 8,437,760 | 4 / 8,454,144 |
| VMA block件数／byte | 3 / 100,663,296 | 3 / 100,663,296 |

固定サイズcontrolのCPU active中央値は変更前14.80–16.10 µs、変更後15.30–16.35 µsで範囲が重なる。
交互サイズのGPU Graph中央値も変更前6.368–6.640 µs、変更後6.320–6.448 µsで、GPU高速化は主張しない。
再利用と引き換えに保持allocationは増える。block容量が今回増えなかったことを、VRAM budgetや全負荷の保証にしない。

#### Draw listの本実装と比較計測

**標準の不透明描画はbatch経路を既定としてmainへ統合した。**
非空draw listは一つのGraph Raster操作とnative描画区間にし、color/depthを一度clearする。
draw順・MVP/tint・各drawのindex/provenance検査・最終Storeを維持し、空listはclear-onlyとする。
単一drawの`Graph::raster`は参照経路として残し、公開PassEncoder・任意shader・汎用パス統合は追加していない。

同じmeshだけでなく、多数の異なるmeshに対応するため、Graph importのcanonical索引とnative用途集約を
順序付きmapにした。compile側のパス内競合検査はwriter列を使う検索へ変更し、入力全組合せの走査を除去した。
CPUで4096通りの独立pairwise参照との比較、8192入力、重複read、半開区間、失敗contextを確認した。
さらにRasterノード数、128種類のmesh producer、構築失敗とimport同一性を検査した。
strict GPU試験ではscalarとの全RGBA一致、空draw、逆順、同深度、異なるmesh/行列/tint、後続Compute/composite、
後半drawの不正index、同じindex bufferで頂点範囲が異なるdraw、共有Vertex/Indexのscope合成、
96 draw・3 meshのpending中更新/削除と所有の維持を確認した。独立static reviewで追加の修正指摘はなかった。

比較sourceはscalar `bf0d61c`（`776cbab`＋distinct計測ハーネス）と本実装`97d41cc`。
実装のRustコードを変更せず、両方cleanな状態でreleaseを作り、実行時のsource commitと実行ファイルhashを記録した。
共有1 meshとdrawごとに独立したmesh資源を使うdistinctの両方で、同じ3頂点/3 indexの小さい三角形を描く。
draw数0/1/8/32/128/512/1024、overlap 64×64とgrid 512×512で、計28負荷を使った。
history/custom/churnなし、永続mesh、3 in-flight、Disabled要求、warm-up 32＋測定128 frameを各3 run。
各負荷でscalar→batch、batch→scalar、scalar→batchの順に単独実行した。
全168 run・21504測定frameでGPU timestamp availableとwarm-up後のnative作成数安定を確認した。
別のRequired/Core/SyncVal有効56 runでは各8 frameを照合し、28負荷すべての最終RGBAが全byte一致した。
測定frameのchecksumも配置/draw数ごとに両実装・mesh条件・全runで同一だった。

以下はrunごとの中央値の範囲。単位はµs。CPUはpollを除くbuild〜submit復帰の直接計測、
GPUはcompositeとreadbackを含むGraph全体で、draw数自体の削減やinstancingは行っていない。

| 負荷 | CPU scalar | CPU batch | GPU scalar | GPU batch |
|---|---:|---:|---:|---:|
| shared grid・8 draw | 56.75–59.65 | 36.70–38.65 | 70.304–70.336 | 54.400–54.496 |
| shared grid・128 draw | 394.20–423.25 | 51.50–52.45 | 314.592–315.408 | 56.128–56.144 |
| shared grid・1024 draw | 3303.05–3387.45 | 141.90–214.80 | 1914.976–1917.072 | 68.512–68.544 |
| distinct grid・128 draw | 679.05–736.00 | 381.45–408.00 | 315.056–315.136 | 55.840–55.872 |
| distinct grid・1024 draw | 6814.90–6977.00 | 3349.95–3521.70 | 2156.848–2171.040 | 71.232–71.280 |
| distinct overlap・1024 draw | 6720.30–6874.55 | 3332.35–3389.15 | 1636.272–1848.432 | 36.048–36.112 |

gridの8 draw以上ではshared/distinctとも全runでCPU中央値・p95とGPUが改善した。
distinctではCPU側に多数の資源のsnapshot・検証・命令準備の負担が残り、sharedと同じCPU時間にはならない。
1024 distinctの物理entry容量は2057、warm-up後の作成数も2057で安定した。
最後の統計はmeshを登録中に取得しており、登録済み論理byteはshared 96、distinct 98,304。
その後に全meshを削除し、native所有者の破棄後まで診断ゼロを確認した。

小規模sceneのCPU tailの変動は引き続き残す。
通常条件のshared grid 0 drawはscalarの中央値34.15–35.85 µs／p95 46.10–69.20 µsに対し、
batchは中央値33.25–55.00 µs／p95 43.60–214.50 µsだった。overlap 0 drawでも遅いrunが双方に現れた。
0 drawはどちらもclear/composite/readbackへ進むが、変動の原因をschedulerと断定していない。
別条件の追加controlでは子processを同じ論理CPU（affinity mask 1）へ固定し、
sharedの0/1 draw・両配置をwarm-up 64＋測定512 frame、各3 runの交互順で測った。
overlap 0 drawの中央値はscalar 15.90–16.50 µs、batch 16.20–16.40 µs、
p95は19.10–23.00 µsと19.10–21.20 µsだった。
grid 0 drawの中央値は32.80–34.90 µsと32.55–32.90 µs、p95は40.80–63.60 µsと41.40–75.80 µsだった。
1 drawは両配置の全runでbatch中央値が小さかったが、p95の変動は残り、通常desktopでの非回帰は保証しない。

利益はGraph粒度、import/競合/用途検索、barrier、描画scope、状態設定を合わせた変更の結果で、
begin/end削減だけへ帰属しない。CPU readback照合とchecksumもloop時間へ影響するため、FPS倍率とは呼ばない。
distinctも同じ小さいgeometryの独立資源であり、重いmesh、別GPU/vendor、tile GPU、任意shaderの性能は未確認。
[比較JSON](renderer/rendergraph-metrics.json)のschema 2に環境・source/実行ファイルhash、全runの統計・生sample、
保持メモリ、affinity control、RGBAのSHA-256を保存した。以前の試作測定はGit履歴に残す。
cache単独変更時の比較は同じJSON内に元のsourceと条件で保持する。
性能runの実効Core/SyncValは未観測のnullであり、Disabled要求と外部Layerが絶対にない証明は区別する。

#### 初回GPU実行のnative異常

前回の`ba91f3b`での最初のpresentation全GPU実行は、buffer試験後のDevice smoke開始付近で`0xc0000005`により終了した。
Windows Application Errorのmoduleはunknown、offsetは`0xcb`で、直前のValidation警告・エラーはなかった。
同時期に試作側のGPU suiteも実行していたが、並行実行を直接原因とは断定していない。
Device単独、その後のpresentation全30件を2 run、headless全29件、上記比較と例の単独実行では再現しなかった。
失敗ログを保存し、原因未確定の観測を`sashiko-0pb`で追跡する。driver原因や解決済みとは扱わない。
batch本実装`97d41cc`のheadless 33件・表示込み34件、56比較runと各例でも再現しなかった。
今回の`2e543b4`のheadless 40件・表示込み41件・公開負荷1件、release検証・計測と各例も単独実行し、再現していない。

### エンジン負荷と入力・資源管理

最終ライブラリソースe96d270をreleaseで確認した。
大meshは400×400 cell、160,801頂点・960,000 index、8,342,428 byte。
別meshと合わせた11,764,664 byteを256 KiB stagingから47 chunkで受理し、
最後の受理からCPU完了待ちなしで描画へ進む。頂点／index byteの照合も含む。

engine_workloadsのverifyは開発検証・native Core＋SyncValありで45画像、
benchmarkはRenderer診断なし・native Disabledで519画像が全RGBA期待値と一致した。
32個のCPU assetを保持した4-mesh cacheの入れ替え、3 pending中の更新・削除／再登録、
2 Viewの先行build、独立renderer入力を含む。verifyはnative破棄後まで診断ゼロ。
製品runのnative実効フラグは未観測としてnullを記録した。

変更前d61ca29と製品構成を、32 warm-up＋128測定frame×3 run、3 in-flightで比較した。
大meshを64×64へ描くwarm経路で、CPU activeはbuild開始からsubmit復帰まで、
cold upload・snapshot作成・容量待機を含まない。GPUはreadback込みで表示・VSyncを含まない。

| 指標 | 変更前 | 製品構成 |
|---|---:|---:|
| CPU active p50／p95 | 56.0／93.2 µs | 21.3／49.7 µs |
| GPU Graph p50／p95 | 111.072／112.128 µs | 110.688／114.240 µs |
| cold upload受理／完了観測 | 5.623／5.673 ms | 7.291／7.369 ms |

検証・診断の設定を意図的に変えた作業環境サンプルで、個別修正の因果効果やGPU高速化を示さない。
clock・affinity・電力・OS負荷を固定せず、統計的な有意差やFPSを主張しない。
cold uploadは事前生成済みmeshの転送操作で、level load全体の時間ではない。
最終常駐4 mesh／19,600論理byte、staging high-water 262,144 byte、
VMA Allocation 12,459,488 byte、block 100,663,296 byteは前後で同じだった。
trimは明示APIであり、この負荷へ暗黙のevictionを追加していない。

条件・生sample・ソースhash・再構築可能な通常ライブラリallocation probeとLLVM文字列検査結果は
[現在のエンジン負荷データ](renderer/engine-workloads-metrics.json)へ保存した。
以前の登録／cache索引化比較と出力hashはGit履歴に残す。

### 第二APIの準備とbuffer実行

M4の第二APIはD3D12を選定した。既存Windows実機とshaderツールを使って、
同じ入力・Graph・GPUでVulkanと比較しやすいことが理由である。
準備4課題（`sashiko-we8.1`・`.2`、`sashiko-6qc`・`sashiko-k51`）に続き、
M4-03の公開`D3D12Runtime`とM4-04の共有Graph buffer実行を追加した。
Windows限定の`d3d12` featureで、単一DIRECT queueのupload／copy／readbackを使える。
旧 M4-03/04 では、画像、import/export、上限付き再利用と一般 RHI の実装を受入範囲に含めていない。

bindingsは`windows-bindgen`／`windows-default`／`windows-core` 0.100.0、MSRV 1.95で固定した。
入力`Windows.Win32.winmd`のSHA-256は`818706A4908FE51447EBFD88F1E54195CEDA5EC437F95FE17F1250471680811D`、
M4-03/04で必要APIのfilterを拡張したLF固定の生成Rustは
`05ADD69A1266EF2B3EF24D73CDCAC193A0D603B441ACCEDD6D1B1EB7A490D9C0`で再生成一致した。
通常ビルドは生成済みRustを使い、generatorとmetadataの依存は独立workspaceで監査する。
既存依存の`windows-link` 0.2と新規0.100.0の併存、tool監査の未使用license許可に関するwarningは
GPU Validationとは別の依存監査診断として確認した。ライセンスやadvisoryの除外追加はない。

固定SDK 1.4.341.1のSPIRV-Cross 1.4.341.0とDXC 1.9.0.5180で5種類のshaderを生成・検証し、
既存SPIR-V、HLSL、DXIL、binding／定数reflection、manifestの再生成一致を確認した。
固定toolのhash・引数と4／80-byte定数、行列・座標・samplerの対応は
[ツールガイド](../guides/tooling.md#d3d12の固定shader生成)と管理下metadataに記録した。
生成物の改変とSDK不足が失敗することも確認した。

準備段階のソース`e96d270410db3f528bfec2df9ff067d6200c489d`での3回成功に加え、
統合ソース`2b15cd0bc7ca68892f433c1a67d5033278f7252f`、clean mainで
[準備スクリプト](../../scripts/verify-m4-preparation.ps1)を1回再実行して成功した。
機材・実行担当・再実行方法は[開発手順](../guides/development.md#m4のd3d12準備と実gpu受入経路)を参照する。

| 確認 | 準備probeの結果 |
|---|---|
| GPU同一性 | NVIDIA RTX 3060、vendor/device IDとDXGI／Vulkan LUIDが一致 |
| 能力 | SM6.0、RGBA8 typed UAV load/store、resource binding tier 3、heap tier 2 |
| allocation基準 | DEFAULT／UPLOAD／READBACKの64-byte committed bufferを作成・検査・破棄。各allocation 65,536 byte、alignment 65,536 |
| Debug Layer／GBV | Device作成前に設定、InfoQueue取得と起動message ID1016のGBV有効報告を確認。設定getterだけから推測していない |
| 終了後診断 | 最終Device Releaseを含むcallbackとDXGI global queueを確認。warning／error／corruption、callback失敗、破棄メッセージはゼロ |
| Vulkan検証 | 実選択Deviceを使い、Core／SyncValの実効と破棄後の診断ゼロを確認 |

初期storage filterはINFOだけを65件抑制していた。filterのallow／deny全条件を検査し、
警告・error・corruptionを抑制しないことを確認してから解除した。元のfilterと件数はJSONへ残し、
解除後の追加抑制はゼロ。既存メッセージを消去して成功扱いにはしていない。
最初のprobeで検出したDEFAULT bufferの初期状態に関する警告1328は`COMMON`への修正で解消し、例外は追加していない。

M4-03/04の通常経路は、Graph構築／compileの不変保証と実行順を共有し、
D3D12でlive操作の対応可否と作成上限をprepare時に確定する。submit時に同じGraph内容を再走査しない。
DEFAULTは`COMMON`から明示legacy transitionを記録し、同一buffer内の非重複copyはscratch経由で実行する。
1 bufferの2 GiB制限はライブラリの対応上限であり、実native allocation成功やVRAM予算の保証ではない。
DeviceのCOM所有共有、processで固定した検証設定、最終所有者の解放順とcallback寿命は独立レビューで確認した。
診断なしではnative診断module・Session fieldを除外し、monitorはZSTとなることをCPU試験でも確認した。
同期計画、native作成失敗、Fence、Device異常、GPU利用中の所有は製品にも残る。

最適化済みの厳格runtime試験では、共有する二つのruntimeの先行shutdown、設定不一致の拒否、
最終shutdown後の同一process内再作成と再終了が成功した。
buffer寿命試験では未投入キャンセル、最初の実committed resource作成後の注入失敗、
二つの投入の逆順待機、runtimeを先に終了したpending、pending Drop、readbackのowner／二重消費拒否、
readbackなしの空Graphについて正常完了と最後のnative参照の解放順を確認した。
別途CPU試験で、voidのExecuteより前の所有確立と後続Signal失敗／unwind時の保持を確認した。
実native OOMやDevice removalを発生させた試験ではない。Device部分初期化の解放はRAIIと静的レビューで確認した。

[二API反復スクリプト](../../scripts/verify-m4-buffer.ps1)は同じcleanソースで
`-Runs 3 -OutputDirectory .tools/m4/runtime-buffer/acceptance-final`を実行した。
各構成は別processのreleaseで、各回VulkanとD3D12のGPU作業を逐次実行した。

| 比較 | 3回共通の結果 |
|---|---|
| 実adapter | RTX 3060、vendor `4318`／device `9351`、両APIの有効LUID `[116,226,0,0,0,0,0,0]`が一致 |
| 入力 | 一度compileした同じ10-pass Graph。3 upload、4 copy（同一buffer内1件）、3 readback |
| 内容 | 部分offsetと未変更領域を含む308 byte／backendが、期待値・Vulkan・D3D12で全一致 |
| 厳格構成 | `vulkan,d3d12,development-validation`。Debug Layer／GBV、Core／SyncValの実効を確認。最終解放までwarning／error／corruption／callback失敗／問題本文欠落ゼロ |
| 製品構成 | `vulkan,d3d12`。開発検証・両native診断・Graph診断・debug assertionsが無効。明示native Disabledで同じ全byte一致 |
| 証拠 | `summary.json`、各構成のfeature tree、6回分のJSON／ログに原byte・checksum・実効設定・終了診断を保持 |

製品構成の診断件数0は観測を組み込まない結果であり、外部からの検証注入がなかった証明には使わない。
GBVを有効にしてbuffer copyを確認したが、shaderの計装を実行した証拠ではない。
この旧M4-03/04受入では、画像等価性と二APIの性能比較、長時間耐久、実VRAM飽和は未実行で、性能優位や閾値を受入条件にしていない。
旧M4-04までの6／22課題を確認した実績であり、旧M4全体や新Bistro計画の完了ではない。
実GPU CIは追加せず、既存CIはCPU／buildと依存監査を担当する。

別GPU/driver、Linux表示・実GPU、Mac/Metal、実native OOM/Device loss/Surface loss、
拡張なしWSI、透明Window、HDR、物理aliasing、複数queueは今回の追加実機確認に含まない。
上記の追加affinity controlを除き、clock・affinity・電力・OS負荷は固定せず、他エンジンとの性能比較も行っていない。
過去のtransfer-only Criterionや局所compiler比較の数値を、現在のframe基準値やFPSに読み替えない。

### 再現物

今回の10構成の品質・release両構成・独立feature・Rustdoc・実GPU・表示例のログは`.tools/graph-review/gates/`、
3回反復の環境・clean source commit・shader hash・全probe JSON／logは
`.tools/graph-review/preparation-final/`へ保存した。最初のPython経由起動はPowerShell module探索で失敗し、
その証拠は`.tools/graph-review/preparation/`に保持した。PowerShellからの直接起動で前提検査を省かず成功した。
再実行sourceと生成済みbindings／shaderはGit管理し、`.tools/`だけに依存しない。

M4前の入力・資源管理のゲートは`.tools/engine-readiness/gates/`へ保存した。
`{cpu,vulkan,presentation}-{check,clippy,test}.log`、`fmt.log`、`examples-test.log`、
`gpu-{vulkan,presentation}.log`、`gpu-game-public.log`、`workloads-{verify,benchmark}.log`、
`frame-verify.log`、`distinct-verify.log`、`headless.log`、`windowed-{on,off}.log`を含む。
現在の負荷とCPU保持量probeは[エンジン負荷JSON](renderer/engine-workloads-metrics.json)に収めた。以前の索引化probeはGit履歴を参照する。
大メッシュの再実行は開発ガイドの`engine_workloads`を使う。性能値だけの固定合否閾値はCIに追加していない。

今回のゲートは`.tools/opaque-batching/gates/{cpu,vulkan,presentation}-{check,clippy,test}.log`と`fmt.log`、
`examples.log`、`gpu-{vulkan,presentation}.log`、`default-verify.log`、`windowed-{on,off}.log`。
比較の各run JSON/RGBAと追加controlは`.tools/opaque-batching/{comparison,controls}/`へ保存した。
共有する条件・統計・生sampleは[RenderGraph比較JSON](renderer/rendergraph-metrics.json)を正とし、比較sourceはmainのGit履歴から取得できる。
cache比較のprobeとログは`.tools/pre-m4/`にあり、前回のnative異常は同ディレクトリの
`gates/gpu-all-initial-native-crash.log`、単独Device確認は`gates/gpu-device-isolated.log`へ残した。
ローカルの`.tools/`自体を共有sourceの代わりにはしない。
既存GLSL／SPIR-V binaryは今回も変更せず、固定SDKで再生成一致を再確認した。
今回追加したD3D12依存・生成tool依存・DXILの検証結果は上記M4準備のログを参照する。

従来のM3ゲートは`.tools/m3/gates/{cpu,vulkan,presentation}-{check,clippy,test}.log`、
`gpu-all.log`、`windowed-smoke.log`、`example-cpu.log`、`shader-verify.log`、`headless-example.log`。
Linux CI修正後の追加確認は`ci-fix-{vulkan,presentation}-{check,clippy,test}.log`と`ci-fix-gpu.log`。
統合verifyのJSON/PPMは`.tools/m3/frame-verify.json`、`frame.ppm`、
WSI能力の元情報は`.tools/m3/preflight-vulkaninfo.log`、第二API probeは`.tools/m3/second-api-probe.txt`。
`.tools/`はGit対象外で、再実行方法は開発ガイドに記載する。
性能runの生ログは`.tools/m3/gates/frame-baseline.log`、Gitで共有する基準データは
[current-metrics.json](renderer/current-metrics.json)を正とする。
