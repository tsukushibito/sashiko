---
name: sashiko-profile
description: Sashiko の提示間隔、CPU 負荷、GPU パス、遅いフレームや処理の重なりを調べるときに使う。残響の谷・広域森林飛行の収録、保存データの比較、会話用の日本語タイムライン PNG、通常権限の Tracy 解析に対応する。
---

# Sashiko のフレーム計測

[運用手順](../../../docs/guides/profiling.md#frame-profiling)を確認する。PowerShell でリポジトリ直下から `cargo sashiko --project examples/echoes-of-the-valley --json profile` に以下の操作を続ける。別のゲームでは `--project` を変え、`list` で計測プリセットを確認する。保存済み run の解析では `--project` を省ける。各コマンドは JSON を返す。

1. 既存収録の質問なら `summary RUN`、`slow RUN`、`frame RUN N --around 1` を先に読む。RUN は manifest.json の親。再収録は不要。
2. 新規収録では `doctor valley-tour --assets GAME` を確認する。GAME は準備済みの game ディレクトリ。素材が未準備なら `cargo sashiko --project examples/echoes-of-the-valley cook --output DIR` で準備する。森林飛行で `GAME/forest-trial.sfr` がなければ `cargo run --locked --release -p echoes-of-the-valley --features review-cli --bin valley-forest -- GAME` を実行する。`doctor forest-flight --assets GAME` の `inputs.input_sha256` を確認する。メインチェックアウトの `task-runs/<Beads ID>/` へ保存する。実機計測の競合を避け、`xtask/verify/exclusive_work.ps1` 内で `run forest-flight --issue ID --assets GAME --api d3d12` を実行する。通常の谷は `valley-tour`、Vulkan は `--api vulkan`。同じ条件の `--mode baseline` と比較する。主スレッドを比較する場合は `--cpu system`、`--cpu high-qos`、`--cpu cpu-sets` を使って `frame_thread` の要求・適用値を確認する。`performance-cores` はプロセス全体の比較用。
3. `timeline RUN --frame N` で対象の前後 2 枚を描く。全体は `overview RUN`、内訳は `breakdown RUN`、変更前後は `compare BEFORE AFTER`。必要なら `--output FILE.png`。会話には対象フレーム番号、集計範囲、条件の差と PNG のリンクを添える。
4. 追加の CPU 詳細が必要なら `setup` で固定版の Tracy を用意して短い `--mode tracy --frames 240 --warmup 60` を別に収録する。`zones RUN N` で自己時間と行番号、`zones RUN N --thread all` でスレッド別、`callers RUN NAME` で全収録の呼び出し関係を見る。ホストの GUI 操作、昇格、ETW は不要。

提示成功の間隔は画面の表示時刻とは異なる。CPU 区間は待ちを含み、親子は重なる。CPU 使用時間は複数フレームの平均。同期できた GPU 件数と時刻の誤差を確認する。空白だけから GPU のアイドル、OS のスケジュール、待ちの原因を断定しない。Tracy の費用は通常実行と分ける。
