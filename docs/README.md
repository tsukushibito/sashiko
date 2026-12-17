# Sashiko 開発ガイド

このディレクトリには現行の利用手順・設計・実装指針を置きます。
過去の版の検証記録や置き換え済みの設計判断はGit履歴から参照します。

RenderGraph は[図で読む設計ガイド](design/rendergraph-overview.md)から読み始められます。
[Mermaid の設計図集](design/rendergraph-diagrams.md)では、主要な型、依存解析、GPU実行、資源の寿命と容量を辿れます。
検索・章ナビゲーション付きの HTML 版は [mdBook の生成手順](guides/html-docs.md)に従って作成します。
生成先は `build/docs/index.html`、配布用ZIPは `build/rendergraph-html.zip`、CI の配布物は `rendergraph-html` です。

## 開発するときの入口

| 目的 | 参照先 |
|---|---|
| ゲームを見つけ、起動・検査・計測する | [プロジェクトと CLI](guides/projects.md)・[実行例](guides/examples.md) |
| 開発と SDK 配布の構成を確認する | [リポジトリの開発作業](guides/development.md#repository-tasks)・[SDK 配布設計](design/sdk.md) |
| 作業範囲・公開権限や並列作業を確認する | [リポジトリの作業規約](../AGENTS.md)・[Beads の操作と同期](../.beads/README.md) |
| クレートの責務やテストの置き場所を決める | [クレート境界](guides/development.md#crate-boundaries)・[テスト方針](guides/development.md#testing-policy) |
| 変更に必要な検証を選ぶ | [変更別の確認範囲](guides/development.md#verification-scope)・[CI の所要時間を比較する条件](guides/development.md#ci-performance) |
| ゲームの処理ごとに予約量と不足時の動作を決めたい | [メモリ規約と容量管理](design/memory.md)・[検証手順](guides/development.md#operation-memory)・[谷での適用結果](verification/world.md#capacity-policy) |
| 描画経路の保証を確認する | [検証の配置](guides/validation-policy.md)・[通常フレームのメモリ規約](design/implementation-policy.md#steady-state-memory)・[Vulkan の設計](design/vulkan.md) |
| 課題の作業場所を決め、完了時に片付ける | [課題別の生成物の保管と削除](guides/development.md#task-outputs) |
| 実機で確認した範囲と制限を調べる | [分野別の検証結果](verification/current.md)・[測定資料を残す基準](guides/development.md#verification-retention) |

## 最初に読む

### ゲーム制作とプレイの検証

| 読みたいこと | 入口 |
|---|---|
| 人と LLM がゲームとエンジンを一緒に改修し、複数作品で使うには | [Sashiko ゲームエンジン設計](design/game-engine.md)（作品ごとの組み込み、プレイ評価、編集データ、受け入れ条件） |
| Survivor の設計と制作計画を知りたい | [3D 見下ろし型ローグライトサバイバーの制作計画](design/survivor-game.md) |
| 「残響の谷」を遊ぶ、配置を編集する、Windows 版を作る | [起動と操作](guides/examples.md#echoes-of-the-valley)・[ゲームの構成](design/open-world-action.md#echoes)・[実機での検証](verification/world.md#echoes) |
| オープンワールドの開発計画を確認し、3 区画の往復を試したい | [Phase 1〜7 と実行手順](design/open-world-action.md)・[区画の再訪、メモリと時間的 AA の検証](verification/world.md#open-world) |
| Codex から入力を送り、同じ tick の状態や画面を確認する | [固定更新と割り当て](design/game-engine.md#fixed-input)・[操作プロトコル](guides/development.md#input-inspector)・[「残響の谷」の実行例](guides/examples.md#valley-input-qa)・[照合結果](verification/world.md#valley-input-qa) |
| ゲームの映像・音声で操作を選び、直前の区間を確認する | [対話プレイと自動 QA](guides/examples.md#valley-media-qa)・[固定 tick の履歴と消去](design/live-inspector.md#valley-media)・[実機での照合](verification/world.md#valley-input-qa) |
| 見た目を変える前に何を記録し、どの差を確認するか | [見た目を変更するときの検証方針](guides/development.md#image-regression) |
| 画面に見える木の LOD、影、TAA の履歴を調べるには | [画素から描画品質を調べる](guides/visual-qa.md)・[実機検証](verification/runtime.md#visual-qa) |
| プレイ中の個体を人と LLM が同じ時点で調べるには | [ライブインスペクタの設計](design/live-inspector.md) |
| 地形・手置き・生成物を確認し、Codex に画像で修正を依頼する | [ワールドレビューの使い方](guides/examples.md#world-review)・[造成と道・川の指示](guides/examples.md#terrain-routes)・[外観と SDF 文字](design/gui-framework.md#studio)・[区画原本と一括確定](design/open-world-action.md#world-review)・[採用分と次回起動の検証](verification/world.md#world-review) |

### 物理・アニメーション・音声・エフェクト

| 読みたいこと | 入口 |
|---|---|
| 物理の実行先を選び、同じ入力を異なる CPU で再現したい | [物理デモ](guides/examples.md#physics-lab)・[現行の物理 API](design/game-engine.md#衝突問い合わせと剛体)・[CPU と GPU の分担](design/physics.md#execution)・[決定性の保証範囲](design/physics.md#determinism)・[定常時のメモリ](design/physics.md#memory)・[再生・実機計測](verification/physics.md#physics) |
| 人型・四足型の動きを変換し、キャラクターの制御や描画に組み込む | [比較サンプルと素材の再生成](guides/examples.md#animation-lab)・[アニメーション設計と保存形式](design/animation.md)・[接地、位置・向きの補正、性能](verification/animation.md#character-motion) |
| 効果音、会話、空間音響、動的 BGM を組み込みたい | [音声の機能と契約](design/game-engine.md#game-audio)・[取り込み、編集と再生](guides/tooling.md#game-audio)・[信号と負荷の測定](verification/gameplay.md#game-audio) |
| 曲と効果音を作り、ゲームと同じ音で聴き比べたい | [音楽制作室と書き出し](guides/tooling.md#audio-production)・[「残響の谷」の曲と発音条件](design/open-world-action.md#valley-audio)・[通し録音の結果](verification/gameplay.md#valley-audio) |
| 粒子・光の軌跡・足跡を 3D や UI に加えたい | [VFX の再生と素材](design/game-engine.md#game-vfx)・[実行と調整](guides/examples.md#game-vfx)・[画質と負荷](verification/renderer.md#game-vfx) |

### 素材・ワールド・植生

| 読みたいこと | 入口 |
|---|---|
| ゲーム用の素材を取り込み、配布・差し替えたい | [Rust での装備の取込と配布](guides/tooling.md#equipment-cook)、[既存エンジンの比較、オフラインと実行時の責務、規模別の受け入れ条件](design/asset-pipeline.md) |
| Git worktree で大型の素材を扱いたい | [原本の選択取得、変換済みデータの共有、worktree 別の世代管理と受け入れ条件](design/asset-pipeline.md#worktree-storage) |
| 固定常駐、Mip 配信、仮想テクスチャを使い分ける | [設定とクック](design/asset-pipeline.md#virtual-textures)・[転送と同期](design/vulkan.md#vt-streaming)・[比較手順](guides/examples.md#vt-inspect)・[実機計測](verification/assets.md#vt-evaluation) |
| ゲーム独自のバイオームを作り、植生と地表材質を決める | [分布と散布、SVT と RVT](design/open-world-action.md#biome)・[検証と描画負荷](verification/world.md#biome) |
| 広域描画の計画と仮想ジオメトリの設計を確認し、植生の表示を比較する | [Phase 6 の統合計画](design/open-world-action.md#world-drawing)・[仮想ジオメトリ](design/open-world-action.md#virtual-geometry)・[比較手順](guides/examples.md#world-drawing)・[実機での比較](verification/world.md#world-drawing) |
| ゲームに遠景まで続く森林を配置する | [森林のクック、常駐、画面上の誤差と切り替え](design/forest.md)・[表示と実機負荷](verification/forest.md) |
| スギ・ケヤキ・アカマツを生成して編集する | [樹形スタジオと Rust API](guides/tooling.md#vegetation)・[成長モデルと谷への導入](design/open-world-action.md#vegetation)・[方式と描画負荷の比較](verification/vegetation.md#vegetation)・[スギ林の影と負荷](verification/vegetation.md#tree-shadow-cost) |
| 草花を設計してスギ林と草原に配置する | [草花の編集と書き出し](guides/tooling.md#ground-cover)・[群落と描画](design/open-world-action.md#ground-cover)・[写真との比較と描画負荷](verification/vegetation.md#ground-cover) |
| 林の光の筋と高さ霧・局所霧を調整する | [標準 Renderer の Froxel](guides/tooling.md#froxel)・[残響の谷での切り替え](guides/examples.md#valley-froxel)・[散乱と照明](design/open-world-action.md#froxel)・[スギ林での検証](verification/vegetation.md#froxel) |
| Namaqualand の屋外区画を歩いて植生 LOD を比較する | [準備・操作](guides/examples.md#namaqualand)・[UE5との影と性能の比較](verification/scenes.md#vsm-walk)・[太陽光の測光](verification/scenes.md#namaqualand-photometry)・[空の照明と明暗差](verification/scenes.md#namaqualand-sky-light)・[岩と地面の接地比較](verification/scenes.md#namaqualand-contact)・[ストリーミング](verification/scenes.md#namaqualand-residency) |

### 描画の組み込みと標準パス

| 読みたいこと | 入口 |
|---|---|
| Examplesを動かしたい | [Examplesの実行と選び方](guides/examples.md) |
| ゲームエンジンに組み込みたい | [シーンの所有、カメラごとの描画方式、1 フレームの組み立て](guides/tooling.md#scene-materials)、[Windows の複数表示](design/rendergraph.md#windows-presentation)、[組み込み機能の検証](verification/runtime.md#engine-integration) |
| 描画の二つのクレートの使い分けと判断根拠を知りたい | [renderer と sashiko-renderer-core の責務と利用コード](design/implementation-policy.md#renderer-core-plan)、[訓練場と Bistro の実機結果](verification/runtime.md#engine-integration) |
| 数学ライブラリの配置や差し替え方を決めたい | [座標変換の責務、公開型と trait の選び方、共通の挙動テスト](design/implementation-policy.md#math-library-policy) |
| Rustで標準パスやレシピを使いたい | [`sashiko-renderer`の標準部品](design/rendergraph.md#公開標準パスと標準グラフ) |
| PBR・Unlit・独自シェーダーを同じシーンで描きたい | [マテリアルの作成・共有・更新](guides/tooling.md#scene-materials) |
| 肌と眼球を描き、FaceWorks の画像と比較したい | [人物の撮影と比較](guides/examples.md#character-rendering-lab)・[材質 API](guides/tooling.md#character-materials)・[設計](design/asset-pipeline.md#character-materials)・[検証結果](verification/renderer.md#character-rendering-lab) |
| PBR Forwardを小さなシーンで試したい | [サンプルの起動](guides/examples.md#pbr-forward-example)、[標準レシピとHDRへのパスの追加](guides/tooling.md#pbr-forward-recipe) |
| Rustで独自パスを組み合わせたい | [パイプラインの準備と合成](guides/tooling.md#rust-pipeline) |

### ライティングとベイク

| 読みたいこと | 入口 |
|---|---|
| 実行時に BLAS・TLAS を更新したい | [AS 管理と Graph の契約](design/rendergraph.md#実行時のレイトレーシング用加速構造)・[実機テスト](guides/development.md#as-test)・[検証結果](verification/lightmaps.md#as-manager) |
| 動的GIを設計・評価したい | [DDGI の実装設計と HWRT・SDF 配布方針](design/ddgi.md)、[Lucy の実行手順](design/ddgi.md#lucy-evaluation)、[実機の誤差・減光応答・GPU時間](verification/ddgi.md#lucy-ddgi) |
| ライトマップと照度プローブを使いたい | [ベイクと描画](guides/examples.md#bistro-baked-lighting)、[Bistro の比較画像と精度](verification/lighting.md#bistro-baked-lighting) |
| 静的ライトマップをベイクしたい | [レシピと公開手順](guides/examples.md#lighting-bake-volumes)・[容量指定の実装と画質・費用](verification/lightmaps.md#budget-lightmap)・[ベイカーの設計](design/lightmap-baker.md)・[Lucy 検証室と Cycles・Glim の比較](verification/lightmaps.md#lucy-lightmap)・[箱を使った M1 実測](verification/lightmaps.md#m1-lightmap)・[Glim と Godot の実測](verification/lightmaps.md#external-lightmap-bakers) |
| ライトマップの保存形式と適応密度の提案を検討する | [Phase 1–3 設計案（PDF）](tmp/Sashiko_Lightmap_Phase1-3_Design.pdf)・[標準昼光の実測](verification/scenes.md#standard-daylight) |
| ライトマップベイクの実装候補と参考資料を調べたい | [技術調査（2026年12月時点）](design/lightmap-baking-research.md)・[現行設計](design/lightmap-baker.md) |

### RenderGraph と実行基盤

| 読みたいこと | 入口 |
|---|---|
| 全体像をつかみたい | [図で読むRenderGraph](design/rendergraph-overview.md)：短いコード例、依存関係の図、処理と資源の寿命 |
| 型や処理の関係を図で追いたい | [設計図集](design/rendergraph-diagrams.md)：型の関係、owned命令、compile、producer/hazard、範囲、投入・完了、import、容量 |
| APIの正確な動作を確認したい | [RenderGraphの契約](design/rendergraph.md)：宣言、初期化、不要パス除去、owned Raster/Computeと画像copy、所有と容量 |
| 公開 API の使い分けを知りたい | [汎用 Graph・標準パス・標準グラフ](design/implementation-policy.md#public-api-layers)と[移行と受入](design/implementation-policy.md#public-api-migration) |
| 準備容量と不足時の対処を知りたい | [容量不足の回復](guides/development.md#runtime-capacity)：Graph／両Runtimeの上限、型付き理由、poll・結果消費・owner返却と再準備の違い |
| Graphの予約量や容量不足を扱いたい | [容量の数え方](design/rendergraph.md#capacity-planning)：各上限の単位、compileの消費、poolの変更と所有者の返却 |
| 共通Runtimeでフレームを処理したい | [準備容量と不足時の回復](guides/development.md#runtime-capacity)と[共通Runtimeと標準HDR出力の検証](verification/runtime.md#shared-runtime-and-standard-output) |
| GPU上の実行を知りたい | [Vulkanの設計](design/vulkan.md)と[D3D12の設計](design/implementation-policy.md#d3d12-runtime)：同期、実行枠、資源管理、投入・完了 |
| 二APIのWindows表示を使いたい | [表示の共通契約](design/rendergraph.md#windows-presentation)と[操作・受入・計測](guides/development.md#windows-presentation)：自由camera、resize、VSync、pending終了 |

### Bistro の描画と比較

| 読みたいこと | 入口 |
|---|---|
| Bistro と Sponza を標準ビューアーで歩く、撮影する | [昼光シーンの再クックと起動](guides/examples.md#standard-daylight)・[4 視点の実機画像](verification/scenes.md#standard-daylight) |
| 2つのBistroサンプルを試したい | [サンプルの起動](guides/examples.md#最初に動かす)、[描画構成とシャドウ再利用](guides/tooling.md#bistro-scene-pipeline) |
| Bistroを二APIで描画・計測したい | [cookとForward PBR](guides/development.md#bistro-pbr)：MikkTSpace、DDS mip、材質・alpha、画像比較と通常releaseの計測 |
| IBL・影・HDRを含むBistroを比較したい | [B3の再現手順](guides/development.md#bistro-b3)、[受入・Godot比較](verification/bistro.md#bistro-lighting)、[120 FPS目標の実測](verification/bistro.md#bistro-120-performance) |
| Bloomを含むBistroを表示・検証したい | [B5の操作・再現手順](guides/development.md#bistro-b5)、[統合受入の結果](verification/bistro.md#bistro-b5-acceptance)、[Bloomの実証](verification/bistro.md#bistro-bloom-fixture) |
| Bistro の到達点を確認したい | [設計と受入条件](design/implementation-policy.md#bistro-roadmap)・[二 API の統合受入](verification/bistro.md#bistro-b5-acceptance) |

### 性能測定と改善の確認

| 読みたいこと | 入口 |
|---|---|
| Windows のゲームで OS 自動・HighQoS・CPU Sets を切り替えたい | [主スレッドの設定](design/game-engine.md#frame-thread)・[谷と森林飛行での比較](verification/runtime.md#frame-thread) |
| 遅いフレームを CLI で調べて CPU と GPU の時間軸を画像にしたい | [収録と画像化](guides/tooling.md#frame-profiling)・[実機検証](verification/runtime.md#frame-profiling) |
| 非管理者でCPU処理の内訳を調べたい | [Tracyの手動zone](guides/tooling.md#tracy-profiling)：既定offの計装、Bistroの測定窓、[実トレースと費用・hotspot](verification/bistro.md#bistro-tracy) |
| 大量オブジェクトの可視判定、Graph構築、コマンド記録を並列化したい | [標準RendererとGraphの仕組み](design/rendergraph.md#raster-recording)、[専用ベンチの実行手順](guides/development.md#standard-renderer-jobs)、[Vulkan・D3D12の実測](verification/runtime.md#standard-renderer-jobs) |
| Graph・D3D12のCPU処理削減を確認したい | [変更前後の通常版計測・実発行数・描画とメモリ受入](verification/bistro.md#bistro-cpu-optimization)：共有binding、不変snapshot、import検索表、SRV再利用とbarrier集約 |
| 現行Graph構築のhotspotと改善を確認したい | [通常releaseの独立前後比較](verification/rendergraph.md#rendergraph-hotspot-optimization)：小writer判定、read索引、Vulkan prepareの分解と交換条件 |
| RenderGraphレビュー修正の結果を確認したい | [保証再利用・画像slot・出力APIの修正受入](verification/rendergraph.md#rendergraph-review-fixes)：CPU、実GPU、通常frameメモリと全Bistro反復の確認範囲 |

## 文書一覧

| 分類 | 文書 | 内容 |
|---|---|---|
| 技術調査 | [ゲームエンジンとレンダラーの GI システム調査](design/gi-systems-survey.md) | 各実装の間接照明方式、ライトマップと動的照明の組み合わせ、比較評価の方法と出典。[動的DDGIの方式・更新予算・Sashikoでの評価案](design/gi-systems-survey.md#practical-ddgi)。 |
| 研究提案・未採用 | [ライトマップを用いた差分 GI（PDF）](design/differential-gi.pdf) | 動的物体による間接光の遮蔽と色移りを扱う。単一物体での比較方法と、複数物体の GPU 試作へ進む条件を示す。 |
| 利用手順 | [Examples](guides/examples.md) | 各ターゲットの前提、入門コマンド、比較・計測の導線 |
| 利用手順 | [開発手順](guides/development.md) | 環境構築、Bistro素材と再現条件の準備、ビルド、試験、性能測定 |
| 利用手順 | [描画品質の検査](guides/visual-qa.md) | シナリオ、対話操作、画素選択と追跡、区間再収録、比較 |
| 利用手順 | [開発ツール](guides/tooling.md) | 依存監査、D3D12 bindings生成、SPIR-V／DXIL検証、[外部シェーダー取込](guides/tooling.md#runtime-shader-import)、[Rustのパイプライン構築](guides/tooling.md#rust-pipeline)、[Bistro cook・shader・比較](guides/tooling.md#bistro-tools)、[Tracy zone](guides/tooling.md#tracy-profiling)・[WPR CPUプロファイル](guides/tooling.md#cpu-profiling)、RenderDoc |
| 利用手順 | [HTML文書](guides/html-docs.md) | フレームワーク比較とmdBook選定、ビルド、閲覧、配布・更新 |
| 設計 | [Sashiko 独自の 3D 物理エンジン](design/physics.md) | CPU の移動と剛体、GPU 一括処理との切り替え、決定性、保存形式、容量不足からの再試行 |
| 設計 | [ライブインスペクタ](design/live-inspector.md) | ECS に依存しない個体の識別、CLI と JSON、観測時点・履歴・編集の契約 |
| 設計 | [Sashiko UI の設計](design/gui-framework.md) | HUD・メニュー・制作ツールの入力、スタイルと SDF 文字、描画資源の寿命、SDR 合成 |
| 実装規約 | [製品版と開発用の検証方針](guides/validation-policy.md) | 保証を置く境界、製品から外す検証、実行状態・失敗処理、ビルド構成と受入 |
| 実装指針 | [Vulkanベストプラクティス](guides/vulkan-best-practices.md) | 一次資料に基づく能力照会、同期・寿命、メモリ、描画・Compute、WSI、検証・性能 |
| 実装指針 | [RenderGraphベストプラクティス](guides/rendergraph-best-practices.md) | 公開設計の比較、依存・内容・寿命、コンパイル、同期、資源配置、並列化、検証 |
| 設計 | [実装方針](design/implementation-policy.md) | [通常フレームのメモリ規約](design/implementation-policy.md#steady-state-memory)、[三層の公開 API 方針](design/implementation-policy.md#public-api-layers)・[移行と受入](design/implementation-policy.md#public-api-migration)、[公開 API の比較](design/implementation-policy.md#public-api-comparison)、[基盤比較と採用・移行範囲](design/implementation-policy.md#foundation-selection)、Bistro の受入条件、現行 D3D12 の契約 |
| 設計 | [RenderGraph](design/rendergraph.md) | 共通宣言・依存解析、二APIのbuffer・画像・trusted Rasterとblend／depth、sRGB・2D mip chain、import/export・履歴、登録資源を保持する再準備、二APIの表示契約、エンジン入力と拡張 |
| 設計の導入 | [図で読むRenderGraph](design/rendergraph-overview.md) | 全体像、具体例、producerとhazard、GPU実行・CPU結果の寿命、現在の対応範囲 |
| 設計図 | [型・依存・寿命の設計図集](design/rendergraph-diagrams.md) | Mermaid定義を正本にした構造図・型関係図・フロー・シーケンス・状態遷移 |
| 設計 | [Vulkan基盤](design/vulkan.md) | 現在有効な契約、Windows表示、任意計測と採用理由 |
| 検証 | [現在の検証状況](verification/current.md)・[検証ファイルの配置](verification/current.md#verification-layout) | 実行済みの確認、測定条件、未確認範囲 |
| 性能目標 | [Godot Bistro比較](verification/bistro.md#godot-bistro)・[生sample](verification/renderer/godot-bistro.json)・[再現手順](guides/development.md#godot-bistro) | B2相当のCPU/GPU予算、60 FPS基本/120 FPS追加目標、全量/culling/計測有無の独立反復と比較条件の差 |
| 照明・性能比較 | [BistroのIBL・影・HDR受入](verification/bistro.md#bistro-lighting)・[共有データ](verification/scenes/bistro-lighting.json)・[比較画像](verification/scenes/bistro-lighting-preview.png) | B3の二API画像・資源受入、全mip・CPU条件を揃えた24回の比較、CPU/GPUの参考予算と残る変動 |
| メモリ・更新受入 | [Bistroの常駐・差し替え](verification/bistro.md#bistro-residency)・[共有データ](verification/assets/bistro-residency.json)・[再現手順](guides/development.md#bistro-residency) | 全素材、同時View、pending差し替え、容量不足と再試行、native必要量とOSの使用量・予算の区別 |
| 検証データ | [ソースレビューと効率整理の証拠](verification/renderer/source-review.json) | Graph依存・区間解析と資源探索の前後CPU比較・生sample、Graph／Runtime容量API、通常frameメモリ、表示/descriptorの整理、native再受入、shader故障/改行再現、Blender全量同等性。所見は[検証状況](verification/current.md) |
| 検証データ | [Bistro素材検証](verification/assets/bistro-assets.json)・[比較画像](verification/assets/bistro-assets-preview.png) | 公式入力hash、全mesh/材質/画像の対応、変換・再生成・CPU画像QA |
| 検証データ | [Bistro alpha解釈](verification/assets/bistro-alpha.json)・[近景比較画像](verification/assets/bistro-alpha-preview.png) | 2材質の元値・全mip、Falcor一次ソース、alpha保持と不透明化の比較・確定方針 |
| 検証データ | [Bistro描画条件](../examples/renderer-scenes/assets/bistro/conditions.json)・[設定検証と実行記録](verification/scenes/bistro-conditions.json)・[CPUプレビュー](verification/scenes/bistro-conditions-preview.png) | 固定7視点・巡回・sun/IBL/露出、照明候補、二API比較と性能校正の条件 |
| 検証データ | [基盤比較の実機小試作](verification/renderer/foundation-comparison.json) | 固定wgpu、二APIのowned Raster/Compute、期待byte、検証flagsの負の対照、source hashと未確認範囲 |
| 素材 | [Bistro LFS素材](../examples/renderer-scenes/assets/bistro/README.md)・[manifest](../examples/renderer-scenes/assets/bistro/manifest.json) | 公式原本・検証済み屋外glTF・環境HDR、取得・ライセンスと全ファイルhash |
| 検証データ | [現在のフレーム計測](verification/renderer/current-metrics.json) | headless／二API Windows表示の環境、CPU／GPU・VSync別統計と生sample |
| 検証データ | [通常フレームのメモリ計測](verification/renderer/frame-memory.json) | CPU確保/再確保/解放とnativeイベントの観測範囲、変動フレームの基準値、ゼロ目標の未達状況 |
| 検証データ | [RenderGraph比較計測](verification/renderer/rendergraph-metrics.json) | 資源cache、標準draw batchの共有／異なるmesh比較、統計・生sample、RGBA照合 |
| 検証データ | [エンジン負荷の計測](verification/renderer/engine-workloads-metrics.json) | 大メッシュ・複数Viewの受入、製品／検証構成の比較、CPU保持量probe・生sample |

## 更新方針

- コマンドや導入方法は`guides/`、仕様・制約・設計の理由は`design/`へ反映します。
- 実行結果と未確認範囲は[検証索引](verification/current.md)から辿れる該当分野の文書にまとめます。資料の追加・置き換え・削除には[検証資料を Git に残す基準](guides/development.md#verification-retention)を使います。
- 段階別のbaselineや日付順のADRファイルは増やさず、現在の文書へ内容を統合します。
  置き換える前の内容はコミットへ残します。
- 新しい文書が必要な場合も、まず既存の文書にまとめられるかを確認します。
  追加・移動時はこの一覧、[HTML 版の目次](SUMMARY.md)、参照リンクと該当する索引を更新します。
- 課題と今後の作業はBeadsで管理します。

過去の状態は、例えば`git log --all -- docs`や`git show <commit>:<path>`で参照できます。
