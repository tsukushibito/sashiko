# Cycles の拡散光輸送参照

[シーン定義](scenes.json)は Blender の右手 Z-up 座標（m）を使う。glTF の Y-up 座標へは `(x, z, -y)` で変換する。床の法線は Blender の +Z。すべての反射面は粗さ 0 の Diffuse BSDF（Lambert）で、RGB は線形 Rec.709。室内は正面を開け、天井直下に両面発光の正方形を置く。室内の環境放射輝度はゼロとする。

| シーン | 測定の目的 |
|---|---|
| `uniform-plane` | 一様な環境下の平面。受光側の反射率を除いた直接光 `E/π` は環境放射輝度 (0.25, 0.5, 1)、間接光はゼロになる。 |
| `diffuse-room` | 赤壁側・緑壁側の床で色移りを測る。中央の箱の真下では面光源が完全に隠れ、正面側には直接光が届く。 |

## 再生成と照合

リポジトリ直下から Python 3.11、`bpy==4.2.0`、`numpy==1.26.4` を使う。次の PowerShell 例では、既存の Blender 用仮想環境を使用する。

```powershell
$python = ".tools/namaqualand-blender/Scripts/python.exe"
$output = "build/tasks/sashiko-2n4s/regenerated"
$reference = "crates/sashiko-lightmap-bake/tests/fixtures/cycles/reference.json"
& $python -B tools/lightmap/cycles_reference.py $output --compare $reference
```

出力先に Blender で開ける 2 個の `.blend` と測定結果ができる。保存したシーンは床全面の UV を持つ。測定時にだけ UV を各受光点の周囲 2 mm 四方へ移し、4×4 テクセルをベイクして平均する。別ベイカーでも同じ面積と法線で照合できる。サンプル数を増やした確認には `--samples 4096` を追加する。

Windows 版 bpy 4.2.0 ではベイク完了後に終了処理が停止する場合がある。この単発コマンドは検査とファイル保存の完了後にプロセスを終了する。終了時に Blender のメモリ解放診断が出る環境では、検査結果の行と終了コード（成功 0、測定・比較の失敗 1）を確認する。

[固定参照値](reference.json)にはシード順の生のパッチ平均と4シードの平均を記録した。Cycles CPU の Diffuse Bake で Direct と Indirect を個別に選び、受光側の Color 成分を除く。拡散反射による色移りには各面の反射率が効く。値は線形 float 画像の RGB で、露出・表示変換・デノイズ・圧縮の前の `E/π`。発光面または空から受光面へ直接届く光を Direct、反射面を経由した光を Indirect に含める。

2,048 samples/texel、最大・拡散バウンスともに8。適応サンプリング、輝度クランプ、デノイズは無効。各色成分のシード平均からの偏差、平面の解析値との差、再生成した平均と保存値の差に `0.002 + 0.04 × |基準値|` を許容する。これはこの参照データの再現判定幅である。実シーンの画質や Sashiko の実装精度には別の受け入れ条件を設ける。

## M0 の現行ベイカー比較と床全面のライトマップ

リポジトリ直下で次のコマンドを実行する。上記の Blender 用 Python とワークスペースの Rust ツールチェーンを使う。Cycles の5パッチを再ベイクして固定参照値と照合し、両シーンの床全面の拡散間接光と現行 CPU ベイカーとの比較表を生成する。

```powershell
.tools/namaqualand-blender/Scripts/python.exe -B tools/lightmap/cycles_reference.py build/tasks/sashiko-bg1e/m0 --m0
```

比較には Blender が読み込んだメッシュのワールド座標、三角形、拡散反射率、発光色を使う。現行の `prepare_surface_bake` と `sample_points` に、各 2 mm 四方のパッチを 4×4 に分けたセルの中心を与える。取得した照度を π で割る。今回の一様な空と発光メッシュでは、全拡散反射率をゼロにしても遮蔽と直接届く光は同じなので、そのベイク値を直接光、元のベイク値との差を間接光として記録できる。これはこの2シーンの測定方法である。

現行 CPU は固定サンプル列を持ち、外部シードを受け取らない。16,384 と 65,536 rays/受光点を別々に測定する。標準出力に高サンプル時の比較表、出力先の `legacy-comparison.json` に両サンプル数の値と差、Cycles の平均とシード間の最大偏差を色成分ごとに保存する。Cycles の8バウンスと現行実装の探索深度の差も含んだ比較である。[保存済みの測定値](legacy-comparison.json)

床全面の参照画像は 64×64 の RGBA 32-bit float OpenEXR。RGB は受光側アルベドを除いた線形の拡散間接光 `E/π`、A は被覆（全床で1）。2 m 四方の床を UV [0,1]² に対応させ、U は Blender の +X、V は +Y に増加する。4シード各 2,048 samples/texel の平均を ZIP 可逆圧縮で保存する。再生成時には全画素の読み戻し一致と被覆を検査し、5か所で床テクセルと小パッチの値を照合する。床1テクセルは 31.25 mm 幅なので、小パッチと比較する検査には絶対 0.006 ＋相対 5% を使う。[一様環境の床 EXR](uniform-plane-indirect.exr)・[室内の床 EXR](diffuse-room-indirect.exr)

## 素材の出典

`Box.glb` は Cesium © 2017、CC BY 4.0。KhronosGroup/glTF-Sample-Assets の固定コミットから原本を同梱した。室内シーンではインポート後に寸法・配置を設定し、材質を中立色の拡散面に置き換える。部屋と測定点はこの試験用に定義した。[原本](https://github.com/KhronosGroup/glTF-Sample-Assets/blob/5bad5aaa0bbb5d0f9cdc934e626f27d0df1e79b8/Models/Box/glTF-Binary/Box.glb)・[素材クレジット](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models/Box)・[ライセンス](https://creativecommons.org/licenses/by/4.0/)
