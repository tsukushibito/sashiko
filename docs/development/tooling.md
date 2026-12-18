# リポジトリのツール

<a id="repository-tasks"></a>

## 保守コマンド

[ゲーム制作](../guides/projects.md)では `cargo sashiko` を使います。エンジン開発者向けの作業は `cargo xtask list` と `cargo xtask list --json` で調べます。コマンドを追加するときは [処理と説明の一覧](../../xtask/src/main.rs)も更新します。

```sh
cargo xtask check
cargo xtask check deps
cargo xtask check ci
cargo xtask docs check
cargo xtask docs browser
```

`check` は依存境界、整形、シェーダーの整合性と CPU 構成のビルド確認をまとめた入口です。`check ci` では CI 制御と作業ディレクトリのテストを行います。文書検査には [mdBook とブラウザー用の準備](html-docs.md)が必要です。CI は最小のチェックアウトでも同じ検査を起動できるよう、`xtask/` の個別スクリプトを直接使うことがあります。

複数の作業ツリーで `target/` を共有しても、`cargo xtask` と `cargo sashiko` は起動元のワークスペースを使います。別の作業ツリーでビルドされた実行ファイルを再利用する場合も、Cargo が実行時に渡す `CARGO_MANIFEST_DIR` から検査対象やサンプルの場所を決めます。各ツリーで確認するときは `cargo sashiko doctor --json` の `source` を確認できます。

制作ツールは `tools/sashiko-*/`、保守や生成は `xtask/`、CI 専用の判定は `ci/` に置きます。ゲーム固有のレシピは各サンプル、クレート単体の検証はそのクレートで保守します。配布用ソースとツールの選択は [SDK 設計](../design/sdk.md)に従います。

プロジェクトの準備・実行・配布は [cargo sashiko](../guides/projects.md) を使います。チェックアウトの保守には `cargo xtask` を使います。以下の対応表は内部処理の調査や統合 CLI で扱わない操作に使ってください。

## 用途別の実装

| 用途 | リポジトリ直下からの入口 |
|---|---|
| 素材の変換 | `tools/sashiko-asset-cook/`（環境マップ、モーション、ライトマップを含む） |
| 樹木と草花の生成、比較、編集と glTF 出力 | [樹形スタジオ](production-tools.md#vegetation)の `tools/sashiko-vegetation-studio/` |
| 音源の取り込み、編集、配布と試聴 | [音声ツール](production-tools.md#game-audio)の `tools/sashiko-audio-studio/` と `tools/sashiko-editor/` |
| ワールドの編集・レビュー | `tools/sashiko-world-review/` と `tools/crates/sashiko-world-review-core/` |
| シーン別の素材作成・照合 | [renderer-scenes のパイプライン](../../verification/scenes/renderer/pipeline/)に昼光、Bistro、Sponza、Namaqualand、FaceWorks と glTF 検査をまとめる |
| ゲーム固有の準備・操作 | [谷の素材](../../examples/echoes-of-the-valley/pipeline/)と[入力検査](../../examples/echoes-of-the-valley/inspect/) |
| 機能別の検証 | `cargo sashiko list --verification` で[シーンとホスト](../../verification/README.md)を検索。各プロジェクトが変換や実行の手順を持つ |
| 計測・診断 | `tools/sashiko-profile/`（フレーム、CPU、Tracy）、`tools/sashiko-qa/`（操作・画像比較） |
| エンジンの検証 | [外部ホスト・参照計算・ベンチマーク](../../verification/README.md) |
| 配布・開発作業 | `tools/sashiko-cli/python/package_game.py`、`cargo xtask list`（シェーダー再生成、文書検査など）、`ci/` |

### 計測と検証の入口

| 調べる内容 | 使用するもの |
|---|---|
| 通常実行の提示間隔、CPU と GPU の内訳 | [`cargo sashiko profile`](../guides/profiling.md#frame-profiling)。自作ゲームの FrameReport は `index` で読み込む |
| ゲーム進行、入力と状態の一致 | [入力インスペクタ](inspector.md#input-inspector) |
| PNG の許容差を超えたら失敗にする回帰試験 | [`cargo sashiko qa diff`](testing.md#png-diff) |
| OS のサンプルとソース行 | [Windows CPU 計測](diagnostics.md#cpu-profiling) |

`tools/sashiko-profile/cpu_profile/host_policy.py` はフレーム計測と描画ベンチマークで共有する。
制御した CPU での比較は、対象プロセスのアフィニティと HighQoS の両方を読み戻せた場合に限る。
Windows Server 2022 などで読み戻しに失敗した場合は、子プロセスを再開せずに計測を中止する。

新しい検証では共通の記録と解析を使い、シーン固有の入力や独立した参照計算を分ける。

## cargo-deny

採用版は**0.20.2**。この環境では公式Windows x64配布物を
`.tools/cargo-deny/bin/cargo-deny.exe`へ配置している。

```powershell
& ./.tools/cargo-deny/bin/cargo-deny.exe --version
& ./.tools/cargo-deny/bin/cargo-deny.exe --locked --color never check
```

別環境では[公式リリース](https://github.com/EmbarkStudios/cargo-deny/releases/tag/0.20.2)の
対応する配布物を取得するか、次のように同じ版をソースから導入する。

```sh
cargo install --locked --version 0.20.2 --root .tools/cargo-deny cargo-deny
```

検査条件は[deny.toml](../../deny.toml)で管理する。
Windows MSVCとLinux GNU、全feature、開発用・ビルド用依存を対象に、
advisory、ライセンス、重複・wildcard、取得元を確認する。
CIの`dependencies` jobも同じ設定を使い、公式Action v2.1.1を完全SHA、
実行用Rustを1.99.0へ固定する。

依存ライセンスの許可一覧はApache-2.0、ISC、MIT、Unicode-3.0である。
`licenses.private.ignore`は`publish = false`のworkspace crateを扱うための設定で、
第三者依存の検査除外や、このプロジェクトの配布ライセンス指定ではない。
advisoryの個別除外はない。設定の意味は[公式ライセンス設定](https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html)を参照する。
任意のTracy計装に使う`tracy-client-sys 0.30.1`だけは、同梱Tracy/libbacktraceのBSD-3-Clauseを
`deny.toml`のpackage/version限定例外で許可する。宣言は`(MIT OR Apache-2.0) AND BSD-3-Clause`であり、
一般のBSD-3-Clause許可へ広げない。通常構成の依存へTracyを追加する理由にも使わない。

重複版はwarningとして確認する。現在の`syn` 2と3は、Criterionの異なる間接依存が
互換性の異なるmajor版を要求しているため併存する。新しい重複が出たら依存経路と必要性を確認する。
この扱いは、実Vulkan受入試験のValidation warning／errorゼロという条件とは別である。
