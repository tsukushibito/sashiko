# Beads の利用手順

このリポジトリは **Beads v1.3.4** を使って課題を管理します。
課題 ID の接頭辞は `sashiko`、保存先は組み込み Dolt DB です。
別途 Dolt サーバーや Go をインストールする必要はありません。

## CLI のインストール

Windows の PowerShell で公式インストーラーを実行します。

```powershell
irm https://raw.githubusercontent.com/gastownhall/beads/v1.3.4/install.ps1 | iex
```

インストーラーが取得するのは実行時点の最新リリースです。
v1.3.4 に揃える場合は、[公式リリース](https://github.com/gastownhall/beads/releases/tag/v1.3.4)
の Windows 用 ZIP と `checksums.txt` を取得し、SHA-256 を検証してから展開してください。

Windows の標準インストール先は `%LOCALAPPDATA%\Programs\bd` です。
`bd` が見つからない場合はこのフォルダーをユーザーの PATH に追加し、
ターミナルを開き直してください。この環境では PATH を設定済みです。

```powershell
bd version
```

## 課題を進める

変更と公開の権限は [AGENTS.md](../AGENTS.md#scope-and-completion) に従います。
読み取りだけの質問やレビューでは、必要に応じて既存の課題を参照できます。
課題の作成や担当の変更は不要です。

課題を扱うセッションの開始時は `bd prime` で [短い案内](PRIME.md) と保存済みのメモを確認します。
作業が決まっていれば `bd show <id>`、候補を探すときは `bd ready` を使います。
依頼に合う課題がなければ `bd create "課題のタイトル" -t task -p 2 -d "目的と完了条件"` で作成します。

以下は一つの課題を担当し、進捗を記録して完了するまでの例です。

```powershell
bd show sashiko-xxxxx
bd update sashiko-xxxxx --claim
bd update sashiko-xxxxx --append-notes "判断の根拠、確認結果、残る制約"
python -B tools/task_outputs.py sashiko-xxxxx
bd close sashiko-xxxxx --reason "完了した範囲と確認結果"
python -B tools/task_outputs.py sashiko-xxxxx --apply
```

`sashiko-xxxxx` は実際に作成された課題 ID に置き換えてください。
依存関係は `bd dep add <依存する課題ID> <先に完了すべき課題ID>` で記録します。
親子間も含め、引き継ぐのは基準コミット、入力の取得・生成手順、条件と結果です。
課題を閉じる前に、統合担当者が成果物の引き渡しとジョブ・利用者の終了を確認します。
最後のコマンドは[その課題の一時出力と専用ビルドだけを削除](../docs/guides/development.md#task-outputs)します。
使用中なら回収を保留し、理由と最終利用者を Beads に記録します。

並列作業では、同じ clone のメインチェックアウトで `bd` を実行すると、
各 worktree から同じ DB を参照できます。メインのパスは通常、
`git rev-parse --path-format=absolute --git-common-dir` が返す共有 `.git` の親です。
worktree ごとの DB 初期化は不要です。統合担当者が完了確認、課題の終了と同期を行います。

## 同期と別の clone のセットアップ

Git が管理するのは設定ファイルと hooks です。
課題 DB 自体（`.beads/embeddeddolt/`）は Git の通常のコミット対象外で、
Dolt の履歴として別途同期します。JSONL の手動コピーを共有手順には使いません。

同期先は `git+ssh://git@github.com/tsukushibito/sashiko.git` です。
SSH 認証とリポジトリへのアクセス権が必要です。
移行前のコミットや記録にある `renderer-` で始まる課題 ID は、
接尾部を保って `sashiko-` に読み替えます。子課題の番号もそのまま使えます。
課題データは Git リモートの `refs/dolt/data` に保存されます。

その後、別の clone では CLI のインストール後に次を実行します。

```powershell
bd bootstrap --yes
bd hooks install --beads
git lfs install --local --skip-repo
bd ready
```

Git LFSも事前に導入してください。`--beads`はGit追跡済みの`.beads/hooks/`を使い、
Beadsマーカー外にあるLFS処理を保持します。`git lfs install --force`で共用hooksを上書きしないでください。
素材の取得とhash照合は[Bistro素材ガイド](../examples/renderer-scenes/assets/bistro/README.md)に従います。

同期先に課題 DB がまだ公開されていない場合、`bd bootstrap` は失敗することがあります。
その場合は元の環境から先に `bd dolt push` を実行してください。

共有開始後は作業前に `bd dolt pull`、作業後に `bd dolt push` で同期します。
通常の `git push` と課題 DB の同期は別の操作です。

## 動作確認

```powershell
bd config get issue_prefix
bd ready --json
bd hooks list
bd dolt status
bd doctor --check=artifacts
```

v1.3.4 の組み込みモードでは `bd doctor` 全体の診断は未対応です。
DB の状態と個別の診断で確認してください。
