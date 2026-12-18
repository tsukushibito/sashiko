# ゲームを配布する

[プロジェクト設定](projects.md)の `package` が対象の配布形式を決めます。実行前に素材の再配布条件と同梱するライセンスを確認します。個人用の素材、セーブ、検査や計測の記録は含めません。

## Windows の配布物

[標準シェーダー](../development/shaders.md#sample-cook)を両 API 向けに用意してから、配布するプロジェクトを選びます。

```powershell
cargo xtask shaders cook
cargo xtask shaders materials
cargo sashiko --project examples/echoes-of-the-valley package --output "$taskRun/release" --json
```

「残響の谷」は既定で通常版の `echoes-of-the-valley.exe` を同梱します。[配置エディタ](../../examples/echoes-of-the-valley/docs/review.md)も配布する場合は、別の出力先で次を実行します。

```powershell
cargo sashiko --project examples/echoes-of-the-valley package --output "$taskRun/release-editor" --json -- --with-editor
```

同じゲームの Cargo パッケージから `desktop` と `editor` を順にビルドし、編集用の `valley-editor.exe` を追加します。通常版の実行ファイルには編集機能が入りません。同梱通知は編集機能を含めて収集します。

パッケージ作成だけを試すには、変換済みのキャラクターを使う Animation Lab でも確認できます。

```powershell
$release = cargo sashiko --project verification/scenes/animation package --output "$taskRun/lab" --json | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Package failed" }
$release.artifact
```

出力先には新しいディレクトリを使います。上のレシピは素材準備、Release ビルド、同梱内容の検査と ZIP 作成を行います。配布前に別の場所へ展開し、開発用のデータや環境変数を参照せずに起動できることを確認します。

## ブラウザー向けの出力

```powershell
cargo sashiko --project verification/hosts/jobs-web package --output "$taskRun/jobs-web"
python -B verification/hosts/jobs-web/serve.py "$taskRun/jobs-web"
```

このレシピでは出力先が配布ディレクトリです。共有メモリを使う構成には対応する HTTP ヘッダーが必要です。専用サーバーとツールの準備は [ブラウザーのジョブ試験](../development/testing.md#cpu-jobs) を参照してください。
