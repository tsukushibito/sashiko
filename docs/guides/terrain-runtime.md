# 地形をゲームに組み込む

[Terrain Walk](../../examples/terrain-walk/src/main.rs) はクック済みの渓谷を歩く小さな Windows 用ゲームです。
[Terrain Lab](terrain-lab.md) と同じ地形、接地、川、水たまり、VSM と DDGI を使います。
制作時に必要な原本と素材はプロジェクトに残し、ゲームには選択した版と描画プログラムだけを渡します。

## 最初の起動

[初回の準備](terrain-lab.md#初回の準備)でシェーダーを用意し、PowerShell 7 で
[課題用の出力先](getting-started.md#出力を分ける)を設定してください。素材ツールは Python 3.11 以降と Pillow を使います。
追加画像の変換には NumPy、素材の選択画面には Tk が必要です。手元にパックがない場合も簡易材質で起動できます。

```powershell
$p = 'examples/terrain-walk'
cargo sashiko --project $p terrain validate
cargo sashiko --project $p cook --output "$taskRun/walk"
cargo sashiko --project $p run --assets "$taskRun/walk/game" -- --ddgi --rain
```

WASD で移動、ドラッグまたは矢印で視線を変更します。R が雨、N が昼夜、Esc が終了です。
起動引数は `--vulkan`、`--night`、`--mute`、`--ddgi`、`--rain`。DDGI は Ray Query 対応 GPU で使えます。
`--check` では画面を作らず、地形の読み込み、足元の高さ、画像参照と降雨後の貯水を検査します。

## プロジェクトの素材

標準パックが手元にある場合は `$packs` に親フォルダーを指定します。作り直す場合は Terrain Lab でクックした
`$assets` と[取得先一覧](../../verification/scenes/terrain/sources.json)から新しいフォルダーに出力します。

```powershell
$materials = 'tools/sashiko-asset-cook/python/terrain_pack.py'
$packs = "$taskRun/packs"
python $materials packs $assets verification/scenes/terrain/sources.json $packs
python $materials install $packs "$p/materials"
cargo sashiko --project $p cook --output "$taskRun/with-materials"
cargo sashiko --project $p terrain edit -- --frame-thread high-qos
```

- **Terrain Essentials** の土、砂利、岩肌を下地に使います。川岸は土と砂利を組み合わせます。
- **Temperate Ground** の自然草地、緑の草原、乾燥草地、苔の湿地、林床を初期の 5 枠に入れます。
- `library.json` には素材の出典、条件、プレビュー、編集用 PNG と変換済み画像のハッシュがあります。
  各パックの `manifest.json` でファイルを照合できます。画像はプロジェクト内で内容ごとに共有します。
  取り込んだ素材はパックから独立しています。変更済みの同名素材には別の ID を指定してください。
- 一部だけ取り込むときは `python $materials import "$packs/temperate-ground" "$p/materials" moss --new shady` を使います。
  コピー先の `selection.json` が下地の各役割と重ねる素材の順を決めます。
  登録数は自由です。使用する地表は異なる ID を 5 個選択します。
  パックも素材フォルダーもない場合は簡易材質で初回のクックを行います。
- 別の場所にプロジェクトを保存するときは `materials/`、初期の `terrain.json`、編集案件の `.sashiko/terrain/` も一緒に保管します。
  サンプルでは素材と個人案件を Git から除外しています。初期の原本を変更しても既存の案件には反映されません。

## 地形と素材を編集する

`terrain edit` は初回クックで作った `.sashiko/assets` を参照します。別案件は `--workspace`、別のプレビュー素材は `--assets` で指定します。
初期の渓谷と対応する素材で自動検査を行う場合は
`cargo sashiko --project $p terrain edit -- --studio-check "$taskRun/studio" --width 1920 --mute`
を実行します。出力先に新しい検査用の案件を作るため、既存の `--workspace` との併用はできません。

[直接編集と提案の比較](terrain-lab.md)に加えて「管理」で次の操作ができます。

1. 層を選択し、前後に移動、複製、削除、濃度変更。名前はコピーして「名前を貼付」で変更します。
2. 「調査」で地面をクリックすると、傾斜、土の飽和度、集水面積、水深、保護の強さを確認できます。
   マスクは選択地点と半径から作ります。「保護」と「土壌」は地面をドラッグして描きます。
3. 道・川は選択層の制御点を順に選び、地点への移動、幅、高さ、川の深さを変更します。
4. 「素材ライブラリ」は別窓で開きます。パックや他の案件からの取り込み、複製、画像からの作成ができます。
   色は必須です。法線、粗さ、高さ、AO は省略できます。DirectX 法線は緑成分を反転します。
   実寸、法線強度、乾湿の変化、平均反射率、自動配置の範囲を設定し、枠を選んで適用します。
   手描きで使用中の ID が外れる変更は拒否されます。使用中の枠同士は入れ替えられます。
5. 原本は編集ごとに保存されます。Ctrl+S で `world/` と制作時の水・天候を保存します。
   塗装の配分は草地ブラシで地面を指すと確認できます。比較中は雨水の進行を止めます。

## 配布する

```powershell
cargo sashiko --project $p terrain validate
cargo sashiko --project $p cook --output "$taskRun/release"
cargo sashiko --project $p package --assets "$taskRun/release/game" --output "$taskRun/dist"
& "$taskRun/dist/terrain-walk.exe" --check
```

`dist` をまとめて移動できます。標準起動では実行ファイルに隣接する `assets` を参照します。
開発時は `--terrain <案件の world フォルダー>` で別の公開版を指定できます。
[アセットグラフ](../../examples/terrain-walk/sashiko-assets.toml)は地表、地形、シェーダーを個別にキャッシュします。
前処理では選択した素材と案件の原本を照合します。編集履歴、過去の版、制作時の水は配布しません。

## 自分のゲームで使う

CPU では `sashiko` の既定機能を無効にし、`asset,terrain` を選択します。
[TerrainAsset::open と TerrainRuntime::new](../../examples/terrain-walk/src/main.rs) で地形を復元し、
`query` で地面を、`water` と `contact` で水位を調べます。`physics` を追加すると `feet` と `walk` が使えます。
Windows で描画する場合は `terrain-rendering` と `d3d12` または `vulkan` を選択します。
[ゲームの初期化と更新](../../examples/terrain-walk/src/play.rs)が照明や天候を変更する例です。

現行の描画構成は 512×512 セル、水系 128×128 セル、最大 160 万三角形です。
原点、区画数、格子間隔は変更できます。撮影用の視点と小物の配置には渓谷用の設定が残ります。
制作画面のホストは Terrain Lab と共有します。シード変更と侵食の計算は同時に 1 件までバックグラウンドで進めます。
その間に原本や提案が更新されると、古い計算結果を破棄します。衝突・描画資源の反映と地形ブラシの確定には待ち時間があります。
[測定結果と検証範囲](../verification/world.md#terrain-runtime)も参照してください。
