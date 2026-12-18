# Bistro の統合受入と性能の検証

<a id="bistro-assets"></a>

## 入力と公開物の完全性

2026-12-17 に [Bistro のマニフェスト](../../verification/scenes/renderer/assets/bistro/manifest.json)の全 409 ファイル、計 1,769,364,887 バイトについて実ファイルのサイズと SHA-256 を照合した。原本、配布用の変換結果、環境画像を含む。
LFS ポインターのままでは検査できない。取得範囲と素材ごとのライセンスは [Bistro の素材](../../verification/scenes/renderer/assets/bistro/README.md)を参照。

```sh
python -B verification/scenes/renderer/pipeline/bistro/verify_lfs_assets.py
```

実行時に必要なパッケージの内容と変換条件は[制作入力](assets.md#bistro-project-inputs)、[シーンのクック](assets.md#bistro-scene-cook)、[描画単位](assets.md#bistro-gpu-batches)を参照。

<a id="bistro-conditions"></a>

## 表示条件

[サンプルの準備手順](../../verification/scenes/renderer/docs/bistro.md)で同じ入力を使い、[ビューアー](../../verification/scenes/renderer/docs/viewer.md)で視点・露出・解像度・API を固定する。
[晴天の確認](scenes.md#standard-daylight)では太陽高度 28.6°、直射法線照度 100,000 lx とした。水平な 18% グレー板の合成輝度は実測 3,861 cd/m²、計算 3,852 cd/m² だった。ここでの測光値は線形フィルム上の値で、表示用画像の画素値とは区別する。
