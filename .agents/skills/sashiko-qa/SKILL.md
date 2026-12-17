---
name: sashiko-qa
description: Sashiko のゲームで描画の破綻、ちらつき、LOD、樹木や地形の配置、モーション、影、TAA の履歴を画素と時系列から確認するときに使う。「残響の谷」の一括収録、停止・コマ送り、仮想入力、追跡、区間再収録、前後比較に対応する。
---

# Sashiko の画質検査

[ガイド](../../../docs/guides/visual-qa.md)と [検証済みの範囲](../../../docs/verification/runtime.md#visual-qa)を確認する。リポジトリのルートで PowerShell を使う。

1. 同じ課題で収録済みの run がある場合は `summary RUN`、`issues RUN` で全体を把握する。`timeline RUN --from 121 --peak lod_changes` などで未保存の時刻も含めて調査箇所を絞る。`analyze RUN` は全体の判定と保存分の再検査 `rescan` を併記する。主観的な演出と技術的な不変条件を分ける。
2. 新規収録では `cargo build --locked --release -p sashiko-qa-cli -p echoes-of-the-valley --features echoes-of-the-valley/visual-qa` を使う。`target/release/sashiko-qa.exe doctor --assets GAME --api vulkan` で準備済みの谷を確認する。`list` と [TOML の例](../../../examples/echoes-of-the-valley/qa/step.toml)から条件を選ぶ。ゲームのセーブや制作データを編集しない。
3. GPU の競合を避け、`tools/bistro/exclusive_work.ps1` で `run valley-forest --issue ID --assets GAME --api vulkan --frames 24 --save 142,144 --limit-mib 8192` などを実行する。メインチェックアウトの `task-runs/<Beads ID>/` に新しい run を作る。別課題の一時ファイルは使わず、入力がなければ [準備手順](../../../docs/guides/examples.md#echoes-of-the-valley)から生成する。`checked`、`missing`、`notes` と `host.log` を確認する。
4. `objects RUN --frame N` で物体を絞り、`inspect RUN --frame N --pixel X,Y --view color --around 2` で画素と前後の画像を調べる。`id`、`lod`、`motion`、`sun`、`cascade`、`shadow0` ～ `shadow3`、`weight`、`reason`、`previous`、`history` も利用できる。座標は左上原点。配置の `levels` が複数あるときは `objects RUN --frame N --prefix ID --lod LEVEL` で切り替えの各段階に絞って `pixel` を取得する。追跡に `object` を使い、樹群は `members RUN --object ID` で展開する。
5. 操作が必要なら `open` の `session` を同じマシンの CLI に `--session` で渡す。`pause`、`preview`、`pick`、`track`、`input`、`camera`、`step`、`capture`、`recapture` を使い、最後に `close` して最終結果を確認する。機能は `capabilities.json` に従う。
6. 保存範囲が足りないときは `replay RUN --from N --frames COUNT --assets GAME --issue ID` で履歴を再構成する。保存枠超過の場合は `replay RUN --missing --limit-mib 8192 --assets GAME --issue ID` で不足した番号だけを補える。`compare BEFORE AFTER` の API、ハッシュ、対応したフレーム、欠落、差分を確認する。`peak_pixel` で表示色の最大差を、`differences` にある `view`、`first` と `texel` で各画像の最初の差を確認する。

報告には実行条件、検査数と保存範囲、判定、代表フレーム・画素、根拠の数値と画像、未確認部分を含める。`REVIEW` は確認候補。`UNVERIFIED` は再試行の条件を調べる。個別の描画修正やコンテンツの合格判定は依頼範囲に従う。速度の調査は [sashiko-profile](../sashiko-profile/SKILL.md) を使う。
