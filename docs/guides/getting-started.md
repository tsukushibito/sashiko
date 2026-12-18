# Sashiko を始める

まず小さなゲームを実行し、次に自分のプロジェクトから使える操作を確認します。ここではソースを取得したディレクトリから作業します。独立した SDK の配布は準備中です。

## 最初の実行

Rust のバージョンは `rust-toolchain.toml` で指定します。Windows では MSVC と Windows SDK、Linux では C/C++ コンパイラーとリンカーを用意します。ゲームごとのツールは `doctor` で調べます。

```sh
cargo sashiko list
cargo sashiko list --verification
cargo sashiko --project verification/hosts/inspector-door doctor --json
cargo sashiko --project verification/hosts/inspector-door run -- --ticks 69
cargo sashiko --project verification/hosts/inspector-door inspect --json
```

最後のコマンドは検査用にゲームを起動し、 `hello` を送ります。応答が読めれば、GPU や外部素材の準備に進む前に操作を試せます。表示を試す場合は Windows で [Physics Lab](../../verification/scenes/physics/README.md#physics-lab) を起動します。

## 出力を分ける

以下の PowerShell 例では `$taskRun` を作業用のディレクトリとします。個人のプロジェクトでは `$taskRun = Join-Path $HOME "sashiko-work"` のように、書き込み可能な作業場所を選びます。このリポジトリの開発では [担当課題の出力先](../development/workflow.md#task-outputs) を設定し、以降の例も同じ変数を使います。素材、収録、配布物には別々の子ディレクトリを指定します。

## 次に読む

- [サンプルゲームと機能別の検証](examples.md)で、対応する操作や必要な入力を確認できます。
- [プロジェクト設定](projects.md)にゲームの起動方法と制作ツールを登録します。
- [素材の準備](assets.md)、[画質検査](visual-qa.md)、[フレーム計測](profiling.md)、[ゲームの配布](packaging.md)は同じ設定から実行できます。
