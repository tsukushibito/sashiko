# 地形をゲームに組み込む

[Terrain Walk](../../examples/terrain-walk/src/main.rs) はクック済みの渓谷を歩く小さな Windows 用ゲームです。
[Terrain Lab](terrain-lab.md) と同じ地形、接地、川、水たまり、VSM と DDGI を使います。
制作時に必要な原本と素材はプロジェクトに残し、ゲームには選択した版と描画プログラムだけを渡します。
[初夏の里山の配布例](../../verification/scenes/terrain/README.md#satoyama)では、
アカマツと四種の樹木、立体草、岩峰を含む地形を読み、幹の周りや踏み跡を歩けます。
[谷の原本](../../verification/scenes/terrain/README.md#satoyama-valley)を使うと、同じ地点から木橋を渡り、
対岸の林道や下流の集落まで歩けます。遠くの山並みは歩ける範囲の外側にあります。
谷の配布版で渓流から歩くには `--start-camera 3`、木橋を望む岸からは `--start-camera 4`、
[岩の水際](../design/water.md#岩際の反射)を浅瀬で見るには `--start-camera 10`、急流では `--start-camera 11`、
橋の上からは `--start-camera 12` を付けます。番号は配布した `scene.cameras` の 0 始まりの添字です。
視点の水平位置と向きを使い、足元を地面や橋に合わせます。省略すると従来どおり開始点から歩けます。

## 最初の起動

[初回の準備](terrain-lab.md#初回の準備)でシェーダーを用意し、PowerShell 7 で
[課題用の出力先](getting-started.md#出力を分ける)を設定してください。素材ツールは Python 3.11 以降と Pillow を使います。
地表の合成には NumPy と OpenCV、素材の選択画面には Tk が必要です。手元にパックがない場合も簡易材質で起動できます。

```powershell
$p = 'examples/terrain-walk'
cargo sashiko --project $p terrain validate
cargo sashiko --project $p cook --output "$taskRun/walk"
cargo sashiko --project $p run --assets "$taskRun/walk/game" -- --ddgi --rain
```

WASD で移動、ドラッグまたは矢印で視線を変更します。R が雨、N が昼夜、Esc が終了です。
起動引数は `--vulkan`、`--night`、`--mute`、`--no-splash`、`--ddgi`、`--rain`。DDGI は Ray Query 対応 GPU で使えます。
Terrain Walk の[起動ロゴ](../design/game-engine.md#startup)は Esc、Enter、Space で飛ばせます。
`--no-splash` はロゴと起動音を省き、`--mute` は起動音と環境音を消します。
`--check` では画面を作らず、地形の読み込み、足元の高さ、画像参照と降雨後の貯水を検査します。

## 地形にキャラクターを加える

[雨を曳く鹿](../../examples/rainbound-hart/src/play.rs) では、公開済みの谷を読み込むときに
`TerrainRenderer::open_with_content` にゲーム用のメッシュ数と画面表示用の `FrameCanvas` を渡します。
同じ `TerrainContent` の `agx_lut` に[変換済みの LUT](assets.md#サンプルゲーム) のバイト列を渡すと、
カメラの表示に AgX Base sRGB を使います。指定しない場合は Neutral です。
このゲームは `TerrainSettings::light` を `Light::Dynamic` にして、
`probe_coverage` に `ProbeCoverage::Landscape`、`distant_sun` に `true` を指定します。
[谷全体で間接光と固定した太陽の影を使う](../design/rainbound-hart.md#谷の間接光)ため、地形は一括で読み込みます。

初期化時のコールバックでメッシュと材質を登録し、同時に描く最大数の物体を用意します。
返された `world.objects` の長さを控えておき、各フレームではその後ろにその時点の姿勢の物体を追加します。
手前の地形と植生は残してください。[モデルの登録と更新例](../../examples/rainbound-hart/src/play/models.rs)

地表の転送は画面の描画とは別に完了します。計測を終了する前や `renderer.into_runtime()` で
描画を終える前に、`world.drain_ground_pages(&mut renderer)?` で最後の転送を回収してください。
[ゲームの終了処理](../../examples/rainbound-hart/src/play.rs)では、その後に DDGI のバッファを解放します。

地形の編集用オーバーレイとゲーム用の表示は別々に使います。追加の描画がなければ `TerrainRenderer::open` で起動できます。

[効果音の実装例](../../examples/rainbound-hart/src/play/foley.rs)では、`world.weather.sound.live_controller()` で
環境音と同じ出力を使い、再生が終わった音の枠を `poll` で戻します。機器が切断されて `None` が返ったら、
それまでの音源と再生ハンドルの使用を終えます。

## プロジェクトの素材

標準パックが手元にある場合は `$packs` に親フォルダーを指定します。作り直す場合は Terrain Lab でクックした
`$assets`、土と砂利の元画像がある `$scans`（それぞれの diff、nor_gl、ao、disp、rough の 2k JPG）と[取得先一覧](../../verification/scenes/terrain/sources.json)から新しいフォルダーに出力します。

```powershell
$materials = 'tools/sashiko-asset-cook/python/terrain_pack.py'
$packs = "$taskRun/packs"
python $materials packs $assets verification/scenes/terrain/sources.json $packs --scans $scans
python $materials install $packs "$p/assets"
cargo sashiko --project $p cook --output "$taskRun/with-materials"
cargo sashiko --project $p terrain edit -- --frame-thread high-qos
```

- **Terrain Essentials** の土、砂利、岩肌を下地に使います。川岸は土と砂利を組み合わせます。
- **Temperate Ground** の自然草地、緑の草原、乾燥草地、苔の湿地、林床を初期の 5 枠に入れます。
- **Temperate Trees** はスギ、ケヤキ、アカマツと 4 種のスギ林の樹形、**Temperate Understory** は草、シダ、ササ、黄花、青花です。
  前者には樹形の設定、樹皮、葉の原画が、後者には草花を再生成する設定が入ります。
- **Temperate Grass** はノシバ・チガヤ・ススキの単株と 7 種類の群落の計 10 点です。
  立体草を使う場合は `temperate-grass` を含むパックを用意します。
- `library.json` には素材の出典、条件、プレビュー、編集用 PNG と変換済み画像のハッシュがあります。
  各パックの `manifest.json` でファイルを照合できます。画像はプロジェクト内で内容ごとに共有します。
  取り込んだ素材はパックから独立しています。変更済みの同名素材には別の ID を指定してください。
- 一部だけ取り込むときは `python $materials import "$packs/temperate-ground" "$p/assets" moss --new shady` を使います。
  コピー先の `selection.json` が下地の各役割と重ねる素材の順を決めます。
  登録数は自由です。使用する地表は異なる ID を 5 個選択します。
  パックも素材フォルダーもない場合は簡易材質で初回のクックを行います。
- 別の場所にプロジェクトを保存するときは `assets/`、初期の `terrain.json`、編集案件の `.sashiko/terrain/` も一緒に保管します。
  サンプルでは素材と個人案件を Git から除外しています。初期の原本を変更しても既存の案件には反映されません。

## 林の作例を試す

元の渓谷を維持しながら、同じゲームの別データとして林を作れます。新規フォルダーの絶対パスを使います。
[作例のレシピ](../../examples/terrain-walk/grove.py)は木 28 本、草花 858 株、岩 2 個と視点、歩行開始点、DDGI 範囲を設定します。
既存の原本や案件がある場所には生成できません。

[草原のアカマツの配布例](../../verification/scenes/terrain/README.md#アカマツの試験区をゲームへ配布する)では、同じゲームで立体の樹皮を持つ木を歩いて確認できます。
固定地形の `scene.grove.asset` に指定した樹木は、専用の `.tree` と `.bark` を一組で読みます。
歩行に使う幹の断面列 `scene.grove.stem` には、同じ出力の `tree.json` の `stem` を設定します。

```powershell
$grove = [IO.Path]::GetFullPath("$taskRun/grove")
python $materials install $packs "$grove/assets"
python examples/terrain-walk/grove.py $grove
cargo sashiko --project $p terrain validate --data $grove
cargo sashiko --project $p vegetation validate fern --data $grove
cargo sashiko --project $p cook --output "$taskRun/woodland" -- --data $grove
cargo sashiko --project $p terrain edit --data $grove -- --ddgi
cargo sashiko --project $p vegetation edit sugi --data $grove
cargo sashiko --project $p run --assets "$taskRun/woodland/game" -- --ddgi --rain
```

「植生」の「素材ライブラリ」で素材を選び「選択枠に適用」を押します。単体、散布、消去を切り替えられます。
半径・密度・最小間隔・倍率・シードを調整し、保護や水面の外に配置します。
「選択」で個体を選ぶと移動、回転、拡縮、別の素材の割り当て、削除ができます。
配置編集の取り消しとやり直しは地形と共通です。地形を変えると同じ位置で再接地します。
幹には歩行用の当たり判定があります。草花や装飾用の岩にはありません。
`--bare-ground` は確認用に植生と小物の描画を省きます。地形と幹の歩行判定は残ります。

「植物を編集」で別窓の植生エディタを開きます。Ctrl+S で同じ素材を使う配置すべてに変更が反映されます。
別案を残す場合はライブラリで先に複製します。「樹皮・葉の変更」には正方形の PNG を使い、
葉は透過付きの 2×2 アトラスにします。素材そのものの更新は配置の取り消し履歴から独立しています。
再生成が完了したら地形エディタでも Ctrl+S を押して公開します。配布には再度クックします。

## ノシバとチガヤを配置する

新しいフォルダーに林道と川の作例を作ります。木、従来の草花、岩は配置しません。

```powershell
$meadow = [IO.Path]::GetFullPath("$taskRun/meadow")
python $materials install $packs "$meadow/assets"
python examples/terrain-walk/grove.py $meadow --meadow
cargo sashiko --project $p cook --output "$taskRun/meadow-build" -- --data $meadow
cargo sashiko --project $p terrain edit --data $meadow
```

ススキの作例では、上の `grove.py` コマンドの `--meadow` を `--susuki summer` または
`--susuki autumn` に替えます。標準の夏と秋の群落を両方取り込んでください。
`cargo sashiko --project $p vegetation edit susuki-summer --data $meadow` で群落を編集できます。
地形の制作中は主群落に `susuki-summer` または `susuki-autumn` を設定し、**Y** で季節を切り替えます。
地形に保存した季節が次のクックに反映されます。歩行ゲームは選んだ季節のデータだけを読みます。

ススキは塊の内側で高く、外側で低くなります。林道や水際の草を減らすには「立体草」の密度と除外を使います。
遠くまで穂を残すには、植生スタジオで群落の [LOD 3・4 の自動距離](../development/production-tools.md#grass-reference)を確認してください。
以前取り込んだ群落で距離が固定されている場合は、該当段の「切替の目安」を「戻す」で自動にし、保存してから再クックします。

「植生」→「立体草」で混生、ノシバ、チガヤの枠を切り替えます。素材名を押すとライブラリを開けます。
白穂を見るにはチガヤ枠に `plumes`、踏み跡を見るには混生枠に `trail` を適用します。
「植物を編集」で単株や群落を開けます。地形に割り当てるのは保存済みの群落です。
単株を改訂しても採用するまで群落に組み込んだ版は変わりません。

| ブラシ | 塗った場所での効果 |
| --- | --- |
| 密度 | 0〜100% で発生量を指定。草種と地表材質は維持します。 |
| チガヤ | ノシバとチガヤの選択割合を指定。0% でノシバ枠、100% でチガヤ枠を選びます。 |
| 除外 | 立体草と遠景の被覆を消します。密度と草種の指示は残ります。 |
| 除外を解除 | 残っている指定が再び有効になります。 |
| 指定を消して自動に戻す | 密度、草種、全てのいずれかを選んで塗ります。解除した項目は現在の地表に追従します。 |

地面を指すとブラシの設定値とは別に、その場所の指定と除外状態が表示されます。
林道や水際の草だけを減らした後で地表を塗り直せます。常時水没する場所と深い轍は空けます。
一時的な雨や水たまりで植え直すことはありません。

立体草はゲームと Terrain Lab が共通の骨格から GPU 上で復元します。旧形式の生成済みデータを使っていた場合は、群落の設計と原画を残し、上の手順で再生成してください。
群落の距離や切替幅は植生スタジオで調整できます。試験区と草原では U で原本と GPU 表示を切り替えられます。

[「反応」タブ](../development/production-tools.md#grass-response)で草種ごとの踏み跡の戻り方や雨の反応を設定し、群落に保存します。
Terrain Lab の歩行モードと配布版では WASD で歩き、Shift を押しながら走ります。草の密度は移動速度に影響しません。
同じ場所を往復し、後ろを振り返ると繰り返し踏んだ部分が長く倒れているのを確認できます。雨天では濡れた葉から落ちるしずくや草擦れ音も変化します。

編集後は上の cook を再実行し、次の手順で同じ版を配布できます。出力先には新しいフォルダーを使います。

```powershell
cargo sashiko --project $p package --assets "$taskRun/meadow-build/game" --output "$taskRun/meadow-game"
& "$taskRun/meadow-game/terrain-walk.exe" --check
& "$taskRun/meadow-game/terrain-walk.exe" --ddgi --rain
```

`--without-grass` は立体草の全段だけを外し、木や従来の草花、岩を維持します。
[同じ経路での検証](../verification/world.md#terrain-meadow)に使用できます。

## 地形と素材を編集する

`terrain edit` は初回クックで作った `.sashiko/assets` を参照します。別案件は `--workspace`、別のプレビュー素材は `--assets` で指定します。
初期の渓谷と対応する素材で自動検査を行う場合は
`cargo sashiko --project $p terrain edit -- --studio-check "$taskRun/studio" --width 1920 --mute`
を実行します。出力先に新しい検査用の案件を作るため、既存の `--workspace` との併用はできません。

`I` で[岩壁の編集](terrain-lab.md#岩壁を誘導して仕上げる)を開きます。誘導線、手置き、固定・除外、地質の設定も同じ履歴と公開先を使います。

[直接編集と提案の比較](terrain-lab.md)に加えて「管理」で次の操作ができます。

1. 層を選択し、前後に移動、複製、削除、濃度変更。名前はコピーして「名前を貼付」で変更します。
2. 「広域表示」を押すと保護、飽和、傾斜、集水、水深を順に表示します。「調査」で地面をクリックすると、傾斜、土の飽和度、集水面積、水深、保護の強さを確認できます。
   マスクは選択地点と半径から作ります。「保護」と「土壌」は地面をドラッグして描きます。
3. 道・川は選択層の制御点を順に選び、地点への移動、幅、高さ、川の深さを変更します。
4. 「素材ライブラリ」は別窓で開きます。パックや他の案件からの取り込み、複製、画像からの作成ができます。
   新規作成時に下地（土 soil、砂利 gravel、岩 stone）か草地 cover を指定します。色は必須です。法線、粗さ、高さ、AO は省略できます。DirectX 法線は緑成分を反転します。
   土と砂利は粗さ、起伏、吸水の倍率も調整できます。岩は色と法線を使います。下地の調整版は新しい ID で保存します。
   草地では実寸、法線強度、乾湿の変化、平均反射率、自動配置の範囲を設定し、枠を選んで適用します。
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
[アセットグラフ](../../examples/terrain-walk/sashiko-assets.toml)は基礎地形、層の合成、排水・河川、詳細面、窪地、地表、植生、配置、統合、シェーダーごとにキャッシュします。
前処理では選択した素材と案件の原本を照合します。編集履歴、過去の版、制作時の水は配布しません。

## 自分のゲームで使う

CPU では `sashiko` の既定機能を無効にし、`asset,terrain` を選択します。
[TerrainAsset::open と TerrainRuntime::new](../../examples/terrain-walk/src/main.rs) で地形を復元し、
`query` で地面を、`water` と `contact` で水位を調べます。`physics` を追加すると `feet` と `walk` が使えます。
Windows で描画する場合は `terrain-rendering` と `d3d12` または `vulkan` を選択します。
[ゲームの初期化と更新](../../examples/terrain-walk/src/play.rs)が照明や天候を変更する例です。

<a id="terrain-shadow-quality"></a>

### 太陽の影と手元の光

[TerrainSettings](../../crates/sashiko/src/landscape/render.rs) を作るときに `shadow_quality` を指定します。
植生の種類や数が変わっても設定は変わりません。

| `shadow_quality` | 高さ 1,080 画素のバイアス | 視点から 5 m での影の幅（1 テクセル） | 要求する段 |
| --- | ---: | ---: | --- |
| `None` | — | — | 太陽の影を無効にする |
| `Some(ShadowQuality::Standard)` | 0 | 1.25 mm | 有効な最細段から最終段まで |
| `Some(ShadowQuality::Lightweight)` | +2 | 5 mm | 有効な最細段と最終段 |

標準設定は全解像度でバイアス 0 です。里山と配布サンプルが使う軽量設定は
画面の高さが 1,200 画素以下で +2、2,400 画素以下で +1、それより高ければ 0 です。
`virtual_lod_bias: Some(n)` で −7 から +7 の範囲で段だけを変更できます。
[ページの要求と受光](../design/implementation-policy.md#標準-pbr-で太陽光に使う仮想シャドウマップ)は同じ距離境界を使います。

`local_lights` に初期光源を渡して必要な数を準備します。毎フレームの位置や強さは
`TerrainRenderer::local_lights` に反映します。光源を追加する際は準備済みの個数・種類を守ってください。
[Terrain Lab の点光源](../../verification/scenes/terrain/src/desktop.rs)が視点に追従させる例です。
材質を独自にクックする場合は配布プロファイルの `geometry` で `local_lights` を有効にします。
標準シェーダーを更新したときは、[同じ版で材質もクック](../development/shaders.md)してから配布データを作り直します。
既存の地形・植生の原本はそのまま使えます。

### 地表の仮想テクスチャ

固定地形の地表を全域 VT 960 で描くには `TerrainSettings` の `ground_texels_per_metre` に
`Some(960)` を指定します。さらに `ground_source_cache` に書き込み可能なディレクトリを指定すると、
[重み・詳細と UV1 格子を 64 m 四方ずつ入れ替えます](../design/terrain.md#ground-streaming)。
既定値の `None` は全域常駐です。配信を使えるのは立体草の群落を含まない正方形の固定地形で、
`ground_hybrid` は無効にします。移動中は周囲 3×3 区画を先読みし、移動量に応じて
短時間で通過する細かいページの生成を抑えます。一時的に粗い親ページが見えることがあります。
停止すると通常の詳細度に戻り、周囲 4×4 区画のうち、その視点で必要な入力だけを追加で読みます。
瞬間移動の後も、公開済みのページを使いながら配信を続けます。
`TerrainRenderer::simulate` が視点に合わせて更新します。時刻を止めたままページの到着を待つ場合は
`update_ground_pages` を呼びます。終了前に `drain_ground_pages` で最後の投入を回収します。
`ground_page_stats()` の `inputs` から区画数や転送量、読み込み失敗数を確認できます。
[負荷と使用量の比較](../verification/world.md#ground-inputs)と
[移動中の負荷と瞬間移動後の画質](../verification/world.md#ground-motion)も参照してください。

### 地形と岩を区画ごとに読む

広い地形は [64 m 区画の索引](../design/terrain.md#terrain-atlas)を使えます。
公開フォルダーを `TerrainAtlas::open` で開き、`TerrainRuntime::from_atlas` に
地形の索引、配置、パレットを渡します。全域の地形を 50 cm 間隔で展開する必要はありません。

Windows の `terrain-rendering` 構成では、素材を配布する前に
`TerrainRuntime::bake_ground_sources` を一度実行します。戻り値の `.ground` ファイルと、
公開フォルダーの `atlas.json`、参照する `revisions` と `objects` を配布してください。
入力画像の版は地形の索引とパレットで決まります。クックをやり直したときは
古いキャッシュの名前を変えて使い回さず、再生成してください。
ゲーム側では `ground_source_cache` に配布したファイルのディレクトリを指定します。
配布物は読み取り専用で利用できます。確認には [Terrain Lab の再現手順](../../verification/scenes/terrain/README.md#sector-atlas) が使えます。

描画の更新で視点の近くにある地盤、岩、衝突、間接光を入れ替えます。
描画していない地形で物理判定だけを使う場合は、`open_collision` で読み込みを開始し、
シミュレーションごとに `CollisionStream::advance` を呼びます。
`collision_ready` で移動先の準備を確認し、地面には `bed_height`、岩の上下の接地には
`feet_below`、カメラには `camera_position` を使います。
`atlas_stats` と `collision_stats` で読み取り失敗や未到着の区画を確認できます。
読み取り元を復旧してから `retry_sector` でその座標を再要求してください。

[原本の scene](../../crates/sashiko-terrain/src/layout.rs) に開始点 start（XZ）、cameras（eye と target）、rocks（XZ、向き、寸法）、plants、probes（min、max、counts、updates）を設定します。
向きはラジアンです。地形と水系は長方形にも対応し、描画用の詳細面は最大 160 万三角形です。
樹木と従来の草花は常駐 4,096 個体、木と草花がそれぞれ最大 16 素材、計 90 万三角形までです。
これらは開始点からの距離で読み込み時に詳細度を決め、風は描画グループごとに反映します。
[立体草](../design/terrain.md#meadow)は別に区画を準備し、カメラを移動するたびに詳細度を選びます。

通常の制作画面は terrain-editor、検証シナリオは Terrain Lab が起動します。シード変更と侵食の計算は同時に 1 件までバックグラウンドで進めます。
その間に原本や提案が更新されると、古い計算結果を破棄します。衝突・描画資源の反映と地形ブラシの確定には待ち時間があります。
[測定結果と検証範囲](../verification/world.md#terrain-runtime)も参照してください。
