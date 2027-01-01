# Sashiko ドキュメント

ゲームを動かすには [最初の実行](guides/getting-started.md)、エンジンを変更するには [開発の進め方](development/workflow.md) から始めます。実測値と適用範囲は [現行実装の検証状況](verification/current.md) にまとめています。

## ゲーム制作

| やりたいこと | 読むガイド |
|---|---|
| 開発環境を用意し、最初のゲームを動かす | [導入](guides/getting-started.md) |
| ゲームの設定と使えるコマンドを調べる | [プロジェクトと CLI](guides/projects.md) |
| 雨を曳く鹿を起動する、エンジンの機能を一つずつ試す | [サンプルゲームと機能別の検証](guides/examples.md) |
| 初夏の里山を舞台にした短編の遊び方、原画、今後の構想を見る | [雨を曳く鹿](design/rainbound-hart.md) |
| 雨を曳く鹿に代わる、時刻と天候を変えて遊ぶ次のサンプルゲームの企画と原画を見る | [狐の嫁入り](design/fox-wedding.md) |
| 渓谷を生成して歩く、マウスで編集する、Codex の提案や雨天の照明を比べる | [Terrain Lab](guides/terrain-lab.md) |
| 地表素材を選び、編集した地形を配布する | [岩壁の誘導と固定](guides/terrain-lab.md#岩壁を誘導して仕上げる)、[地形をゲームに組み込む](guides/terrain-runtime.md)、[地形と岩の区画配信](design/terrain.md#terrain-atlas) |
| 素材を取得・変換し、ゲームに渡す | [素材の準備](guides/assets.md) |
| 人物や怪異、小物を原型からゲーム用に仕上げる | [Meshy と Blender で高品質なモデルを作る](guides/meshy-blender.md) |
| 水彩で花を描き、PBR と見比べる | [Watercolor Lab](guides/watercolor.md) |
| 同じ操作を再生し、描画の差を調べる | [画質検査](guides/visual-qa.md) |
| 遅いフレームを特定し、条件を揃えて比べる | [性能計測](guides/profiling.md) |
| 検査済みの配布物を作る | [ゲームの配布](guides/packaging.md) |

## エンジン開発

- [課題と出力の管理](development/workflow.md)、[クレートの責務とビルド](development/repository.md)、[保守ツール](development/tooling.md)
- [変更に応じた検証](development/testing.md)、[実機試験](development/gpu-tests.md)、[性能とメモリ](development/performance.md)、[CI](development/ci.md)
- [制作ツール](development/production-tools.md)、[素材パイプライン](development/asset-tools.md)、[インスペクタ](development/inspector.md)、[CPU・GPU 診断](development/diagnostics.md)
- [描画の組み込み](development/rendering.md)、[サンプルと専用ビルド](development/renderer-examples.md)、[シェーダー](development/shaders.md)
- [描画パイプラインと共通基盤](design/renderer-pipelines.md)
- [RenderGraph](development/rendergraph-best-practices.md)、[Vulkan](development/vulkan-best-practices.md)、[検証方針](development/validation-policy.md)、[HTML 生成](development/html-docs.md)

## 設計と技術契約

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
- [初夏の里山の景観目標](design/satoyama.md) — 林道、草原、渓流から尾根と谷全体までの参考画 6 枚
- [里の木橋と登山道の人道橋](verification/current.md#hart-bridges) — 三人称での往復、分岐の踏み跡、木組みと蹄跡の検査
- [地形の生成・編集と水系](design/terrain.md)、[地表被覆の GPU 合成と仮想テクスチャ](design/terrain.md#ground-pages)、[最近景の比較](verification/world.md#ground-hybrid)、[全域 VT 960 の区画配信と転送量](verification/world.md#ground-inputs)、[土と砂利の反復模様](verification/world.md#ground-stripes)、[移動中の負荷と瞬間移動後の復帰](verification/world.md#ground-motion)
- [川、水たまり、水際](design/water.md)
- [時刻・天候・風・雨と夜空](design/environment.md)
- [森林のクックと広域描画](design/forest.md)
- [RenderGraph の詳細な契約](design/rendergraph.md)
- [Vulkan の実行基盤](design/vulkan.md)
- [Renderer の実装方針と受入条件](design/implementation-policy.md)
- [ゲームエンジン向けアセットパイプラインの到達設計](design/asset-pipeline.md)
- [合成材質・材質 LOD とシェーダー](design/materials.md)、[PBR マテリアルデカール](design/materials.md#material-decals)、[路面と岩肌への配置](design/terrain.md#terrain-decals)
- [静的サーフェスライトマップベイカーの目標設計](design/lightmap-baker.md)
- [動的拡散GI（DDGI）の設計](design/ddgi.md)

## 技術調査

調査資料は設計を検討するための参考です。実装の対応範囲と測定結果は各設計と検証ページを参照してください。

- [ゲームエンジンとレンダラーの GI システム調査](design/gi-systems-survey.md)
- [ライトマップベイクの技術調査（2026年12月）](design/lightmap-baking-research.md)
- [差分 GI の研究提案（PDF）](design/differential-gi.pdf)

## 検証と更新

[検証結果の索引](verification/current.md)から分野ごとの対象、条件、測定値、未確認事項を確認できます。契約を変更するときは、使い方、設計、該当する検証結果、[本の目次](SUMMARY.md)と参照元を同時に更新します。保存する情報は[検証資料の基準](development/workflow.md#verification-retention)に従います。
