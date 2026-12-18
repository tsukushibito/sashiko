# 複数のクレートにまたがる検証

個々の API のテストは各クレートの `src/` と `tests/` に置く。
ここでは外部の利用者、比較する実装、独立した正解が必要な検証を管理する。
実行する場所と残す理由を分けて判断する。

## 機能ごとに試す

ルートで `cargo sashiko list --verification` を実行すると、CLI で操作できるプロジェクトと対応する操作が分かる。対象に合う単体試験や既存の実機試験がある場合はそれを使う。複数の機能を組み合わせる必要があるときは、必要な場面だけを起動できる[検証シーン](../docs/guides/examples.md#frame-scene)を選ぶ。

| 確認したいこと | 入口 |
|---|---|
| 物体の移動、カメラカット、LOD、影 | [frame](scenes/frame/sashiko.toml) の `motion`、`cut`、`lod`、`shadow`。QA と計測で同じ経路を選べる。[準備と実行](../docs/guides/examples.md#frame-scene) |
| ポスト処理、エフェクト | [post](scenes/effects/src/bin/post.rs) と [vfx](scenes/effects/src/bin/vfx.rs) は共通シェーダーだけで動く。[Cargo で個別に起動](../docs/development/renderer-examples.md#effects-scenes) |
| 骨格と動作、物理 | [Animation Lab](scenes/animation/README.md) と [Physics Lab](scenes/physics/README.md) は画面なしでも実行できる。[動作の固定入力](fixtures/characters/) |
| 音源、ブラウザーでの並列処理 | [音声](../docs/guides/assets.md#audio-demo)、[Web のジョブ](../docs/development/testing.md#cpu-jobs) |
| 実データを使う描画 | [標準ビューアー](scenes/renderer/docs/viewer.md) とシーン別の変換レシピ |

## 受入試験と参照計算

| 検証対象 | ここで確認する保証 | 入口 |
|---|---|---|
| 外部インスペクター | 製品版が要求を受け付けず、開発版ではプロセス間の操作、状態観測、異常な要求からの回復ができる | [検証用ゲームと独立したクライアント](hosts/inspector-door/verify.py) |
| シーン編集 | 保存・再読込、同時編集の拒否、Rust ホストによるクリップ評価と画面の整合性 | [検証用ホストとシーン](hosts/scene-editor/verify.py) |
| 入力と計測 | 複数の実機試験で同じ時刻・カメラ条件を使う | [開発用の共通ヘルパー](fixtures/example-support/) |
| CPU ジョブと資源再利用 | スレッド数・並列方式・負荷を固定し、結果の一致と時間を別々に確認する | [ワーカー比較](benchmarks/worker-budget/examples/)、[資源探索](../docs/development/performance.md#resource-reuse-measurement) |
| 材質 LOD | 通常・遠景・自動の各版で画素の被覆、描画数、フレーム時間、定常時の資源操作を両 API と両方式で確認する | [比較スクリプト](benchmarks/renderer/material_lod.py)、[入力と実行手順](scenes/renderer/docs/viewer.md#material-lod-gallery) |
| DDGI | 既知の放射輝度・距離の積分、Cycles 参照と動的変化、実デバイスでのフォールバック | [DDGI](references/ddgi/)、[実行条件](../docs/design/ddgi.md) |
| ライトマップと拡散反射 | 別の積分法、外部ベイカー、対応する表面上の測定で偏りを検出する | [ライトマップ](references/lightmap/)、[倍精度の反射モデル](references/diffuse/) |

CPU の積分試験、実 GPU での描画内容の照合、ヒープ操作とネイティブ資源の計測、画像の許容差、QA の要確認フレームにはそれぞれ別の判定基準がある。
[検証範囲](../docs/development/testing.md#verification-scope)と[検証方針](../docs/development/validation-policy.md#verification)に従い、同じ失敗を検出できる場合に限り試験を統合する。
再生や比較に必要な入力はクレートの固定データ、バージョンを固定した外部入力、生成手順から準備する。
出力は[課題ごとの領域](../docs/development/workflow.md#task-outputs)に保存する。
