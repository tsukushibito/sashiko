---
name: sashiko-job-wakeup
description: Sashikoの長時間ベイクや検証を開始し、終了時に元のCodexスレッドで成果物の確認を再開する。定期的なモデル呼び出しを避けたい場合に使う。
---

# 長時間ジョブの完了通知

リポジトリのルートから `tools/jobs/thread_completion.py` を使う。Pythonとpsutilが必要。ユーザーが指定した最後の工程（例：取り込みと固定視点の撮影）までを行うコマンドを一つ用意する。既に実行中のジョブを二重起動しない。

1. 通常のジョブ実行権限で、未使用の `build/tasks/<Beads ID>/<run>` を指定して起動する。Windowsの例：

   ```powershell
   python tools/jobs/thread_completion.py run build/tasks/<Beads ID>/bake-run -- python build/tasks/<Beads ID>/bake.py
   ```

   `exec_command` の短い `yield_time_ms` を使い、ラッパーをバックグラウンドセッションで継続させる。起動時の表示または `job.json` から通知先UUIDを取る。作業ディレクトリと引数はそのまま子に渡る。ジョブ自身の成果物は元の出力先、標準出力と標準エラーは実行記録の `job.log` に入る。

2. ジョブとは別のコマンドセッションで、同じ実行ディレクトリに通知を**一度**登録する。ジョブが先に終了した場合も同じ操作でよい。

   ```powershell
   python tools/jobs/thread_completion.py notify --thread <起動時のUUID> build/tasks/<Beads ID>/bake-run
   ```

   このコマンドも短い `yield_time_ms` で開始する。通知プロセスがジョブの終了を待つので、登録後はユーザーに実行場所を伝えてターンを終えられる。Windowsの制限されたアカウントからユーザーのApp Serverソケットやプロセスにアクセスできない場合は、**通知コマンドだけ**を対象に必要な権限を取得する。ジョブに通知用の権限を付与しない。

3. 完了メッセージを受けたら、対象の `result.json` の終了コード、ログと実際の成果物を確認し、元の依頼の範囲で結果を伝える。0以外の終了やラッパーの途中終了も通知対象。

## CLIとDesktop

起動時の `CODEX_THREAD_ID` と祖先の `codex app-server --listen` を使う。共有デーモンなどの接続可能な所有元には公式の `codex queue --remote … --thread … --resume` を使う。専用のstdioサーバーには、同じユーザーの共有デーモン経由で元スレッドのキューに追加し、ロード中の所有元に処理を任せる。この経路ではDesktopのスレッドを開いたままにする。接続環境や所有元が異なるときは通知先を推測しない。既知のローカル所有元なら `run --server <endpoint>`、同一プロファイルでロード中の専用所有元なら `run --shared-inbox` を選べる。

`notification/receipt.json` の `queued` はキュー受付、`queued_with_warning` は受付後の警告、`unconfirmed` は受付未確認を示す。途中終了で `notification/` だけが残る場合もある。確認できない送信を自動再送しない。新しいターンの開始と成果物の検証は別途確認する。[Codex CLI](https://learn.chatgpt.com/docs/developer-commands#codex-queue)・[App Server](https://learn.chatgpt.com/docs/app-server)
