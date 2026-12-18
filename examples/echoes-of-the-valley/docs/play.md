# 残響の谷の起動と遊び方

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

<a id="echoes-of-the-valley"></a>

## 残響の谷を遊ぶ

Windows 11 x64 の短編三人称アクションです。主人公は [Quaternius Universal Animation Library 2 Standard](https://quaternius.com/packs/universalanimationlibrary2.html) の男性マネキンです。待機、前進の歩行・ジョグ・ダッシュ、跳躍と着地には [UAL1 Standard](https://quaternius.com/packs/universalanimationlibrary.html) を使います。スライド回避と共鳴は UAL2、横移動・後退・発進・停止・旋回は加工した 100STYLE の動作です。ZIP をすべて展開し、`valley` フォルダーの隣の `echoes-of-the-valley.exe` を開いてください。[通常版と配置エディター](../README.txt)はどちらも初回からオフラインで起動できます。

標準は D3D12、1920×1080、[等倍の時間的 AA](#temporal-upscaling)です。初期サイズは `--small`（1280×720）か `--4k`（3840×2160）で変更できます。`--vulkan`、`--fxaa`、`--mute` も指定できます。

タイトルや休息画面の「設定」→「CPU 設定」で、主スレッドの実行方針を切り替えられます。
既定の「OS 自動」で時々引っかかるときは「CPU Sets」（高速なコア群を選択）か「HighQoS」（高速動作を要求）を試してください。
設定はすぐに反映され、`options` に自動保存されます。
希望した方式を適用できない場合は画面に表示し、OS の設定を保ちます。
[`capture` での自動走行](../../../docs/guides/profiling.md#frame-profiling)では `--tour --frame-thread cpu-sets` のように指定できます。
[各方式の対象と制約](../../../docs/design/game-engine.md#frame-thread)も参照してください。

描画を準備するスレッド数は起動時に決まります。既定の `--render-threads auto` は[谷での実測](../../../docs/verification/runtime.md#valley-render-jobs)に基づき、主スレッドと補助スレッド 1 本を使います。利用可能な論理 CPU が 1 個の場合や、自動設定でワーカーを起動できない場合は主スレッドだけで処理します。
自動設定では森林と区画ごとの配置処理を分担し、レンダラーは 1 ビューに 4,096 個以上の描画候補があるときに可視判定なども分担します。
比較するときは `--render-threads 1` で直列、`--render-threads 4` で主スレッドを含めて最大 4 本を指定できます。正の整数を指定すると、利用可能な論理 CPU 数が上限になります。2 以上なら少ない描画候補でも分担できます。設定画面で選ぶ主スレッドの実行方針とは独立しています。

左スティックを浅く倒すと歩き、深く倒すとジョグ、押し込むとダッシュになります。WASD はジョグ、Shift 併用でダッシュです。キャンプから花道をたどり、どちらの遺跡からでも調べてみてください。道しるべで次の目的地の方角と距離を確認できます。操作方法はタイトルと休息画面からも見られます。

| 操作 | キーボード・マウス | Xbox 互換パッド（XInput 0 番） |
|---|---|---|
| 選択と設定変更、決定、戻る | 方向キー、Enter、Esc | 十字キー、A、B |
| 移動、走る | WASD、Shift | 左スティック、押し込み |
| 視点、守護者を注視 | マウス、右クリック | 右スティック、押し込み |
| 共鳴、調べる | 左クリック、E | X、Y |
| 跳ぶ、回避 | Space、Ctrl | A、B |
| 道しるべ、休息 | Tab、Esc | LB、Menu |

紋章、封印、帰還などの節目で進行を自動保存します。`%LOCALAPPDATA%\sashiko\echoes-of-the-valley` の下で旅の記録と設定を分けています。「はじめから」を選んで確認すると旅の記録を置き換えます。詰まった場合は休息の「記録地点から」を使えます。[同梱の遊び方](../README.txt)に謎解きのヒントがあります。

### ソースから起動する

Windows の Rust MSVC、Python 3.11 x64 と[シェーダーのクック環境](../../../docs/development/shaders.md#sample-cook)を用意し、Git LFS のフォント、[樹木の材質原画](../../../tools/sashiko-vegetation-studio/materials/)、[ゲーム用の音源](../sound/banks/)を取得しておきます。以下の PowerShell の例は [素材ガイド](../../../docs/guides/assets.md#残響の谷)と同じ `$taskRun/valley` を使います。

```powershell
$run = Join-Path $taskRun "valley"
git lfs pull --include="tools/sashiko-vegetation-studio/materials/*.png,examples/echoes-of-the-valley/sound/banks/*.zip,crates/sashiko-ui/fonts/NotoSansJP-Regular.otf" --exclude=""
cargo xtask shaders cook
cargo xtask shaders materials --project valley
python -m pip install -r examples/echoes-of-the-valley/pipeline/requirements.txt

$project = "examples/echoes-of-the-valley"
cargo sashiko --project $project cook --output $run
cargo sashiko --project $project run --assets "$run/game"

```

素材準備時に [樹形スタジオ](../../../docs/development/production-tools.md#vegetation) の CLI がスギ・ケヤキ・アカマツの共有モデルを生成します。[森林 LOD](../../../docs/design/forest.md) の生成器第 7 版に更新するには、既存の素材にも `cargo sashiko --project examples/echoes-of-the-valley cook --output $run -- --offline --ui-only` を実行します。版が古い場合や必要なファイルが欠けている場合は樹木も再生成します。同じ版のまま樹種の設定や原画を編集した場合は、`--ui-only` を外して再生成してください。同じ処理で取り込み木にも遠景を作り、ワールドの配置から `<revision>.forest` を生成します。通常プレイ中に原型の生成処理は走りません。既存のセーブと配置原本はそのまま使えます。[樹木の選び方](../../../docs/design/open-world-action.md#vegetation)・[実機比較](../../../docs/verification/vegetation.md#vegetation)

[温帯針葉樹林](../../../docs/design/open-world-action.md#sugi-stand)は谷の西側にあります。ワールドレビューで X = −164 m、Z = 124 m 付近から X が小さく Z が大きくなる方向を向くと、手前のシダや若いスギと奥の成木を見比べられます。[撮影用の視点と配置結果](../../../docs/verification/vegetation.md#sugi-stand)に同じ構図の座標を載せています。`cook` は制作原本からワールドを再生成して出力先の起動版を切り替えます。以前のワールドを比較用に残す場合は出力先を分けてください。

[素材表](../sources.json)の URL から初回のみ取得し、SHA-256 が一致した原本を `source` に保存します。地形、草花、砂漠の樹木などには [Poly Haven の CC0 素材](https://polyhaven.com/collections/namaqualand)を使います。加工内容と書体の情報は[クレジット](../CREDITS.txt)を参照してください。再作成時の `--offline` はキャッシュの不足・不一致をエラーにします。既存のデータに UI、シェーダー、演出と[制作原本](review.md#world-review)の変更を反映するには `--ui-only` を指定します。

再起動時は上の `run` だけを実行します。

#### モデルと動作を再生成する場合

通常のプレイ、ヘッドレス検証と ZIP の作成は[変換済みのデータ](../characters/valley.json)を使います。原本から作り直す場合のみ次を実行します。Git LFS から[UAL1 と UAL2 の GLB](../characters/source/quaternius/) を取得します。変換時に両方の GLB と 100STYLE の BVH 7 本 を [SHA-256 一覧](../../../tools/sashiko-asset-cook/python/motion/sources.json)と照合します。

```powershell
git lfs pull --include="examples/echoes-of-the-valley/characters/source/quaternius/UAL*_Standard.glb" --exclude=""
python -m pip install -r tools/sashiko-asset-cook/python/motion/requirements.txt
python -B tools/sashiko-asset-cook/python/motion/cook.py "$run/source" "$run/character" --targets valley --fetch
```

`$run/character` の `valley.json`、その参照先と `valley.png` を `examples/echoes-of-the-valley/characters` に反映して再ビルドします。パレットを変更したときは `cargo sashiko --project examples/echoes-of-the-valley cook --output $run` も再実行します。[動作の作り方](../../../docs/design/animation.md)と[待機・停止の検証](../../../docs/verification/animation.md#valley-ual2)を参照してください。

#### 手元の Erika Archer と比較する場合

[Mixamo](https://www.mixamo.com/) で取得したスキンとテクスチャ入りの Erika Archer の FBX Binary を指定します。上記の Python 環境で、[ローカル変換](../../../tools/sashiko-asset-cook/python/motion/prepare_traveller.py)と起動をまとめて行えます。

```powershell
python -m pip install bpy==4.2.0
$fbx = "$HOME\Downloads\Erika Archer.fbx"  # 実際に取得した名前に変更
cargo sashiko --project examples/echoes-of-the-valley cook --output $run -- --ui-only --mixamo-fbx $fbx
cargo sashiko --project examples/echoes-of-the-valley run --assets "$run/game" -- --local-traveller
```

生成先は `$run/game/traveller` です。再起動時は `--assets "$run/game"` に `--local-traveller` を追加してください。標準の 51 動作と周期やイベントの異なる旧データを使うと起動時にエラーになります。上記の手順で再生成してください。[変換時の体格差の扱い](../../../docs/design/animation.md)も参照してください。

作曲用の録音はゲームの実行に不要です。新しい worktree で音源がポインターのままなら、`git lfs pull --include="examples/echoes-of-the-valley/sound/banks/*.zip" --exclude=""` で取得します。ローカルに取得済みなら `git lfs checkout "examples/echoes-of-the-valley/sound/banks/*.zip"` も使えます。既存のゲームへ反映するには `cargo sashiko --project examples/echoes-of-the-valley cook --output $run -- --offline --ui-only` を実行します。[音楽制作室、楽譜、通し録音](../../../docs/development/production-tools.md#audio-production)・[場面ごとの音の変化](../../../docs/design/open-world-action.md#valley-audio)

### 配布用の ZIP を作る

```powershell
cargo sashiko --project examples/echoes-of-the-valley package --output "$run/release" -- --with-editor
```

出力先で Windows 用 ZIP、クレジット、内容検査の結果を確認します。手元で取り込んだ FBX や `traveller` の生成物は ZIP や Git に含めません。

<a id="valley-weather"></a>

### 谷の一日を再生する

通常の新規プレイは 09:30 に始まり、天候は下の試験の 0.1 倍で進みます。舞台は南緯 35.5°、北は −Z、春分に近い第 80 日です。タイトルは専用の照明と時計を使います。プレイを止めている間や地形の準備待ちには環境も止まります。チェックポイントにシードと各時計の位置を保存します。従来の第1版のセーブは進行状況を保って 09:30 に再開し、次回保存時に第2版に移ります。環境の記録がない既存の操作テープも同じ朝から再生します。起動引数を与えると再開時にも指定が優先されます。操作の記録を再生するときは記録と異なる指定を拒否します。

準備した素材を使い、次の例をそれぞれ単独で実行します。時刻はゲーム内の太陽時です。数値だけを調べる例は素材のない環境でも動きます。

```powershell
cargo sashiko --project $project run --assets "$run/game" -- --weather day
cargo sashiko --project $project run --assets "$run/game" -- --weather-at 14:00 --weather-speed 0
cargo run --locked --release -p echoes-of-the-valley -- --headless --weather-tick 4800 --probe-weather 0 2 194 --weather-map "$taskRun/rain.svg"
```

| 試験開始から | tick（60 Hz） | 太陽時 | 谷の状態 |
|---:|---:|---:|---|
| 0 秒 | 0 | 06:00 | 朝霧 |
| 20 秒 | 1200 | 08:00 | 晴れ |
| 40 秒 | 2400 | 11:00 | 雲が増える |
| 60 秒 | 3600 | 13:00 | 曇り、突風 |
| 80 秒 | 4800 | 14:00 | 降水帯の中心が谷を通過。中心で 15 mm/h |
| 100 秒 | 6000 | 16:00 | 雨上がり |
| 120 秒 | 7200 | 17:30 | 夕暮れ。その後も風と雲の移動は継続 |

- `--weather day` で 120 秒の一日を再生します。`calm`、`steady`（東へ 5 m/s）、`gust`、`clear`、`overcast`、`rain`、`after-rain` では天候のキーを固定します。これらは 09:30 から始まり、太陽は動きます。
- `--weather cycle` で 06:00 から 240 秒で一昼夜を進めます。天候は朝の晴天で固定し、日付と月齢は深夜をまたいで進みます。`--weather-at 23:30 --weather-speed 0` と組み合わせて夜に固定できます。通常プレイは引き続き谷の一日を使います。
- `--weather-at HH:MM` または `--weather-tick N` で開始位置を指定します。`--weather-seed N` で風の位相を決めます（符号なし 32 ビット、既定 42）。天候オプションを一つでも与えると省略時の設定は `day`、等速です。
- `--weather-speed` は太陽と天候の進行倍率です（0～60、0.001 刻みに丸めます）。正の倍率では風と上空の移流を実時間相当で保ち、0 では全ての環境時計を止めます。
- `--headless` に `--probe-weather X Y Z` を付けると、指定位置（m）の風速、雲量、降水強度、視程などを JSON で返します。`--weather-map FILE.svg` は原点を中心に一辺 500 m、Y = 2 m の雲量・降水強度と風を新規ファイルに描きます。[画質検査](../../../docs/guides/visual-qa.md)のフレームにも主人公の位置での値を `state.environment` に残します。

空と植生の動きは[共通の環境](../../../docs/design/environment.md)を使います。雨域は雲量に反映されます。降水強度と地表の湿りを調べられますが、雨粒や水たまりの描画、濡れた材質への切り替えは含みません。

<a id="valley-ddgi"></a>

### 残響の谷の間接照明

通常のプレイでは D3D12 と Vulkan の描画デバイスがハードウェアレイクエリに対応していれば DDGI を使います。非対応の場合や、地形を編集・比較する画面では区画ごとの環境マップを使います。プレイ時は次の指定を一つだけ選んで[負荷と画面を比較](../../../docs/verification/world.md#valley-ddgi)できます。

| 起動引数 | 間接照明 |
|---|---|
| `--no-ddgi` | 従来の環境マップ |
| `--ddgi-approx` | DDGI の広域履歴。粗い面の鏡面反射を照度 / π で近似 |
| `--ddgi` | 同じ広域履歴で[反射方向の放射輝度](../../../docs/design/ddgi.md)も利用。対応 GPU での既定 |

DDGI を明示するとレイクエリ非対応時には起動エラーになります。地形、岩や遺構に加え、生成した木と手で置いた木も光を遮ります。幹と樹冠は木ごとに計 24 枚の三角形にまとめます。地面はプローブを通して、樹冠の隙間からの天空光と、日に照らされた物体からの反射光を受けます。細かい枝葉の透過、風による変形、シダや主人公による間接光の遮蔽は扱いません。鋭い反射には環境マップを使い、粗い反射は DDGI で観測した分だけ置き換えます。

太陽の直射は最大 90,000 lx、晴天時の天空光は最大 13,326 lx です。[昼夜の照明](../../../docs/design/environment.md#sky)に従い、太陽高度、原点の雲量、月から求めた光を影、大気、環境マップと DDGI に渡します。雲ごとの地表への投影は含みません。照度と自動露出の比較には[軽量シーン](../../../docs/guides/examples.md#env-scene)を使います。

`capture` 構成で `--forest-tour --frames 480 --mute` を指定すると、杉林の中を目の高さで移動します。最初の 120 フレームは静止し、その後は 1 フレーム当たり 2 tick で同じ経路をたどります。人物・HUD・演出は表示しません。計時には `--gpu-profile`、パス別の内訳には `--gpu-passes` を追加します。どちらも計測のためフレームごとに GPU の完了を待ちます。通常の描画間隔を測るときはこの2つと撮影の指定を外し、`--no-vsync` で垂直同期を解除します。画質確認は別に実行します。

```powershell
cargo build --release --locked -p echoes-of-the-valley --features qa,capture
$target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
$game = Join-Path $target "release/echoes-of-the-valley.exe"
$out = Join-Path $run "forest"
New-Item -ItemType Directory -Path $out -Force | Out-Null
$forest = @("--assets", "$run/game", "--forest-tour", "--frames", "480", "--mute", "--at", "392")
& $game @forest --user "$out/play" --shot "$out/forest.png"
& $game @forest --user "$out/height" --froxel off --shot "$out/forest-height.png"
foreach ($light in "direct", "indirect", "shaded") {
    & $game @forest --user "$out/$light" --ddgi-view $light --shot "$out/forest-$light.png"
}
```

`--ddgi-view` は森林撮影専用です。直射、プローブからの間接光、合成結果を同じ露出（−10.5 EV）で比較するため、空気散乱と雲、露出の自動調整を含むポスト処理を外します。通常のプレイでは全画質設定で露出（倍率の2を底とする対数）を −15.75～−10 EV の範囲で自動調整し、標準の補正は −0.15 EV とします。`--no-post` では −14.25 EV に固定します。

<a id="temporal-upscaling"></a>

### 「残響の谷」の時間的 AA とアップスケーリング

画質を優先する場合は既定の等倍 TAA から始めます。負荷を下げるには、3D 描画の縦横を指定して低解像度の映像と過去の標本を組み合わせます。ウィンドウ、文字、HUD は出力寸法を保ちます。たとえば 1920×1080 の 50% は 960×540 で、描画する画素数は 1/4 です。形状の処理、履歴の復元や表示処理もあるため、全体の時間は画素数に比例しません。

```powershell
# それぞれ単独で実行。配布版のフォルダーから起動する例
.\echoes-of-the-valley.exe --render-scale 67
.\echoes-of-the-valley.exe --4k --render-scale 50
.\echoes-of-the-valley.exe --render-scale 50 --temporal-quality balanced
.\echoes-of-the-valley.exe --render-scale 50 --supersampled-history
.\echoes-of-the-valley.exe --target-gpu-ms 8 --render-scale 83 --vulkan
```

| 引数 | 動作 |
|---|---|
| `--4k` | 初期出力を 3840×2160 に設定。50% なら 3D は 1920×1080。`--small` と同時には指定できない |
| `--render-scale 50`〜`100` | 各軸の百分率を整数で指定。既定は 100。端数は四捨五入 |
| `--temporal-quality high` | 既定。細い輪郭と、遮蔽物の後ろから現れる面の復元を優先 |
| `--temporal-quality balanced` | 履歴のフィルターを短くし、遮蔽解除用の追加画像を省く |
| `--temporal-quality performance` | 速度の探索範囲を狭め、履歴を双線形で補間 |
| `--supersampled-history` | 履歴の縦横を出力の 2 倍にしてから縮小。移動時の細部を残しやすい。履歴の画素数は 4 倍 |
| `--target-gpu-ms 8` | 例では、提示を除く GPU 描画時間の目標を 8 ms にして自動切替。既定では無効 |
| `--fxaa` | FXAA を単独で使用。縮小描画時は空間拡大。時間的品質や倍密度履歴の明示指定とは併用できない |

自動切替では 50、67、83% のうち指定した上限未満の段階と、上限自体を準備します。例の上限 83% なら 50、67、83% の 3 段階です。上限から開始し、初期の 16 件を除いて 8 件ずつの GPU 計測の中央値で判定します。目標を 4% 超えると 1 段階下げます。上位段階の画素数で見積もっても 6% 以上の余裕が 3 区間続くと 1 段階上げます。変更直後の 8 件は使いません。計測不能な区間では変更しません。CPU 負荷、提示待ち、下限での処理時間によっては目標に届きません。固定倍率より多くの画像を確保します。

`--post-quality low` は通常 FXAA を選びますが、`--temporal-quality` または `--supersampled-history` を指定すると時間的 AA が優先されます。シェーダーを更新したときは実行ファイルを再ビルドし、`cargo sashiko --project examples/echoes-of-the-valley cook --output $run -- --offline --ui-only` で素材に反映します。[設計](../../../docs/design/open-world-action.md#時間的-aa)・[実機の画質と処理時間](../../../docs/verification/world.md#taa-stability)
