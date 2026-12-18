---
name: sashiko-qa
description: Sashiko の描画結果を画像、画素、物体、時系列から調べる。ちらつきや残像の調査、保存済みの収録の解析、対話操作、再現と画像比較に使う。
---

# Sashiko の画質検査

[画質検査ガイド](../../../docs/guides/visual-qa.md)から調査目的に合う操作を選ぶ。`DIR` はプロジェクトのパス、`RUN` は収録ディレクトリ。

- 保存済みの収録は `cargo sashiko qa summary RUN` で読める。確認候補は `issues`、時系列は `timeline`、物体は `objects`、画素と周囲のフレームは `inspect` で調べられる。
- 新規収録では `cargo sashiko --project DIR qa list` で対象のシナリオを確認する。実機を使うときは[共有 GPU の利用手順](../../../docs/development/testing.md#shared-gpu)に従う。入力の確認は `doctor`、一括収録は `run`。ゲームのセーブや制作データは編集しない。対話操作は `open` で開始し、`list --session ID` でゲームが提供する操作を確認する。終了時は `close` で結果を確定する。
- 見た目を変更するときは[検証方針](../../../docs/development/testing.md#image-regression)に従う。記録した入力と時刻の再現には `replay`、同条件の収録の比較には `compare`、PNG 同士の比較には `diff` を使える。

`REVIEW` は確認候補。意図した変化と描画の破綻を区別する。`UNVERIFIED` は未確認で、`notes` と `missing` から不足した条件を調べられる。
