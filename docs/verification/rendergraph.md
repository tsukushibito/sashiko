# RenderGraph の構築・容量とメモリの検証

[構築時間](#rendergraph-hotspot-optimization)、[容量と保証の再利用](#rendergraph-review-fixes)、[通常フレームのメモリ](#通常フレームのメモリ規約と実装)は、入力と計測区間ごとに比較する。
各機能の導入時に扱わなかった GPU 経路については [二 API の実行結果](backends.md)を参照。

<a id="rendergraph-hotspot-optimization"></a>

## 現行RenderGraphの構築hotspotと削減

Windows x64、RTX 3060 で Vulkan と D3D12 を別々に実行した。1920×1080、同時進行 2 フレーム、計測用の GPU クエリーと CPU タイマーを有効化し、開発検証、メモリ計測、Tracy は無効にした。各 API で 3 プロセスを実行し、Graph 構築時間の中央値を集計した。

| API | 各走の平均値の中央値 | 各走の p95 の中央値 |
|---|---:|---:|
| Vulkan | 0.917 ms | 1.231 ms |
| D3D12 | 0.916 ms | 1.203 ms |

同じ入力で多数の読み取りを扱う費用を調べたもの。現在の別シーンでの費用は [固定負荷の手順](../development/performance.md#cpu-profile-workload) で構築とコンパイルを分けて測る。これは GPU の描画時間や提示間隔の値には使えない。

<a id="rendergraph-review-fixes"></a>

## RenderGraphの保証再利用・容量・公開APIのレビュー修正

[現在の契約](../design/rendergraph.md)、[容量の数え方](../design/rendergraph.md#capacity-planning)、
[再実行手順](../development/testing.md#graph-review-gates)を更新した。

| 修正 | 確認したこと |
|---|---|
| readerの区間複製を除去 | read-only accessを一件ずつ記録し、同じ範囲はAVLのkeyを共有。部分read→全域readと逆順の2,048 read、部分上書き、RAW/WAR/WAW、容量不足後の再利用を確認 |
| 一般indexのprefix保証 | count A/B/A、異なる頂点・Device上限、部分byte write、穴、snapshot、offset 0の完全prefix copyとshifted copyを確認。満杯は`GraphMetadata/Reconfigure`で、要約を追い出して再走査しない |
| Vulkanの共有descriptor | 異なる2 setは容量1で拒否し、同じsetの2 drawは容量1で描画成功。red→green→red、取消・reset・pending中の保持と出力を確認 |
| D3D12の画像slotとtarget view | description別候補/cursor、重複class、4,096画像、未使用classを含む返却を確認。3枚の色画像でもRTVは描画先の1個だけ、depth-onlyではDSV1個・RTV0個を実GPUで確認 |
| 確定したFrameGraph | graph/output/readbackを個別変更できないcompile-fail例、caller所有のimport出力とreadback/exportの対応、既存consumer移行、`buffer_desc`のowner・世代拒否を確認 |
| 説明・可読性 | 全13 Graph容量の単位と相互関係、compileの消費、import/exportとpoolの寿命をRustdocへ記載。`declare_pass`の圧縮記述を展開 |

<a id="program-binding"></a>

## Program由来bindingとshader stageのowned計画

buffer/ImageView/samplerの型付きbindingをComputeと各drawで共用し、Programから用途・
Vertex/Fragment/Compute stageと実footprintを導く。descriptor全範囲と実アクセスを分け、
命令・binding・定数・View/samplerを準備済みarenaへ所有する。
実際の別VS/FSに結び付いた`textured_mesh()`はVS Uniform16 byteとFS sampled画像/samplerを持つ。
既存の四Compute assetも同じGraph入口を使う。契約は[Graph設計](../design/rendergraph.md#owned-shader-bindings)に従う。

公開 API の試験では短命な入力、draw ごとの材質、mip・layer・depth の初期化、書き込み前の読み取り、循環、後続 draw でのフィードバックの拒否を確認した。スロット、種別、容量を誤った場合に確保済みの領域を再利用できることも確認した。[実機での Raster](backends.md#native-raster) と [Compute](backends.md#native-compute) は別に検証する。

## 通常フレームのメモリ規約と実装

[通常フレームのメモリ計測](../development/performance.md#frame-memory)で構成別に測る。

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
CPU のみの計測からはネイティブ資源の作成・破棄回数を判断できない。
[再実行手順](../development/performance.md#通常フレームのメモリ計測)を参照する。

共通はGraph/Snapshot/ImportRangesの準備済みslot、flatなaccess/draw/name/uploadと解析workspaceを使う。
論理Graphの区間は予約済みAVL node arenaへ移行し、offset順による全配列の後続移動を除去した。
`Graph::compile(self)`で同じbackingを凍結し、consumerが終わるまでpinする。全accessの一時Vecも`.2.2.1`で除去した。
Vulkanはnative実行/descriptor/stagingとwork/result/exportを別寿命のpoolへ分け、D3D12もnative実行と独立resultを事前作成する。
通常の容量不足では増設・暗黙waitをせず、必要な検査・同期・GPU/present/CPU寿命・native失敗処理を維持する。
資源変更に伴う旧meshの最後のsource/登録/Map nodeと旧Swapchainの破棄は明示保守へ分け、
通常frameの作業枠・readback返却はそのまま進める。旧meshのprepared pinが後から戻るcaseと、
回収可能な旧Swapchainを保持したまま18sourceを描くcaseでもゼロを確認した。

計測対象は Renderer が発行した操作に限る。ドライバーや OS 内部の確保、実際の VRAM の常駐量、別機材での長時間試験、実際の OOM とデバイスロストは含まない。

## D3D12 の再利用候補の探索

[資源探索のベンチマーク](../development/performance.md#resource-reuse-measurement)を Windows の release で実行した。5 条件とも予熱後、1 標本 256 フレーム、31 標本で通常確保・ゼロ初期化確保・再確保・解放は各 0 回。CPU 側の候補選択、利用判定、参照の取得・返却を測った。ドライバーと GPU の操作は含まない。
