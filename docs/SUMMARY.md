# 目次

[Sashiko ドキュメント](README.md)

# ゲーム制作

- [Sashiko を始める](guides/getting-started.md)
- [ゲームプロジェクトと CLI](guides/projects.md)
- [Terrain Lab で地形を作る](guides/terrain-lab.md)
- [地形をゲームに組み込む](guides/terrain-runtime.md)
- [サンプルゲームと機能別の検証](guides/examples.md)
- [ゲームの素材を準備する](guides/assets.md)
- [水彩レンダラーと Watercolor Lab](guides/watercolor.md)
- [画素から描画品質を調べる](guides/visual-qa.md)
- [ゲームの性能を調べる](guides/profiling.md)
- [ゲームを配布する](guides/packaging.md)

# エンジン開発

- [開発の進め方](development/workflow.md)
- [クレートの責務とビルド環境](development/repository.md)
- [リポジトリのツール](development/tooling.md)
- [変更に応じた検証](development/testing.md)
- [継続的インテグレーション](development/ci.md)
- [GPU と表示の受け入れ試験](development/gpu-tests.md)
- [描画性能とメモリの測定](development/performance.md)
- [ゲームを外部から操作する](development/inspector.md)
- [制作ツールの個別操作](development/production-tools.md)
- [素材の変換とパッケージ管理](development/asset-tools.md)
- [描画パイプラインと材質の組み込み](development/rendering.md)
- [描画 API のサンプルと専用ビルド](development/renderer-examples.md)
- [シェーダーと D3D12 バインディングの保守](development/shaders.md)
- [CPU と GPU の詳細な調査](development/diagnostics.md)
- [RenderGraph設計のベストプラクティス](development/rendergraph-best-practices.md)
- [Vulkan実装・レビューのベストプラクティス](development/vulkan-best-practices.md)
- [製品版と開発用の検証方針](development/validation-policy.md)
- [HTML 文書の生成とフレームワーク選定](development/html-docs.md)

# 設計と技術契約

- [図で読む RenderGraph](design/rendergraph-overview.md)
- [型・依存・寿命の設計図集](design/rendergraph-diagrams.md)
- [Sashiko ゲームエンジン設計](design/game-engine.md)
- [Sashiko SDK の配布設計](design/sdk.md)
- [処理ごとのメモリ規約と容量管理](design/memory.md)
- [Sashiko 独自の 3D 物理エンジンの設計方針](design/physics.md)
- [Sashiko UI の設計と制作ツールへの適用](design/gui-framework.md)
- [ライブインスペクタの設計](design/live-inspector.md)
- [キャラクターアニメーションの設計方針](design/animation.md)
- [オープンワールド3Dアクションの開発計画](design/open-world-action.md)
- [地形と岩壁の生成・編集、区画配信と水系](design/terrain.md)
- [初夏の里山の景観目標](design/satoyama.md)
- [川、水たまり、水際](design/water.md)
- [時刻・天候・風・雨と夜空](design/environment.md)
- [森林のクックと広域描画](design/forest.md)
- [RenderGraph の詳細な契約](design/rendergraph.md)
- [Vulkan の実行基盤](design/vulkan.md)
- [Renderer の実装方針と受入条件](design/implementation-policy.md)
- [描画パイプラインと共通基盤](design/renderer-pipelines.md)
- [ゲームエンジン向けアセットパイプラインの到達設計](design/asset-pipeline.md)
- [合成材質・材質 LOD とシェーダー](design/materials.md)
- [静的サーフェスライトマップベイカーの目標設計](design/lightmap-baker.md)
- [動的拡散GI（DDGI）の設計](design/ddgi.md)

# 技術調査

- [ゲームエンジンとレンダラーの GI システム調査](design/gi-systems-survey.md)
- [ライトマップベイクの技術調査（2026年12月）](design/lightmap-baking-research.md)

# 検証結果

- [現行実装の検証状況](verification/current.md)
  - [広域描画・区画配信とワールド編集](verification/world.md)
  - [樹木・草花・森林の影と霧](verification/vegetation.md)
  - [森林 LOD の表示と実機負荷](verification/forest.md)
  - [シーンの表示と画質比較](verification/scenes.md)
  - [ゲームの統合・操作・音声](verification/gameplay.md)
  - [アニメーションとスキニング](verification/animation.md)
  - [物理と再生の再現性](verification/physics.md)
  - [アセットの変換・公開・配信](verification/assets.md)
  - [加速構造と静的ライトマップ](verification/lightmaps.md)
  - [光源・プローブと反射](verification/lighting.md)
  - [動的 GI の追跡と更新](verification/ddgi.md)
  - [DDGI と ADGI の履歴・収束](verification/adgi.md)
  - [標準描画・シェーダーと画面効果](verification/renderer.md)
  - [実行基盤・並列処理と開発ツール](verification/runtime.md)
  - [RenderGraph の構築・容量とメモリ](verification/rendergraph.md)
  - [Vulkan・D3D12 の実行と表示](verification/backends.md)
  - [Bistro の素材と表示条件](verification/bistro.md)
