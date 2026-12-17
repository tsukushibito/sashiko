---
name: sashiko-qa
description: Sashiko のゲームで描画の破綻、ちらつき、LOD、樹木や地形の配置、モーション、影、TAA の履歴を画素と時系列から確認するときに使う。「残響の谷」の一括収録、停止・コマ送り、仮想入力、追跡、区間再収録、前後比較に対応する。
---

# Sashiko の画質検査

[見た目の変更に関する検証方針](../../../docs/development/testing.md#image-regression)と[操作ガイド](../../../docs/guides/visual-qa.md)を確認する。リポジトリ直下で `cargo sashiko --project examples/echoes-of-the-valley --json qa` に以下の操作を続ける。別のゲームでは `--project` を変え、`list` で対応シナリオを確認する。保存済み run の解析では `--project` を省ける。

1. 変更の意図と維持する箇所を決め、変更前に影響箇所を記録する。同じ課題の既存 run があれば `summary RUN`、`issues RUN`、`timeline RUN` を先に読む。対象が明らかなときは該当箇所だけを調べる。毎回の固定経路巡回や広範囲の回帰試験は不要。
2. 新規収録では `doctor --assets GAME --api d3d12` で準備済みの谷を確認する。既定の保存先はメインチェックアウトの `task-runs/<Beads ID>/`。別課題の一時ファイルを使わず、[固定入力から準備](../../../examples/echoes-of-the-valley/docs/play.md#echoes-of-the-valley)する。ゲームのセーブや制作データは編集しない。
3. `xtask/verify/exclusive_work.ps1` で GPU 利用を調整する。下見には `quick --issue ID --assets GAME` が使える。1 API・640×360 の往復中に全 100 枚を検査し、数値と小さな画像を保存する。`quick.unobserved` と `quick.views`、`timeline RUN --from 17 --peak lod_changes` を調べる。指定箇所の収録には `run --scenario FILE.toml` や `open` を使う。[TOML の例](../../../examples/echoes-of-the-valley/qa/step.toml)と `list` を参照。下見の 1 枚を詳細に調べる場合は `replay RUN --from N --frames 1 --extent 1920,1080 --assets GAME --issue ID`。原寸の保存量を必要な範囲に絞る。`checked`、`missing`、`notes` と `host.log` を確認する。
4. `objects RUN --frame N` で物体を絞り、`inspect RUN --frame N --pixel X,Y --view color --around 2` で画素と前後の画像を調べる。`id`、`lod`、`motion`、`sun`、`cascade`、`shadow0` ～ `shadow3`、`weight`、`reason`、`previous`、`history` も利用できる。座標は左上原点。配置の `levels` が複数あるときは `objects RUN --frame N --prefix ID --lod LEVEL` で切り替えの各段階に絞って `pixel` を取得する。追跡に `object` を使い、樹群は `members RUN --object ID` で展開する。
5. 操作が必要なら `open` の `session` を同じマシンの CLI に `--session` で渡す。`pause`、`preview`、`pick`、`track`、`input`、`camera`、`step`、`capture`、`recapture` を使い、最後に `close` して最終結果を確認する。機能は `capabilities.json` に従う。
6. 変更後に `replay BEFORE --from N --frames COUNT --assets GAME --issue ID` で入力・時刻を再現する。保存枠超過は `replay RUN --missing --limit-mib 1024 --assets GAME --issue ID` で不足分を補える。`compare BEFORE AFTER` で同じ条件・解像度の画像を比較し、API、ハッシュ、対応条件、欠落、差分を確認する。`peak_pixel` で表示色の最大差を、`differences` の `view`、`first` と `texel` で各画像の最初の差を確認する。`analyze` は原寸の保存分だけを再検査する。

報告には実行条件、検査数と保存範囲、判定、代表フレーム・画素、根拠の数値と画像、未確認部分を含める。`REVIEW` は確認候補。想定した変化と周囲や時間方向の破綻を区別する。結論と再現手順を残し、大きな読み戻しは照合後に回収する。`UNVERIFIED` は再試行の条件を調べる。個別の描画修正やコンテンツの合格判定は依頼範囲に従う。速度の調査は [sashiko-profile](../sashiko-profile/SKILL.md) を使う。
