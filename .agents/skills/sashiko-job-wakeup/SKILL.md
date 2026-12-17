---
name: sashiko-job-wakeup
description: clock.sleep が使えない環境でのみ、Sashiko の CI・ベイク・長時間検証の完了を元の Codex スレッドに一度通知する。
---

# 長時間ジョブの完了通知

このセッションで `clock.sleep` が使える場合は [通常の待機](../../../AGENTS.md#waiting-for-ci-and-long-running-jobs) に戻る。
ラッパーの起動や通知登録は不要。以下はネイティブ待機が使えない場合に限る。

## 通知の登録

チェックアウトのルートで Python と psutil を使う。実行中のジョブには監視コマンドを指定する。
通知の実行記録だけをこのチェックアウトの `build/tasks/` に置き、単発のスクリプトと成果物は
[メインチェックアウトの共有出力先](../../../docs/development/workflow.md#task-outputs) に置く。

1. 通常のジョブ権限で未使用の実行ディレクトリを指定する。PowerShell でのベイク例

   ```powershell
   $main = Split-Path -Parent (git rev-parse --path-format=absolute --git-common-dir)
   $issue = '<Beads ID>'
   $run = "build/tasks/$issue/bake-run"
   python xtask/task/thread_completion.py run $run -- python "$main/task-runs/$issue/bake.py"
   ```

   `exec_command` の短い `yield_time_ms` を使い、ラッパーをバックグラウンドセッションで継続させる。起動時の表示または `job.json` から通知先UUIDを取る。作業ディレクトリと引数はそのまま子に渡る。ジョブ自身の成果物は元の出力先、標準出力と標準エラーは実行記録の `job.log` に入る。

2. ジョブとは別のコマンドセッションで、同じ実行ディレクトリに通知を**一度**登録する。ジョブが先に終了した場合も同じ操作でよい。

   ```powershell
   python xtask/task/thread_completion.py notify --thread '<起動時のUUID>' 'build/tasks/<Beads ID>/bake-run'
   ```

   このコマンドも短い `yield_time_ms` で開始する。通知プロセスがジョブの終了を待つので、登録後はユーザーに実行場所を伝えてターンを終えられる。Windowsの制限されたアカウントからユーザーのApp Serverソケットやプロセスにアクセスできない場合は、**通知コマンドだけ**を対象に必要な権限を取得する。ジョブに通知用の権限を付与しない。

3. 完了メッセージを受けたら、対象の `result.json` の終了コード、ログと実際の成果物を確認し、元の依頼の範囲で結果を伝える。0以外の終了やラッパーの途中終了も通知対象。

## GitHub Actions の完了待ち

push または手動起動に対応するリポジトリ・workflow・コミット・run ID を確認する。既に完了していれば結論をその場で確認する。実行中なら、手順1の子コマンドに既存 run の監視を指定する。

```powershell
python xtask/task/thread_completion.py run 'build/tasks/<Beads ID>/ci-<run ID>' -- gh run watch '<run ID>' --repo tsukushibito/sashiko --exit-status --interval 30
```

手順2の通知を一度登録し、待機だけが残ったらターンを終了する。状態の定期取得はバックグラウンドの `gh` が担当する。通知後は同じ run の結論を確認し、失敗したジョブの調査や必要な再検証を元のスレッドで続ける。監視コマンド自体が失敗した場合も、同じ run の状態を確認する。

## CLIとDesktop

起動時の `CODEX_THREAD_ID` と祖先の `codex app-server --listen` を使う。共有デーモンなどの接続可能な所有元には公式の `codex queue --remote … --thread … --resume` を使う。専用のstdioサーバーには、同じユーザーの共有デーモン経由で元スレッドのキューに追加し、ロード中の所有元に処理を任せる。この経路ではDesktopのスレッドを開いたままにする。接続環境や所有元が異なるときは通知先を推測しない。既知のローカル所有元なら `run --server <endpoint>`、同一プロファイルでロード中の専用所有元なら `run --shared-inbox` を選べる。

`notification/receipt.json` の `queued` はキュー受付、`queued_with_warning` は受付後の警告、`unconfirmed` は受付未確認を示す。途中終了で `notification/` だけが残る場合もある。確認できない送信を自動再送しない。新しいターンの開始と成果物の検証は別途確認する。[Codex CLI](https://learn.chatgpt.com/docs/developer-commands#codex-queue)・[App Server](https://learn.chatgpt.com/docs/app-server)
