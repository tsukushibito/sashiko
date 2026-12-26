# Sashiko

Sashiko（刺し子）は、AI エージェントと人がゲームを共同開発するための Rust 製ゲームエンジンを目指しています。シーンやアセットを編集し、その結果を再現可能な実行・検証で確かめられることを設計の軸にします。

[はじめての実行](docs/guides/getting-started.md)では、小さなゲームで起動と状態の検査を試せます。Bistro・Sponza・Namaqualand の起動方法は[シーンビューアーのガイド](verification/scenes/renderer/docs/viewer.md)を参照してください。

短編アクション **[残響の谷](examples/echoes-of-the-valley/docs/play.md#echoes-of-the-valley)** では、二つの花道から好きな方を選び、音の謎を解き、石の守護者の封印を解いて帰還します。Windows 版の作成と GPU を使わない通しプレイの両方を試せます。

## プロジェクトを見つける

```sh
cargo sashiko list
cargo sashiko list --verification
cargo sashiko --project examples/echoes-of-the-valley doctor --json
cargo sashiko --project examples/echoes-of-the-valley profile list --json
cargo xtask list
```

[ゲーム制作の入口](docs/guides/projects.md)は `cargo sashiko` です。ルートの `list` でサンプルゲームを、`list --verification` で検証用のプロジェクトを探せます。描画機能を個別に調べるときは[小さなシーン](docs/guides/examples.md#frame-scene)を使うと、ゲーム素材の準備を省けます。プロジェクト内なら `--project` を省略できます。リポジトリの検査や生成には [`cargo xtask`](docs/development/tooling.md#repository-tasks) を使います。配布版の作り方と初版の対象範囲は [Sashiko SDK の設計](docs/design/sdk.md)を参照してください。

## ワークスペースの構成

| 配置 | 役割 |
|---|---|
| [`crates/`](crates/) | ゲーム向け API とランタイム。描画、物理、地形、区画読み込み、音声、ゲーム内で使う任意の計測・検査機能 |
| [`tools/crates/`](tools/crates/) | 編集、生成、ベイク、レビュー、QA・検査結果の解析に使う共通ライブラリ |
| [`tools/`](tools/) 直下 | プロジェクト CLI、素材変換、QA、プロファイル、エディタと各スタジオ |
| `examples/` | サンプルゲーム「残響の谷」とその素材・シナリオ・起動手順 |
| `hosts/` | Web と WinForms のホスト統合 |
| [`verification/`](verification/README.md) | 機能別の検証シーン・ホストと固定入力、ベンチマーク、独立した参照計算 |
| `xtask/` と `ci/` | リポジトリの開発作業と CI の制御 |
| `compat/` | ワークスペースの依存差し替え |

[クレートの責務と依存関係](docs/development/repository.md#crate-boundaries)は `cargo xtask check deps` で検査できます。「残響の谷」は同じ Cargo パッケージのまま、編集・レビュー・QA を選んだときに対応する制作機能を組み込みます。

## ゲームを作る

三人称の移動・アニメーション・区画読み込みを組み合わせた[オープンワールドの往復例](docs/design/open-world-action.md)を、GPU なしで実行できます。[出力先](docs/development/workflow.md#task-outputs)を設定し、同じ保存先で二度実行すると、橋で拾った鍵が次の起動にも引き継がれます。

```powershell
cargo run --locked --release -p sashiko --features physics --example open_world -- "$taskRun/route"
```

[sashiko クレート](crates/sashiko/src/lib.rs)は固定更新、入力とリプレイ、シーンと原型、アニメーション、空間検索、HUD、音声、セーブを提供します。[地形](crates/sashiko-terrain/)と[区画読み込み](crates/sashiko-streaming/)を使う[最小ゲーム](verification/hosts/standalone/main.rs)では、描画機能を有効にせずに地形を読み込み、移動して区画を解放します。GPU なしで固定更新を使う最小例は `cargo run --locked -p sashiko --example fixed_game` で実行できます。

[sashiko-audio](crates/sashiko-audio/src/lib.rs) は描画と独立して動きます。[音声の制作と試聴](docs/development/production-tools.md#game-audio)では、音源の取り込み、Tk エディタ、Windows・Linux・macOS と Web で同じ空間音響と動的 BGM を鳴らす手順を紹介します。

## 描画サブシステム

Bistroの原本と検証済み素材はGit LFSで共有します。
取得・ライセンス・容量は[素材ガイド](verification/scenes/renderer/assets/bistro/README.md)を参照してください。

[描画基盤](docs/design/renderer-pipelines.md)は、Graph と実行環境の `sashiko-renderer-core`、
カメラ・形状・ビュー記録を共有する `sashiko-renderer`、標準描画の `sashiko-renderer-pbr` に分かれます。
GPUに依存しないRenderGraphの宣言・解析と、Vulkan 1.3（ash / vk-mem）および
WindowsのD3D12による実行を提供します。どちらも単一キューで、メッシュ描画、深度、Raster・Compute、
資源の転送、import/export、履歴、読み戻し、Windows表示に対応します。

設計上、シーン階層・アニメーション・カメラ・アセットのロードとフレーム進行はエンジン側の責務です。
用途に合わせて次の入口を選べます。

| 用途 | 入口 |
| --- | --- |
| 画風に合わせて材質とパスを定義する | `sashiko-renderer` の `GeometryScene` と `MaterialTable` を使い、`ViewPipeline` を実装します。[入力と履歴](docs/design/renderer-pipelines.md) |
| 標準シーンにメッシュ・材質を登録し、カメラごとに描く | `sashiko-renderer-pbr` の `ViewRenderer` に標準または独自の `ViewPipeline` を登録します。複数の方式・解像度のビューを一つのGraphに記録できます。[組み込み手順](docs/development/rendering.md#scene-materials) |
| 標準PBRに独自パスを組み込む | `GeometryPipeline` からHDRと必要な深度を受け取り、Bloomや独自エフェクト、SDR出力をつなぎます。[パス合成](docs/development/rendering.md#rust-pipeline) |
| 描画をエンジン独自に定義する | `sashiko_renderer_core::graph` で依存と描画を宣言し、`sashiko_renderer_core::runtime::Runtime` で準備・投入・完了確認を行います。[RenderGraphの契約](docs/design/rendergraph.md) |

PBR は合成材質を使い、Forward+（既定、1×・4×）とネイティブ向けの Visibility Buffer（1×）を選べます。WebGPU は Forward+ です。[材質の設計](docs/design/materials.md)と[事前クック](docs/development/shaders.md#sample-cook)を参照してください。
`renderer-scenes`の`renderer-scenes`は標準レシピ、`renderer-scenes-graph`は公開Graph APIの実例です。
native実行のmip/layer等の制約は[対応範囲](docs/design/rendergraph.md#対応範囲と処理の境界)、
実行済みの確認と未確認範囲は[検証状況](docs/verification/current.md)を参照してください。

既定featureはGPU・ウィンドウに依存しません。アプリは依存するクレート（`sashiko-renderer-pbr`、`sashiko-renderer`、`sashiko-renderer-core`）の `vulkan`、`d3d12`、必要なら `presentation` を選びます。
独自パイプラインのクレートはバックエンドを指定せずに実装できます。起動や構成変更時に `Preparation` で容量を集約し、通常フレームで再利用します。

- [ドキュメント一覧](docs/README.md)
- [図で読むRenderGraph設計](docs/design/rendergraph-overview.md)・[HTML版の生成](docs/development/html-docs.md)
- [Mermaidで読む型・依存・寿命の設計図集](docs/design/rendergraph-diagrams.md)
- [サンプルゲームと機能別の検証](docs/guides/examples.md)
- [開発・ビルド・試験](docs/development/workflow.md)
- [開発ツール](docs/development/tooling.md)
- [Vulkanベストプラクティス](docs/development/vulkan-best-practices.md)
- [実装方針](docs/design/implementation-policy.md)
- [RenderGraphの契約](docs/design/rendergraph.md)
- [Vulkan基盤の設計判断](docs/design/vulkan.md)
- [現在の検証状況](docs/verification/current.md)

最初に、GPUなしで利用側のパス合成を確認できます。

```powershell
cargo run --locked -p sashiko-renderer-core --no-default-features --example graph_composition
```

[小さな PBR シーンやヘッドレス描画](docs/development/renderer-examples.md)と、[標準ビューアーで使える検証シーン](docs/guides/examples.md#character-rendering-lab)を用意しています。

課題管理には [Beads](https://github.com/gastownhall/beads) を使用します。
導入・日常操作・同期の手順は [.beads/README.md](.beads/README.md) を参照してください。
