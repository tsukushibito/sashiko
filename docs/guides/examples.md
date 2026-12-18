# サンプルを選ぶ

`cargo sashiko list` の各プロジェクトに表示される操作が利用できます。以下はリポジトリのルートから実行する例です。

<a id="physics-lab"></a>

## 物理とアニメーション

初回とシェーダー更新後に、Windows で[シェーダーの事前クック](../development/shaders.md#sample-cook)を行います。

```sh
cargo xtask shaders cook
cargo sashiko --project examples/physics-lab run
cargo sashiko --project examples/animation-lab run -- --human --bones
```

[Physics Lab](../../examples/physics-lab/README.md) で箱をクリックすると衝突や回転を観察できます。[Animation Lab](../../examples/animation-lab/README.md) では人型と四足型のクリップ、骨格、目標位置への補正を切り替えます。

<a id="echoes-of-the-valley"></a>

## 残響の谷

Windows の三人称ゲームです。[起動と遊び方](../../examples/echoes-of-the-valley/docs/play.md)でフォント、樹木、音源を取得し、[素材を変換](assets.md)して、返されたゲーム素材の場所を `$game` に設定してから起動します。

```powershell
cargo sashiko --project examples/echoes-of-the-valley run --assets $game
```

<a id="world-review"></a>
<a id="gui-hud-terminal"></a>

- [ワールド編集と提案の採否](../../examples/echoes-of-the-valley/docs/review.md)では地形を変え、木や岩を配置します。
- [入力と再生](../../examples/echoes-of-the-valley/docs/inspection.md)では同じ経路でゲームの状態を調べます。
- [森林、画面効果、HUD と端末](../../examples/echoes-of-the-valley/docs/rendering.md)ではカメラや描画設定を比較します。

## 音とブラウザーのジョブ

音の空間配置は [Audio Demo](assets.md#audio-demo) で確認できます。ブラウザーのジョブを試すには [Jobs Web をパッケージ化](packaging.md)します。

<a id="character-rendering-lab"></a>

## 描画シーン

[標準ビューアー](../../examples/renderer-scenes/docs/viewer.md)では Bistro を起動できます。Sponza の取得、Lucy の[ライトマップとプローブ](../../examples/renderer-scenes/docs/baking.md)、[Namaqualand の生成と配信](../../examples/renderer-scenes/docs/namaqualand.md)、[FaceWorks の肌と目](../../examples/renderer-scenes/docs/faceworks.md)は、シーンごとの固定入力と専用レシピを使います。

描画機能を一つずつ試すには、[小さな PBR シーンやヘッドレス描画の例](../development/renderer-examples.md)を使います。
