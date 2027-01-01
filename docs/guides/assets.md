# ゲームの素材を準備する

人物や怪異、小物のモデルを作るときは、[Meshy と Blender で高品質なモデルを作る](meshy-blender.md)から始めます。

`cargo sashiko --project DIR cook` は、プロジェクトが選んだ変換処理を実行します。[作業場所](getting-started.md#出力を分ける)に新しい出力先を決め、結果の `assets` を次の操作に渡します。素材の原本は編集用に保管します。形式の不一致で読み込めない場合は、同じ原本とレシピを使って新しい出力先に素材を作り直します。ゲームの起動と QA の両方で、再生成した `assets` を指定します。

描画機能の個別検査には[小さなシーン用の準備](examples.md#frame-scene)だけで済みます。以下はゲームや各検証プロジェクトを扱う場合の手順です。

## サンプルゲーム

[雨を曳く鹿](examples.md#雨を曳く鹿)は集落と木橋を含む初夏の里山の公開データを読み込みます。
[ゲームの `cook`](../../examples/rainbound-hart/README.md#ソースから起動する) で地形と表示用の AgX LUT をまとめて準備し、
生成した `valley/player` を指定します。Terrain Lab で谷だけを公開すると、この LUT は含まれません。
里山の地形を `terrain-walk` に渡す手順は[地形をゲームに組み込む](terrain-runtime.md)を参照してください。
<a id="audio-demo"></a>

## 音源を聴く

```powershell
$audio = cargo sashiko --project verification/scenes/audio cook --output "$taskRun/audio" --json | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Audio preparation failed" }
cargo sashiko --project verification/scenes/audio run --assets $audio.assets
```

## 同じプロジェクトで素材を切り替える

`sashiko-assets.toml` を使うプロジェクトでは `--target` と `--profile` で生成対象を指定できます。標準ビューアーの起動設定は Bistro の Vulkan 用です。Lucy は生成後に専用の視点を選びます。

```powershell
cargo sashiko --project verification/scenes/renderer cook --target bistro --profile vulkan --output "$taskRun/bistro"
cargo sashiko --project verification/scenes/renderer run --assets "$taskRun/bistro"
cargo sashiko --project verification/scenes/renderer cook --target lucy --profile vulkan --output "$taskRun/lucy"
```

[個別の音源・樹木の編集](../development/production-tools.md#vegetation)、[glTF 装備の取り込み](../development/asset-tools.md#equipment-cook)、[シェーダーの準備](../development/rendering.md#shader-profiles)では制作ツールを直接使う工程を説明します。
