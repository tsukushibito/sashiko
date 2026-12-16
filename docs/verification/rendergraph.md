# RenderGraph の構築・容量とメモリの検証

[構築時間](#rendergraph-hotspot-optimization)、[容量と保証の再利用](#rendergraph-review-fixes)、[通常フレームのメモリ](#通常フレームのメモリ規約と実装)は、入力と計測区間ごとに比較する。
各機能の導入時に扱わなかった GPU 経路については [二 API の実行結果](backends.md)を参照。

<a id="rendergraph-hotspot-optimization"></a>

## 現行RenderGraphの構築hotspotと削減

`sashiko-7ft.9`。比較元は`5da64b2079d65db4d2b87a2674e81f5e20c67e7d`、
実装は`55744b5f5b4a5dcd93f2b3a28f447ccdd8a02127`。
Windows 11／Core i5-14600KF／RTX 3060・driver 610.88／Rust 1.99.0で確認した。
過去のB3値を現在のhotspotの根拠にせず、同じ利用側測定コード・画質・phase境界で取り直した。
CPU範囲を校正する`sashiko-7ft.10`のGodot比較とは独立した変更前後比較である。

通常releaseは`vulkan,d3d12`だけを有効にし、Tracy・追加検証・memory計装を除外した。
全量`full-a3`と`ibl-final`、1920×1080、route、2 in-flight、1,440 warmup＋720測定frame、
GPU query/native CPU timerありを前後で統一し、各API/sourceを3独立processで直列実行した。
全childは停止状態で作り、Pコアの論理CPU 0〜11（mask 4095）とHighQoSをnative読戻ししてから再開した。
build/cook・他の試験・画像解析とは共有lockで排他した。初期にTracy exportと重なったcohortは無効として除外した。
正式B3の3,600/1,800 frame窓とは区別し、before→afterの逐次cohortであることも限界として保持する。

| Graph構築 | Vulkan 変更前→後 | D3D12 変更前→後 |
|---|---|---|
| processごとの平均のrun中央値 | 2.574→0.917 ms | 2.471→0.916 ms |
| 個別frame p95のrun中央値 | 3.466→1.231 ms | 3.042→1.203 ms |
| 平均のrun間範囲 | 2.522〜3.043→0.907〜0.925 ms | 2.460〜2.508→0.894〜0.933 ms |
| 平均の減少率 | 64.39% | 62.92% |

この率はGraph build区間のelapsedだけである。最終drainを含む同じ旧protocol窓の
process charged CPU/frameのrun中央値は
Vulkan 7.595→7.465 ms、D3D12 7.357→7.205 ms、wall/frameは7.744→7.591 msと7.402→7.273 msだった。
全体差は約2%に留まり、3 processの小差から有意差・FPS向上を主張しない。GPUとpollingの費用は残る。
この窓を`.10`が校正した新しい共通CPU範囲やGodotの描画CPUへ読み替えない。
caller phaseへ内包されるnative timerを加算せず、広い`poll_and_retire`とyieldを除くactive-hostの
`poll_calls_elapsed`も混同しない。保存した全12runのroute0 HDR/SDR/depthは実ファイルのSHA-256を再計算し、
同APIの前後・反復でbit一致した。

最小の既定off Tracy scopeを追加した`20b0dc5`と実装後を、Pコア・同じ60測定/120 warmupで比較した。
pass内overlapは0.747→0.017 ms/frame、exact-read圧縮は0.960→0.117 ms/frame、
Graph buildは2.485→0.904 ms/frameだった。binding構築は変更前0.048 ms/frameであり、今回の優先対象にしなかった。
多数readerまでsortする費用と、resource/range/全属性をreadごとにhashする費用を、
[小writerの厳密比較と最初のreadの再利用](../design/rendergraph.md)で減らした。
単なるphaseの付替え、固定plan cache、unsafe化やvalidation offへの移動ではない。

Vulkanの変更前prepare prelude内ではimport revision照合0.055 ms、resource lease取得0.061 ms、
後続のcanonical snapshot copyは0.119 ms/frameだった。owner/generation lookupはO(1)であり、
線形lookupが主因とは扱わない。これらのscopeは既存native prepareのtimer境界を変更せず、
可変importの照合、予定状態rebase、lease、同期・完了・失敗時保持を維持して分解した。
今回のnative prepare短縮は主張しない。

一般入力の交換条件も、同じ公開Graphの構築・declare・取消/返却を使って確認した。
2,048 access、100 warmup、31×100 cycle、前後交互の各3独立processのsample中央値のrun中央値は、
同一read反復75.8→24.6 μs、異なるresource114.9→52.7 μs、1 writer127.9→95.5 μsだった。
単一resourceの全て異なるrangeは86.5→94.8 μs、read/write混在の多数writerは93.1→98.7 μsで、
約9.6%／6.0%の追加費用がある。GPUやcompileを含むframe全体の比較ではない。
準備metadataはWindows x64で24R byte/Graph slot増える。全range・purpose・stage・access属性の一致、
最初の競合pair、全accessによる容量拒否と一般区間索引を維持し、一律高速化を主張しない。

release workspace試験はCPU shipping **241件**／strict **243件**、
二API・presentation・memory計装あり shipping **443件**／strict **456件**が成功した。
後二構成のignored各94件は別枠であり、焦点GPU試験は二構成各5件、計10件を明示実行して成功した。
4構成のall-targets Clippyとfmtも通過した。
独立した`frame_memory`の二構成各6 processは、可変draw/Program/attachment、取消、pending・保持結果、
全slot返却を含み、Rust alloc/alloc_zeroed/realloc/dealloc、VMA host alloc/realloc/free、
Renderer発行native object/resource/memory/descriptor作成・破棄/確保・解放が全窓ゼロだった。resetは別計上した。
両APIの表示・resize・取消・pending終了/通常frameメモリも、shipping/strictの4試験で成功した。
表示のshippingは両APIでゼロを維持した。D3D12 strictは既存試験の診断baselineとして
Rust alloc 8回/645 byte（realloc/dealloc、VMA host、native作成/破棄はゼロ）を観測した。
この診断費用をshippingのゼロ条件へ含めず、Vulkan strict表示のRenderer通常窓はゼロだった。

全量B3のstrict/shipping・二API各3 process、計12 processは全て成功し、
既存profileの**1,360件の画像比較**が通過した。全7視点、shadow map 4枚、AA-off、同時View、
容量拒否/再試行、pending差し替えと復元を含む。同APIの反復とstrict/shippingはbit一致し、
全runで通常窓のRust/VMA host/nativeのゼロ条件を維持した。
strictはVulkan Core/SyncValとD3D12 Debug Layer/GBVの実効、終了後までのwarning/error/callback失敗ゼロを確認し、
例外・抑制は追加していない。正常終了した画像はSHA-256と全byte照合後に同一内容だけをhardlinkで共有し、
raw path・内容・report hashを保った。省容量化は全process/比較の完了後、共有lockの所有下で行った。

条件・source/EXE/PDB identity、全runの平均/p95、生counter、コマンドと原本のhashは
[ソースレビューの証拠](renderer/source-review.json)の`rendergraph_hotspot_optimization`へ記録した。
driver/OS内の未観測allocation、他機材、長時間soakと実OOM/Device loss注入は実行していない。
Godot 比較との統合・CI は `sashiko-7ft.10` で完了した（`3d8369d`）。

<a id="rendergraph-review-fixes"></a>

## RenderGraphの保証再利用・容量・公開APIのレビュー修正

`sashiko-kkv`／`.1`〜`.5`。比較元`30eb807`、統合受入ソース
`66765be2a1a5ce691fc7c91379f73ca640ad0425`、Windows x64／Rust 1.99.0／RTX 3060・driver 610.88。
[現在の契約](../design/rendergraph.md)、[容量の数え方](../design/rendergraph.md#capacity-planning)、
[再実行手順](../guides/development.md#graph-review-gates)を更新した。
[ソースレビューの証拠](renderer/source-review.json)の`rendergraph_review_fixes`へsource/binary hash、コマンド、
生のメモリcounter、B3の実行条件・結果とCPU局所比較を記録した。ログ・raw画像は`.tools/kkv/`へ保持する。

| 修正 | 確認したこと |
|---|---|
| readerの区間複製を除去 | read-only accessを一件ずつ記録し、同じ範囲はAVLのkeyを共有。部分read→全域readと逆順の2,048 read、部分上書き、RAW/WAR/WAW、容量不足後の再利用を確認 |
| 一般indexのprefix保証 | count A/B/A、異なる頂点・Device上限、部分byte write、穴、snapshot、offset 0の完全prefix copyとshifted copyを確認。満杯は`GraphMetadata/Reconfigure`で、要約を追い出して再走査しない |
| Vulkanの共有descriptor | 異なる2 setは容量1で拒否し、同じsetの2 drawは容量1で描画成功。red→green→red、取消・reset・pending中の保持と出力を確認 |
| D3D12の画像slotとtarget view | description別候補/cursor、重複class、4,096画像、未使用classを含む返却を確認。3枚の色画像でもRTVは描画先の1個だけ、depth-onlyではDSV1個・RTV0個を実GPUで確認 |
| 確定したFrameGraph | graph/output/readbackを個別変更できないcompile-fail例、caller所有のimport出力とreadback/exportの対応、既存consumer移行、`buffer_desc`のowner・世代拒否を確認 |
| 説明・可読性 | 全13 Graph容量の単位と相互関係、compileの消費、import/exportとpoolの寿命をRustdocへ記載。`declare_pass`の圧縮記述を展開 |

release workspace試験はCPU **239件**／追加検証・Graph診断あり **241件**、
Vulkan/D3D12・presentation・memory-profilingあり **441件**／追加検証・Graph診断あり **454件**が成功した。
後二構成のignored各94件はこの件数へ含めない。別途、両APIの新しい回帰3件と既存の
owned Raster／caller-composed Engine Graphをshipping/strictで明示実行し、計10件成功した。
四構成のall-targets Clippy、warnings拒否Rustdoc、fmt、全featureのall-targets checkとHTMLのリンク検査も成功した。

独立した12個の`frame_memory` process（shipping/strict各6個）はCPU、両APIのowned/custom Raster、
Vulkan Engine画像経路の構築・compile・prepare・record・submitから完了／CPU結果・全slot返却までを確認した。
全窓でRust alloc／alloc_zeroed／realloc／deallocと要求byte、VMA host alloc／realloc／free、
native資源・memory・descriptorの作成／破棄・確保／解放がゼロで、resetは別計上した。
可変draw／Program／attachment、取消、保持結果、複数pendingを含み、準備と終了の費用は別に記録した。

既存のB3全量受入も両API×strict/shipping×独立3 process、計12回すべて成功した。
geometryは`full-a3`、IBLは`ibl-final`を使い、全7視点、4 shadow map、AA-off、同時View、
容量拒否／再試行、pending差し替え・復元を含む。既存profileの**1,360件の画像比較がすべて成功**し、
同API反復とstrict/shippingはbit一致した。strictはVulkan Core/SyncValとD3D12 Debug Layer/GBVの実効と
終了後までのwarning/error/corruption/callback失敗ゼロを確認し、例外・抑制を追加していない。
全runで通常frameのRust/VMA host/nativeのゼロ条件も維持した。

reader索引はWindows x64で一件72 byteとresource root 8 byteを予約し、writer nodeの旧履歴リンク8 byteを除いた。
queryは最悪O(S×R)となり得る。prefix要約は既定64件・768 byteとVec headerを各storeへ追加し、
Vulkanのbinding索引とD3D12のclass/target索引も準備時のmetadataを増やす。これらの交換条件と失効条件を現行設計へ記載した。
同一CPU小負荷の3回交互比較では、read-only断片化ケースのcompile/返却中央値は101.57→12.09 μs、
同一全域readの反復は4.86→4.74 μsだった。ただし他のworkerのCPU負荷は管理しておらず、
全Bistroの通常release比較、GPU時間短縮や一般的な高速化率の証拠にはしない。
今回のGPU受入も計装付きの正しさ・メモリ確認であり、通常性能の再計測ではない。
driver/OS内部の未観測allocation、別機材、長時間soak、実OOM/Device loss注入とWSI受入は再実行していない。

## 公開三経路のconsumer移行と混合Compute受入

`sashiko-7ft.2.7.4`。`frame_loop`と`engine_workloads`の代表構築を
`begin_graph`／`connect_snapshot`→公開`graphs::forward`→利用側post→`select_output`へ移行した。
既存Engine便利APIも同じ公開recipeを使うため、用途のある便利入口は維持する。
`frame_scaling`の古いexample CPU試験も現行の容量・pool・公開構成へ更新した。
ライブラリの同期・寿命・検証配置やshader binaryは変更していない。

[共有fixture](../../crates/sashiko-renderer-core/fixtures/standard_fixture.rs)は、標準forward直接、
identity post、利用側post、標準パスからの直接合成という4出力で三経路を比較する。
既存trusted sampled乗算／storage加算shaderを`Graph::dispatch`で接続し、
無効・乗算→加算・加算→乗算への交換・追加加算を選ぶ。3×7のRGBA16F全画素を独立期待値と照合する。
draw数0／1／4／2、tint・行列・Uniform offsetを変え、使わない多段postは通常のcullingで除く。
直接合成には同geometry depth prepassとLoad・等深度描画、標準outputを含める。

Windows x64、Rust1.99.0、NVIDIA RTX3060／driver610.88。GPU作業は全て逐次実行した。

| 確認 | 結果 |
|---|---|
| CPU公開API | 既存標準API10試験に加え、12変動frameで三経路の構築・post選択・不要枝除去・slot返却を確認 |
| workspace・静的検査 | CPU160件、release全feature325件、release二API製品301件（各Rustdoc1件を含む）が成功。frame_loopのexample CPU9件、全feature／targetのcheck・Clippy、fmt、diffとwarnings拒否の全feature Rustdoc生成も成功 |
| 二API実GPU | strict／shippingの別processが成功。旧RGBA8／HDRの17出力を保持し、4case×4出力を追加。各API各3回、33 readback・4096 byte／回を独立期待値とAPI間で照合 |
| 所有・失敗・Engine回帰 | `engine_graph`のstrict／shipping各1試験、既存Engineのstrict8試験が成功。旧新mesh・複数View・短命入力・出力権限・pending保持・cancel・容量拒否を維持 |
| Vulkanの出力選択 | `engine_graph`のrelease strict／shippingの両方で、同じframeの選択画像（RGBA16F、3×2）と履歴画像（RGBA8、5×3）のreadbackを各画像の期待値と照合。frame所有出力を二度解放した後も、呼び出し側所有の画像は登録済みで、両方の画素を回収できた。strictではnative破棄後までCore＋SyncValのwarning／errorが0件 |
| 代表consumer | `frame_loop`はstrict／shipping各48測定frameと12 warm-upで描画・履歴・入力churnを確認。`engine_workloads`はstrict45画像、shipping519画像を全RGBA照合し、大mesh・2View・streaming・pending更新と退役を確認 |
| 混合構成の通常frameメモリ | 両APIで24 warm-up＋24変動frame、4出力・672 byte／frame、3 pending＋3保持結果を確認。構築／compileからnative実行・完了・readback・全slot返却までRust alloc／alloc_zeroed／realloc／dealloc、VMA host alloc／realloc／free、native作成／破棄が全て0 |
| 既存メモリ回帰 | CPU24frame・Vulkan Engine画像48frameと、両API Compute-only各24frameもゼロを維持。Engine画像ではdraw／pass変更、material・行列変更、prepared容量満杯とcancel、結果返却を再確認 |

strictはCore＋SyncVal／Debug Layer＋GBVを実効確認し、最終native破棄後までwarning／error／corruptionゼロ。
shippingはRenderer追加検証・専用診断を除外し、native Disabledを指定した別buildで内容を照合した。
混合メモリの診断baselineも各API別processで同じ範囲がゼロだった。
native resetはVulkan48回、D3D12は記録cancelも含む96回で、作成・破棄とは別計上する。
最大20 draw、vertex/indexとprovenance、11 HDR＋2 D32／frameと両種のProgramを準備境界で予約し、
通常frameの暗黙増設や待機を加えていない。

実行コマンド、source hashとraw報告は[検証データの`standard_composition`](renderer/frame-memory.json)に記録する。
一般import／履歴は`.2.5`、独自graphics shader・半透明／blend／depthは`.2.8`、
[表示と通常フレーム時間](backends.md#windows-display)、[PBR](bistro.md#bistro-pbr)、[最終トーンマッピング](bistro.md#bistro-lighting)はそれぞれの受入結果を参照する。
consumer例の既存計時値を新たな時間性能比較として採用せず、外部Layer注入とdriver内部確保は未観測とする。
Vulkan／VMA一般推奨からの新たな例外は設けていない。

## 公開標準パスと標準グラフ

`sashiko-abr`で標準パス、Forwardレシピ、snapshotの標準描画ヘルパーを`sashiko_renderer::standard`へ移した。
組み込みProgramの信頼境界とバイナリ、資源の所有、Graphの解析とnative実行は`renderer-core`が担う。
CPUとVulkanは出力確定を共有し、Graphの置換、互換性のない出力と未初期化の読み取りを引き続き拒否する。
入力接続のscratchは拡張callbackの前に返し、Vulkanの常駐入力pinは従来どおり投入または取消まで保持する。
YAMLは独立featureで、既定の型付きRust APIの通常依存は`renderer-core`だけである。

型付きAPI単体14件とworkspace CPU301件が成功した。全feature／全targetのClippy、全featureのRustdoc、fmt、
固定ツールによるSPIR-V／DXILの再生成照合とABI検証、mdBookとChromiumのMermaid検査も成功した。

RTX 3060のVulkan／D3D12で、最適化した厳格・製品の各構成を実行した。各API・構成で3回、
1回あたり33 readback・4,096 byteを照合し、標準レシピと直接合成の出力が一致した。
BistroのHDR、Neutral、sRGB、FXAA、IBLと影を両API・構成で確認し、厳格構成の検証警告・エラーは0件だった。
VulkanのEngine回帰では常駐版の保持と退役、Graph置換拒否、出力の登録所有を確認した。

通常フレームの計測はCPUの24フレーム、両APIの標準合成を厳格・製品で各24フレーム、
Vulkanの常駐入力・画像出力を厳格・製品で各48フレーム実行した。Rustの確保・再確保・解放、
VMAのhost確保・再確保・解放、Renderer発行のnative資源・メモリの作成・破棄はすべて0件だった。
枠のresetは別に計上した。YAML featureの有効時には付属例で両APIの出力も照合した。
実GPUの範囲はオフスクリーンで、driver内部の確保は計測対象外とした。Vulkan／VMA一般推奨からの例外はない。
ログは`.tools/sashiko-abr/`と`.tools/renderer-abr-gpu/`に保存した。

以下は移動前の公開標準部品の受入結果である。

`sashiko-7ft.2.7.3`。公開`standard::passes::{opaque, depth_prepass, output}`と
`standard::graphs::{forward, forward_with_post}`を追加した。標準層は公開Graph／Program／copy APIだけを使い、
Engineの便利経路も公開forwardを呼ぶ。任意depthとcaller指定attachment・Clear／Load／Store、
unlit scene-linear colorのpost境界を公開し、export／readback／submit／presentは部品から分離する。
同geometry prepass後には限定ProgramのLESS_OR_EQUAL＋depth writeなしを使い、0 drawでもdepth Loadを必須にした。
既存meshのLESS＋write、生成時の定数保証、資源pinとnative同期・寿命・容量・失敗処理は維持する。

Windows x64、Rust1.99.0、NVIDIA RTX3060／driver610.88。GPU試験は逐次実行した。

| 確認 | 結果 |
|---|---|
| CPU契約 | workspaceの通常CPU・release全feature・release二API製品構成が成功。公開標準APIの10試験で直接利用、多段post、直接合成、0 draw、未初期化Load／Discard、任意depth、culling、容量、post出力とGraph置換拒否を確認 |
| 二API実GPU | Core＋SyncVal／Debug Layer＋GBVのstrictと、Renderer追加検証・専用診断なし＋native Disabledのshippingが成功。各API各3回、17 readback・1408 byte／回を独立期待値とAPI間で比較 |
| 新規描画内容 | RGBA8／RGBA16Fの同geometry prepass後に色が描け、奥の形状を拒否し、手前のoverlayを描いても元のD32が変わらないことを確認。標準forwardの空描画clear、二段画像copyのpost、HDR出力copyも照合 |
| Engine回帰 | 既存Vulkan EngineのCore＋SyncVal有効8試験が成功。公開recipeへの委譲後も既存描画・入力所有・cancel等を維持 |
| 通常frameのメモリ | CPU24frameは任意depthのforward／post、Vulkan画像48frameはrecipeと直接prepass構成を切り替え、draw数0／1／4／2、複数pending、cancel、容量不足、結果返却を含めて成功。Rust alloc／alloc_zeroed／realloc／dealloc、VMA host alloc／realloc／free、native作成／破棄は全て0。native reset96回は別計上 |
| 静的検査・文書 | 全feature／targetのcheck・Clippy、fmt、diff検査と独立レビューが成功。全feature Rustdocをwarnings拒否で生成。mdBook17ページ・2012ローカル参照、Mermaid32図とviewer／theme／mobile／printの検査も成功 |

native strictは最終破棄後までVulkan warning／errorとD3D12 warning／error／corruptionゼロ。
メモリprobeはprepass＋colorのため最大4物体に8 drawを準備境界で予約し、通常frameで増設しない。
raw報告、実行コマンドとUTF-8 LFソースhashは[検証データの`standard_graph`](renderer/frame-memory.json)に記録する。
色／depthの契約と利用例は[現行設計](../design/rendergraph.md#公開標準パスと標準グラフ)を参照する。

この段階のpost二APIfixtureは両API対応の画像copyを使い、利用側Computeの三経路受入は上記`.2.7.4`で追加した。
[一般資源の取込と履歴](backends.md#resource-update)、[独自 Raster](backends.md#custom-raster)、[PBR](bistro.md#bistro-pbr)、[最終トーンマッピング](bistro.md#bistro-lighting)はそれぞれの受入結果を参照する。
表示・通常frame時間性能、非観測の外部Layer注入やdriver内部確保は今回の保証に含めない。
prepassedもGraphでは保守的depth read/writeを維持し、Vulkan／VMA一般推奨からの新たな例外や性能改善の主張はない。

## 利用側Graphへの入力接続と出力選択

`sashiko-7ft.2.7.2`。`FrameSnapshot::connect_graph`と、Vulkan常駐入力向けの
`begin_graph`／`connect_snapshot`／`submit_graph`を追加した。接続だけではRaster・画像・export・readbackを追加しない。
複数snapshot/View、同mesh旧新版、任意の画像/buffer出力を扱い、一画像の便利経路も構成後に`select_output`する。
`prepare_snapshot`の非mesh登録余裕も利用側指定とし、標準color/depth用の二枠を一律に要求しない。
公開標準パス・標準グラフは上記`.2.7.3`で追加し、三経路受入と代表consumer移行は`.2.7.4`で確認した。
この `.2.7.2` の受入には [一般資源の取込と履歴](backends.md#resource-update)および [独自 Raster](backends.md#custom-raster) を含めていない。

`RasterParameters::new`で有限値を保証する不変公開型へ統一し、snapshotと利用側が同じ`Graph::raster`を使う。
保証済み定数の再走査とEngine専用のvalidated描画入口を除去し、公開iteratorの実要素ごとに容量を確認する。
接続scratchはuser code中にlockを保持せず、正常・失敗・unwindで返却する。
常駐meshは構築からcompile・submit/cancelまで既存の準備済みleaseでpinし、受理後はRuntimeのGPU所有へ引き継ぐ。
公開したmesh bufferはwriteと直接exportを構築時に拒否し、不変版とindex provenanceを保つ。
同期・GPU完了・native失敗・owner/世代・容量の保証は製品構成にも残す。

Windows x64、Rust 1.99.0、NVIDIA RTX3060／driver610.88でGPU試験と計測を逐次実行した。

| 確認 | 結果 |
|---|---|
| workspace CPU試験 | 通常構成と最適化済み検証有効・無効構成が成功。短命入力・接続のみのculling・容量・不正iterator・有限値生成を確認 |
| 新公開APIのVulkan実GPU | Core/SyncVal有効と製品相当の両構成で成功。snapshotなしCompute/copy、旧新meshの異なる寸法HDR全画素、複数export、未投入cancel・pending削除・出力権限を照合 |
| mesh-onlyの最小registry | 二つのmesh bufferだけのregistryで成功。非mesh余裕0で画像出力なしのreadback、余裕1と過大値の容量拒否を確認 |
| 既存Rasterの二API受入 | Vulkan/D3D12のstrict・shipping両構成で成功。各backend各3回、順序・Load・深度・texture・HDRの9出力を既存期待値と照合 |
| 既存Engine回帰 | Core/SyncVal有効の8試験と、製品相当のpending旧mesh保守退役・無確保試験が成功 |
| 新接続経路のメモリ | CPU24frame、Vulkan画像48frameの可変draw/パス・複数pending・cancel・容量不足・CPU結果返却を含む計測で、Rust alloc/alloc_zeroed/realloc/dealloc、VMA host alloc/realloc/free、native資源・memory作成/破棄はすべて0。native reset96回は再利用として別計上 |
| 静的検査・レビュー | 全feature/targetのClippy、format、diff検査と独立した所有/APIレビューが成功。重大・中程度の指摘なし |

実行コマンド、ソースhash、メモリのraw報告は[検証データの`graph_input_connection`](renderer/frame-memory.json)を参照する。
Vulkan Core/SyncValとD3D12 Debug Layer/GBVのstrict回帰は最終native破棄後までwarning/errorゼロ。
製品相当はRenderer追加検証・診断featureを無効にしnative検証をDisabled指定した。
非観測の外部Layer注入やdriver内部確保、表示・通常frame時間性能、一般D3D12常駐入力、履歴は今回の実証範囲に含めない。
本変更は既存の同期・寿命・生成時保証を引き継ぎ、Vulkan/VMA一般推奨からの新たな例外は設けていない。

## 公開APIの三層方針と移行計画

`sashiko-7ft.2.7.1`。[公開API方針](../design/implementation-policy.md#public-api-layers)として、
汎用Graph API、同じ公開APIで定義する標準パス、それらから構成する標準グラフを採用した。
Engineによる現行固定構成と移行後の契約を区別し、入力接続・出力所有・標準部品・consumer受入を`.2.7`、
一般import/履歴/退役を既存`.2.5`、独自Raster/blend/depthを新`.2.8`、表示と時間計測を既存`.2.6`へ分けた。
[着手順序](../design/implementation-policy.md#public-api-migration)をBeadsの依存へ反映し、小HDR外部Bloom`.5.1`を`.2.7`後へ前倒しした。

文書と課題計画のみの変更であり、公開API・native実行・shader・検証配置・メモリ保証の実装は変更していない。
独立した設計・作業計画レビューで重大な指摘なし。0 draw時のLoad保持、構築時からの資源pin、課題の親の表記を明確化した。
`bd dep cycles`は循環なし。mdBook 0.5.4でHTML17ページを生成し、ローカルリンク・fragment・資源の検査、
Mermaid 12.3.0 bundle一致、32図の実描画・viewer・theme・mobile・print・外部asset非依存の検査が成功した。
Rust試験・実GPU受入・時間/メモリの再計測は今回実行していない。新APIの対応や性能を今回の文書検査の成果としない。
同期・寿命・Load/Storeと検証済み入力の保証は既存方針を維持し、一般推奨からの新たな例外は設けていない。

<a id="program-binding"></a>

## Program由来bindingとshader stageのowned計画

`sashiko-7ft.2.2.5`、実装・統合確認点`52a5d74`。
buffer/ImageView/samplerの型付きbindingをComputeと各drawで共用し、Programから用途・
Vertex/Fragment/Compute stageと実footprintを導く。descriptor全範囲と実アクセスを分け、
命令・binding・定数・View/samplerを準備済みarenaへ所有する。
実際の別VS/FSに結び付いた`textured_mesh()`はVS Uniform16 byteとFS sampled画像/samplerを持つ。
既存の四Compute assetも同じGraph入口を使う。契約は[Graph設計](../design/rendergraph.md#owned-shader-bindings)に従う。

Windows x64 / Rust 1.99.0で、CPU default132件、`vulkan,d3d12` release製品269件・
追加検証/graph診断あり282件と各Rustdoc1件が成功した。新しい公開API回帰8件、
構成例の無効化試験1件と実行、内部の所有/stage対応・shader reflection契約を確認した。
短命入力とdraw別material、選択mip/layer/depthの初期化、producer/culling、WAR/循環、
後半drawのfeedback拒否、foreign資源、slot/種別/容量失敗後の再利用、descriptor末尾の未初期化を確認した。
全target Clippyは`presentation,d3d12,memory-profiling`の診断有無で成功し、fmtも通過した。
固定SDKによるSPIR-V/DXIL再生成一致、SDK不要ABI試験、matrix layoutとVS/PS signatureの不一致拒否も成功した。

CPUの新しい`shader_bindings`窓は24変動frame、1/2/3 Raster段×2draw、
Uniform offset 0/16/32と3mip×2layerのView変更、sampled Compute出力64 byte、取消・不要write・
3plan保持・全返却/resetを含み、製品releaseのRust確保/ゼロ初期化確保/再確保/解放と要求byteは全0だった。
既存4窓も全0で、追加検証ありは別baselineとして確認した。native実行の測定とは区別する。

RTX 3060 / driver 610.88でVulkan strictの正しさゲート53件（WSI込み）と、製品構成の境界1件が成功した。
二API共有Graphはstrict/製品の両方で10pass・308 byteが全一致した。strictは最終native解放後まで診断ゼロ、
製品は追加診断除外/native Requested Disabledを確認し、外部layer注入の不存在証明とはしない。
liveなbuffer dispatch・textured Raster・sampled dispatch計画は拒否し、拒否時のnative作成/解放8eventは全0だった。
Vulkanの取得/再利用数は不変で、culled枝専用の資源も取得しない。
この`52a5d74`受入点では、D3D12の画像計画は先行する画像uploadの未対応判定で拒否するため、新shader命令のnative loweringを通した証拠にはしない。
製品Engine48frame、WSI18source/36present・18readbackも再受入し、RendererのRust4event・VMA host3event・
Resetを除くnative8eventは全0だった。WSIのcaller要求は別rowで記録する。

`.2.2` では CPU 計画、構成と所有を確認した。実行は [Raster](backends.md#native-raster)、[Compute と画像コピー](backends.md#native-compute)、
[外部 Bloom](bistro.md#bistro-bloom-fixture) の各受入で確認した。HDR Graph 形式、storage-image Compute、
任意shader取込、複数subresourceを覆うViewは今回の実装範囲に含めない。
Vulkan guidanceの用途別stage/access・descriptor/資源寿命と検証配置を維持し、新しい規約例外はない。
Linux/別GPU・driver実GPU、長時間耐久、実native OOM/loss、時間性能と物理VRAM改善は未確認。
コマンド・生counter・容量・native比較は[機械可読記録](renderer/frame-memory.json)の`owned_shader_bindings`にある。

## 明示Programとowned Raster列

`sashiko-7ft.2.2.4`、実装・統合確認点`5d7fb6b`。
実在する両APIのmesh資産へ結び付いた`ManagedRasterProgram::mesh()`と借用draw sliceを公開Rasterへ接続し、
従来のsingle-draw操作とEngine内部batchを同じprepared owned coreへ統合した。
Program identity、順序、各80-byte定数とbuffer/attachment参照を保持し、Engineの有限値保証は再走査しない。
空sliceはattachment-onlyへ正規化する。Vulkanは同じmesh shaderとnative所有者を使い、
複数drawでも指定したLoad/Storeを記録する。
契約と未対応形は[Graph設計](../design/rendergraph.md#producer範囲attachment)と[Vulkan設計](../design/vulkan.md#graphのshaderと描画)に従う。

Windows x64 / Rust 1.99.0で、公開API8件・内部所有/解決失敗2件・Program資産契約1件（Vulkan有効時は2件）の新規回帰を含め、
CPU default122件、`vulkan,d3d12`のrelease製品257件・追加検証/graph診断あり270件、各Rustdoc1件が成功した。
fmtと全target Clippyは`presentation,d3d12,memory-profiling`の追加検証/graph診断有無で成功した。
短命sliceの変更後も残るdraw順/定数/Program/View、後半drawの未初期化・foreign buffer・非有限値・容量・解決失敗、
共有Vertex/Index用途、culling、Load/Discard、slot pin/返却を確認した。
頂点stride28・VS定数80 byte・1 RGBA8出力は既存DXIL reflectionとsource、Vulkan実asset対応へ結び付けた。

製品CPUの新しい`owned_raster`窓は24変動frame、0/1/4/2 draw、共有2mesh、任意depth、定数/clear値変更、
呼出元配列の変更、未compile取消、不要な後続write、3plan保持、全返却/resetまで含み、
Rust alloc/alloc_zeroed/realloc/deallocと要求byteは全0だった。既存CPUの3窓も全0を維持し、
追加検証/graph診断ありは別baselineで確認した。CPU rowだけをnative実行の証拠にしない。

RTX 3060 / driver 610.88でVulkan strictの正しさゲート52件（WSI込み）が成功し、
製品構成の境界テストも別に実行した。depth0と青色をseedした後のLoad/Load複数drawは1024 byteの青色を保持し、
旧batchのClear固定へ戻る退行を検出する。既存のdraw順/深度/Compute連携、後半index不正、共有buffer用途も通過した。
CPU color-only Rasterのnative拒否と、その後の正常実行を確認した。
Engine製品48frame、WSI製品18source/36present・18readbackも再受入し、RendererのRust4event・
VMA host3event・Resetを除くnative作成/解放8eventは全0だった。WSI caller要求は別rowに保持する。
二API共有buffer Graphはstrict/製品とも308 byte全一致。strictはCore/SyncValまたはDebug Layer/GBVの実効と
最終native所有者解放後まで警告/error等ゼロを確認し、製品は追加診断除外/native Requested Disabledで確認した。

この`5d7fb6b`受入点では、このmeshはdescriptor bindingを持たない。`.2.2.5`で別Programのbinding/stage CPU計画を接続したが、他のshader/PSO、
D3D12 Raster、depth-only/MRT 描画、first_index/base_vertex/多 instance と一般 native subresource 実行はこの受入の対象外だった。
index本文の範囲・未知内容・Device上限とGPU寿命は既存native経路で維持し、CPU Programだけから安全を推定しない。
新しい規約例外はない。Linux/別GPU・driver実GPU、長時間耐久、実native OOM/loss、時間性能と物理VRAM改善は未確認。
shader/bindingsは無変更で再生成Verifyは未実行。コマンド・生counter・容量・native結果は
[機械可読記録](renderer/frame-memory.json)の`owned_raster`にある。

## attachment配列と画像subresourceのCPU計画

`sashiko-7ft.2.2.3`、実装・統合確認点`f290cef`。
`ImageDesc`のmip/layer数と同じ論理画像に属する単一subresource View、
描画命令なしの`attachment_pass`のcolor配列/optional depthを追加した。
短命sliceの所有、各mip/layerの初期化・producer・RAW/WAR/WAW・culling・全域export、
Load/Store/Discardとowner/extent/format/alias/容量失敗後の再利用を確認した。
旧`clear_attachments`入口は置換し、固定mesh Rasterは従来の形だけを扱う。
CPUで扱える構成とnative実行範囲は[Graph契約](../design/rendergraph.md#画像subresourceとowned-attachment配列)に従う。

Windows x64 / Rust 1.99.0で、公開API8件・所有/限定lowering2件・資源契約4件の新規回帰を含め、
CPU default111件、`vulkan,d3d12`のrelease製品245件・追加検証/graph診断あり258件、各Rustdoc1件が成功した。
fmtと全target Clippyは`presentation,d3d12,memory-profiling`の追加検証/graph診断有無で成功した。
新しいCPUメモリ窓は24変動frame、3mip×2layer、color-only/depth-only/MRT、Load/Store、
clear値変更、未compile取消、culled枝、3plan保持、全owner返却とslot resetまでを含み、
製品releaseのRust alloc/alloc_zeroed/realloc/deallocと要求byteは全0だった。
従来のsnapshotとowned Computeの窓も全0を維持し、追加検証ありは別baselineで確認した。
準備境界のattachment arenaによる保持容量は増える。counterゼロから常駐量・時間性能の改善は推定しない。

RTX 3060 / driver 610.88で、Vulkan strictの正しさゲート52件（WSI込み）が成功した。
新しいnative境界テストはstrict/製品で別実行し、単一画像cacheと同じbase extentを持つmulti画像の取得・準備拒否、
liveなcolor-only/depth-only/MRT拒否、culled multi枝の非取得、従来clearの赤色64 byteを確認した。
Engineの製品48frameとWSIの製品18source/36present・18readbackも再受入し、RendererのRust4event、
VMA host3event、Resetを除くnative作成/解放8eventは全0だった。WSIの同期的なcaller要求は別rowに保持する。
二API共有Graphはstrict/製品とも10pass・308 byteが全一致した。
strictはCore/SyncValまたはDebug Layer/GBVの実効と、最終native所有者解放後まで警告/error等ゼロを要求した。
製品は追加検証・専用診断を除外してnative Requested Disabledとし、外部layer注入の不存在証明にはしない。

このattachment/subresource CPU契約の受入点では、native画像は1mip/1layer、新attachmentのloweringは1 RGBA8＋D32・両方Clear/Storeに限定していた。
その受入単独を一般owned Raster・graphics Program/PSO・複数subresource View・Bistroのnative実行の証拠にしていない。
全 2D mip chain・sRGB・二 API PBR の対応と受入は [Bistro の PBR](bistro.md#bistro-pbr) を参照する。
同期/寿命/validation配置/shader信頼境界の新たな例外はない。Linux/別GPU・driverの実GPU、長時間耐久、
実native OOM/loss、時間性能は未確認。shader/生成bindingsは無変更のため再生成Verifyは未実行とした。
実行コマンド・生counter・native境界の結果は[機械可読記録](renderer/frame-memory.json)の`attachment_subresource_cpu`にある。

## 管理下buffer Computeのowned計画

`sashiko-7ft.2.2.2`、実装・統合確認点`65893fa`。
`Graph::dispatch`は管理下uniform/storage readbackのProgram identity・workgroup数と、
manifest順の論理buffer descriptorを準備済み領域へ所有する。
shader実footprintを別契約として保持し、32-byte descriptorでも読書き・初期化は先頭16 byteだけに限定した。
所有・保証境界・制限は[Graph契約](../design/rendergraph.md#owned-shader-bindings)に従う。
この`65893fa`のowned計画受入では、一般Computeのnative実行、native Program/Bindingsのimport/保持、MRT/subresourceのnative実行、一般Rasterを含めていなかった。
後続の [Compute](backends.md#native-compute)・[Raster](backends.md#native-raster) と [Bistro の PBR](bistro.md#bistro-pbr) はそれぞれ実機で確認した。

Windows x64 / Rust 1.99.0で、公開API8件と内部契約2件の新規回帰を含め、
CPU default97件、`vulkan,d3d12`のrelease製品231件・追加検証/graph診断あり244件、各Rustdoc1件が成功した。
短命入力後の所有、descriptor tailの未初期化拒否、直前producerとculling、RAW/WAR/WAWの逆順制約拒否、
同bufferの非重複実範囲、slot/foreign・旧世代handle/range/alias/dispatch不正、途中容量失敗後の再利用とplan pinを確認した。
fmtと全target Clippyは`presentation,d3d12,memory-profiling`の追加検証/graph診断有無で成功した。
shader・生成bindingsは変更せず、既存SPIR-V/DXIL reflectionのABI一致・不一致拒否スクリプトも成功した。
shader/bindings再生成Verifyは今回未実行である。

CPUメモリfixtureへowned dispatchの別計測窓を追加した。24変動frame、consumer数1/2/3、
offset 0/16/32と入力値変更、culled枝、未compile取消、3plan保持、全owner返却とslot resetを含め、
製品releaseのRust alloc/alloc_zeroed/realloc/deallocと要求byteは全0だった。
従来のsnapshot/build/compile/return窓も全0を維持し、setup/shutdownの正の対照を確認した。
追加検証/graph診断ありreleaseは別baseline実行で正しさとcounterを観測した。
CPUのみのnative counterゼロをnative dispatchの証拠には使わない。
[容量・生counter・コマンド・native境界の結果](renderer/frame-memory.json)の`owned_compute_cpu`へ記録した。

RTX 3060 / driver 610.88で、二API共有buffer Graphをstrictと製品の別runで逐次実行した。
両backendのlive dispatch拒否、その後の実行枠再利用、culled dispatch枝の非取得を確認し、
既存10passの308 byteは各backend・CPU期待値間で全一致した。
strictはCore/SyncValとD3D12 Debug Layer/GBVの実効、最終native所有者解放後まで警告/error等ゼロを確認した。
既存管理下buffer資源/版・producer→StorageReadのnative回帰もstrict3件・製品3件を逐次実行し成功した。
これは既存private実行fixtureの回帰であり、新しいGraph dispatchの実GPU実行ではない。
製品は追加検証・専用診断を除外しnative Requested Disabledで確認した。外部layer注入の不存在証明にはしない。
同期・資源寿命・shader信頼境界・準備容量・validation配置の一般推奨から新たな例外はない。
このowned計画の受入単独ではLinux/別GPU・driverの実GPU、長時間耐久、実native OOM/loss、一般dispatchの二API内容照合を確認していない。
後続のnative受入と分け、時間性能・物理VRAMの改善の根拠にもしていない。

## 通常フレームのメモリ規約と実装

`sashiko-dzz` / `sashiko-7ft.2.2.1`。従来の実装確認点は`43ef7e9`。
追加compile改善の`d633021`でも下表の5経路を製品releaseで再受入し、全ての通常窓でゼロを維持した。
この比較での容量・counter・実行コマンドは [ソースレビューの証拠](renderer/source-review.json) の
`rendergraph_efficiency_improvements.compile_time_reduction.current_memory_reports`、旧基準と負の対照は[従来の計測](renderer/frame-memory.json)にある。
[規約](../design/implementation-policy.md#steady-state-memory)に従い、準備済み資源・容量内の通常frameでは
Rendererの汎用heap alloc/alloc_zeroed/realloc/deallocと、Renderer発行のnative資源/メモリ作成・破棄を行わない。
入力・draw数・pass構成を毎frame変え、構築/compileからGPU/present完了、CPU結果消費/返却まで確認した。
固定plan再生だけの別入口や、元の確保する通常入口は残していない。

| 製品releaseの計測 | 通常窓 | Rust 4 event | VMA host 3 event | native作成/解放8 event |
|---|---|---|---|---|
| CPU snapshot/build/compile/return | 24frame、3owner保持 | 0/0/0/0 | 対象外 | 対象外 |
| D3D12 buffer | 48frame＋未消費結果破棄/切離し退役 | 0/0/0/0 | 対象外 | 全0 |
| Vulkan buffer | 48frame＋未消費結果破棄 | 0/0/0/0 | 0/0/0 | 全0 |
| Vulkan Engine Raster/Compute/Composite | 48frame、3pending/3held結果 | 0/0/0/0 | 0/0/0 | 全0 |
| Vulkan WSI | 18source/36present、18readback（同時保持6）、3pending/3held結果 | 0/0/0/0 | 0/0/0 | 全0 |

Rust欄はalloc/alloc_zeroed/realloc/dealloc、host欄はallocate/reallocate/freeの順で、要求byteも全0だった。
既存枠のResetは許可し、descriptorの暗黙freeとは区別する。
全ての通常owner Dropを窓内に含め、setup/shutdownの正の対照でhook稼働を確認した。
CPUのみのnativeゼロは証拠に使わない。[機械可読の結果・容量・実行コマンド](renderer/frame-memory.json)と
[再実行手順](../guides/development.md#通常フレームのメモリ計測)を参照する。

共通はGraph/Snapshot/ImportRangesの準備済みslot、flatなaccess/draw/name/uploadと解析workspaceを使う。
論理Graphの区間は予約済みAVL node arenaへ移行し、offset順による全配列の後続移動を除去した。
`Graph::compile(self)`で同じbackingを凍結し、consumerが終わるまでpinする。全accessの一時Vecも`.2.2.1`で除去した。
Vulkanはnative実行/descriptor/stagingとwork/result/exportを別寿命のpoolへ分け、D3D12もnative実行と独立resultを事前作成する。
通常の容量不足では増設・暗黙waitをせず、必要な検査・同期・GPU/present/CPU寿命・native失敗処理を維持する。
資源変更に伴う旧meshの最後のsource/登録/Map nodeと旧Swapchainの破棄は明示保守へ分け、
通常frameの作業枠・readback返却はそのまま進める。旧meshのprepared pinが後から戻るcaseと、
回収可能な旧Swapchainを保持したまま18sourceを描くcaseでもゼロを確認した。

WSIは通常epoch全体を囲み、同期的なwinit/WindowのRust要求を別rowへ示す。
この独立fixtureはshipping RendererのRust worker/native Rust診断callbackを持たない。
native/host callbackはevent pump中も含むepoch全体を数え、callerとRendererのnative/host rowは重複し得る。
資源変更/resize/VSync/suspend/取得後取消、明示保守、追加1sourceのpending終了は別境界に記録した。
旧世代の実破棄を通常pollへ戻さず、完了観測と枠返却は通常経路に維持した。

以下は`43ef7e9`時点の受入範囲である。Windows x64/Rust 1.99.0、RTX 3060/driver 610.88で、開発release CPU230件/製品release CPU214件と各Rustdoc1件、
全target Clippyの有効/無効構成、fmtが成功した。strict Vulkan51件（WSI以外）、WSI1件、
32 CPU asset/GPU常駐3のstream/churn/複数View/別renderer/replay受入をstrict/製品で確認した。
二API共通の10pass Graphはstrict/製品とも308 byte全一致。D3D12 strict寿命1件・管理下Program2件も成功した。
strictはCore/SyncValまたはDebug Layer/GBVの実効と最終native所有者解放後までwarning/error等ゼロを維持する。
製品測定は追加検証なし・native Requested Disabledで行い、外部Layer注入の不存在を証明したとは扱わない。
固定D3D12 bindings再生成VerifyのSHA-256は`c179861321f92adb42ccd014b0284a9d8e0e37e02f5cc21c9c7e51cc1b3e7f1c`。
shaderは無変更で今回の再生成Verifyは対象外とした。

native hookの独立監査では通常frame/退役/presentの未計測factory/drop/resetはなかった。
VMA host rowはVulkanへ転送されたcallback要求も含み、VMA/driverの起源を分けない。
Vulkan device memoryは成功通知、D3D12 committed resourceは暗黙heap要求、descriptorはset/要素数で、物理割当数として加算しない。
callback外のdriver/OS/native内部、D3D12 bootstrap/CPU shader blobとtest専用旧factoryは未観測であり、
後者を通常の準備済みframe経路で呼ばないことを別に監査した。
この所有・回収受入では、別GPU/driver・Linux実GPU・長時間耐久・実native OOM/loss・時間性能/物理VRAM改善は未確認である。
準備容量による常駐量増加、木の更新とprovenance等の配列操作は代償として残り、ゼロからCPU/GPU高速化を推定しない。

CPUの移行前基準値`117ae5b`は同じ24変動frameで2,502/24/62/2,526回だった。
同構成のrequire-zeroが旧基準を拒否する負の対照も保存した。
旧合成compileの37,953要求は別入力のalloc/realloc要求で、deallocや通常frame全体の証拠ではない。
後続の owned 命令や MRT・subresource はこの `.2.2` の計測に含めていない。
実装commitの[CI 43674843105](https://github.com/tsukushibito/sashiko/actions/runs/43674843105)は全10job成功、初回、4分53秒だった。

## Graph・表示・descriptorの効率整理

`sashiko-0dm`の2.2レビュー修正は`9f65b97`で統合確認した。
Rasterのvertex/index集約は使用resource列だけを初期化・sort・列挙し、各passでの全resource走査を除去した。
同一bufferの両用途、最大index範囲、従来のaccess順を保ち、後半draw/attachment/access容量失敗後の
別meshによる再試行と、pass間・slot再利用の回帰を確認した。追加準備領域はresource上限×usize、
既定x64で2 KiB/slotである。密な入力のsort費用を含む実時間性能は未測定。
D3D12は製品の`bounded`経路に重複する未使用のtest用buffer計画・記録を削除し、
実buffer一つの作成後失敗fixtureと、管理下shaderのprivate実GPU受入を維持した。

Windows x64 / Rust 1.99.0でCPU133件、`vulkan,d3d12`のrelease製品270件・
追加検証/graph診断あり283件と各Rustdoc1件、fmt、全target Clippyの
`presentation,d3d12,memory-profiling`の追加検証/graph診断有無が成功した。
CPUの既存5計測窓は各24変動frameで、両構成のRust確保/ゼロ初期化確保/再確保/解放と要求byteが全0だった。
追加検証ありは別baselineであり、CPU窓をnative実行のメモリ計測とは扱わない。

RTX 3060 / driver 610.88でVulkan batchの順序/深度/Compute内容、後半不正index、
共有Vertex/Indexの厳格3件、製品構成のattachment境界1件が成功した。
D3D12は実buffer部分作成失敗/取消/pending寿命の厳格1件、保持した管理下shader fixtureの
strict2件・製品2件が成功した。二API共通buffer Graphも別processのstrict/製品で各10pass・308 byte全一致。
strictは最終native解放後まで警告/error・callback失敗ゼロ、製品は追加診断除外/native Requested Disabledを確認した。
この受入では、外部layer注入の不存在、実OOM/loss、別GPU/driver、時間性能・物理VRAM改善は未確認。
同期・GPU/CPU寿命・容量/native失敗の保証とvalidation配置を維持し、新しい規約例外はない。
shader/生成bindingsは無変更で再生成Verifyは実行していない。コマンド・counter・確認点は
[機械可読記録](renderer/frame-memory.json)の`graph_review_cleanup`に記録した。

`sashiko-l3g`と、`sashiko-6de` / `sashiko-ygu` / `sashiko-xqo` / `sashiko-0g6` / `sashiko-9nb` / `sashiko-agu`。
追加compile改善は`2b392d3`との比較で、統合実装は`d633021`。配列実装`1fbe51c`も同じharnessで再測定した。
[生sample・public API/Engine harness・実行コマンド](renderer/source-review.json)の
`rendergraph_efficiency_improvements.compile_time_reduction`へ記録した。途中のpipeline単体と初回計測も残す。

明示依存をpassごとの予約済みlinked arenaへ追記し、後続passのoffset更新を除去した。
内容/hazardの区間はresourceごとの予約済みAVL frontierへ移し、無関係な後続segmentの移動を除去した。
producer、未初期化read拒否、culling後の再解析、RAW/WAR/WAW、容量上限は維持する。
構築時と追加検証のoverlap判定、Raster/clearのtargetとclear値検査は共通helperへ整理した。
容量不足は11項目とGraph/import slot等の種別・上限・判明した必要数を、heap確保なしで返す。

追加改善では、全辺が前向きなら従来と同じ順序を直接出力し、CSR/ready heapの構築を省く。
全passが宣言順のまま残る場合だけ初回dataflowの内容を再利用し、同じwriteのreplayを省く。
cullingや並べ替えがあれば再計算し、hazard・容量拒否・循環・診断lifetimesは維持する。
区間nodeは96/104→64/64 byte、reader履歴は32→24 byteへ縮小した。
既知の隣接位置を分割に使い、高さ不変で再balanceを止め、全域置換では古い木をまとめて回収する。
固定planのcacheや診断を外して見掛けの時間だけを減らした比較ではない。

Windows x64 / Core i5-14600KF / Rust 1.99.0、`rustc -O`のfeatureなしで同じharnessを使い、
計測processだけを同じlogical CPU（mask `0x1`）へ固定した。100msの共通process warm-upに続き、各入力は8回warm-up後9回、表は中央値である。
clock/priorityは固定せず、前回→pipeline単体→今回→配列参考の順で別processを逐次実行した。
初回の小規模caseに見えた悪化は共通warm-up後に再現せず、初回sampleも保存した。周波数・schedule・背景負荷の寄与は分離していない。
時間はGraph構築後のcompileのみで、構築・plan返却は含まない。全寿命の確保ゼロは別の連続区間で確認する。

| CPU入力 | 配列参考 `1fbe51c` | 前回 `2b392d3` | 今回 `d633021` |
|---|---:|---:|---:|
| 8,192passの疎な依存chain追加のみ | 28.669 ms | 0.0276 ms | 0.0279 ms |
| 8,192個の穴を挟むwriteのcompile、offset降順 | 120.549 ms | 4.117 ms | 1.202 ms |
| 同、固定seedの順序 | 62.719 ms | 8.251 ms | 2.905 ms |
| 同、offset昇順 | 1.638 ms | 5.085 ms | 1.414 ms |
| 8,192個の隣接write＋全域read、昇順 | 1.470 ms | 2.883 ms | 1.188 ms |
| 同、固定seedの順序 | 41.913 ms | 5.517 ms | 2.574 ms |
| 8,192passのdisjointな後向き依存chain | 20.177 ms | 2.579 ms | 1.502 ms |
| 8,192個のwriteを全域writeで上書きして除去 | 0.439 ms | 1.184 ms | 0.398 ms |
| Engine 128mesh/1,024draw＋2Compute/readback、260pass | 0.0842 ms | 0.0192 ms | 0.0121 ms |
| Engine 1,024mesh/1,024draw＋2Compute/readback、2,052pass | 3.8434 ms | 0.1600 ms | 0.0924 ms |
| 同、未使用Compute branchも追加して除去 | 3.8383 ms | 0.1558 ms | 0.1137 ms |

前回悪化した昇順・広いreadも今回の同条件では短縮した。Engine入力は小さなtriangleの共有/別meshであり、
重いgeometry・Bistro・実アプリ全体・GPU時間・FPSの改善を示さない。16/128passの小規模入力と不要branchも測定した。
1mesh/8,192drawをbatch化した6passのEngine caseは約0.5〜0.7µsで、100nsの時計粒度付近の差を改善・退行と断定しない。
全入力での速度を保証せず、壁時計の固定CI閾値も追加しない。
同じCPUメモリfixtureの準備時Rust要求byteは配列114,504→前回153,240→今回122,088となった。常駐/peak/VRAMの値ではない。
通常24frameの全counterゼロは維持した。

Vulkanは最後に確立したreadのexact stage/access pairを累積readerとwriterから分離し、
同じbuffer readのCPU回帰で依存生成8→1を確認した。新scope、write、layout変更は必要依存を保持する。
Snapshotごとに16 byte増える。submit/retire/reset等は予約上限全体ではなく当該Graphのresource prefixだけを走査し、
大小のGraph再利用と取消・途中失敗を確認した。D3D12 mapの二重初期化も除去した。

統合後はCPUのみ87件、開発release245件、製品release229件と各Rustdoc1件、fmtと全target Clippyが成功した。
RTX 3060 / driver 610.88でstrict Vulkan52件（WSI込み）、D3D12寿命1件、二API共有bufferのstrict/製品を逐次実行した。
共有bufferは各backend308 byte全一致。strictはCore/SyncValまたはDebug Layer/GBVの実効と、最終native解放後まで警告/error等ゼロを要求する。
製品の同一reader、並べ替えreadback、mesh描画、旧mesh退役、5経路のメモリ・表示受入も成功した。
適用した同期・所有・入力保証の一般推奨からの新しい例外やpolicy変更はない。
この受入では、Linux/別GPU・driver、Bistro全体、実OOM/loss、長時間耐久、GPU性能・物理VRAM改善は未確認である。
shader/生成bindingsは無変更で再生成Verifyは今回未実行。既知の未再現起動異常`sashiko-0pb`の解決も主張しない。

`sashiko-agv`、比較元`413ff7d`。read/exportのproducerを最終依存集合へ直接追加し、
readごとの一時BTreeSetと取り込み直しを除去した。途中に未初期化の穴があれば解析全体を失敗にし、
producer/culling/hazard/live cycleと最終内容再計算は維持する。
この比較点では全accessの解析用一時Vecは未変更だった。現行では上記`.2.2.1`の準備済みworkspaceへ移行済みである。

表示は同queueでcanonical scopeが正確にFRAGMENT/SAMPLED_READ、layoutがSHADER_READ_ONLYのときだけ
source画像barrierを省き、Swapchain画像barrierと呼出しは残す。新write/scope/layoutでは必要依存を記録する。
previousの保持をscalar scopeへ狭め、唯一のowned Snapshotをnextへmoveして2回目のcloneを除去した。
内容revision/初期化/provenance/writer、submit受理時公開、source leaseとGPU/present退役を維持する。
D3D12はtable用rangeだけを作り、buffer-only bindingの全None table配列を除去した。
mixed root index、native pointerの安定、全資源の強保持と部分失敗cleanupは維持する。
適用した同期・所有・境界保証の一般推奨からの新たな例外はない。

[同一の既存CPU harnessと結果](renderer/source-review.json)でrelease/default featureなしを比較した。
2,048資源/4,096passのcompileは確保要求40,001→37,953回、総要求byte 7,125,062→6,912,070。
8,192drawのframe構築は18回/1,706,449 byteで不変だった。allocatorのalloc/realloc要求であり、
常駐量・peak・CPU時間・GPU性能の改善率を示すものではない。

Windows x64/Rust 1.99.0でfmt、CPUのみ/製品/開発の全target Clippy（`-D warnings`）、
CPUのみ通常71件、製品release通常192件、開発release通常203件と各Rustdoc 1件が成功した。
CPU回帰は表示の省略・失効条件を1件追加し、D3D12は既存試験をinterleaved root順へ変更した。
producerは既存のhole/producer/export/culling回帰を活用し、同じ契約の試験を複製していない。

RTX 3060/driver 610.88でreleaseの適用実GPU8件を逐次実行した。
strict/製品それぞれでWSI 1件、D3D12 managed 2件、二API共有buffer Graph 1件が成功した。
WSIは同一出力2回のaccepted presentを18出力分確認し、間に明示GPU waitを追加せず、
内容照合、resize/VSync/取得後取消、pending終了と最終Window/native所有者の解放を確認した。
strictはCore/SyncValまたはDebug Layer/GBVの実効と最終native解放後まで警告/エラー等ゼロを維持する。
製品構成は追加検証/専用診断を除外し、releaseとnative Requested Disabledで同じscenarioを実行した。
外部Layer注入の不存在を証明したとは扱わない。独立レビューに未解決指摘はない。
正式ログは`.tools/agv/gates/`。実行filterは[開発ガイド](../guides/development.md)と機械可読の結果を参照する。
shader/生成bindingsは無変更で今回再生成Verifyは実行していない。
この再編受入では、全Graph/transfer実GPUの再受入、Linux/別GPU/driver、Bistro全体、時間性能/長時間耐久、実native OOM/lossは未実行。
既知の未再現native起動crash `sashiko-0pb`の解決も主張しない。

<a id="repository-review"></a>

## ソース全体のレビューと効率修正

### 2026-11-18の同期・再試行と公開経路の整理

比較元は `3fee629`。Windows／RTX 3060（610.88）、Vulkan SDK 1.4.341.1 を使用した。

| 課題 | 確認した境界 |
|---|---|
| `sashiko-80w` | `syncval_shader_accesses_heuristic=true` の Core/SyncVal で、同一Graphと連続submitのfragment→Computeサンプルを実行。依存stageと取得byteを照合し、解放後まで診断ゼロ |
| `sashiko-ywn` | 間接引数の予約失敗を64回繰り返し、同じGraphで正常な資源作成、compile、返却に成功。最適化したCPUメモリ窓の確保・再確保・解放は各ゼロ |
| `sashiko-9o5` | 作業セットの不正descriptor、縮小した範囲容量、先行資源作成後の故障注入に対して、旧クラスと登録済みの二つの区間を取得でき、正常な再準備にも成功。厳格構成でcache回帰4件も通過 |
| `sashiko-6vg` | Vulkan Win32の厳格・製品構成で表示slot準備失敗、native作成後の画像準備失敗、退役待ちと再試行を確認。各36 present・18 readbackで通常フレームのCPU／native確保・解放はゼロ |
| `sashiko-kvr`、`sashiko-fdx` | 二APIの厳格・製品構成で、Graph経由の非ゼロoffset、RGBA8・RGBA16F・D32、二版の保持と再利用、9×3画像の反転と赤青入れ替えを期待値と照合 |

`sashiko-9o5` の小規模な故障注入では、VMA allocationの個数とbyteが再準備前の5件・8,384 byteから
旧資源と新資源の併存時に6件・8,448 byteへ増え、失敗後は5件・8,384 byteへ戻った。
この値はVMAのallocation統計であり、VMA blockやプロセスのVRAM使用量は別の指標である。
WSIでは実際に旧Swapchainを退役させた後にエラーを注入した。ドライバーOOM自体の再現は未実施。

統合後に、画像同期、作業セットの失敗と再試行、両APIのWin32表示、Vulkan画像フレームのメモリ、
MRT・4× MSAA・間接描画・インスタンシング・Bloomの実GPU試験、headlessのPPM出力を厳格・製品の両構成で再確認した。
CPU専用、全feature、最適化した二API製品構成のworkspace試験と、CPU／Vulkan単独／D3D12単独／全featureのClippyも通過した。
シェーダーABIと固定ツールでの再生成、BistroのPython試験、HTML 18ページのリンクとMermaid 32描画を確認した。

`sashiko-jgs` の画像受入は、全Bistroの1080p、Forward 1×、直接描画、Bloom tentで実行した。
両APIの厳格・製品構成を3回ずつ実行し、同一APIの反復一致、二APIの126画像面と15 ROIの比較、通常フレームのメモリ条件を通過した。
先行pilotで材質欠落、shadow receiverのずれ、二重sRGB変換、alpha強制不透明化の検出も確認した。
画像要約のSHA-256は`28cd3786debc9af368c1dfc8d984338730fa2b648c8d30bd2abcf569ca2f54f6`。
生のレポートと比較画像はローカルの`E:/renderer-review-20261118-3fee629`に保存した。

最初の製品Vulkanスモークは24 presentとresize／最小化／復帰まで通過し、カメラ再生の画像判定で失敗した。
`sashiko-bmq`で受理されなかった提出のキャプチャを破棄し、スモーク中の入力をスクリプトに限定した。
再試験では両APIの厳格・製品計4条件で24 present、カメラ再生、復帰、pending終了と最初の表示画像を照合した。
巡回は4条件で24 warmup＋1,800 frameを完走し、通常フレームの確保・解放・native作成／破棄はゼロだった。
厳格構成の巡回は、スモーク専用修正前に採取した同一の通常巡回経路の結果を使用した。
結合した表示要約のSHA-256は`3be379043f343e27ab6ff56d85a1ac9927f95565fe9f3a2830341c5cace8e0bc`。

`sashiko-420`、比較元`f649bcf`。第一者のRenderer Rust 64ファイル、example 11、
integration test 4、Bistro Python 28、validator 2、PowerShell 6と、benchmark、
独立試作、生成・依存設定、CI、文書構成を分担レビューし、主要な修正を別担当が再レビューした。
生成bindingsとshader成果物はFFI・ABI・所有・固定入力による再生成の境界で確認した。
配布asset全体の任意の破損や全driverの動作を証明するレビューではない。

| 課題 | 確認した問題と修正 |
|---|---|
| `sashiko-420.1` | compile解析用の名前・初期範囲・依存の複製を借用へ変更。drawの中間配列を除去し、不変snapshotのパラメーター保証をprivateな値で引き継ぐ |
| `.2` | mesh uploadの完了prefix・残byte・全resident退役走査をcursor、残量、retiring索引へ変更。不要なLRU sortと重複Arc cloneを除去。readbackは退役後に一度sortして検索。importはowner/generation/revisionを維持し、深い不変metadata再比較だけ開発診断へ移す |
| `.3` | resize時とsampleの重複Fence pollを除去。再描画の期限を固定し、ゼロ寸法で待機する。非ゼロ寸法への復帰はSwapchain作成済みかどうかに依存しない |
| `.4` | 同一file/archive/FBXの重複hash、画像sourceの全量保持、Node Bufferの複製、出力されないtangent計算を除去。validatorによる入力上書きと、失敗した比較結果をsummaryが成功として公開する不具合も修正 |
| `.5` | 不変Device限界値を初期化時から再利用。参照transferの二重検査・初期化範囲の複製/書込ごとの再反映・記録後のplan保持を除去。広域dead-code抑止を撤去し、参照専用経路とprivate INFO履歴をtest構成へ限定 |
| `.6` | D3D12 readbackの全量zero-fill後の上書きを除去。結果検索/残数判定の二乗走査をsort・二分探索・残数へ変更し、保証されたCOM親interfaceへのQueryInterfaceを除去 |
| `.7` | 同一queueで既に可視化済みの完全に同じread scopeだけ、重複barrierを省略。CPU回帰は8読取の依存8件から1件。新stage/access、write、WAR、layout変更への依存は保持 |
| `.8` | PPMのpixelごとの小書込をbuffer化。計測reportにcompile featureを記録し、観測したnative検証のbenchmark混入を拒否。shader hashをstream化、照合textをLF固定、全SPIR-Vのcompile/検証成功後に公開 |

[機械可読の証拠と同一CPU harness](renderer/source-review.json)を保存した。Rust 1.99.0、release、
default featureなしで、2,048資源/4,096passのcompileはallocation要求46,146→40,001回、
総要求byte 7,230,276→7,125,062。8,192drawのframe構築は19→18回、
2,689,489→1,706,449 byteだった。後者はsnapshot作成後の測定で、常駐量・peakではない。
GPU速度、wall-clock、Bistro性能の改善率は測定していない。

Blender 4.5.16 LTSの同一入力でtangent計算の有無を比較し、1,296mesh/
2,832,120triangle、11,664配列比較とmetadata、全407個のglTF関連fileが一致した。
alpha再検証の出力39,662 byteも変更前後で一致した。
shaderは最後のcompileを故障させても全5個の既存SPIR-Vを保持し、
`core.autocrlf=true`のcheckout相当で13個のtextがLFとなって再生成照合に成功した。

構成上のGraphとengineの相互依存、Program/bindingと記録、物理資源とGraph、
WSIの複数所有境界の同居は、下記`sashiko-hyf`で機能追加前に整理した。
[責務の境界](../design/implementation-policy.md#source-boundaries)を整理した時点での方針は、backend の private 分離、生成 bindings の隔離、
`foo.rs` と `foo/`、integration test と実 GPU の ignored 試験の区分を維持することだった。
現在のraw Graph作成境界のextent/clear検査、動的なowner/revision、同期・寿命・容量・native失敗は保持する。
一般Programをさらに拡張する場合も、read scope省略の成立条件を再確認する。
既知の未再現native起動crash `sashiko-0pb`は未解決で、このレビューで解決したとは扱わない。

統合したRustソースでfmt、製品/開発の全target Clippy（`-D warnings`）、CPU通常66件、
`presentation,d3d12`のrelease通常180件、追加検証/Graph診断ありのrelease通常191件が成功した。
RTX 3060で逐次実行したreleaseの厳格Vulkan 46件、製品経路/新規回帰4件、
Renderer追加scanなしのbatch 1件、D3D12寿命1件、二API共有bufferの厳格/製品各1件の
合計54件が成功し、表示smokeも厳格/製品の両方で成功した。
各厳格gateは正常終了とnative最終解放後まで既存の診断判定を維持し、新規native警告/エラーはない。
製品構成の成功をnative検証が実効有効だった証拠へ流用しない。
Python 60件、Node 10件とshader再生成照合が成功した。
公式offline glTF validatorの0 error/1,591 warning/1,591 infoは従来の`issues`全体と一致し、
nativeの診断ゼロと区別する。Linuxは実GPU未実行で、CIのCPU/build確認を別に記録する。

<a id="source-reorganization"></a>

### B1実装前の4つの責務境界の整理

`sashiko-hyf`、整理前`9f6b3a4`。`sashiko-7ft.2.1`の一般Program機能を始める前に、
4点を実装・統合した。[設計](../design/implementation-policy.md#source-boundaries)と
[機械可読の検証記録](renderer/source-review.json)の`source_reorganization`に対応する。

| 対象 | 整理後の境界 |
|---|---|
| GPU非依存Graph | 公開facade、resource/pass/error/builder、共通解析を分離。Graphからengine型を参照せず、mesh変換はengine bridge、保証と追加はGraph builderが担当 |
| Vulkan Program | publication、creation、inline BindingPool、native recordを分離。作成・bindingにGraph依存なし。追加allocation/Arc/lockなし、lease保持とpool→Programの解放順を維持 |
| 両APIの物理資源 | backend直下のresources、Vulkan errorへ抽出。物理owner/factoryにGraph型の依存なし。D3D12のCPUアクセスは完了・範囲・排他的所有のprivate unsafe契約を明記 |
| Windows表示 | native Surface/Swapchain/slot/acquire guard/Program/commandsとGraph adapterを分離。native側にGraph状態を持たず、private slot/guardの操作が取消と退役を所有 |

公開入口はfacadeからの直接reexportで維持し、並行API、一般RHI、`mod.rs`を追加していない。
独立レビューでmesh provenance/Arc共有/失敗時の未追加、部分作成cleanup、
descriptorと参照資源、GPU＋present両完了、未確定失敗時の保持・旧世代退役を確認した。
依存方向の機械検査もすべて成功した。shaderのsource/binaryと、実行可能な固定操作の範囲は変えていない。

統合後のfmt、製品/開発の全target Clippy（`-D warnings`）、CPU通常67件、
`presentation,d3d12`のrelease通常183件、追加検証/Graph診断ありのrelease通常194件が成功した。
前節と同じrelease実GPU54件および製品/厳格の表示smokeが再び成功し、
resize/cancel/pending終了と最終native解放の既存診断判定を維持した。新規native警告/エラーはない。
Programのnative call site 38件とshader include 6件は不変。
WSIは53→52件で、唯一の差は不変limitsの再照会を既存Device cacheへ置換したことだった。
固定SDKのSPIR-V/DXIL再生成照合も成功した。

同じrelease CPU harnessで、compileのallocation 40,001回/7,125,062要求byteと、
frame構築18回/1,706,449要求byteが整理前後で一致した。
これは合成入力のallocation要求の確認で、実時間・GPU速度・Bistro性能の測定ではない。
Linux実GPU、別GPU/driver、Bistro全体、既知`sashiko-0pb`の再現・解決は今回未実行である。
