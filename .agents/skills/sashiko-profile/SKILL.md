---
name: sashiko-profile
description: Sashiko のフレーム提示間隔、CPU 負荷、GPU パス、処理の重なりを調べる。保存済みの計測結果や FrameReport の解析、新規収録、性能比較に使う。
---

# Sashiko のフレーム計測

[性能計測ガイド](../../../docs/guides/profiling.md)から調査目的に合う操作を選ぶ。`DIR` はプロジェクトのパス、`RUN` は収録ディレクトリ。

- 保存済みの計測は `cargo sashiko profile summary RUN` で読める。遅いフレームの抽出は `slow`、特定フレームの内訳は `frame`、時間軸の描画は `timeline`。FrameReport の取り込みには `index` を使う。
- 新規収録では `cargo sashiko --project DIR profile list` で対象のプリセットを確認する。実機を使うときは[共有 GPU の利用手順](../../../docs/development/testing.md#shared-gpu)に従う。入力の確認は `doctor`、収録は `run`。Tracy で収録した CPU 区間は `zones` と `callers` で調べられる。
- 計測を比較するときは `compare` の `conditions_changed` で条件の違いを確認する。計測自体の負荷とゲームの処理時間を区別する。

提示間隔はアプリの提示成功の間隔。CPU 区間には待ちも含まれ、親子の区間は重なる。GPU との前後関係を読むときは時計の同期状況と誤差を確認し、時間軸の空白だけで待ちの原因を断定しない。
