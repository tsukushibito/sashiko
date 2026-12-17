# 複数のクレートにまたがる検証

個々の API のテストは各クレートの `src/` と `tests/` に置く。
ここでは外部の利用者、比較する実装、独立した正解が必要な検証を管理する。
実行する場所と残す理由を分けて判断する。

| 検証対象 | ここで確認する保証 | 入口 |
|---|---|---|
| 外部インスペクター | 製品版が要求を受け付けず、開発版ではプロセス間の操作、状態観測、異常な要求からの回復ができる | [検証用ゲームと独立したクライアント](hosts/inspector-door/verify.py) |
| シーン編集 | 保存・再読込、同時編集の拒否、Rust ホストによるクリップ評価と画面の整合性 | [検証用ホストとシーン](hosts/scene-editor/verify.py) |
| 入力と計測 | 複数の実機試験で同じ時刻・カメラ条件を使う | [開発用の共通ヘルパー](fixtures/example-support/) |
| CPU ジョブと資源再利用 | スレッド数・並列方式・比較版を固定し、結果の一致と時間を別々に確認する | [ワーカー比較](benchmarks/worker-budget/compare.py)、[資源探索](benchmarks/measure_resource_reuse.py) |
| DDGI | 既知の放射輝度・距離の積分、Cycles 参照と動的変化、実デバイスでのフォールバック | [DDGI](references/ddgi/)、[実行条件](../docs/design/ddgi.md) |
| ライトマップと拡散反射 | 別の積分法、外部ベイカー、対応する表面上の測定で偏りを検出する | [ライトマップ](references/lightmap/)、[倍精度の反射モデル](references/diffuse/) |

CPU の積分試験、実 GPU での描画内容の照合、ヒープ操作とネイティブ資源の計測、画像の許容差、QA の要確認フレームにはそれぞれ別の判定基準がある。
[検証範囲](../docs/guides/development.md#verification-scope)と[検証方針](../docs/guides/validation-policy.md#verification)に従い、同じ失敗を検出できる場合に限り試験を統合する。
再生や比較に必要な入力はクレートの固定データ、バージョンを固定した外部入力、生成手順から準備する。
出力は[課題ごとの領域](../docs/guides/development.md#task-outputs)に保存する。

O3DE 26.10 と比較した時点の [実行手順](https://github.com/tsukushibito/sashiko/blob/ef4b828c261115e2ddce85d0e93d7a5211025cd7/docs/design/ddgi.md#L155-L197)と
[旧 Sponza 実験の復元手順](../docs/verification/ddgi.md)は過去の測定を調べるために使う。
