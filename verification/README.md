# 複数のクレートにまたがる検証

個々の API のテストは各クレートの `src/` と `tests/` に置く。
ここでは外部の利用者、比較する実装、独立した正解が必要な検証を管理する。

## 機能ごとに試す

変更した挙動を再現できる小さな試験を選ぶ。ルートの `cargo sashiko list --verification` は
`sashiko.toml` があるプロジェクトの操作を表示する。`effects-scenes` のように Cargo から直接実行するものは下表から選ぶ。

| 確認したいこと | 入口 |
|---|---|
| 地形の生成、侵食、編集、渡河、雨水と照明 | [Terrain Lab](scenes/terrain/README.md)。独立した渓谷での直接編集、提案の部分採用、保存と 8 本の固定シナリオ |
| 昼夜、天候、風、露出、月と星、間接光 | [frame の屋外シーン](../docs/guides/examples.md#env-scene)。手動切替と 65 枚の固定シナリオを共用 |
| 雨粒、飛沫、濡れ、反射と波紋、雨音と風音 | [frame の env-rain](../docs/guides/examples.md#rain-scene)。手動切替と 241 枚の降雨・乾燥、通常描画での反射比較。[DDGI の濡れ連動と固定版](../docs/guides/examples.md#rain-gi)で反射光も比較 |
| 物体の移動、カメラカット、LOD、影 | [frame](scenes/frame/sashiko.toml) の `motion`、`cut`、`lod`、`shadow`。QA と計測で同じ経路を選べる。[準備と実行](../docs/guides/examples.md#frame-scene) |
| 水彩、材質別の湿り気、紙目、PBR 比較 | [Watercolor Lab](../docs/guides/watercolor.md)。Vulkan・D3D12・[WebGPU](../docs/guides/watercolor.md#watercolor-webgpu) で同じ静物を生成する |
| ポスト処理、エフェクト | [post](scenes/effects/src/bin/post.rs) と [vfx](scenes/effects/src/bin/vfx.rs) は共通シェーダーだけで動く。[Cargo で個別に起動](../docs/development/renderer-examples.md#effects-scenes) |
| 骨格と動作、物理 | [Animation Lab](scenes/animation/README.md) と [Physics Lab](scenes/physics/README.md) は画面なしでも実行できる。[動作の固定入力](fixtures/characters/) |
| セーブの置き換えと中断 | [IndexedDB の小さな検証ページ](../docs/development/testing.md#save-web)で Chrome と Edge を確認 |
| 音源、ブラウザーでの並列処理 | [音声](../docs/guides/assets.md#audio-demo)、[Web のジョブ](../docs/development/testing.md#cpu-jobs) |

## 実データや外部実装が必要なとき

- [標準ビューアー](scenes/renderer/docs/viewer.md)で実データを描画するときは、対象シーンの変換レシピを選ぶ。[仮想テクスチャの実機試験](../docs/verification/assets.md#vt-evaluation)では、共通シェーダーと描画試験用の材質を使う。
- Bistro の[昼光と公開画像](scenes/renderer/pipeline/bistro/compare_daylight.py)、[手動配置した反射プローブの重み](scenes/renderer/pipeline/bistro/check_reflection_probes.py)、Sponza の[材質と O3DE の出力](scenes/renderer/pipeline/sponza/audit_o3de_materials.py)は個別に照合できる。
- [Namaqualand](scenes/renderer/docs/namaqualand.md) の外部比較用には、Unreal Editor で[岩と地形の参照マップを作り](scenes/renderer/pipeline/namaqualand/prepare_ue_contact_reference.py)、[太陽と空を設定する](scenes/renderer/pipeline/namaqualand/apply_ue_solar.py)。

## 受入試験と参照計算

| 検証対象 | ここで確認する保証 | 入口 |
|---|---|---|
| 独立したゲーム | 制作ツールと検証クレートがない環境で、地形の読み込みと移動を実行し、デスクトップ構成も検査する | [検証スクリプト](hosts/standalone/verify.py) と [最小ゲーム](hosts/standalone/main.rs)。依存取得後に `python -B verification/hosts/standalone/verify.py "<課題の出力先>/外部 game"` を新しいディレクトリで実行 |
| 外部インスペクター | 製品版が要求を受け付けず、開発版ではプロセス間の操作、状態観測、異常な要求からの回復ができる | [検証用ゲームと独立したクライアント](hosts/inspector-door/verify.py) |
| シーン編集 | 保存・再読込、同時編集の拒否、Rust ホストによるクリップ評価と画面の整合性 | [検証用ホストとシーン](hosts/scene-editor/verify.py) |
| 入力と計測 | 複数の実機試験で同じ時刻・カメラ条件を使う | [開発用の共通ヘルパー](fixtures/verification-support/) |
| 描画の並列化 | 同じ入力で処理方式を変えて FPS とフレーム間隔を比較する | [描画数を変えた比較計測](../docs/development/performance.md#raster-draw-scaling) |
| CPU ジョブと資源再利用 | スレッド数・並列方式・負荷を固定し、結果の一致と時間を別々に確認する | [ワーカー比較](benchmarks/worker-budget/examples/)、[資源探索](../docs/development/performance.md#resource-reuse-measurement) |
| 材質 LOD | 通常・遠景・自動の各版で画素の被覆、描画数、フレーム時間、定常時の資源操作を両 API と両方式で確認する | [比較スクリプト](benchmarks/renderer/material_lod.py)、[入力と実行手順](scenes/renderer/docs/viewer.md#material-lod-gallery) |
| DDGI | 既知の放射輝度・距離の積分、Cycles 参照と動的変化、実デバイスでのフォールバック | [DDGI](references/ddgi/)、[実行条件](../docs/design/ddgi.md) |
| ライトマップと拡散反射 | 別の積分法、外部ベイカー、対応する表面上の測定で偏りを検出する | [ライトマップ](references/lightmap/)、[倍精度の反射モデル](references/diffuse/) |

CPU の積分試験、実 GPU での描画内容の照合、ヒープ操作とネイティブ資源の計測、画像の許容差、QA の要確認フレームにはそれぞれ別の判定基準がある。
[検証範囲](../docs/development/testing.md#verification-scope)と[検証方針](../docs/development/validation-policy.md#verification)に従い、同じ失敗を検出できる場合に限り試験を統合する。
再生や比較に必要な入力はクレートの固定データ、バージョンを固定した外部入力、生成手順から準備する。
出力は[課題ごとの領域](../docs/development/workflow.md#task-outputs)に保存する。
