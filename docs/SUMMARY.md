# 目次

[設計ガイドの入口](README.md)
[図で読む RenderGraph](design/rendergraph-overview.md)
[型・依存・寿命の設計図集](design/rendergraph-diagrams.md)

# 現在の設計

- [Sashiko ゲームエンジン設計](design/game-engine.md)
- [Sashiko SDK の配布設計](design/sdk.md)
- [処理ごとのメモリ規約と容量管理](design/memory.md)
- [Sashiko 独自の 3D 物理エンジンの設計方針](design/physics.md)
- [Sashiko UI の設計と制作ツールへの適用](design/gui-framework.md)
- [ライブインスペクタの設計](design/live-inspector.md)
- [キャラクターアニメーションの設計方針](design/animation.md)

- [3D 見下ろし型ローグライトサバイバーの制作計画](design/survivor-game.md)
- [オープンワールド3Dアクションの開発計画](design/open-world-action.md)
- [森林のクックと広域描画](design/forest.md)
- [RenderGraph の詳細な契約](design/rendergraph.md)
- [Vulkan の実行基盤](design/vulkan.md)
- [Renderer の実装方針と受入条件](design/implementation-policy.md)
- [ゲームエンジン向けアセットパイプラインの到達設計](design/asset-pipeline.md)
- [静的サーフェスライトマップベイカーの目標設計](design/lightmap-baker.md)
- [動的拡散GI（DDGI）の設計](design/ddgi.md)

# 設計を読むための指針

- [RenderGraph のベストプラクティス](guides/rendergraph-best-practices.md)
- [Vulkan のベストプラクティス](guides/vulkan-best-practices.md)
- [製品版と開発用の検証](guides/validation-policy.md)

# 技術調査

- [ゲームエンジンとレンダラーの GI システム調査](design/gi-systems-survey.md)
- [ライトマップベイクの技術調査（2026年12月）](design/lightmap-baking-research.md)

# 実行と検証

- [現在の検証状況](verification/current.md)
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
  - [Bistro の統合受入と性能](verification/bistro.md)
- [Examplesの実行と選び方](guides/examples.md)
- [ゲームプロジェクトと CLI](guides/projects.md)
- [開発・ビルド・試験](guides/development.md)
- [画素から描画品質を調べる](guides/visual-qa.md)
- [開発ツール](guides/tooling.md)
- [HTML 文書の生成と選定理由](guides/html-docs.md)

