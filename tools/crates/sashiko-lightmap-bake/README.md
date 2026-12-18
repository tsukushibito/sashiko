# sashiko-lightmap-bake

静的な不透明 Lambert 面の拡散間接光を、指定したテクスチャ常駐バイト数に収める。Vulkan Ray Query を使い、全ミップ付き RGBA16F ページと描画用頂点・インデックス・元三角形への対応を返す。

```rust
let options = BakeOptions::new(699_048, 4096);
let lightmap = bake(&meshes, sky, options)?;
```

容量は余白と空き領域を含む。描画メッシュと作業メモリは別に報告する。`Allocation::SurfaceArea` は既定の面積比例配分。照明の予備測定による可変密度は `options.allocation = Allocation::Adaptive`（比較用 CLI では `--adaptive`）で選べる。`sample_points` は任意の受光点で直接光と間接光を返し、`SceneBaker::diffuse` の完成ページを独立に検査できる。[Lucy の画質・費用](../../../docs/verification/lightmaps.md#budget-lightmap)・[再測定手順](tests/fixtures/cycles/README.md#budget)

`SceneBaker` は cook 済みシーンをページ単位で処理する。テクスチャ、アルファマスク、HDR 天空、太陽と局所光の輸送に使うシェーダーは `shaders/scene.comp.hlsl`。クレートのディレクトリで `dxc -spirv "-fspv-target-env=vulkan1.3" -T cs_6_6 -E main shaders/scene.comp.hlsl -Fo shaders/scene.comp.spv` で再生成し、`spirv-val --target-env vulkan1.3 shaders/scene.comp.spv` で検査する。[cook・表示・比較の手順](../../../verification/scenes/renderer/docs/baking.md#budget-scene)

## 目標機能

- **光輸送**　静的シーンの材質・光源・遮蔽物を取り込み、Vulkan Ray Query で間接光と色移りを積算する。テクセルごとの収束に応じてサンプルを配分する。
- **解像度**　3D表面で予備測定した照明を使い、同じ容量で補間誤差の小さいチャート配分を選ぶ。局所分割は描画用メッシュに適用する。
- **アトラス**　一緒に読み込むチャートをまとめて配置する。境界の光漏れ、ミップ間のにじみ、HDR 圧縮後の誤差まで評価する。
- **比較**　所定の画質に達するまでの時間、ベイク中のピーク VRAM、完成アセットの容量を測る。

[クッカー](../../../verification/scenes/renderer/docs/baking.md#lighting-bake-volumes)の表面ライトマップはこのクレートで生成する。[sashiko-lighting](../sashiko-lighting/) は共通の光輸送基盤、プローブと反射を担当する。

[Glim の生成フロー・Sashiko の設計候補と比較条件](../../../docs/design/lightmap-baker.md)

[光輸送の検証シーンと Blender Cycles の線形参照値](tests/fixtures/cycles/README.md)
