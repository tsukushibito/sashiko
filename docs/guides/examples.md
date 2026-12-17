# Examplesの実行と選び方

リポジトリのルートでコマンドを実行します。RustとC/C++のセットアップは
[必要なツール](development.md#必要なツール)、GPUの検証設定は
[製品・開発用の検証設定](development.md#validation-settings)を参照してください。
出力先の `sashiko-xxxxx` は[担当中の課題 ID](development.md#task-outputs)に置き換えます。

`cargo sashiko list` でプロジェクトごとに使える操作を確認できます。[統合 CLI のガイド](projects.md)には素材作成、実行、QA、計測、ゲームのパッケージ化をまとめています。以下では個別の設定と直接起動する方法も紹介します。

<a id="physics-lab"></a>

## Physics Lab で剛体を動かす

Windows ではリポジトリのルートから次のコマンドで起動します。箱と床は起動時に生成し、シェーダーと日本語フォントはリポジトリ内のものを使います。

```powershell
cargo run --locked --release -p physics-lab --features desktop
```

上部のタブをクリックするか、数字キーでシーンを選びます。積み箱とドミノは開始から 1.5 秒後に自動で動き始めます。箱の中心と角をクリックし、回転の違いを比べてみてください。

| 操作 | 動作 |
|---|---|
| `1` 積み箱 | 42 個を 7 段に積み、下から 2 段目の 4 個を前後へ押す |
| `2` ドミノ | 16 枚ずつ 3 列の先頭を 0.3 秒間隔で倒す |
| `3` 一斉落下 | 256 個の箱を中央に向けて回転させながら落とす |
| 左クリック | レイが最初に当たった箱の表面に力積を加える |
| 右ドラッグ、↑ / ↓、Home | 視点を回転、ズーム、初期視点に戻す |
| Space、→、S | 一時停止と再生、停止して 1 tick 進める、1/4 速と等速を切り替える |
| R、Esc | 現在のシーンを初期状態に戻す、終了する |

下部には休止していない動的剛体数、リセット以降に接触が始まった累計回数、経過 tick を表示します。[物理更新](../../examples/physics-lab/src/lab.rs)は CPU で 60 Hz 固定です。描画は標準で D3D12、末尾に `-- --vulkan` を付けると Vulkan になります。

### 同じシーンを再現する

`desktop` を外すとウィンドウを開かず、既定で全 3 シーンを各 480 tick 実行します。`--scene` には `stack`、`domino`、`rain` を指定できます。表示版の `--ticks N` は最初に表示する tick です。`--frames N` を付けると手動操作を止め、指定枚数を 1 tick 刻みで表示して終了します。次の 2 行はともに 180 tick 目の状態ハッシュを出力します。

```powershell
cargo run --locked --release -p physics-lab -- --scene rain --ticks 180
cargo run --locked --release -p physics-lab --features desktop -- --scene rain --frames 181
```

`desktop,memory-profiling` で起動すると最初の 20 枚を除いた計数を終了時に表示します。静止画を残す場合は `--frames` を外し、`--features capture -- --scene domino --ticks 185 --shot <新規PNGのパス>` を指定します。

<a id="echoes-of-the-valley"></a>

## 残響の谷を遊ぶ

Windows 11 x64 の短編三人称アクションです。主人公は [Quaternius Universal Animation Library 2 Standard](https://quaternius.com/packs/universalanimationlibrary2.html) の男性マネキンです。待機、前進の歩行・ジョグ・ダッシュ、跳躍と着地には [UAL1 Standard](https://quaternius.com/packs/universalanimationlibrary.html) を使います。スライド回避と共鳴は UAL2、横移動・後退・発進・停止・旋回は加工した 100STYLE の動作です。ZIP をすべて展開し、`valley` フォルダーの隣の `echoes-of-the-valley.exe` を開いてください。[通常版と配置エディター](../../examples/echoes-of-the-valley/README.txt)はどちらも初回からオフラインで起動できます。

標準は D3D12、1920×1080、[等倍の時間的 AA](#temporal-upscaling)です。初期サイズは `--small`（1280×720）か `--4k`（3840×2160）で変更できます。`--vulkan`、`--fxaa`、`--mute` も指定できます。

タイトルや休息画面の「設定」→「CPU 設定」で、主スレッドの実行方針を切り替えられます。
既定の「OS 自動」で時々引っかかるときは「CPU Sets」（高速なコア群を選択）か「HighQoS」（高速動作を要求）を試してください。
設定はすぐに反映され、`options` に自動保存されます。以前の設定にこの項目がなければ「OS 自動」を使います。
希望した方式を適用できない場合は画面に表示し、OS の設定を保ちます。
[`capture` での自動走行](tooling.md#frame-profiling)では `--tour --frame-thread cpu-sets` のように指定できます。
[各方式の対象と制約](../design/game-engine.md#frame-thread)も参照してください。

左スティックを浅く倒すと歩き、深く倒すとジョグ、押し込むとダッシュになります。WASD はジョグ、Shift 併用でダッシュです。キャンプから花道をたどり、どちらの遺跡からでも調べてみてください。道しるべで次の目的地の方角と距離を確認できます。操作方法はタイトルと休息画面からも見られます。

| 操作 | キーボード・マウス | Xbox 互換パッド（XInput 0 番） |
|---|---|---|
| 選択と設定変更、決定、戻る | 方向キー、Enter、Esc | 十字キー、A、B |
| 移動、走る | WASD、Shift | 左スティック、押し込み |
| 視点、守護者を注視 | マウス、右クリック | 右スティック、押し込み |
| 共鳴、調べる | 左クリック、E | X、Y |
| 跳ぶ、回避 | Space、Ctrl | A、B |
| 道しるべ、休息 | Tab、Esc | LB、Menu |

紋章、封印、帰還などの節目で進行を自動保存します。`%LOCALAPPDATA%\sashiko\echoes-of-the-valley` の下で旅の記録と設定を分けています。「はじめから」を選んで確認すると旅の記録を置き換えます。詰まった場合は休息の「記録地点から」を使えます。[同梱の遊び方](../../examples/echoes-of-the-valley/README.txt)に謎解きのヒントがあります。

### ソースから起動する

Windows の Rust MSVC と Python 3.11 x64を用意し、Git LFS のフォント、標準シェーダー、[樹木の材質原画](../../tools/sashiko-vegetation-studio/materials/)、[ゲーム用の音源](../../examples/echoes-of-the-valley/sound/banks/)を取得しておきます。以下の PowerShell の例では生成物をメインチェックアウトの課題別ディレクトリに置きます。

```powershell
$run = Join-Path (Split-Path (git rev-parse --path-format=absolute --git-common-dir)) "task-runs/sashiko-xxxxx"
git lfs pull --include="tools/sashiko-vegetation-studio/materials/*.png,examples/echoes-of-the-valley/sound/banks/*.zip,crates/sashiko-ui/fonts/NotoSansJP-Regular.otf,crates/sashiko-renderer/standard-shaders/**" --exclude=""
python -m pip install -r examples/echoes-of-the-valley/pipeline/requirements.txt
python -B examples/echoes-of-the-valley/pipeline/prepare.py $run --run
```

素材準備時に [樹形スタジオ](tooling.md#vegetation) の CLI がスギ・ケヤキ・アカマツの共有モデルを生成します。[森林 LOD](../design/forest.md) の生成器第 7 版に更新するには、既存の素材にも `python -B examples/echoes-of-the-valley/pipeline/prepare.py $run --offline --ui-only` を実行します。版が古い場合や必要なファイルが欠けている場合は樹木も再生成します。同じ版のまま樹種の設定や原画を編集した場合は、`--ui-only` を外して再生成してください。同じ処理で取り込み木にも遠景を作り、ワールドの配置から `<revision>.forest` を生成します。通常プレイ中に原型の生成処理は走りません。既存のセーブと配置原本はそのまま使えます。[樹木の選び方](../design/open-world-action.md#vegetation)・[実機比較](../verification/vegetation.md#vegetation)

[温帯針葉樹林](../design/open-world-action.md#sugi-stand)は谷の西側にあります。ワールドレビューで X = −164 m、Z = 124 m 付近から X が小さく Z が大きくなる方向を向くと、手前のシダや若いスギと奥の成木を見比べられます。[撮影用の視点と配置結果](../verification/vegetation.md#sugi-stand)に同じ構図の座標を載せています。`prepare.py` は制作原本からワールドを再生成して出力先の起動版を切り替えます。以前のワールドを比較用に残す場合は出力先を分けてください。

[素材表](../../examples/echoes-of-the-valley/sources.json)の URL から初回のみ取得し、SHA-256 が一致した原本を `source` に保存します。地形、草花、砂漠の樹木などには [Poly Haven の CC0 素材](https://polyhaven.com/collections/namaqualand)を使います。加工内容と書体の情報は[クレジット](../../examples/echoes-of-the-valley/CREDITS.txt)を参照してください。再作成時の `--offline` はキャッシュの不足・不一致をエラーにします。既存のデータに UI、シェーダー、演出と[制作原本](#world-review)の変更を反映するには `--ui-only` を指定します。

準備したゲームは `cargo run --release --locked -p echoes-of-the-valley --features desktop -- --assets "$run/game"` で再起動できます。旧版の `traveller` ディレクトリが残っていても標準モデルを使います。古いデータに`mannequin.rgba` がない場合は `python -B examples/echoes-of-the-valley/pipeline/prepare.py $run --offline --ui-only` で追加します。

#### モデルと動作を再生成する場合

通常のプレイ、ヘッドレス検証と ZIP の作成は[変換済みのデータ](../../examples/characters/valley.json)を使います。原本から作り直す場合のみ次を実行します。Git LFS から[UAL1 と UAL2 の GLB](../../examples/characters/source/quaternius/) を取得します。変換時に両方の GLB と 100STYLE の BVH 7 本 を [SHA-256 一覧](../../tools/sashiko-asset-cook/python/motion/sources.json)と照合します。

```powershell
git lfs pull --include="examples/characters/source/quaternius/UAL*_Standard.glb" --exclude=""
python -m pip install -r tools/sashiko-asset-cook/python/motion/requirements.txt
python -B tools/sashiko-asset-cook/python/motion/cook.py "$run/source" "$run/character" --targets valley --fetch
```

`$run/character` の `valley.json`、その参照先と `valley.png` を `examples/characters` に反映して再ビルドします。パレットを変更したときは `prepare.py` も再実行します。[動作の作り方](../design/animation.md)と[待機・停止の検証](../verification/animation.md#valley-ual2)を参照してください。

#### 手元の Erika Archer と比較する場合

[Mixamo](https://www.mixamo.com/) で取得したスキンとテクスチャ入りの Erika Archer の FBX Binary を指定します。上記の Python 環境で、[ローカル変換](../../tools/sashiko-asset-cook/python/motion/prepare_traveller.py)と起動をまとめて行えます。

```powershell
python -m pip install bpy==4.2.0
$fbx = "$HOME\Downloads\Erika Archer.fbx"  # 実際に取得した名前に変更
python -B examples/echoes-of-the-valley/pipeline/prepare.py $run --ui-only --mixamo-fbx $fbx --run
```

生成先は `$run/game/traveller` です。再起動時は `--assets "$run/game"` に `--local-traveller` を追加してください。標準の 51 動作と周期やイベントの異なる旧データを使うと起動時にエラーになります。上記の手順で再生成してください。[変換時の体格差の扱い](../design/animation.md)も参照してください。

作曲用の録音はゲームの実行に不要です。新しい worktree で音源がポインターのままなら、`git lfs pull --include="examples/echoes-of-the-valley/sound/banks/*.zip" --exclude=""` で取得します。ローカルに取得済みなら `git lfs checkout "examples/echoes-of-the-valley/sound/banks/*.zip"` も使えます。既存のゲームへ反映するには `python -B examples/echoes-of-the-valley/pipeline/prepare.py $run --offline --ui-only` を実行します。[音楽制作室、楽譜、通し録音](tooling.md#audio-production)・[場面ごとの音の変化](../design/open-world-action.md#valley-audio)

### 配布用の ZIP を作る

```powershell
python -B examples/echoes-of-the-valley/pipeline/package.py $run --with-editor
```

このコマンドで素材の準備、release ビルド、依存ライブラリの表示とライセンスの収録、ZIP 内全ファイルの照合を行います。出力は `$run/windows` と `$run/echoes-of-the-valley-win64.zip` です。既存の成果物を保持するため同名の出力がある場合は新しいディレクトリを指定してください。パッケージ作成時の `--offline` には Cargo の依存クレートも必要です。ZIP は標準モデル、動作、パレットを含みます。取得した FBX とローカルの  `traveller` の生成物は個人の作業場所に保管し、ZIP や Git に含めないでください。

<a id="valley-ddgi"></a>

### 残響の谷の間接照明

通常のプレイでは D3D12 と Vulkan の描画デバイスがハードウェアレイクエリに対応していれば DDGI を使います。非対応の場合や、地形を編集・比較する画面では区画ごとの環境マップを使います。プレイ時は次の指定を一つだけ選んで[負荷と画面を比較](../verification/world.md#valley-ddgi)できます。

| 起動引数 | 間接照明 |
|---|---|
| `--no-ddgi` | 従来の環境マップ |
| `--ddgi-approx` | DDGI の広域履歴。粗い面の鏡面反射を照度 / π で近似 |
| `--ddgi` | 同じ広域履歴で[反射方向の放射輝度](../design/ddgi.md)も利用。対応 GPU での既定 |

DDGI を明示するとレイクエリ非対応時には起動エラーになります。地形、岩や遺構に加え、生成した木と手で置いた木も光を遮ります。幹と樹冠は木ごとに計 24 枚の三角形にまとめます。地面はプローブを通して、樹冠の隙間からの天空光と、日に照らされた物体からの反射光を受けます。細かい枝葉の透過、風による変形、シダや主人公による間接光の遮蔽は扱いません。鋭い反射には環境マップを使い、粗い反射は DDGI で観測した分だけ置き換えます。

太陽光は光線に垂直な面で 90,000 lx です。プレイ中の太陽高度は約 40.17° なので、開けた水平面の直射は約 58,052 lx です。天空光の水平面照度には、太陽高度が近い[環境省の晴天設定（表4-3、夏至8時）](https://www.env.go.jp/policy/etv/pdf/list/h26/110-1402b.pdf#page=14)の 13,326 lx を使います。両者の合計約 71,378 lx は遮蔽と反射を計算する前の基準です。空の色は同梱の `sky-light.hdr16` の天頂方向の照度から取り、DDGI では上半球の一様な放射輝度に換算します。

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

`--post-quality low` は通常 FXAA を選びますが、`--temporal-quality` または `--supersampled-history` を指定すると時間的 AA が優先されます。別の版から更新するときは、実行ファイルと一緒に `prepare.py` でシェーダーも更新してください。[設計](../design/open-world-action.md#時間的-aa)・[実機の画質と処理時間](../verification/world.md#taa-stability)

<a id="world-drawing"></a>

### 「残響の谷」で植生の描画と区画転送を比べる

以前の素材ディレクトリを使う場合も `prepare.py` を実行して、第 6 版の樹木原型、第 3 版の草花原型、標準・比較用シェーダーとワールドを一緒に更新します。素材の原本があれば `--offline` を使えます。

標準では[草花 5 種](tooling.md#ground-cover)と[樹木](../design/open-world-action.md#vegetation)に共通の PBR 描画を使います。`--world` の比較モードでは各区画で先頭の最大 51 か所のイネ科だけを[比較用の草](../../examples/echoes-of-the-valley/src/desktop/scene/grove.rs)に置き換え、同じ位置での二重描画を防ぎます。形と密度も変わります。`hiz` はこの比較用の草だけに効きます。

| 引数 | イネ科の描画 |
|---|---|
| `--world off`（標準） | すべての草花に生成した株と群落を使います。 |
| `--world gpu` | GPU で表示範囲、LOD、密度を判定し、材質と LOD ごとにまとめて間接描画します。 |
| `--world cpu` | 同じ草と描画方式で表示判定を CPU に移します。 |
| `--world hiz` | GPU 判定に現在の深度による遮蔽を追加します。 |

```powershell
$run = Join-Path (Split-Path (git rev-parse --path-format=absolute --git-common-dir)) "task-runs/sashiko-xxxxx"
python -B examples/echoes-of-the-valley/pipeline/prepare.py $run
cargo build --release --locked -p echoes-of-the-valley --features capture,editor
foreach ($mode in "cpu","gpu","hiz","off") {
    ./target/release/echoes-of-the-valley.exe --assets "$run/game" --user "$run/player" --mute --tour --stride 2 --frames 360 --gpu-profile --world $mode
}
```

Vulkan では起動引数に `--vulkan` を加えます。配布構成（`--features desktop`）で高速移動を比べるには `--tour --stride 16 --mute`、等速には `--tour --stride 1 --mute` を使います。提示枠の既定値は Vulkan で 1、D3D12 で 2 です。同じ API と解像度で `--present-frames 1` と `--present-frames 2` を切り替え、提示間隔の p95、p99、25 ms を超えた回数を比べてください。描画・転送用の Graph は常に 2 枠です。[実機での比較](../verification/world.md#valley-pacing)

Windows の配布構成はコンソールを開きません。上の手順で準備した素材を使い、次のように標準出力を受け取ると、各走行が終わるたびに結果を読めます。

```powershell
cargo build --release --locked -p echoes-of-the-valley --features desktop
foreach ($slots in 2,1) {
    Write-Output "Vulkan --present-frames $slots"
    python -B -c "import subprocess, sys; print(subprocess.check_output(sys.argv[1:]).decode())" ./target/release/echoes-of-the-valley.exe --assets "$run/game" --user "$run/player" --vulkan --tour --stride 16 --mute --present-frames $slots
}
```

アプリは、前の提示要求が受理されてから次の要求が受理されるまでの時間を測ります。`--gpu-profile` は提示ごとに GPU を待つため、通常の提示間隔の測定では外します。`capture` では最初の 120 フレームを除いた最長フレームについて、ゲーム更新、シーン・音、描画・提示の時間を表示します。メモリを調べる場合は `memory-profiling` を追加し、`--memory-start 480 --frames 720` のように読み込み後の区間を指定します。

`capture` 付きのビルドでは次の比較用引数を組み合わせられます。同じワールドとリプレイで引数を一つずつ変えます。[森林密度と GPU 時間の比較](../verification/vegetation.md#forest-density)

| 引数 | 変わる処理 |
| --- | --- |
| `--no-depth-prepass` | 標準の不透明面とアルファマスク面の深度を色と一緒に書き込みます。深度テストは継続します。 |
| `--no-z-sort` | 不透明面の距離帯ごとの並べ替えを省きます。半透明の順序は変わりません。 |
| `--no-instance-batching` | 可視判定後に隣り合う同形状・同材質のモデルをまとめる処理を省きます。 |

<a id="camera-post"></a>

<a id="gpu-passes"></a>

#### RenderGraph のパス別 GPU 時間を測る

上の `--gpu-profile` を `--gpu-passes` に替えます。通常の `capture` ビルドでは `--frames` も指定します。
終了後の標準出力に従来の `gpu_ns` 行と、各フレームの `gpu_detail` に続く JSON が出ます。
`passes_ns` は実行順の `[名前, ns]` の配列です。同名パスは複数回現れます。
`tail_ns` は最後のパス以降、`present_ns` は別途提出した全画面描画の GPU 時間です。
`prepare_ns`、`record_ns`、`submit_ns`、`retire_ns` は Runtime の CPU 時間です。
詳細計測では各フレームにつき最大 128 パス、名前は合計 4,096 バイト分を開始時に確保します。

`review` ビルドでは `--review-session` と組み合わせて、画像を読み戻さずに
[スギ林のカメラ経路](../verification/scenes/valley-sugi-poses.json)を再生できます。
PowerShell 7 でリポジトリのルートから実行します。`$run/game` は生成済みのゲーム資産を指します。
計測では `output` に書き込まないため、同じ経路ファイルをそのまま再利用できます。
静止画を保存するときは `output` に未作成のフォルダーを指定し、撮影ごとに名前を変えます。

```powershell
cargo build --release --locked -p echoes-of-the-valley --features review --bin echoes-of-the-valley
$poses = Get-Content -Raw docs/verification/scenes/valley-sugi-poses.json | ConvertFrom-Json
$shots = foreach ($p in $poses) {
    $view = @{eye=$p[0..2]; yaw=$p[3]; pitch=$p[4]; tick=$p[5]; fov_y=58; extent=@(1920,1080); terrain_only=$false}
    @{viewpoint=$view; after=$false}
}
@{base="$run/game/world"; output="$run/replay"; viewpoint=$shots[0].viewpoint; shots=$shots} |
    ConvertTo-Json -Depth 8 -Compress | Set-Content "$run/route.json" -Encoding utf8NoBOM
./target/release/echoes-of-the-valley.exe --assets "$run/game" --review-session "$run/route.json" --gpu-passes
```

標準は D3D12 です。Vulkan は `--vulkan` を追加します。変更案のないレビューで
`shots` に 1 件以上の視点を渡し、先頭で読み込みが安定してから 16 回更新した後、
1 視点につき 1 フレームを計測します。全体のみを測る場合は `--gpu-profile` に替えます。
どちらも提示ごとに完了を待つため、通常の FPS 測定とは分けます。
[両 API での測定値と読み方](../verification/vegetation.md#sugi-gpu)

[草花の比較](../verification/vegetation.md#ground-cover)では、上の `$poses` を次に置き換え、`$shots` 以降を実行します。`$path` は林床が `floor`、草原が `meadow` です。比較ごとに `output` を分けてください。

```powershell
$path = "floor"
$poses = foreach ($i in 0..239) {
    $t = $i / 239.0
    if ($path -eq "floor") {
        $x = -164.2 - 3*$t
        $z = 124 + 6*$t
        $yaw = -2.55 + 1.3*$t
        $pitch = -0.41 + 0.13*[math]::Sin(5*$t)
        $height = 1.27 - 0.45*$t
    } else {
        $x = -35 - 8*$t
        $z = 110 + 2*$t
        $yaw = 2.4 + $t
        $pitch = -0.29 - 0.19*[math]::Sin(4*$t)
        $height = 1.28 - 0.8*$t
    }
    $y = 3.6*[math]::Sin(0.041*$x)*[math]::Cos(0.035*$z) + 0.75*[math]::Cos(0.09*$x+0.04*$z) + $height
    $coords = @($x,$y,$z,$yaw,$pitch) | ForEach-Object { [math]::Round([double]$_,5) }
    ,($coords + (240 + [int][math]::Floor(600*$t)))
}
```

提示の滑らかさは `--gpu-passes` を `--review-timing` に替えて測ります。
2 視点以上が必要です。各フレームの完了待ちを省き、最初の提示から最後の提示までの間隔を集計します。
`--no-vsync` を併用すると垂直同期を解除するよう要求します。
ディスプレイやウィンドウシステムによる上限が残る場合があります。
ビルドの feature に `memory-profiling` を加えると同区間の確保・解放も出力します。

<a id="valley-froxel"></a>

#### 体積霧と木漏れ日を比較する

Windows 版の「残響の谷」は通常プレイと `--forest-tour` で `--froxel balanced` を使います。樹冠や地形がつくる影を霧の中の直射光にも反映し、[DDGI](#valley-ddgi) が有効なら霧への間接光もプローブから求めます。非対応機や `--no-ddgi` では環境マップを使います。対応する描画方式は Vulkan・D3D12 の標準 Forward、Forward+、Deferred です。

`--froxel off` で従来の高さに応じた大気と雲に戻ります。表面の DDGI には影響しません。[林内の撮影例](#valley-ddgi)の `forest.png` と `forest-height.png` で[木陰の霧の違い](../verification/world.md#valley-fog)を確認できます。レビュー用の `--review-session` と広域の森林負荷試験（`--world forest`、`--world forest-faults`）では、体積霧を明示的に指定したときだけ有効にします。表面光を切り分ける `--ddgi-view` では大気と雲も外します。

| 起動オプション | 1920×1080 の格子 | 用途 |
|---|---|---|
| `--froxel performance` | 120×68×32 | 追加負荷とメモリを抑える |
| `--froxel balanced` | 160×90×48 | 通常プレイの既定 |
| `--froxel high` | 240×135×64 | 細い筋や輪郭の比較 |

```powershell
./target/release/echoes-of-the-valley.exe --assets "$run/game" --froxel balanced
foreach ($quality in 'off', 'performance', 'balanced', 'high') {
    ./target/release/echoes-of-the-valley.exe --assets "$run/game" --review-session "$run/route.json" --froxel $quality --vulkan --gpu-passes
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
```

- ワールドレビューの GUI では `valley-review gui` にも `--froxel balanced` など、上表の品質または `off` を指定できます。静止画の撮影では、霧の履歴を使うときに地形の安定後 16 フレーム待ちます。
- ゲームと `--review-session` では、品質に `--froxel-no-history` を加えると格子内の標本位置が固定されます。画面全体の時間的 AA の選択とは独立です。
- `--vsm` と併用した場合、霧による追加の粗いページは既定で最大 120 枚です。`--froxel-pages 0` は表面が要求したページだけを共有します。指定範囲は 0～961 枚です。CSM ではページを使いません。

スギ林の同じ場所で樹冠を通る光の筋を比べるには、次の例で 2 枚の静止画を撮影します。
画像は `$pair/off/0000/color.png` と `$pair/balanced/0000/color.png` です。
計測用のオプションを外すと、色と同じ視点の選択用データも保存されます。

```powershell
$pair = New-Item -ItemType Directory -Path (Join-Path $run ("canopy-" + (New-Guid)))
$view = @{eye=@(-192,4.912526109248857,112); yaw=0.914; pitch=0.48; tick=240; fov_y=58; extent=@(1920,1080); terrain_only=$false}
foreach ($quality in 'off', 'balanced') {
    $path = Join-Path $pair.FullName "$quality.json"
    @{base="$run/game/world"; output=(Join-Path $pair.FullName $quality); viewpoint=$view; shots=@(@{viewpoint=$view; after=$false})} |
        ConvertTo-Json -Depth 8 -Compress | Set-Content $path -Encoding utf8NoBOM
    ./target/release/echoes-of-the-valley.exe --assets "$run/game" --review-session $path --froxel $quality --vulkan
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
```

[標準 Renderer への組み込み](tooling.md#froxel)・[格子と照明の設計](../design/open-world-action.md#froxel)・[GPU 時間と画質の比較](../verification/vegetation.md#froxel)

#### 同じ経路で太陽の影を切り替える

通常プレイとレビューでは、生成木の幹・枝・葉を最大 512 三角形の不透明な影用メッシュにまとめます。
スキャン木は元の影を使います。次の比較設定は表示用の木を変えません。

| オプション | 影に使う形状と描画順 |
| --- | --- |
| `--tree-shadow proxy`（既定） | 全距離で影用メッシュを使います。 |
| `--tree-shadow hybrid` | LOD 0 が影を担当する近景だけ元の幹・枝と葉のマスクを使います。 |
| `--tree-shadow original` | 各距離で表示用メッシュを使い、葉を α テストします。 |
| `--shadow-sort` | 光源に近い順に 24 m の帯に分けて描きます。既定は無効です。 |

通常プレイと `--review-session` では、標準の 4 段カスケード（CSM）を `--vsm` で仮想シャドウマップ（VSM）に切り替えられます。
上の手順で作った経路の出力先だけを変更し、同じ視点で比較します。

```powershell
$route = Get-Content -Raw "$run/route.json" | ConvertFrom-Json
$route.output = "$run/replay-vsm"
$route | ConvertTo-Json -Depth 8 -Compress | Set-Content "$run/vsm.json" -Encoding utf8NoBOM
./target/release/echoes-of-the-valley.exe --assets "$run/game" --review-session "$run/vsm.json" --gpu-passes --vsm
```

- VSM で樹木と地形をページ単位で絞り込むには、`--vsm-meshlets cull --vsm-meshlet-target both` を追加します。Vulkan では `multiDrawIndirect` が必要です。追加指定のない VSM はメッシュ単位で判定します。
- `--vsm-meshlets` は `split`（分割のみ）、`sort`（分割内の光源順）、`cull`（ページ除外）、`both`（順序と除外の併用）を選べます。`--vsm-meshlet-target` の対象は `trees`（既定）、`terrain`、`both` です。
- 影の細かさを調整する場合は `--vsm-lod-bias 1` などを追加します。範囲は整数 −7～7、既定は 0 です。正の値では近い位置から粗いページを選択します。
- 画質を確認するときは `--gpu-passes` を外し、`shots` を必要な視点だけに絞ります。通常のレビュー撮影では視点ごとに表示の安定を待つので、動画の移動中とキャッシュの状態が異なります。
- この切り替えはゲーム実行ファイルのレビュー用です。通常プレイとスタジオの標準設定は CSM です。
  [スギ林での比較と計測区間](../verification/vegetation.md#sugi-vsm)

### 同じ場面でカメラの効果を比較する

[設定ファイル](../../examples/echoes-of-the-valley/postprocess.json)は起動時にゲームのデータフォルダーから読みます。ソースから起動した場合は `$run/game/postprocess.json`、配布版は `valley/postprocess.json` を編集します。F6 で数値を再読込し、F7 で効果を切り替えます。読み込みエラーや起動時に予約していない処理の追加では元の設定を維持します。新しい処理を使うときは再起動します。

| 起動引数 | 「残響の谷」の設定 |
|---|---|
| `--post-quality low` | FXAA、1 段のブルーム、色調、自動露出 |
| `--post-quality balanced`（既定） | 時間的 AA、3 段のブルーム、色調、自動露出、GTAO、シャープニング。タイトルと遺物の発見時にだけ被写界深度を使う |
| `--post-quality high` | 標準に加え、5 段のブルーム、遮蔽の標本数増加、画面空間反射と弱い物体ブラー |
| `--no-post` | 追加パスと補助面を準備せず固定露出。大気、通常の AA と表示変換は維持 |

F7 は固定露出に戻して比較できます。準備済みの描画先は保持するため、負荷比較には起動引数を使います。`--fxaa` は時間的 AA を空間フィルターに切り替えます。速度が必要な場合は FXAA と物体ブラーも併用できます。ゲーム中にカメラが揺れて見づらくなるのを避け、`camera_blur` は全設定で 0 にしています。`sun_flare`、`grain`、`chromatic_pixels`、`vignette` も初期値は 0 です。たとえば夕景だけ少し周辺を暗くしたい場合は、使用中の設定に `"vignette": 0.16` を追加して起動します。画面上のメニュー、字幕や HUD は後から描くため影響を受けません。

`renderer-scenes` の `post` は外部素材のいらない比較用チャートです。明るい点、移動する縞と平面を奇数寸法で入力し、`--sky` で太陽の遮蔽を外します。`--off` で未処理、Windows で `--d3d12` を付けると D3D12 です。PNG は確認用に輝度を圧縮します。実機テストは変換前の半精度画素を検査します。

```powershell
cargo run --release --locked -p renderer-scenes --no-default-features --features post-scene,d3d12 --bin post -- --sky --shot "$run/post.png"
cargo test --release --locked -p renderer-scenes --no-default-features --features post-scene,d3d12,development-validation --bin post -- --ignored --test-threads=1
cargo test --release --locked -p sashiko-renderer --features vulkan,d3d12,development-validation --test camera_exposure -- --ignored --test-threads=1
```

[ゲームへの組み込み](../design/game-engine.md#camera-post)・[実機検証と処理時間](../verification/renderer.md#camera-post)

### 谷の地形を変えて木や岩を配置する

`--with-editor` を付けた ZIP には `valley-editor.exe` が入ります。展開後に開くと、旅人の東に編集用のカメラが移動します。通常版の実行ファイルには編集機能と区画のデバッグ画面を含めていません。ソースからは次のコマンドで起動できます。

```powershell
cargo run --locked --release -p echoes-of-the-valley --features editor -- --assets "$run/game" --editor
```

| やりたいこと | 操作 |
|---|---|
| カーソルを移動する | WASD または方向キー。Shift で 5 m 刻み |
| 地形造形と配置を切り替える | T |
| 地面を盛る、掘る、平らにする、なだらかにする | 地形造形で C。Q で強さ 0.5〜2 m、R で半径 4〜16 m |
| 水色の円の内側にブラシをかける、元の地形に近づける | Space または Enter、X で復元。1 回ずつ重ねられます |
| 木・岩・低木・シダを選び向きと大きさを調整する | C で種類、Q で 45 度回転、R で倍率 1〜4 |
| 配置する、近くの追加物を消す | Space または Enter、X で 3 m 以内の追加物を一つ削除 |
| 取り消す、やり直す | Z、Y |
| 地形と配置を保存する、再読込する | P、L。終了前に P で保存してください |
| 編集とプレイを切り替える | M。編集中は物語が止まります |
| 区画の状態を見る | V。色の付いたマスが衝突用の地形、水色の下線が詳細な地表などの転送が終わった区画、橙が旅人、白がカーソルと追加物です |

試すときは起動直後に T を押し、Space を何度か押して丘を作ります。Z で直前の状態に戻せます。地形の格子は 2 m 間隔で、最大 8,192 点、元の標高から上下 12 m まで編集できます。遺跡や昇降台の周辺などではブラシの一部または全部が効きません。転送が終わるまでは簡略化した地面が見えます。

木や岩などを追加できるのは 32 個までです。街道や遺跡では木や岩を置けない場所があります。地形と配置の保存先はユーザーディレクトリの `layout/data.json` です。通常版を `echoes-of-the-valley.exe --layout` で起動すると、保存した地形と配置で遊べます。編集した谷の進行は `playtest` に保存し、通常の `journey` と分けています。`--user` を使うときは両方に同じパスを渡してください。

<a id="world-review"></a>

### ワールドレビューで Codex に修正を依頼する

**人が撮影して指示を残し、Codex が案を作り、人が採用分を確認して確定します。** 「残響の谷」では[地形の造成・道・川](#terrain-routes)、手置き、生成した木・岩・低木の個体、草花の密度、バイオームや散布の規則を変更できます。

#### Windows で開く

[ソースから起動する](#ソースから起動する)と同じ環境で、作業するチェックアウトごとに出力先を分けます。初回と、バイオーム導入前の素材から更新するときは、Python で地表のアトラスと仮想ページを含めて準備します。この版の素材が準備済みなら [インストール](../../examples/echoes-of-the-valley/pipeline/install-review.ps1) から実行してください。

```powershell
$run = Join-Path (Split-Path (git rev-parse --path-format=absolute --git-common-dir)) "task-runs/sashiko-xxxxx"
python -m pip install -r examples/echoes-of-the-valley/pipeline/requirements.txt
python -B examples/echoes-of-the-valley/pipeline/prepare.py $run
& ./examples/echoes-of-the-valley/pipeline/install-review.ps1 $run
& "$run/World-Review.cmd"
```

次回からは `World-Review.cmd` をダブルクリックします。標準は Direct3D 12 です。Vulkan は `& "$run/World-Review.cmd" --backend vulkan` で選べます。インストール時に Rust の実行ファイルとシェーダーを更新します。制作原本の場所はビルドしたチェックアウトに結び付きます。作業場所を変えた場合はその場所で再ビルドしてください。

画面上部の案件名から既存の案件を開くか新規作成します。保存先は `$run/reviews-v2/<ID>/review.json` です。旧形式の `reviews` はそのまま残り、新しい案件には引き継ぎません。特定の案件は `--review <review.json のパス>`、別の保存先は `--inbox <フォルダー>` で指定します。画面全体を一度だけ PNG で保存するには `--capture-ui <出力ファイル>` を使います。

| 作業 | 操作 |
|---|---|
| 外観を整える | 「外観」でグラファイト・ライト・インディゴと、角丸・直角の枠線付きスタイルを選べます。左右の境界をドラッグして幅を変え、左の保存視点や右の指示一覧は折りたためます。右の入力欄はどの表示でも使えます。設定は次回も有効です。 |
| 位置を決める | 中央の「3D」で右ドラッグで見回し、WASD で移動、Q/E で下降・上昇、Shift で加速します。ホイールで画角を調整し、Home で基準視点に戻ります。T で地形だけの表示と景観込みの表示を切り替えます。 |
| 分布を見る | 「俯瞰」で全域を開き、レイヤーからバイオーム、境界の混合度、地表材質、生成密度、上書き、各環境値、保護区域、道と川、水深を選びます。点は生成物と手置きです。地図上に印を付けて「地点を 3D で」を押すと、その場所の地表を見渡せます。3D のレイヤーも同じ一覧で切り替えます。 |
| 視点を残す | 基準の 3D で「ピン」「経路」「ブラシ」を選び、左クリックまたはドラッグするとその視点を撮影し、最初の印を静止画に残します。Space で先に撮影することもできます。左のサムネイルから保存視点を呼び出せます。 |
| 指示を付ける | 静止画はホイールで拡大・縮小、中ドラッグで移動します。太さの変更、消しゴム、Ctrl+Z／Ctrl+Y で印を調整します。右の対象と輪郭を確認し、日本語の指示を入力して Ctrl+Enter で保存します。別々に採否を決めたい指示は「＋ 新規」で分けます。 |
| 対象を補正する | 「自動」で要確認になったら、木の奥の斜面には「地形」、手置きの物には「手置き」、木や岩の個体には「生成物」で ID を指定します。草と花は「地形」で範囲を指定します。遠景や空などには「画像」を使います。 |
| 依頼する | 入力中の文章と印は手元の下書きに自動保存されます。指示ボックスに保存した後で「Codex 用にコピー」を押し、同じチェックアウトを参照できる Codex のチャットに貼り付けます。画像とデータはローカルに残ります。 |
| 比較する | 外部から届いた案は自動で反映されます。「比較」で変更前・左右比較・変更後・差分を選びます。境界をドラッグして見比べ、「注釈」で印を表示・非表示にできます。「3D で比較」ではカメラを保ったまま Tab で前後を切り替え、Esc で戻ります。 |
| 採否を決める | 「詳細」で本文や修正案を確認し、採用・保留・却下・再修正を選びます。Ctrl または Shift を押しながらクリックすると複数選択できます。再修正は理由を添えて依頼します。提案付きの指示を書き換えると、確認後にその提案と採否が取り消されます。 |
| 制作原本を更新する | 「採用 1 件を確認」など、採用件数のボタンでプレビューを作ります。「採用＋保留」と「採用分のみ」を見比べ、「採用分のみ」の表示で「一括確定」を選びます。指示と変更ファイルを確認して「一括確定する」を押します。起動中のゲームはそのままです。次回は同じ `--assets` を指定して通常版を起動します。 |

<a id="review-proposals"></a>
#### 別セッションから修正案を作る

コピー時点から指示が変わることがあります。`show` で最新版を読み、`waiting` と `rework` の指示に
対応する画像・注釈・対象・再修正理由を確認します。指示ごとに `propose` で案を作り、`compare` で
影響を比べます。他の案は残し、採否と一括確定は依頼者の明示を待ちます。

- [道や川](#terrain-routes)は `paths` の順序を守り、`survey` と `profile` で地形と保護範囲を調べてから
  `put_route` を提案します。`check` と断面で勾配・水深・土量を確認します。
- [バイオーム・散布・個体](#biome-proposals)は `base_source` の定義を使います。
  生成した個体は安定 ID、草花や環境値の範囲は `grid_spans` で指定します。

[谷の CLI](../../examples/echoes-of-the-valley/src/review.rs) と画面は一つの指示ボックスを共有します。以下は PowerShell 7 での例です。自分のレビューを指定し、`show` の `directory` を起点に `frames` の元画像と、`instructions` の注釈画像・本文・対象を照合します。数値は例です。区画境界の丘を下げる I001 に対し、書き込み前に読み取った版を渡します。

```powershell
$review = Read-Host "コピーした依頼文の review.json のパス"
$tool = "$run/valley-review.exe"
$r = & $tool show $review | ConvertFrom-Json
$r.instructions.I001
'[{"op":"sculpt","stroke":{"center":[50,190],"radius":11,"strength":2,"brush":"lower"}}]' |
    & $tool propose $review --revision $r.revision --id I001 --ops - --summary "境界の丘を最大2 m下げる"
$r = & $tool show $review | ConvertFrom-Json
& $tool compare $review --revision $r.revision
```

`--ops` は UTF-8 の JSON 配列のファイル、または標準入力を示す `-` です。谷では水平面を X/Z、標高を Y として距離を m で扱います。

| 操作 | JSON 配列に入れる要素の例 |
|---|---|
| 地形 | `{"op":"sculpt","stroke":{"center":[50,190],"radius":11,"strength":2,"brush":"lower"}}`。ブラシは `raise`、`lower`、`flatten`、`smooth`、`restore` です。 |
| 追加 | `{"op":"add","item":{"id":"rock-01","kind":"boulder","x":46,"z":190,"scale":3,"turn":1}}`。種類は `tree`、`fir`、`boulder`、`bush`、倍率は 1〜4、向きは 45 度刻みで 0〜7 です。 |
| 移動 | `{"op":"move","id":"rock-01","x":56,"z":189}`。必要なら `scale` と `turn` を加えます。区画を越えても ID は同じです。 |
| 削除 | `{"op":"remove","id":"rock-01"}` |

<a id="terrain-routes"></a>

#### 指示線から道や川を作る

**人は経路を描き、仕上がりを伝えます。** 例えば「キャンプの東に二人で並べる砂の道を通す」「道から見える場所に浅い小川を作る」を別の指示として残します。俯瞰または静止画で「地形」「経路」を選び、川は上流から下流に描きます。始点を緑、終点を黄色の矢印で示します。太さ、路肩、水深、残す木など、判断に必要な条件は本文に書きます。

**Codex は基準版を調べ、指示ごとに提案します。** `show` の `instructions.I001.target.paths` は、地形に戻せた点を筆順に並べた `[[X,Y,Z],…]` の列を、途切れた部分ごとに分けたものです。空や消した部分を越えてつながず、俯瞰で位置を照合します。範囲指定には `grid_spans` を使います。`routes` は基準の制御点、`candidate.routes` と `preview.routes` は各案の制御点です。既存の経路は同じ ID で編集します。

以下は谷を複製し、道の指示 I001 と小川の指示 I002 を保存した例です。数値はこの例の地形に合わせてあります。実際の案件では、対象の位置、既存の経路、材質名と保護区域を先に確認してください。

```powershell
$r = & $tool show $review | ConvertFrom-Json
$r.instructions.I001.target.paths
'{"points":[[24,190],[50,190],[82,190]],"area":{"shape":"circle","center":[49,152],"radius":8}}' |
    & $tool survey $review --revision $r.revision --query -
'{"line":[[20,158],[49,152],[80,158]],"spacing":1}' |
    & $tool profile $review --revision $r.revision --query -

@'
[{"op":"put_route","route":{"id":"east-path","curve":"smooth","material":"sand","shoulder":4,
  "section":{"kind":"road","max_grade":0.15},
  "points":[{"xz":[24,190],"y":3,"width":6},{"xz":[50,190],"y":2.5,"width":7},{"xz":[82,190],"y":0.5,"width":5}]}}]
'@ | & $tool propose $review --revision $r.revision --id I001 --ops - --summary "緩やかに下る砂の道"
$r = & $tool show $review | ConvertFrom-Json
@'
[{"op":"put_route","route":{"id":"brook","material":"rock","shoulder":5,
  "section":{"kind":"river","depth":1.2,"speed":0.9},
  "points":[{"xz":[20,158],"y":1,"width":6},{"xz":[49,152],"y":0.3,"width":8},{"xz":[80,158],"y":-1.5,"width":6}]}}]
'@ | & $tool propose $review --revision $r.revision --id I002 --ops - --summary "道の北に浅い小川"
$r = & $tool show $review | ConvertFrom-Json
& $tool check $review --revision $r.revision --scope candidate
'{"route":"brook","across_at":29,"half_width":9,"spacing":0.25}' |
    & $tool profile $review --revision $r.revision --scope candidate --query -
& $tool compare $review --revision $r.revision
```

| 調べること | 読み方 |
|---|---|
| `survey` | `points` と `area` の片方または両方で 1〜8,192 点を照会します。標高、法線、傾斜角、曲率、最寄りの格子点の保護状態、地表材質、手置き、固定個体、規則別の生成数を返します。経路上では `route` と `projection`、水中では `water` に水位、水深と X/Z の流速ベクトルが入ります。 |
| `profile` | 任意の折れ線 `line` または `route` の ID を指定します。経路の始点からの水平距離 `across_at` を付けると横断、外すと縦断です。`half_width` は横断の片側の長さ、`spacing` は測点の間隔です。基準と指定版を同じ位置で比較します。末端も含めるので、18 m を 0.1 m 間隔で測ると 181 点になります。 |
| `check` | `samples` と `capacity` は地形の使用点数と上限です。`earthworks` は影響区画、格子点の高低差から概算した切土・盛土量、各経路の延長、最小幅、最大勾配、隣り合う測点の最大高低差、川の最小中心水深と警告を返します。歩きやすさはゲームでも確認してください。 |

3 コマンドとも `--scope` は `base`（既定）、`candidate`（採用＋保留）、`preview`（採用分のみ）です。読み取りでも `show` で得た最新の `--revision` を指定します。`propose` が失敗した場合は、出力の ID、位置や理由を確認し、同じ指示の操作列を直します。採否や一括確定は依頼者が決めます。

制御点の `width` は全幅、`shoulder` は片側のすり付け幅です。どちらも谷では 2 m 以上です。`curve` は `smooth`（既定）または `linear` です。道の `y` は路面標高、`max_grade` は上り下りの勾配の絶対値で、0.15 は 15 ％です。川の `y` は水位で、下流へ上げられません。`depth` は中心の目標水深、`speed` は流速の大きさ（m/s）です。変更時は `put_route` に全制御点を渡します。削除は `{"op":"remove_route","id":"brook"}` です。道と川の交差、橋、合流は扱いません。

| その他の造成 | 操作例 |
|---|---|
| 平らな面、または一定勾配にする | `{"op":"grade","area":{"shape":"circle","center":[50,128],"radius":7},"target":{"shape":"plane","origin":[50,128],"y":2,"slope":[0.03,0]},"feather":5}`。`slope` は X/Z 方向に 1 m 進んだときの標高差です。省略すると水平になります。`feather` は選択範囲の内側で周囲となじませる幅です。 |
| 凹凸をならす | `{"op":"grade","area":{"shape":"samples","grid_spans":[[64,24,26]]},"target":{"shape":"smooth","strength":0.5}}`。強さは 0〜1 です。 |
| 地表を塗る | `{"op":"set_material","area":{"shape":"circle","center":[50,128],"radius":7},"material":"sand","strength":0.9}`。範囲の上書きを戻すには `clear_override` の `target` に `layer` が `material` の範囲を指定します。 |

**人は「断面」と「比較」で採否を決めます。** 左右の矢印で道、川、指示線を切り替えます。縦断のほか、道・川の延長の 25・50・75 ％地点で横断を確認できます。黄は変更前、緑は変更後、青は水位です。「保護区域」「道と川」「水深 (m)」「標高 (m)」「傾斜 (°)」の分布を確かめ、通常の地表に戻して水面と岸のつながりを見ます。削除案は元の中心線で比較できます。[計算の範囲と制約](../design/open-world-action.md#terrain-routes)

#### ゲーム独自のバイオームを作る

谷の例では [カタログ](../../examples/echoes-of-the-valley/world/biomes/catalog.json) に素材と散布規則、同じフォルダーの各 JSON にバイオームを定義します。既存の材質と規則を使う場合は JSON を 1 ファイル追加できます。例えば `world/biomes/wet_forest.json` を次の内容にすると、[針葉樹林](../../examples/echoes-of-the-valley/world/biomes/forest.json) の気温条件、地表や草花を引き継いだ「湿潤林」ができます。

```json
{
  "name": "湿潤林", "parent": "forest", "priority": 6, "color": [35, 94, 99],
  "conditions": {"moisture": {"min": 0.85, "max": 2.0, "falloff": 0.05}},
  "scatter": {"fir": 0},
  "properties": {"mist": 0.9, "echo": 0.65}
}
```

湿度が 0.85 以上の場所を中心に、針葉樹林より優先して割り当てます。モミの密度は 0 で、境界では隣のバイオームの密度が混ざります。谷は `mist` を霧に使います。追加した `echo` はゲームのコードから `sample.property("echo")` で混合後の数値を取得できます。音に反映する処理は作品側で用意します。

森を濃くするには、各バイオームの `scatter.tree` と `scatter.fir` を増やします。値の単位は本/m² です。カタログの `candidates_per_m2` で候補の密度、`spacing_m` で最小間隔を調整します。実際の本数は傾斜、間隔、道や遺跡の保護領域によって変わります。100 m 四方の木・岩・低木を合わせた 64 件の制限は撤廃しました。配信用のメモリ枠を超えた場合は、表示された必要バイト数と利用可能量を見て密度や間隔を見直してください。[密度別の実測](../verification/vegetation.md#forest-density)

作業中の案件は開始時の原本を参照します。新しい定義を試すときは、別の制作コピーで原本を変更してから `valley-review prepare --assets <素材フォルダー>` でクックし、新しい案件の俯瞰図で分布を確認してください。材質の種類や生成モデルも増やすときは、作品の素材と描画・衝突の対応を更新します。[分布、継承、仮想ページの仕組み](../design/open-world-action.md#biome)

<a id="biome-proposals"></a>
#### バイオーム・散布・個体の修正案

`show` の `base_source/biomes` にある `catalog.json` と ID 別の定義がこの案件の基準です。谷の例では `forest` はバイオーム、`fir` は散布規則です。別の作品ではその作品の名前を使います。更新操作には対象の JSON を読み、変更する項目だけを直してから**定義全体**を渡します。継承元は `parent` で指定します。

| 目的 | 操作例 |
|---|---|
| 範囲を草原に寄せる | `{"op":"set_biome","biome":"grassland","strength":0.9,"area":{"shape":"circle","center":[-150,147],"radius":13}}`。強さは 0〜1 です。 |
| 湿度を指定する | `{"op":"set_environment","field":"moisture","value":0.6,"area":{"shape":"samples","grid_spans":[[73,-76,-74],[74,-75,-74]]}}`。標高と傾斜は地形から決まるため `sculpt` や `grade` を使います。 |
| 草を半分にする | `{"op":"set_density","rule":"grass","multiplier":0.5,"area":{"shape":"circle","center":[-150,147],"radius":8}}`。倍率は 0〜100 で、候補の上限は規則で決まります。 |
| 定義と規則を変える | `update_biome` に `id` と `definition`、`update_scatter` に `id` と `rule` を渡します。新しい ID は制作原本のカタログと定義で追加します。 |
| 岩を残す、または除外する | `{"op":"pin_generated","id":"41369ddfd3e4e531"}` または `exclude_generated`。ID は例です。必ず指示の `target.instance.id` にある 16 桁の小文字の文字列を使います。 |
| 移動して固定する | `{"op":"move_generated","id":"41369ddfd3e4e531","xz":[-149,146]}`。必要なら `yaw`（0〜2π ラジアン）と `scale` も指定します。地形に追従し、保護区域や他の固定物と競合すると失敗します。 |
| 上書きを消して再生成する | `{"op":"clear_override","target":{"layer":"generated","id":"41369ddfd3e4e531"}}`。範囲を戻す場合は `target` に `layer` と `area` を指定します。`biome` は範囲だけ、`environment` には `field`、`density` には `rule` を加えます。 |

範囲は円のほか、地形を選んだ指示の `target.grid_spans` を `shape: "samples"` に渡せます。各行は Z、開始 X、終了 X の格子番号で両端を含みます。点の並びと穴を保ったまま指定できます。草と花は範囲で調整します。除外済みの個体を戻すときは基準の区画別 `generated.json` で ID を確認してください。

`candidate.impact` は採用と保留の合計、`preview.impact` は採用分だけの再生成結果です。`cells` は対象区画、`edited_points` は範囲で指定した格子点数、`changed_samples` は実際に値が変わった格子点数です。`by_rule` は規則別に追加・除外・移動・向きや大きさなどの変更・固定・固定解除を数えます。移動して固定した個体は両方に数えます。画面では「詳細」と一括確定前のダイアログでも確認できます。

必要な先行案があれば `propose` に `--requires I001 --reason "丘の形に合わせて配置"` を付けます。静止画比較の結果は `comparisons` に返ります。指定視点の 3D 比較には `compare` に `--frame F001 --live` を加えます。次の操作は依頼者が判断した内容に合わせて実行します。

```powershell
# 3 件の提案から丘だけを採用する例
$r = & $tool show $review | ConvertFrom-Json
& $tool decide $review --revision $r.revision --accept I001 --reject I002 --rework I003 "木の位置をもう少し手前に"
$r = & $tool show $review | ConvertFrom-Json
$p = & $tool preview $review --revision $r.revision | ConvertFrom-Json
$p.preview
& $tool compare $review --revision $p.revision --scope preview
```

採用分の操作、原本の差分と比較を確認し、一括確定の指示が出た時点で、**確認したときの版とトークン**を渡します。

```powershell
& $tool finalize $review --revision $p.revision --token $p.preview.token
```

画面なしでも `create --assets <game> --title <題名>`、`show`、`prompt`、`annotate`、`propose`、`decide`、`preview`、`finalize` を利用できます。俯瞰の `capture --overview` と静止画比較は CPU 上で動きます。3D の `capture` と `compare` には Windows の実機描画が必要です。`capture` は `--live`、`--frame F001`、`--viewpoint <JSON>` や `--backend vulkan` に対応します。`annotate` の `--strokes` は左上原点の画素で、例は `[{"type":"pin","points":[[368,284]]}]` です。`path`、`brush`、`erase` も同じ形式で、ペイントと消しゴムには画素単位の `radius` を指定できます。各コマンドの残りの引数は `--help` で確認できます。

#### 競合や中断から戻る

- 他のセッションが更新したら、`show` で新しい版を確認します。古い版のまま変更を送ると拒否されます。編集中に同じ指示が変わった場合、画面で「別の指示として保存」を選ぶと双方が残ります。「外部版に戻す」は手元の下書きを破棄します。
- 原本や起動版が基準から変わったときは、表示された変更を確認し、対象の Worktree で素材を準備し直して新規レビューを作成します。採否の操作だけでは原本は変わりません。
- 一括確定の途中で停止したら、`.world-transaction/owner.json` のレビュー、版、トークンを使って同じ `finalize` を再実行します。原本が更新済みでも、起動版の切り替えが残っている場合があります。容量不足などを解消して再試行します。復旧中に原本を外部から編集した場合は、新旧の両方を保全し、差分を確認します。
- 配布物には確定した一つの版を同梱します。個人用の `--layout` はユーザーの保存内容を使い、通しプレイの `--replay` は録画に含まれる配置と地形を使います。`--layout` と `--replay` の併用時は両者の一致が必要です。

[データと確定処理の設計](../design/open-world-action.md#world-review)・[検証条件と結果](../verification/world.md#world-review)

<a id="valley-input-qa"></a>

### Codex から入力を送り、同じ操作を再現する

[QA クライアント](../../examples/echoes-of-the-valley/inspect/valley.py)はタイトルから開始し、キーで移動、マウスで視点変更、アクションでジャンプ、ゲームパッドで回避した後、休息画面から音量を変えてプレイに戻ります。回避では `wait` を使い、動き始めた瞬間に停止してスナップショットを採ります。次の例は GPU、素材、実デバイスなしで動きます。出力先は実行ごとに新しい名前にします。

```powershell
$qa = Join-Path (Split-Path (git rev-parse --path-format=absolute --git-common-dir)) "task-runs/sashiko-xxxxx"
$game = "./target/release/echoes-of-the-valley.exe"
cargo build --locked --release -p echoes-of-the-valley --features qa
python -B examples/echoes-of-the-valley/inspect/valley.py $game "$qa/cpu"
python -B examples/echoes-of-the-valley/inspect/valley.py $game "$qa/cpu" --replay-only
```

初回は `tape.json` に入力、`checks.json` に 8 地点の状態を保存し、別プロセスで再生して全項目を比較します。`--replay-only` は保存済みの 2 ファイルを使い、比較だけを繰り返します。Linux では実行ファイル名の `.exe` を外してください。記録にはデバイスの操作、アクション、無操作の時間が含まれます。再生では初期状態、割り当て、感度を揃えます。下の通しプレイの `--record` はゲーム用に変換した操作と地形・配置を保存する別の形式です。 画面付きの記録に `--assets` を指定したときは、直後の CPU 再生も同じフォルダーから読み込みます。後で再生する場合は `--replay-only --assets <同じ版のフォルダー>` を使います。`Player` の `terrain_samples` と `placements` で起動中の編集点数と手置き数を確認できます。

Windows で画面も確認するには、[ソースから起動する](#ソースから起動する)の手順で作成した `$run/game` を指定します。

```powershell
cargo build --locked --release -p echoes-of-the-valley --features qa,capture
python -B examples/echoes-of-the-valley/inspect/valley.py $game "$qa/d3d12" --assets "$run/game"
python -B examples/echoes-of-the-valley/inspect/valley.py $game "$qa/vulkan" --assets "$run/game" --vulkan
```

各出力先の `window` に専用のセーブと 4 枚の PNG を保存し、同じ入力をヘッドレスで照合します。画面の保存中は入力 tick を固定し、描画・転送と読み戻しを進めます。クライアントは `--qa-wait-scene` で現在の tick までに公開された周辺区画と共用モデルの準備を最長 120 秒待ちます。転送途中を調べたいときは直接起動し、この引数を省略します。

映像による QA は `--qa-media` で実行します。次のコマンドは入力記録の tick 40 から 100 までを
15 fps で取り出します。48 kHz ステレオのゲーム音を含む MP4 を検査し、音声の長さ、最大値、実効値、クリップ数も表示します。無音を検証する場合は `--mute` を追加します。Python の依存は `examples/echoes-of-the-valley/inspect/requirements.txt` にあります。

```powershell
python -B examples/echoes-of-the-valley/inspect/media.py $game --assets "$run/game" --tape "$qa/d3d12/tape.json" --start 40 --ticks 60
```

通常はゲームの個人データ、フレーム、MP4 のいずれもディスクに保存しません。
必要な 1 本を残す場合だけ `--output <未使用のファイル名.mp4>` を指定し、確認が済んだら削除します。
`--vulkan`、`--fps 30`、区画の準備中を含める `--immediate` も選べます。
[区間とデータ形式](../design/live-inspector.md#valley-media)

<a id="valley-media-qa"></a>

#### 画面と音から次の操作を選ぶ

Python 3.11 と `python -m pip install -r examples/echoes-of-the-valley/inspect/requirements.txt` を使います。
ゲームとアセットは上の手順と同じです。次の例は専用の Inspector を起動して、1 行ごとに判断を受け取ります。

```powershell
python -B -u examples/echoes-of-the-valley/inspect/play.py $game --assets "$run/game" --view frames --goal "共鳴で道を調べる"
# 状態を読む自動検証は別セッションで実行
python -B examples/echoes-of-the-valley/inspect/play.py $game --assets "$run/game" --qa --auto
```

起動時は描画とシーンの準備を待ちます。画面付きの初回 `hello` は最大 180 秒、以後は 1 応答あたり最大 60 秒です。
最初の `ready` で使える操作名を確認します。標準入力から JSON を 1 行送り、次の応答を待ちます。
Astra などから使うときは親プロセスが標準入出力をパイプでつなぎ、応答のデータ URL を
画像・動画・音声の入力に渡します。Base64 を会話本文やログに出しません。
このツール自体は AI サービスへの接続もモデルの自動起動もしません。

```json
{"op":"observe"}
{"op":"act","ticks":16,"tap":["confirm"],"reason":"はじめからを選択"}
{"op":"act","ticks":60,"hold":["up","run"],"tap":["echo"],"look":[-80,0],"reason":"左の光の方向に走りながら共鳴"}
{"op":"rewind","start":16,"end":76}
{"op":"finish","verdict":"inconclusive","start":16,"end":76,"summary":"共鳴後の反応を確認中"}
```

- `observe` は現在の静止画、`act` は次の 1 区間を返します。`hold` は保持したい操作の**全体**で、
  省いたものは次の区間の最初に離します。`tap` は同じ tick に押して離す操作、
  `look` は相対マウス移動です。1 区間は既定で 24 tick、15 fps。最大 300 tick。
- 既定の `--view mp4` は音声付き MP4、`--view frames` はその動画から取り出した
  時刻付き JPEG（`--pictures` で 1～12 枚）と全区間のステレオ WAV です。
  `rewind` は直近 5 秒の完了済み区間を再表示します。操作は進みません。
- プレイヤー視点ではゲームの内部状態・イベントを問い合わせません。
  `--qa` を指定したときだけ各判断後の状態とイベントを付け、履歴にも操作とイベントを加えます。
  `--qa --auto` では接地・移動距離・回避・ポーズ・再開と音声を調べるフィードバックテストを実行できます。
- `finish` で `pass`、`fail`、`inconclusive` のいずれか、判定根拠と対象の tick を報告します。
  最大 128 判断・4096 入力です。新しいヘッドレスプロセスで入力記録を最後まで再生し、
  QA モードでは各判断後の公開フィールドも照合します。プレイヤー視点での再生確認は
  入力の完走までで、画面の一致を保証しません。
- JSON レポートは標準出力の `report` に返します。`--report <未使用のファイル名.json>` の場合だけ
  入力記録を含むレポート 1 件（最大 2 MiB）を保存します。映像や音声は含めません。
  再調査時は上の `media.py --tape` にこのファイルを渡し、同じビルドとアセットで必要な区間だけ再取得します。
  標準入力を閉じると、明示的に保存していない履歴はセッションとともに消えます。

独自のシナリオではゲームを `--headless --inspect-stdio` で起動し、停止中に標準入力へ [Live Inspector の要求](development.md#input-inspector)を 1 行ずつ送ります。画面付きなら `--inspect-stdio --qa-dir <新規フォルダー> --assets <game> --small --mute` を指定します。親フォルダーは先に作成してください。実デバイスのゲーム入力を止め、通常のセーブと設定を使わずに開始します。標準入力を閉じて終了します。

次の例の `PLAYER` は `find` の応答にある `result.objects[0].id` に置き換えてください。

```jsonl
{"id":"1","op":"hello"}
{"id":"2","op":"find","kind":"Player"}
{"id":"3","op":"input.key","key":"Enter","down":true}
{"id":"4","op":"input.key","key":"Enter","down":false}
{"id":"5","op":"step","ticks":13}
{"id":"6","op":"input.action","action":"jump","down":true}
{"id":"7","op":"input.action","action":"jump","down":false}
{"id":"8","op":"step","ticks":8}
{"id":"9","op":"read","object":"PLAYER","fields":["page","clock","y","grounded"]}
```

入力は 60 Hz で、タイトルや休息中も `step` の回数だけ進みます。ゲーム内の `clock` は休息中に止まります。`schema` で `Player` の項目を調べ、`page_changed` と `dodge_started` を `wait` や `watch` で観測できます。入力の予約と記録は合計 4,096 イベントまでです。`qa` を外した配布用ビルドは操作要求を受け付けません。[入力の設計](../design/game-engine.md#fixed-input)・[検証結果](../verification/world.md#valley-input-qa)

### 通しプレイを再現する

GPU なしで以下を実行できます。自動操作はプレイヤーと同じ固定更新に移動・共鳴などの入力を渡します。二度目は保存した入力を読み、帰還と完了 tick を確認します。`--record` は新規ファイルを指定します。`--layout --record` なら地形の差分と追加物の配置も記録します。再生時は `--replay` だけで記録時の地形と配置を復元し、ディスク上の配置には書き込みません。`--layout` も指定した場合は、現在の配置と記録が一致しなければ開始前に停止します。

```powershell
New-Item -ItemType Directory -Force $run
cargo run --locked --release -p echoes-of-the-valley -- --assets "$run/game" --record "$run/route.json"
cargo run --locked --release -p echoes-of-the-valley -- --assets "$run/game" --replay "$run/route.json"
cargo test --locked --release -p echoes-of-the-valley
```

バイオームと生成物を含めて確認するには、あらかじめ素材を準備し、録画と再生の両方で同じ `--assets` を指定してください。採用を確定して起動版が変わると、古い録画は開始前に停止します。素材を用意せず手続き生成の地形だけで試すときは、両方から `--assets "$run/game"` を外します。

Windows の実画面では `cargo run --locked --release -p echoes-of-the-valley --features capture -- --assets "$run/game" --tour` で開始します。逆順なら `--east-first` を付けます。`--tour` の代わりに `--replay "$run/route.json"` も使えます。自動操作では旅の記録を上書きしません。`--stride 16` は 1 描画につき 16 tick 進む短縮試験です。`--skip 10800 --frames 1920` は指定区間を測り、`--at 80 --shot "$run/frame.png"` は画面を保存します。撮影と性能測定は分けてください。[構成と制約](../design/open-world-action.md#echoes)・[実機の結果](../verification/world.md#echoes)

標準設定と `--fxaa` の両方で、空、遠景の霞、風で動く雲に[共通の大気モデル](../design/open-world-action.md#大気散乱)を使います。軽くしたいときは `--clear-sky` で体積雲だけをオフにできます。以前の素材から更新する場合は `prepare.py` を再実行して新しいシェーダーを用意してください。

`capture` ビルドでは `--look-up` でタイトルの視点を空に向けられます。`--gpu-profile --frames 360` を付けると、終了時に各フレームの描画グラフの GPU 時間（ns）と描画回数を出力します。計測専用に提示ごとに完了を待つため、通常のフレームレート測定や撮影とは分けてください。`capture,editor` では `--editor --sculpt-preview` で半径 12 m の隆起を 3 回試せます。自動保存はしません。

初期区画の転送が進むか確認するには、`capture` ビルドを `--small --frames 250 --check-camp` で起動します。タイトル画面を動かさずに待ち、周囲 6 区画と共用の花モデルが揃わなければ失敗します。Vulkan は `--vulkan` を追加してください。

<a id="forest-trial"></a>

#### 広域の森林を試す

通常の準備で、ゲーム用のワールドと一緒に[森林の階層](../design/forest.md)も生成されます。木の配置を変更して公開すると、影響を受ける区画とその上位のページが更新されます。

次の操作は[負荷試験](../verification/forest.md)専用です。準備済みの素材から、一辺 2 km、102,400 本の独立した `forest-trial.sfr` を作ります。配布用の配置とセーブは使いません。

```powershell
cargo run --locked --release -p echoes-of-the-valley --features review-cli --bin valley-forest -- "$run/game"
cargo run --locked --release -p echoes-of-the-valley --features capture --bin echoes-of-the-valley -- --assets "$run/game" --user "$run/forest-user" --world forest --tour --stride 1 --mute --frames 960
```

`--world forest` は初期視点を準備してから出発します。`--world forest-faults` は開始視点を知らせずに上位階層から開始し、最初の非同期読み込みを 200 ms 遅らせて失敗させた後も周期的に読み込みを遅らせます。どちらも往路の終端で視点を反転します。既定で 960 フレームの 1 往復です。飛行中は風と空の時刻を進め、谷の探索と地形の配信は進めません。記録・リプレイやエディターとは別に、環境光で実行します。Vulkan では `--vulkan` を追加します。

#### 区画の読み込みと解放を測る

Windows の `memory-profiling` ビルドでは `--memory-start 370 --frames 450` のように指定すると、370 枚目の提示後から最終提示までの CPU 確保とネイティブ操作を数えます。終了時の `renderer memory` は、計測区間が終わってからリソース解放前に取得する 1 回の集計です。Vulkan の `vma_allocation_bytes` は割り当て分、`vma_block_bytes` は未使用領域も含む VMA のブロック合計です。

Windows の `capture` ビルドでは `--stream-report ファイル名` で、予約のピークと終了時残量、資産別の要求・公開・取消・退役、推定ファイル量、受理済みの転送量、待ち時間、提示間隔を JSON に保存できます。検証時は専用の `--user` を指定してください。環境音の検証には使用可能な出力デバイスが必要です。`--mute` はミキサーと環境音の読み込みを省きます。

次の例は既に用意した `$run/game` の素材を使います。`--stream-stress` はタイトルからキャンプ、対岸、花畑の間で再開を 8 回繰り返し、旅の保存データには書き込みません。最後の再開は 432 フレーム目です。障害を入れる例では各ファイルワーカーの仕事を 200 ms 遅らせ、描画区画、花、環境音で最初の要求を 1 回ずつ中断します。遅延は 0〜1,000 ms で指定できます。`--stream-tight` は再開試験中の共通上限を CPU 100 MiB、GPU は描画 8 区画と野花 1 組の合計（14,467,144 B）に絞り、予算で受付を延期できたか確認します。通常の[見積もりと上限](../design/open-world-action.md#stream-memory)は別に設定しています。

```powershell
cargo build --release --locked -p echoes-of-the-valley --features capture,editor,memory-profiling
$game = "target/release/echoes-of-the-valley.exe"
& $game --assets "$run/game" --user "$run/profile" --small --vulkan --stream-stress --stream-delay-ms 200 --stream-fail-once --frames 840 --check-camp --stream-report "$run/delay.json"
& $game --assets "$run/game" --user "$run/profile" --small --stream-stress --stream-tight --frames 760 --check-camp --stream-report "$run/tight.json"
```

Windows で `psutil` と `pywin32` が使える場合、[計測スクリプト](../../examples/echoes-of-the-valley/pipeline/measure.py)で同じプロセスのプライベートバイト、ワーキングセット、専用 GPU メモリも約 250 ms ごとに採取できます。出力先には新しいディレクトリ名を指定します。計測専用のセーブでゲーム内音量を 0 にし、環境音の再生と解放は実行します。配布用の `desktop` ビルドを測るときはスクリプトの `--capture` を外してください。

```powershell
python -B examples/echoes-of-the-valley/pipeline/measure.py --capture $game "$run/game" "$run/west-vulkan" --tour --vulkan --stride 16
```

`game.log` はゲームの出力、`memory.json` はプロセス全体の観測値、`stream.json` は `--capture` を指定したときの予約と配信の記録です。[両 API の比較結果](../verification/world.md#stream-memory)も参照してください。

地形ワーカーの費用は次の隔離試験で測ります。物理ワールドの明示的な拡張と拡張後の再利用を測り、別に固定容量のワールドで 25 区画の生成と登録を集計します。通常は生成物 1 個分を追加し、`review-cli` も指定すると密林の配置数で測ります。プロセス全体の確保カウンターを使うため、同じテスト実行ファイル内では他の試験を並行させません。

```powershell
cargo test --locked --release -p echoes-of-the-valley --features desktop,memory-profiling --lib profile_collision_loads -- --ignored --nocapture --test-threads=1
```

<a id="animation-lab"></a>

## 人型と四足型の動き、固定目標への補正を比べる

[animation-lab](../../examples/animation-lab/src/main.rs) は [変換済みの素材](../../examples/characters/CREDITS.txt) を使います。比較だけなら Python や原本の取得は不要です。最初のコマンドは画面を開かずに全動作の接地、目標との距離、障害物での停止を調べます。下の三つは Windows の実機用です。既定の D3D12 から Vulkan に切り替えるときは引数に `--vulkan` を加えます。

Windows 版の ZIP は `python -B examples/animation-lab/package.py "$run/lab"` で作成できます。`$run` は下の撮影例の課題別ディレクトリです。ビルド済みの依存クレートを使う場合は `--offline` を指定できます。配布用の `animation-lab-win64.zip` は 4 体の表示に使う 14 本のクリップ、シェーダー、書体、クレジットと操作説明を含みます。すべて展開して `animation-lab.exe` を開くと、同じ場所の `motion-lab` フォルダーから読み込みます。

```powershell
cargo run --locked --release -p animation-lab -- --check
cargo run --locked --release -p animation-lab --features desktop
cargo run --locked --release -p animation-lab --features desktop -- --human --bones
cargo run --locked --release -p animation-lab --features desktop -- --warp --clip 1
```

| キー | 1 | 2 | 3 |
|---|---|---|---|
| Q で四足型 | 見回す | 歩く | 走る |
| H で人型 | 待機 | 歩く | 走る |
| T で固定目標 | 石碑に触れる | 踏み込む | 半回転 |

四足型は Fox（24 関節）の動作をシェパード（31 関節）にも適用します。人型では同じ 100STYLE の実測動作を Quaternius（62 関節）と Motion Lab の MakeHuman モデル（53 関節）に移しています。B で骨格を重ね、F で二体の接地補正を切り替えます。固定目標では W で接近・踏み込みの進路に壁を置き、C で残りの補正を取り消せます。Space で一時停止、左右キーで 1 tick ずつ移動、S で速度を 0.25・0.5・1・2 倍に変更、R で先頭に戻ります。視点の変更はドラッグまたは A / D、リセットは Home、終了は Esc です。

`--clip 1` から `--clip 3` で動作を指定します。`--frame 97` は先頭を 0 とする 97 tick 目で停止します。撮影するときは `desktop` に代えて `capture` を有効にします。次の例は接触時の PNG 1 枚と、四足型の 1 周分を別々に保存します。連番は描画速度にかかわらず毎秒 60 枚分です。既存ファイルや既存の連番ディレクトリは上書きしません。

```powershell
$run = Join-Path (Split-Path (git rev-parse --path-format=absolute --git-common-dir)) "task-runs/sashiko-xxxxx"
New-Item -ItemType Directory -Path $run -Force | Out-Null
cargo run --locked --release -p animation-lab --features capture -- --warp --frame 97 --shot "$run/contact.png"
cargo run --locked --release -p animation-lab --features capture -- --clip 2 --sequence "$run/walk"
```

### クリップを選んで制作時に変換する

Python 3.11 用の環境で次のように実行します。初回の `--fetch` は選択に必要な[原本](../../tools/sashiko-asset-cook/python/motion/sources.json)だけを取得し、SHA-256 を照合します。全組の再生成には動作・モデルの原本と、FBX 用に bpy 4.2.0 を入れた Python を使います。再実行時は `--fetch` を外してオフラインで処理できます。

```powershell
$tool = "tools/sashiko-asset-cook/python/motion"
python -m pip install -r "$tool/requirements.txt"
python -B "$tool/test_motion.py"
python -B "$tool/cook.py" "$run/source" "$run/one" --fetch --targets primary --clips walk
python -m pip install bpy==4.2.0
git lfs pull --include="examples/characters/source/quaternius/UAL*_Standard.glb" --exclude=""
python -B "$tool/cook.py" "$run/source" "$run/all" --fetch --bpy (Get-Command python).Source
```

[recipes.json](../../tools/sashiko-asset-cook/python/motion/recipes.json) の `profiles` で骨格の系統、関節列と別名、接地点、基準方向を定義します。`clips` で原本の区間、同期点、イベントとルート移動を設定し、`targets` でメッシュと必要な動作を選びます。装備や指先の役割は `sockets`、未対応の関節に与える姿勢は `postures` で指定します。後者はローカル軸と角度を表す回転ベクトルで、長さの単位は度です。`base` で既存の対象のメッシュや姿勢を引き継げます。`valley` の `overrides` はゲーム側の名前を保ったまま、待機や移動などの素材を差し替えます。モデルと同じ GLB に収録されている動作は関節回転を直接読み取ります。別の設定ファイルは `--recipe` で指定します。

接地する脚は `profiles` の `contacts` に末端の関節名を登録します。各クリップの `stance` は変換後の周期を 1 とした「開始位置、長さ」の組です。例えば `"hind_l": [0.76, 0.32]` は左の後ろ脚が周期の 76% から次の周期の 8% まで接地する指定です。姿勢の鏡映や開始位相の調整後に適用されます。ループしない動作で終端を超える設定や、同じ関節に複数の区間を指定することはできません。

入力側の `motion-cache` は制作時だけ使います。出力先は同じ内容のデータを共有し、選択から外した旧ファイルも残します。配布量を比べるときは空の出力先を使ってください。配布には対象素材の作者、出典、ライセンス、変更点を記載したクレジットも含めます。[保存と共有の仕組み](../design/animation.md#animation-library)・[検証と性能](../verification/animation.md#character-motion)

準備時間を比べるには生成した JSON ファイルを渡します。次の例では 1 本、全件、同じ骨格で全件を再利用、1 本ずつ順に追加する場合を測ります。ファイルの読み込みとメッシュの準備は計測に含みません。

```powershell
cargo bench --locked -p animation-lab --features memory-profiling --bench library -- "$run/all/primary.json"
```

<a id="game-vfx"></a>

## GPU パーティクル・軌跡・デカールを試す

「残響の谷」のデスクトップ版は標準で VFX を表示します。歩くと砂埃と足跡が残り、回避中は残光が伸びます。紋章の近くで共鳴すると光が広がり、取得すると HUD にも光が走ります。同じ入力で比較するには起動時に `--no-vfx` を付けます。従来の共鳴範囲と操作案内はどちらでも表示します。

色や粒子数を調整するには準備済みの `game/vfx.json` を編集して再起動します。再配布する値は[元の定義](../../examples/echoes-of-the-valley/vfx.json)に保存してください。古い素材を使っている場合は `python -B examples/echoes-of-the-valley/pipeline/prepare.py $run --offline --ui-only` で定義、アトラスとシェーダーを更新します。アトラスは[準備ツール](../../examples/echoes-of-the-valley/pipeline/prepare.py)が手続き的に生成します。

[検証シーン](../../examples/renderer-scenes/src/bin/vfx.rs)は外部のゲーム素材なしで起動できます。以下は Windows での例です。出力先の `$run` は既存の作業用ディレクトリに合わせてください。

```powershell
cargo run --locked --release -p renderer-scenes --no-default-features --features vfx-scene,d3d12,memory-profiling --bin vfx -- --particles 10000 --shot "$run/vfx.png"
cargo run --locked --release -p renderer-scenes --no-default-features --features vfx-scene,d3d12,memory-profiling --bin vfx -- --screen --d3d12 --shot "$run/ui.png"
```

既定は Vulkan です。正射影の壁への投影、移動するリボン、粒子群を描きます。`--screen` は 3D シーンを用意せず、画面座標の演出だけを描きます。発生数は 1～100,000 の範囲で変更できます。計測は先頭 120 フレームを除いた 240 フレームです。メモリ量を比較するときは画像保存用の読み戻し領域を省くため `--shot` を外してください。

[ゲームに組み込む](../design/game-engine.md#game-vfx)・[性能と検証範囲](../verification/renderer.md#game-vfx)

<a id="gui-hud-terminal"></a>

## HUD と壁の操作端末

HUD または壁の端末で「回復」を押すと、両方の HP 表示がすぐに更新され、背景が緑から 320 ms で通常色へ戻る。

I またはパッド Y を押すと、インベントリが右から入り、もう一度押すと右へ戻る。全幅の移動は 320 ms。移動中も同じ操作で現在位置から反転できる。項目の操作は開き切ると有効になり、閉じ切ると元の画面にフォーカスが戻る。移動方向・時間・イージングはゲームサンプルが指定する。[HUD と端末での開閉動画](../verification/gameplay/inventory-slide.mp4)

Esc またはパッド B で持ち上げ・ドラッグを取り消し、もう一度押すと元の画面とフォーカスに戻る。通常 HUD での Esc は終了。暗い空き枠にもアイテムを移せる。編集時に256文字、表示容量、フォントの制約で入力を適用できない場合、Windows のタイトルバーに理由を表示する。

| 操作 | ゲーム画面での動作 |
|---|---|
| I / パッド Y | 1万個のインベントリを開閉。ホイール、Page Up / Down、右端のスクロールバーで移動。G で 6 列と 4 列を切り替える。 |
| 矢印 / 十字キー、Enter / A | インベントリで移動し、決定で持ち上げ、もう一度決定して入れ替える。マウスでは同じ画面内でドラッグして入れ替える。 |
| S / パッド Start | 設定を開閉。上下で項目を選び、左右で壁、列数、アイテム色の強度を変更する。 |
| F2 | テキスト編集を開く。Shift＋左右で選択し、Ctrl＋A/C/X/V、改行、日本語 IME が使える。F2 または Esc で閉じる。サンプルのフォント・アトラスまたは64描画の容量を超える変更は直前の表示を保持する。 |
| F3 | HUD の移動モードを切り替える。HUD をドラッグすると描画位置と入力領域が一緒に移動する。 |

Windows で次を実行すると、左上の HUD と、室内の斜め向きの端末が同じ HP を表示する。どちらの「回復」ボタンでも HP が 1 増える。10 に達するとボタンが無効になる。Space で端末の前の壁を切り替え、R で HP を 3 に戻し、Esc で終了する。

```powershell
cargo run --release -p sashiko-ui-renderer --features vulkan,presentation --example gui-hud-terminal -- vulkan --window
```

D3D12 では機能名と引数の `vulkan` をともに `d3d12` にする。`--window` を省くと、固定座標の押下、共有 HP、両画面のラベル変化、遮蔽と満タンを実機で検査する。`--capture-dir <保存先>` を付けると初期画面、HUD 操作後、端末操作後、遮蔽時の PNG を保存する。初版の API と検証範囲は[GUI 設計](../design/gui-framework.md)・[実機結果](../verification/gameplay.md#gui-hud-terminal)を参照。

<a id="budget-scene"></a>

## Lucy と実シーンのライトマップ

新ベイカーは既定で表面照度の各ページに BC6H 圧縮を試す。RGBA32F で比較する場合は `"bc6h": false` を指定する。`max_surface_bytes` を省略すると表面全体の容量上限はなく、必須の `texels_per_metre` と受光面積からページを決める。Namaqualand は 232,755,648 B を上限に指定している。この上限は余白・配置表を含む非圧縮ページの見積もりと、実際に格納する全ページの両方に適用し、超過するとベイクを終了する。アトラスの一時ファイル、描画メッシュ、拡散・反射プローブは別会計。詳細な受光面に使う素材UVは自動判定される。[32 texels/m の容量](../verification/lightmaps.md#scaled-lightmap-pages)・[8 texels/m での3視点の画質](../verification/lightmaps.md#compact-namaqualand)

標準ベイクには Vulkan Ray Query 対応 GPU、Python 3 と NumPy、Intel Open Image Denoise 2 のランタイムが必要。OIDN をシステムのライブラリ検索パスにインストールするか、共有ライブラリの絶対パスを `OIDN_LIBRARY` に指定する。Windows の公式 2.3.0 配布物なら `bin/OpenImageDenoise.dll`。任意で `OIDN_DEFAULT_DEVICE` に `cpu` や `cuda` を指定できる。標準ではチャートごとに OIDN RTLightmap を適用し、余白を再構築してから共有辺の照度を補正する。比較用にレシピで `"denoise": false` を指定すると共有辺の補正だけを使う。デノイズに必要な範囲情報は `bake-budget` で生成する。以前の中間アトラスを使う場合はこの段階から再生成する。

Lucy は同梱の Cycles 用 OBJ と室内定義から生成する。`room` 視点で表示できる。ほかのシーンと同様に AgX LUT の入力を用意してから実行する。

```powershell
cargo build --release -p sashiko-asset-cook --features bake-vulkan
$cook = "target/release/sashiko-asset-cook.exe"
& $cook export --project examples/renderer-scenes/sashiko-assets.toml --target lucy --profile vulkan --output "$out/lucy"
```

既存の Sponza・Bistro・Namaqualand の cook 済みパッケージでは評価用コピーを用意する。再ベイク用の元マニフェストを指すパッケージでは、その `lighting-inputs` もコピーする。`$atlas` には新しい出力ディレクトリ、`$recipe` には `examples/renderer-scenes/assets/<scene>/budget.json` を指定する。次のレシピは Sponza と Bistro の設定。Namaqualand のレシピにはプローブで受光する植生のプリミティブ番号も含まれる。`evaluate` を有効にすると、各ページで別シードの4,096サンプル参照を計測する。

```json
{"samples": 1024, "texels_per_metre": 4, "evaluate": true}
```

```powershell
& $cook bake-budget $package $recipe $atlas
& $cook attach-budget $package $atlas
python verification/references/lightmap/scene_quality.py $atlas --output "$out/surface-quality.json"
```

4シーンの標準ベイクは1,024サンプルで、間接光と静的直接光の補間誤差をそれぞれ10%まで許容してチャート密度を選ぶ。面積に応じて測定点を追加し、密度決定後に独立系列で再測定する。チャートは90度回転を許してページに詰める。`texels_per_metre` は密度探索の起点で、既定は4 tex/m。標準設定は上記のレシピで有効になる。[Lucyの配置と画質](../verification/lightmaps.md#surface-chart-packing)

許容誤差を5%にするには `"surface_error_target": 0.05` を指定する。密度別面積、未達面積、実際に使った判定条件と計測秒数は `atlas.json` の `surface_error_target` に記録する。`max_surface_bytes` を超える場合は、本ベイク前に必要容量・格納見積もり・ページ寸法別の枚数を表示して終了する。[密度と容量の決定方法](../design/lightmap-baker.md#surface-error-target)

比較用に `surface_error_target` を省略し、`"adaptive": false` で面積比例、`"adaptive": true` で従来のページ内探索を選べる。後者と明示的な誤差目標の併用は入力エラーになる。旧版と新版は同じシーン、視点、露出設定で撮影する。カメラ参照は Blender の Python で `verification/references/lightmap/scene_cycles.py <source.gltf> <package> <output> <view>` を実行する。生成した2枚の線形 EXR とビューアーの PNG を `verification/references/lightmap/scene_camera_quality.py <package> <capture.png> <seed17.exr> <seed41.exr> --control <previous.png>` に渡すと、共通の AgX 変換を使った前景 RGB の誤差が得られる。[実測値と比較画像](../verification/lightmaps.md#four-scene-lightmaps)

表面誤差目標を使うベイクでは、配置完了時に総ページ数と寸法別の枚数を表示する。各ページの書き出し・評価後に表示する残り時間は、完了したページの面積と実時間から求めた表面ベイクの概算。取り込み・撮影は別工程。

PowerShell で `$env:SASHIKO_PROFILE_SURFACE_BAKE = '1'` を設定して `bake-budget` を起動すると、工程ごとの JSON を標準エラーとアトラスの `profile.jsonl` に書く。秒数は `_s`、ページ番号は0始まり。計測を終えたら `Remove-Item Env:SASHIKO_PROFILE_SURFACE_BAKE` で通常実行に戻せる。

| 行 | 計測区間 |
|---|---|
| `scene_setup` | シーン読込、材質・輸送ジオメトリの展開、GPU初期化 |
| `plan` | 誤差目標に基づく予備計測、チャートの配置とその合計。予備のGPU投入数と受光点数も記録する |
| `page` | `final_s` はページ生成全体。その内側でUV索引構築、三角形探索、受光点の補間・露出位置補正、輸送呼び出し、結果加算、ガードと符号化を測る。`write_s` はページ生成後のファイル出力 |
| `evaluation` | レシピで有効にした独立参照との比較 |
| `total` | レシピ読込前からマニフェスト書出しまでの実時間。受光メッシュの構築など上記以外の作業も含む |

ページの `index_build_s` は全チャートのUV索引を用意する実時間、`indexed_charts` は索引を構築したチャート数。`index_bytes` はページの索引配列と保持中のノード・面番号配列の確保容量をバイトで表し、構築時の一時領域は含まない。

複数の層を使う最終ベイクでは、次層のCPU準備と現層の光輸送が重なる。`triangle_lookup_s`、`receiver_setup_s`、`transport_wall_s` には並行した区間をそれぞれ含む。ページ生成全体の経過時間は `final_s` で確認する。

`transport` にはCPU上での入力の詰め替え・書込み、記録とsubmit、フェンス待ち、読戻し・復号を記録する。`gpu_s` はGPUタイムスタンプが利用可能なときの実行時間で、フェンス待ちと重なる。`fence_return_to_next_submit_s` は同じ工程内で前回の完了をCPUが確認してから次の投入を開始するまでの合計で、受光点準備や転送も含む。この値はベイカーの投入間隔を見る指標で、GPU全体のアイドル時間を直接測るものではない。三角形探索と補間・露出補正を分けるため、計測時のみ並列ループを二段に分ける。速度比較には計測を無効にした実時間も使う。

<a id="vt-inspect"></a>

## 同じ経路で固定常駐、Mip 配信、仮想テクスチャを比較する

[vt-inspect](../../examples/renderer-scenes/src/bin/vt-inspect/main.rs) は画面を開かず、
3 方式で同じカメラを動かしてから、水平の向きを一度に 180 度変えます。
`terrain` は 512 m 四方の固有画像、`shared` は同じ地形を 144 区画に分けて
同じ画像を繰り返す例です。この 2 つは外部データ不要です。Windows での実行例です。

```powershell
$root = Split-Path (git rev-parse --path-format=absolute --git-common-dir)
$out = Join-Path $root "task-runs/sashiko-xxxxx"
cargo build --locked --release -p renderer-scenes --features scene-stream-metrics,d3d12,memory-profiling --bin vt-inspect
$vt = "target/release/vt-inspect.exe"
& $vt --scene terrain --backend vulkan --frames 300 --repeats 3 --output "$out/terrain-vk"
& $vt --scene shared --backend d3d12 --frames 300 --capture --output "$out/shared-dx"
```

Bistro の照度マップを調べる場合は、[標準シーンの手順](#standard-daylight)で
ベイクまで済ませます。以下では `$package` が生成先の `bistro/scene` を指します。
Vulkan だけの環境では上のビルドから `d3d12` を外します。Windows で D3D12 だけを組み込む場合は `--no-default-features` を加えます。`--backend` を省略すると Vulkan が優先され、D3D12 単独構成では D3D12 が選ばれます。

```powershell
& $vt --scene bistro --package $package --backend vulkan --capture --output "$out/bistro-vk"
```

- 出力には新しいディレクトリを指定します。各方式で使う原本からページを切り出し、
  画像ごとに `texture-N.vt` を作ります。Bistro は 1 回あたり約 2.5 GB の空きが必要です。
- `--budget-mib` は比較するテクスチャの上限です。既定は地形 16、共有 10、Bistro 192 MiB。
  `--transfer-kib` は 1 更新の転送上限で、既定は 2,048 KiB です。
  `--separate-charts` で Bistro の物理枠を各照度マップに固定配分できます。
- `results.json` の `results` は試行と方式ごとに、フレーム別の要求と供給、占有枠、転送量、
  所要時間、集計値を記録します。`recovery_95` は 3 フレーム連続で要求の 95% 以上を満たした
  最初のフレームまでの時間です。旋回直後から達成なら 0、未到達なら `null` です。
- `--capture` は最終試行の旋回直前・直後・最終フレームで描画結果と `*.coverage.png` を保存します。
  緑は要求を満たした場所、黄は粗い表示、赤は VT の最粗ページによる代替です。
  VT では `*.requested.png` と `*.supplied.png` で要求と表示の Mip を比較できます。
  `*.residency.png` は常駐が緑、処理中が青、更新待ちが紫、未常駐が赤です。
  速度比較用の実行では `--capture` を省き、追加の読み戻しを避けてください。

[配信方式の選択と入力のクック](../design/asset-pipeline.md#virtual-textures)・[各方式の測定結果と適用範囲](../verification/assets.md#vt-evaluation)

<a id="standard-daylight"></a>

## 標準ビューアーで Bistro と Sponza を歩く

Namaqualand と同じクッカーと `scene-viewer` で、太陽 VSM、表面ライトマップ、L2 照度プローブ、局所反射、FXAA を使う昼光シーンを作る。表示は Blender AgX Base sRGB と自動露出。クック時に Blender 4.5 の固定 LUT を取得する。オフラインでは環境変数 `SASHIKO_AGX_CUBE` に原本の絶対パスを指定する。Bistro の店先と通り、Sponza の回廊と中庭を撮影した。[4 視点の画像と測定結果](../verification/scenes.md#standard-daylight)

Bistro を複数の worktree で開発するときは次のように起動する。最初の worktree で作ったクッカーのパスを各 worktree で共通に使う。Python 3.11 以降と NumPy が必要。LFS ポインターだけの新しい worktree でも、同じ入力に対するシーンと照明を直接開ける。[プロジェクト宣言と配布方法](tooling.md#project-packages)

```powershell
cargo build --release -p sashiko-asset-cook --features bake-vulkan
$cook = (Resolve-Path target/release/sashiko-asset-cook.exe).Path
$project = "examples/renderer-scenes/sashiko-assets.toml"
& $cook run --project $project --target bistro --profile vulkan -- cargo run --release -p renderer-scenes --features scene-viewer --bin scene-viewer -- --api vulkan --package-from-env bistro-corner
```

この起動方法では `run` が変更されたステップを準備し、選択したパッケージを環境変数で子プロセスのビューアーに渡す。Bistro のクック済みデータは Git 共通ディレクトリの `renderer-assets/v1` に保存する。ビューアーの Rust コードだけを編集したときは、同じクッカー・レシピ・入力ならアセットを再変換せずに起動できる。以下の `build/tasks/` は手動の生成・計測例で指定する出力先。[開発プロジェクトの保存場所](../design/asset-pipeline.md#worktree-で共有するプロジェクトパッケージ)

Windows では次のように準備する。Python に NumPy が必要。Bistro は変換済みの屋外素材を Git LFS から取得する。Sponza は指定リビジョンの `Models/Sponza/glTF` を使う。[Bistro の出典とライセンス](../../examples/renderer-scenes/assets/bistro/README.md)・[Sponza の出典とライセンス](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/4995a638c96dbc94376d3d6164e70fee3ac7f7a2/Models/Sponza)

```powershell
$out = "build/tasks/sashiko-uxpp"
git lfs pull --include="examples/renderer-scenes/assets/bistro/converted/**"
git clone --filter=blob:none --sparse https://github.com/KhronosGroup/glTF-Sample-Assets.git "$out/khronos"
git -C "$out/khronos" sparse-checkout set Models/Sponza/glTF
git -C "$out/khronos" checkout 4995a638c96dbc94376d3d6164e70fee3ac7f7a2
cargo build --locked --release -p sashiko-asset-cook --features bake-vulkan
cargo build --locked --release -p renderer-scenes --features scene-viewer,d3d12 --bin scene-viewer
$cook = "target/release/sashiko-asset-cook.exe"
python -B examples/renderer-scenes/pipeline/prepare_standard.py bistro "$out/bistro" --cook $cook
python -B examples/renderer-scenes/pipeline/prepare_standard.py sponza "$out/sponza" --sponza-source "$out/khronos/Models/Sponza/glTF" --cook $cook --backend d3d12 --backend vulkan
```

ベイク前のクックだけを反復・計測するには次のコマンドを使う。[Bistro の初回・照明変更時の所要時間と圧縮画質](../verification/assets.md#bistro-scene-cook)

```powershell
python -B examples/renderer-scenes/pipeline/prepare_standard.py bistro "$out/bistro" --scene-only --cook $cook --timings "$out/bistro/timings.json"
```

次回も同じ出力先を使うと、`scene-cache/` からメッシュ・材質・画像を再利用する。`--cache DIR` で別の保存先を指定できる。配布するのは `scene/`。プロジェクト起動では clone の共有変換ストアを使うので、照明を変更して別の作業ツリーでシーンを組み直す際にも利用できる。

シーンの BC1・BC3・BC5 圧縮には既定で GPU を使う。GPU を利用できない環境や圧縮に失敗した場合は CPU に切り替える。画像の並列数はプロセスが利用可能な論理 CPU 数に合わせ、画像数を上限にする。`--image-workers N` でメモリ使用量や並列数を調整できる。GPU 使用時もデコードとミップ生成は CPU で並列実行する。CPU 固定は環境変数 `SASHIKO_TEXTURE_ENCODER=cpu`、GPU 必須は `gpu`、自動選択は `auto`。クッカーの `scene-texture-encoder` コマンドで選択結果を確認できる。

`--gpu-batch-mib N` で、1回の GPU 送信にまとめる画像の作業量を MiB で指定する（既定 128）。入力の全ミップ、圧縮出力、読み戻しを合算し、準備済みの画像から残容量に収まる組み合わせを選ぶ。追加の枚数上限は `--gpu-batch-images N` で指定でき、`1` で画像別送信と比較できる。キャッシュが空のときの実際の送信回数・枚数分布は計測 JSON の `gpu_batches.submissions` と `images_per_submission` に記録する。`peak_working_bytes` は最大バッチの推定作業バイト数、`readback_wait_s` は送信後の読み戻し待ちの合計秒数、`image_wall_s` はキャッシュ処理を含む画像工程の経過秒数。[Bistro のバッチ別計測](../verification/assets.md#bistro-gpu-batches)

`timings.json` の `texture_encoder` は実際に使ったエンコーダー、`fallback_reason` は CPU への切り替え理由。`gltf_to_publish_s` は glTF 読み込みからシーン公開までの経過秒数、`stages_s` は工程別の作業秒数で、画像処理ではワーカー間の合計。画像変換 `image` の内訳は `decode`、`mips`、`bc_compress`。変換と再利用の件数は `conversions` に保存する。キャッシュ照合には変換器・入力内容・変換条件を使い、ヒット時に格納済みオブジェクトの内容ハッシュを検証する。

`stages_s.mesh_material_placements_wall` は画像工程が終わってからメッシュ・材質・配置を組み立てる区間の経過秒数。glTF の `scene` に `--timings` と `--cache` を指定すると、`serial_cache_s` にメッシュ・材質別の内訳も出力する。`prepare_inputs` はメッシュ属性・インデックスなどの入力ハッシュ生成を含む。`cache_object_publish`、`recipe_publish`、`output_object_publish` は保存先別の経過秒数で、`write_all`、`sync_all`、`rename` はその内数。実行されなかった操作のキーは省略する。[Bistro の実測](../verification/assets.md#bistro-serial-cook)

太陽に正対した面の照度は両シーンとも **100,000 lx**。晴天モデルは Hošek–Wilkie 1.4a、大気混濁度 3、地表反射率 0.2。元の太陽方向を保つため、Sponza の太陽高度は約 69°、Bistro は約 29° になる。円盤の分光放射輝度を CIE 1931 の等色関数で積分し、直射が指定照度になるよう太陽と空の両方に同じ校正倍率を掛ける。下半球は太陽と空に照らされた水平な拡散地面として扱う。背景にだけ太陽円盤を入れ、照明・反射の環境マップには円盤周辺の明るい空を残す。アセットには半精度の格納倍率を記録し、描画・ベイク時に物理単位へ戻す。

通常のクックには同梱のモデル係数を使う。再生成する場合は pbrt-v4 の `20e41fd83789f12550e2c31b2047898c9e20e46c` をチェックアウトし、Clang と NumPy が使える環境で `python examples/renderer-scenes/pipeline/fit_daylight.py PBRT_CHECKOUT` を実行する。クック後に `python examples/renderer-scenes/pipeline/verify_daylight.py sponza PACKAGE`（または `bistro`）で背景円盤の直射法線照度と照明マップの水平面天空照度を再測定できる。[モデルの原典](https://cgg.mff.cuni.cz/projects/SkylightModelling/)・[モデルのライセンス](../../examples/renderer-scenes/pipeline/daylight-LICENSE.txt)

各出力の `scene` を開く。Bistro の視点名は `bistro-corner` と `street`、Sponza は `gallery` と `renderer`。静止画は 1920×1080 で、同名の `.display.json` に撮影時の露出が残る。

Bistro と Sponza のネイティブ版は表示・撮影で使う Forward と Deferred を宣言し、共通 Web ビューアーは両シーンで切り替えられる描画方式と影の検査モードを含める。Namaqualand の Windows 配布では、配布シーンの FXAA・仮想影・表示カーブをプロファイルに反映する。AgX を使う配布物には LUT も同梱する。[ビューアーのプロファイル](../../examples/renderer-scenes/shader-profiles)・[アプリ用シェーダの cook](tooling.md#shader-profiles)

既存のシーンを再ベイクせずに Vulkan シェーダを生成して配置する例。

```powershell
$profile = "examples/renderer-scenes/shader-profiles/bistro.json"
& $cook shader plan --profile $profile --backend vulkan
& $cook shader cook --profile $profile --backend vulkan --output "$out/bistro/scene/shaders"
```

```powershell
$viewer = "target/release/scene-viewer.exe"
& $viewer --api vulkan "$out/bistro/scene" bistro-corner
& $viewer --api d3d12 "$out/sponza/scene" gallery
& $viewer --api vulkan "$out/sponza/scene" renderer --display-capture "$out/sponza/courtyard.png"
```

表面積分の `samples` は既定で 1024。`texels_per_metre` は基準密度で、標準ベイクでは補間誤差を使って実際の密度を選ぶ。

ライトマップの密度、照度プローブ、反射プローブは個別に設定する。マスク材質は照度プローブで受光する。Bistro は昼光用に元のローカルライトを外す。変換元の ORM の R が全域で黒いため、Bistro の照明プロファイルに従いマテリアル AO の強度を 0 にして G の粗さと B の金属度を使用する。Sponza は接線が退化した 4 プリミティブの接線を MikkTSpace で再生成する。プレビューの配置別検査は `coverage.json` に保存する。

Lucy、Bistro、Sponza、Namaqualand は同じ自動配置を使う。既定の拡散・反射プローブの合計予算は保存32 MiB、GPU常駐ピーク64 MiB。変更する場合は通常のレシピの `lighting_bake.probe_budget`、面積予算ベイカーのレシピでは直下の `probe_budget` に、たとえば `{"stored_bytes": 16777216, "resident_bytes": 33554432}` を設定する。必要なプローブ数はシーンから求め、反射は描画時に最大32個を常駐させ、各地点で最大4個を混ぜる。

既存の表面ページを保ってプローブを更新するには、元の `lighting-inputs` を持つパッケージで `sashiko-asset-cook bake-probes <package> <lighting-recipe>` を実行する。プローブで受光する不透明物を含むシーンでは、通常のクック時と同じ `probe_primitives` を渡す。初回のログには保存量、GPUペイロード、キャプチャ数と常駐枠数が出る。照明・形状・材質・予算を保って表面設定やカメラだけを変更すると `joint probes: reused` で再利用できる。

`supported` で `repair` を有効にすると、登録視点から見える材質の鏡面反射も評価し、同じ個数予算の中で候補を入れ替える。暗い客席やひさしを重視する場合は、そこが見える視点をシーンに登録して再ベイクする。[Bistro の手調整と自動配置を同じ予算で比較](../verification/scenes.md#bistro-reflection-fit)

<a id="namaqualand"></a>

## Namaqualand の岩場と花畑を歩く

Poly Haven の Blender シーンから岩場・花畑・遠景の低木を含む区画を作る。素材は CC0。配布ページの「Download the Blender Scene」から取得できる。公式 UE5 ショーケースは景観の比較に使う。[公式素材](https://polyhaven.com/collections/namaqualand)・[ライセンス](https://polyhaven.com/license)・[ショーケースと画像](https://www.fab.com/listings/295ed897-fe78-4711-a583-d9b80fde554a)

### Windows配布版

Windows 11 x64 と D3D12 対応 GPU で、ローカル配布の `Start-Namaqualand.exe` と `namaqualand-v1-win64.zip` を同じフォルダに置き、EXEを起動する。初回は約643 MiBのZIPのSHA-256を照合し、約1.25 GiBのシーンとビューアを `%LOCALAPPDATA%\Sashiko\Namaqualand` に展開する。次回はローカルキャッシュから起動するためZIPは不要。RTX 3060の既存Windows環境で空のキャッシュを指定し、別の作業フォルダから初回の展開と3フレームの表示・終了まで14.34秒、ZIPを置かない場所から再起動して6.59秒だった。初回からネットワーク接続・Python・手動展開は不要。比較機はRTX 3060 12 GB。既定はD3D12で、Vulkanには `Start-Namaqualand.exe --vulkan` を使う。素材の出典・改変・利用条件はZIPの `attribution.json`、依存ライブラリは `notices/` に収録した。

配布担当者は本節の手順で構築した歩行シーンと製品構成のビューアから、次のコマンドでローカル配布用の新規フォルダを生成できる。

```powershell
python -B examples/renderer-scenes/pipeline/namaqualand/package_windows.py "$vsm" target/release/scene-viewer.exe namaqualand-v1 "build/tasks/sashiko-ief4.11/Namaqualand-v1"
```

### アプリに組み込む

メッシュと画像を段階的に読む開発用シーンは、固定常駐の歩行パッケージから新しい出力先へ生成する。既定では最低詳細の画像は最長辺512 px、原型の追加予算は768 MiB・40件、転送予算は1回32 MiB。動作の比較には両パッケージに同じカメラ経路を渡す。ストリーミング版への変換と Windows 用 ZIP の作成は、元の `display.json` と、AgX を選んだ場合の `agx-base.rgba16f` を引き継ぐ。

```powershell
python -B examples/renderer-scenes/pipeline/namaqualand/prepare_stream.py "$vsm" build/tasks/sashiko-ief4.10/stream --route examples/renderer-scenes/assets/namaqualand/walk.json
target/release/scene-viewer.exe --api d3d12 build/tasks/sashiko-ief4.10/stream rock --walk-route examples/renderer-scenes/assets/namaqualand/walk.json
```

既存アプリでは `SceneLoad::open(&package, "rock", extent)?` で初期データを読み込む。
[`scene-viewer` の初期化例](../../examples/renderer-scenes/src/bin/scene_viewer/setup.rs)のように、アプリの Windows ウィンドウ、描画 API、`load.camera()`、`load.assets()` とシェーダーを使って `WindowRenderer` を作る。フレーム数は `load.frame_slots()` 以上を確保する。
次の例は初期転送から描画までの流れを示す。`extent` はクライアント領域のピクセル寸法。

```rust
let mut scene = load.upload(&mut renderer, WindowRenderer::load_surface_lighting)?;
renderer.prepare_scene(scene.assets())?;

// 描画イベントごとにアプリのカメラを適用する。
let pose = scene.named_view();
renderer.set_camera(pose.camera(extent, [0.02, 1500.0])?.camera);
scene.advance_streaming(&mut renderer, &pose, extent, false)?;
renderer.draw(|frame| {
    scene.select_lods(&pose, frame.scene_view().extent[1]);
    if let Some(film) = scene.film_output(frame.scene_view()) {
        frame.draw_film(scene.input(), film)?;
    } else {
        frame.draw_scene(scene.input(), 1.0)?;
    }
    Ok(())
})?;
```

イベントループではサイズ変更を `renderer.resize(extent, scene.assets())` に通知し、準備中のフレームは次の描画イベントで再試行する。終了時は `renderer.into_runtime()` と `scene.release(&mut runtime)` で資源を解放する。[入力・リサイズ・終了処理を含む実装](../../examples/renderer-scenes/src/bin/scene_viewer/window.rs)

### 元素材からの再生成

Windows、Vulkan、Python 3.11、Node.js を使う。ZIP を `build/namaqualand-cache/namaqualand.zip` に置き、初回のみハッシュを照合して展開し、ツールを用意する。

```powershell
$source = "build/namaqualand-cache"
$task = "build/tasks/sashiko-ya35.1"
$python = ".tools/namaqualand-blender/Scripts/python.exe"
if ((Get-FileHash "$source/namaqualand.zip").Hash -ne "e2c61ac273ca291e7f0ddb0f27a4b22a8c2375133228d918c86169ad464a97e7") { throw "Namaqualand ZIP hash mismatch" }
Expand-Archive "$source/namaqualand.zip" $source
py -3.11 -m venv .tools/namaqualand-blender
& $python -m pip install bpy==4.2.0 numpy==1.26.4 opencv-python-headless==4.11.0.86 imageio-ffmpeg==0.8.1 psutil pywin32
npm install --prefix .tools/namaqualand-meshopt meshoptimizer@0.23.0
```

共有する形状と配置を取り出し、テクスチャ・空・環境照明・LOD を含むパッケージを生成する。地表の散布は Blender 座標の X が −5～6 m、Y が −15～0 m の範囲で全配置を使い、外側の 14 m では元の配置を決定的に間引く。地形と遠景の樹木は区画の外にも残す。色・法線・粗さ・抜きマスクを変換し、テクスチャの長辺は植生で 1,024、地形等で 2,048 texel に制限する。地面の多層シェーダーは単層のタイル材質に近似する。背景と環境光には同梱の Rogland Sunset 8K HDR を使う。背景には元の全天球を4096×4096の等面積 RGBA16F（128 MiB）に再投影して線形補間し、記録時の倍率を描画時に戻す。照明用には太陽中心から半径0.32°の円内を周囲の空で補い、取り出したRGB放射輝度を各画素の立体角で積分して指向光の方向・色・照度を求める。両エンジンが使う値とマップの倍率は `solar.json` に保存する。

```powershell
& $python examples/renderer-scenes/pipeline/namaqualand/export.py "$source/Namaqualand.blend" "$task/gltf"
& $python examples/renderer-scenes/pipeline/namaqualand/prepare.py $task "$source/textures/rogland_sunset_8k.hdr" .tools/namaqualand-meshopt/node_modules/meshoptimizer
cargo build --locked --release -p sashiko-asset-cook -p renderer-scenes --features sashiko-asset-cook/bake-vulkan,renderer-scenes/scene-viewer --bin sashiko-asset-cook --bin scene-viewer
$cook = "target/release/sashiko-asset-cook.exe"
& $cook scene "$task/gltf/section.gltf" "$task/scene-only.json" "$task/package"
& $cook bake-budget "$task/package" "$task/budget.json" "$task/atlas"
& $cook attach-budget "$task/package" "$task/atlas"
target/release/scene-viewer.exe "$task/package" rock --walk-route examples/renderer-scenes/assets/namaqualand/walk.json
```

生成した `recipe.json` を `scene` に渡すと、形状の cook から表面ページとプローブの公開までを一括実行できる。分割実行には `scene-only.json` と `budget.json` を使う。

Namaqualand の植物は、太陽の直射光と影を描画時に計算し、間接光の拡散成分を照度プローブから、環境の鏡面反射を反射プローブから受ける。地形と岩は表面ライトマップを使う。植生の受光指定をベイカーに渡し、照度の分割と反射の配置には共通の容量上限を使う。[花・葉の同視点比較](../verification/lightmaps.md#namaqualand-vegetation-lighting)

R で30秒の固定経路と自由移動を切り替える。Home で初期視点に戻り、L で通常と最高詳細を切り替える。F12 で現在のカメラの PNG を作業ディレクトリに保存する。自由移動では WASD で前後左右へ移動し、矢印キーで視線を変える。Esc で終了する。静止画の視点名は `rock`、`flowers`、`vista`。最高詳細は書き出した各配置の元形状、通常は同じ位置・材質・テクスチャで距離に応じて簡略形状を使う。どちらも対象資産を起動時に常駐させる。

```powershell
$viewer = "target/release/scene-viewer.exe"
& $python examples/renderer-scenes/pipeline/namaqualand/measure.py $viewer $task --mode still
& $python examples/renderer-scenes/pipeline/namaqualand/measure.py $viewer $task --mode timing
& $python examples/renderer-scenes/pipeline/namaqualand/measure.py $viewer $task --mode profile
& $python examples/renderer-scenes/pipeline/namaqualand/measure.py $viewer $task --mode movie
& $python examples/renderer-scenes/pipeline/namaqualand/compare.py "$task/evidence"
```

NVIDIA GPU を使い、計測中はほかの GPU 作業を止める。各モードで VSync 無効・1920×1080 のウィンドウを開き、1周ウォームアップした後に3周測る。`profile` は別走行で GPU タイムスタンプを有効にする。動画は同じ時刻を 24 fps で記録する。対話表示のフレーム時間は `timing` に保存する。`package` は再生用で、`gltf` と `*.rgb8` は変換・比較用の中間データ。結果を保存した後は元の ZIP とレシピから再生成できる。[実機検証と成果物](../verification/scenes.md#namaqualand)

<a id="lighting-bake-volumes"></a>

### ライトマップを作成、更新する

`sashiko-lightmap-bake` の `SceneBaker` を使う。ビルドに `bake-vulkan`、実行に Vulkan Ray Query が必要。標準のデノイズには OIDN を使う。環境に用意していない場合はレシピに `"denoise": false` を指定できる。

```powershell
cargo build --release --locked -p sashiko-asset-cook --features bake-vulkan
$cook = "target/release/sashiko-asset-cook.exe"
& $cook bake-lighting "$task/package" examples/renderer-scenes/assets/sponza/bake.json
```

上の例は既存の Sponza パッケージを再ベイクする。入力は照明設定だけを記した JSON か、それを `lighting_bake` に入れた JSON とする。カメラ・空・太陽も変更する場合は、シーン設定内の `lighting_bake` に同じ設定を入れ、`scene` で元のデータから cook する。

```json
{"lighting_bake":{"samples":1024,"texels_per_metre":4,"surface_error_target":0.1,"rough_reflection_lightmaps":true}}
```

`max_surface_bytes` で表面の出力容量に上限を設けられる。`probe_primitives` はプローブで受光する不透明なプリミティブの番号。`rough_reflection_lightmaps` は既定で有効で、粗い鏡面反射の補正に表面の間接照度を使う。旧レシピの `rays_per_texel` は `samples` に置き換える。`metric_charts`、`adaptive_surface_density`、`terrain_primitives`、`volumes` などの専用設定はエラーになる。密度と容量は新しい設定で指定し直す。

アトラスを公開前に確認する場合は、設定を直下に置いた `budget.json` を使って `bake-budget PACKAGE budget.json NEW_ATLAS` を実行する。`atlas.json` と生成ページを確認した後、`attach-budget PACKAGE NEW_ATLAS` で公開する。旧品質範囲の編集と `preview-lighting` は廃止した。

表面ベイクに `SASHIKO_BAKE_BACKEND=cpu` は指定できない。照度・反射だけを再計算する `bake-probes` は CPU も利用できる。次はプローブ専用レシピの例で、表面設定とは分けて保存する。

```json
{"lighting_bake":{"irradiance_probes":{"spacing_metres":0.75,"max_depth":5,"sh_order":"l2"},"reflection_probes":{"method":"supported","spacing_metres":4,"max_probes":16}}}
```

### 近距離の影を比較する

比較用パッケージには、4分割・各1024²、距離60 m、分割係数0.86のCSM、670配置のライトマップ、拡散照度プローブと27個の反射プローブを使う。上でcookした通常LODのパッケージから共通のメッシュとテクスチャを再利用し、ベイク済みデータとカメラを検証用ZIPから復元する。復元先は新しいディレクトリを指定する。ネイティブ1080pの歩行用はFXAA有効、静止画用は4K描画・2×2サンプルの線形平均用にLODの画素しきい値を2倍にしている。

```powershell
$ref = "build/tasks/sashiko-ya35.7"
git lfs pull --include="docs/verification/lighting/shadows/namaqualand-near-csm-evidence.zip"
# 保存済み影ベンチマークの画像ハッシュを再現するため、当時の空と設定を使う。
$archive = "$task/shadow-reference-tools.zip"
git archive --format=zip "--output=$archive" 5ef3142b -- examples/renderer-scenes/pipeline/namaqualand assets/namaqualand
Expand-Archive $archive "$task/shadow-reference-tools" -Force
$historical = "$task/shadow-reference-source"
New-Item -ItemType Directory -Force $historical | Out-Null
Copy-Item "$task/gltf" $historical -Recurse -Force
& $python "$task/shadow-reference-tools/examples/renderer-scenes/pipeline/namaqualand/prepare.py" $historical "$source/textures/rogland_sunset_8k.hdr" .tools/namaqualand-meshopt/node_modules/meshoptimizer
'{"default":"rgba8"}' | Set-Content -Encoding ascii "$task/reference-textures.json"
target/release/sashiko-asset-cook.exe scene "$historical/gltf/section.gltf" "$historical/recipe.json" "$task/reference-package" --texture-policy "$task/reference-textures.json"
python examples/renderer-scenes/pipeline/namaqualand/restore_near_csm.py "$task/reference-package" "$ref/restored-walk"
python examples/renderer-scenes/pipeline/namaqualand/restore_near_csm.py "$task/reference-package" "$ref/restored-stills" --mode scene
cargo build --locked --release -p renderer-scenes --features scene-viewer,d3d12 --bin scene-viewer
target/release/scene-viewer.exe --api vulkan "$ref/restored-walk" rock --walk-route examples/renderer-scenes/assets/namaqualand/walk.json
target/release/scene-viewer.exe --api d3d12 "$ref/restored-stills" b --capture "$ref/flowers-4k.png"
```

経路を測る場合は `--benchmark-route examples/renderer-scenes/assets/namaqualand/walk.json 出力.json` を使う。両APIの9視点、UE5の同一経路計測、単体植生の対照を保存している。[比較結果](../verification/scenes.md#near-csm)

同じベイク・カメラで太陽VSMを表示するには、上で復元した歩行パッケージを使ってVSM用マニフェストを展開する。通常のアプリでは `settings.virtual_shadows` が太陽VSMの切替設定となる。[VSMの画質・速度](../verification/scenes.md#太陽vsmのページ管理と受光)

```powershell
$vsm = "build/tasks/sashiko-ya35.8/restored-walk"
git lfs pull --include="docs/verification/lighting/shadows/namaqualand-vsm-evidence.zip"
python examples/renderer-scenes/pipeline/namaqualand/restore_near_csm.py "$ref/restored-walk" "$vsm" --archive docs/verification/lighting/shadows/namaqualand-vsm-evidence.zip
python examples/renderer-scenes/pipeline/namaqualand/partition_shadows.py "$vsm" --primitive 53 --cell-size 4 --shadow-lods 65 38 64 48 --lod-bias 1
target/release/scene-viewer.exe --api vulkan "$vsm" rock --walk-route examples/renderer-scenes/assets/namaqualand/walk.json
```

<a id="namaqualand-ue-sky"></a>

### UE5でNamaqualandの空を照明に使う

9視点の影比較用レベル `/Game/Ya35ShadowAcceptance/Anchors` と固定時刻の歩行レベル `/Game/VSMComparisonCapture/NamaqualandWalk` を用意した参照プロジェクトで実行する。エディターと撮影プロセスを閉じてから、Python Editor Script Pluginを有効にしたUE5のコマンドレットで比較用レベルを作る。

```powershell
$project = (Resolve-Path "build/tasks/sashiko-ya35/NamaqualandReference/NamaqualandReference.uproject").Path
$script = (Resolve-Path "examples/renderer-scenes/pipeline/namaqualand/prepare_ue_sky_reference.py").Path
& "C:/Program Files/Epic Games/UE_5.8/Engine/Binaries/Win64/UnrealEditor-Cmd.exe" $project -run=pythonscript "-script=$script" -AllowCommandletRendering -dx12 -RenderOffscreen -unattended -nop4
```

作成直後のレベルは旧比較条件（ドームからのSky Lightキャプチャ、太陽6 lx）を再現する。接地を合わせたレベルも使用する場合は次節の手順を済ませ、最後に下記を実行する。既存の歩行・9視点・vistaレベルが更新される。基本の2レベルは `/Game/Photometry39z5/AnchorsSky` と `/Game/Photometry39z5/WalkSky`。遠景の比較には `/Game/RbzaVista/Vista`、接地を合わせた歩行には `/Game/ContactGeometry/WalkExact` を使う。

```powershell
$env:SASHIKO_NAMAQUALAND_SOLAR = (Resolve-Path "$task/solar.json").Path
$script = (Resolve-Path "examples/renderer-scenes/pipeline/namaqualand/apply_ue_solar.py").Path
& "C:/Program Files/Epic Games/UE_5.8/Engine/Binaries/Win64/UnrealEditor-Cmd.exe" $project -run=pythonscript "-script=$script" -AllowCommandletRendering -dx12 -RenderOffscreen -unattended -nop4
```

背景ドームには太陽円盤を含むHDR、Sky Lightの `Specified Cubemap` には円盤を分離したHDRを指定する。Sky Lightの回転は270°で、ドームのキューブ参照方向と一致する。照度の絶対校正は行っていないため、元HDRの1単位を1 cd/m²相当とする共通スケールで比較する。[修正後の実測](../verification/scenes.md#namaqualand-solar)

<a id="namaqualand-contact"></a>

### Namaqualandの岩と地面を同じ形状で比較する

植物や照明を同じ視点で見比べるときは、上記の空を設定したレベルから、岩・崖・地面の19メッシュを元の詳細度で描く比較用レベルを作る。静止画には `/Game/ContactGeometry/AnchorsExact`、歩行には `/Game/ContactGeometry/WalkExact` を使う。UEでは比較用に複製したStatic MeshとFoliage Typeに元の配置を引き継ぐ。Sashikoでは同じ対象だけ簡略メッシュへの切り替えを外す。

```powershell
$script = (Resolve-Path "examples/renderer-scenes/pipeline/namaqualand/prepare_ue_contact_reference.py").Path
& "C:/Program Files/Epic Games/UE_5.8/Engine/Binaries/Win64/UnrealEditor-Cmd.exe" $project -run=pythonscript "-script=$script" -AllowCommandletRendering -dx12 -RenderOffscreen -unattended -nop4
$aligned = "build/tasks/sashiko-bgq3/aligned-sashiko"
python examples/renderer-scenes/pipeline/namaqualand/prepare_contact_reference.py build/tasks/sashiko-ya35.12/reduced-walk-vsm build/tasks/sashiko-ya35.5/source/WalkMeshes.gltf $aligned
target/release/scene-viewer.exe --api vulkan $aligned rock
```

Sashikoの生成先には新しいディレクトリを指定する。入力は焼き込み済みのVSMパッケージと、それと同じプリミティブ順を持つ元のglTF。撮影では植物のLOD、マテリアル、ライトマップ、プローブ、太陽とカメラの設定を引き継ぐ。[接地境界の検証と比較写真](../verification/scenes.md#namaqualand-contact)

生成接線の修正を含む比較には、上記の手順で接地を揃えたパッケージと、現行クッカーで同じ元glTF・レシピから生成したパッケージを使う。検証ZIPの `rebind.py` は、各メッシュについて接線wだけが変わったことを照合してからライトマップ用UVと影メッシュを対応付ける。リポジトリのルートで実行する。

```powershell
$fixed = "build/tasks/sashiko-2064"
target/release/sashiko-asset-cook.exe scene "$task/gltf/section.gltf" "$task/recipe.json" "$fixed/recooked" --texture-policy "$task/reference-textures.json"
git lfs pull --include="docs/verification/assets/namaqualand-tangent-evidence.zip"
Expand-Archive docs/verification/assets/namaqualand-tangent-evidence.zip "$fixed/evidence"
python "$fixed/evidence/rebind.py" $aligned "$fixed/recooked" "$fixed/aligned"
target/release/scene-viewer.exe --api vulkan "$fixed/aligned" b
```

旧CSM・VSM測定を復元するときは、上記の復元ツールが旧マニフェストのSHA-256に一致するメッシュを使う。[再クック前後の通常照明とワールド法線](../verification/scenes.md#namaqualand-tangents)

<a id="landscape"></a>
<a id="landscape-の原画と比較する"></a>

## Landscape の過去の検証

画像、使用素材、再現手順は[整理前のガイド](https://github.com/tsukushibito/sashiko/blob/0ac5b9c30a02ee303c551a1eb5cbfd819eee11b3/docs/guides/examples.md#landscape)を参照してください。汎用 PBRT インポーターの入力例は[クッカーのテスト素材](../../tools/sashiko-asset-cook/tests/fixtures/pbrt)にあります。

## PBRT v4 をシーンパッケージに変換する

PBRT の静的な透視カメラ、RGB film、画像付き infinite light、Include、Attribute/Object スコープ、ObjectInstance、変換行列・平行移動・回転・拡縮、ReverseOrientation、名前付き材質、PNG imagemap、バイナリ little-endian 三角形 PLY に対応します。PLY は位置のみ、または位置・法線・UV の順の入力に対応します。共有形状は配置ごとに複製せず、glTF と同じ頂点・接線・材質・画像の形式に変換します。出力先と同階層の `.sashiko-pbrt-cache` に、入力・変換器・縮尺・面向きから識別したメッシュを保存します。再利用時に出力のハッシュを照合します。

同梱のテスト素材からシーンパッケージを生成する例です。出力の `scene.json` に配置を、`objects/` に共有するメッシュと材質を保存します。

```powershell
target/release/sashiko-asset-cook.exe scene tools/sashiko-asset-cook/tests/fixtures/pbrt/postcards.pbrt tools/sashiko-asset-cook/tests/fixtures/comparison-view.json build/cards
```

## ゲーム更新を Rust で書く

小さな入力・更新ループは `cargo run --locked -p sashiko --example fixed_game` で実行できます。[サンプル](../../crates/sashiko/examples/fixed_game.rs)は右移動を 3 更新続け、その間のジャンプ押下を 1 回消費します。ゲームはキーとアクションの対応を `ActionMap` に渡し、固定更新ごとに `sample` で押下・解放・軸値を読み取ります。Windows ホストでは `WindowInput` が同じマップに物理キーの変化を渡します。

「扉と鍵」のゲームは `cargo run --locked -p inspector-door --features live-inspector -- --inspect-stdio` で起動します。起動直後は tick 0 で停止し、標準入力から JSON を一行ずつ受け取ります。[プレイ中の個体を調べる例](development.md#live-inspector)

<a id="bistro-baked-lighting"></a>

## ライトマップと照度プローブを使う

静的配置には面に沿った拡散間接照度を、移動・スキニングする物体にはワールド空間の照度プローブを使います。メッシュには、材質の UV0 と独立したライトマップ用 UV を一度だけ用意します。同じメッシュと材質を複数の場所に置けます。照度のアドレスは静的配置の ID が決めます。

実行時とベイクには同じ光源記述を使います。太陽は lx、点光源は cd または lm、矩形光源は lm、環境と発光材質は cd/m² で指定できます。[ライトの測光単位](tooling.md#photometric-units)

表面ライトマップとプローブを同じパッケージに保存するには、[クッカーのベイクコマンド](#lighting-bake-volumes)を使います。独自のアセットビルドでは `sashiko_lightmap_bake::SceneBaker` で表面を計算し、`sashiko_lighting::BakeScene` でプローブと反射を生成します。標準 cook は固定照明の 1 条件を保存します。以下は読み込みと描画の例です。

```rust
// メッシュのロード時。uvs は頂点と同じ順序の正規化 UV。
let mesh = meshes.create(MeshData::pbr(&vertices, &indices)?.with_lightmap_uvs(&uvs)?)?;
let index = SurfaceLightmapIndex::from_bytes(&level_index_bytes)?;
let baked = index.load(visible_pages, Some(&probe_bytes), read_blob)?;
let lighting = renderer.load_surface_lighting(&baked, Some(&reflections))?;

let mut curtain = RenderObject::new(mesh, cloth);
curtain.transform = gallery_transform;
let objects = [curtain.with_lightmap(curtain_placement_id), actor];
let input = SceneInput::new(&meshes, &materials, &objects)
    .with_baked_lighting(&lighting, time_of_day);
```

`visible_pages` はロードする GPU ページ番号の列です。`read_blob` は指定ハッシュのバイト列を返します。索引は読み込んだページとプローブを照合し、GPU 用のバイト列を保持します。静的な表面だけが必要なら `probe_bytes` の引数に `None` を渡せます。

`with_lightmap` は呼び出し時のメッシュと変換を記録します。配置を動かしたとき、別メッシュの LOD に切り替えたとき、またはスキンポーズを指定したときは照度プローブを参照します。変形や遮蔽物、照明、材質の変更を静的 GI に取り込むには再ベイクが必要です。プローブのみなら `scene.bake_probes(day, settings)?` と `renderer.load_probe_lighting(...)?` を使えます。鏡面プローブは独立して `scene.bake_reflection_probes(&boxes, day)?` で生成します。

拡散照明には 1～16 条件を渡せます。係数は全区間で 0～1 です。この 3 条件の例では 0.5 が独立してベイクした午後、0.75 が午後と夕方の中間です。キーは等間隔です。鏡面プローブには固定条件または両端の 2 条件を渡します。太陽の方位・色、背景、時計の進行はアプリ側で更新します。ベイクは線形の拡散照度を供給し、直接光の影と鏡面 IBL は通常の描画経路を使います。

### 局所反射プローブの初期配置を生成する

`BakeScene::place_reflection_probes` は Y-up、メートル単位の静的シーンから編集可能な配置候補を返します。探索範囲 `bounds` を指定すると、部屋や階ごとに間隔を変えて試せます。

```rust
let boxes = scene.place_reflection_probes(ReflectionPlacementSettings {
    spacing: 8.0,
    capture_height: 1.5,
    blend_distance: 0.5,
    bounds: None,
    ..Default::default()
})?;
// 必要に応じて位置・箱を編集し、空なら局所反射のベイクを省略する。
if !boxes.is_empty() {
    let reflections = scene.bake_reflection_probes(&boxes, day)?;
    reflections.write(writer)?;
}
```

## メッシュと材質からビューを描く

```powershell
cargo run --locked --release -p sashiko-renderer --features vulkan --example textured_view -- vulkan
```

| 例 | エンジンに取り込める処理 |
| --- | --- |
| `textured_view` | チェッカーテクスチャを使う材質の作成、64×64から32×32へのリサイズ、メッシュと材質の更新 |
| `two_views` | 一度バインドしたシーンを複数のカメラから描画し、別々の画像に出力 |
| `toon_views` | 外部クレートでも実装できる `ViewPipeline` でメッシュと材質を利用 |
| `mixed_post` | PBR、Unlit、独自材質、半透明を含むシーンのHDRにBloomとSDR出力を追加 |

コマンドの `--example` の値を表の名前に替えて実行できる。WindowsのD3D12ではfeatureと末尾の引数をともに `d3d12` に替える。
`toon_views` と `mixed_post` は、選んだ API 用の `toon.frag` を
`crates/sashiko-renderer/tests/fixtures/shaders` から読み込む。配布時は `SASHIKO_EXAMPLE_SHADER_ROOT` に
アセットのルートを指定できる。`mixed_post` では同じルートに使用する Bloom のモジュールも含める。
ヘッドレスの各例は描画結果を読み戻して確認する。エンジン側のイベントループへ組み込む際の起動・更新・解放は[ビューとアセットの手順](tooling.md#scene-materials)、
実際のフレーム処理は[共通のサンプルコード](../../crates/sashiko-renderer/examples/support/views.rs)を参照。

## 最初に動かす

**Graphの合成をCPUだけで確認する**

`graph_composition`は公開Graph APIで利用側のRasterパスをつなぎます。
`rust_pipeline`は`sashiko-renderer`の標準レシピと独自パスを合成します。どちらもCPUでGraphをcompileします。

```sh
cargo run --locked -p sashiko-renderer-core --no-default-features --example graph_composition
cargo run --locked -p sashiko-renderer --no-default-features --example rust_pipeline
```

<a id="character-rendering-lab"></a>

## FaceWorks で肌と眼球を比較する

[人物撮影サンプル](../../examples/renderer-scenes/src/bin/character-rendering-lab.rs)は静止した頭部の照明と眼球を比較する。Digital Ira は肌、左右の目、眉・まつ毛、Lee Perry-Smith は肌の評価に使う。顔のリグ、まばたき、髪や全身アニメーションは扱わない。

### 原本と比較環境の準備

Windows x64、Git、Rust、Python 3.11 と Tk、ネイティブ GPU を使う。NVIDIA 版の再ビルドには Visual Studio 2022 の C++ ツールセット v143 と Windows SDK 10、D3D11 が必要。Vulkan の検証には SDK の検証レイヤー、D3D12 の検証には Windows のグラフィックスツールも用意する。

[FaceWorks の利用条件](https://github.com/NVIDIAGameWorks/FaceWorks/blob/1624b67e26b984d393f053fbf2761e5c6207b44e/license.txt)を確認する。準備スクリプトは [NVIDIA FaceWorks](https://github.com/NVIDIAGameWorks/FaceWorks/tree/1624b67e26b984d393f053fbf2761e5c6207b44e) と DXUT の固定リビジョンを各自の環境で取得する。[原本のハッシュ](../../examples/renderer-scenes/pipeline/faceworks/assets.json)を照合し、`sashiko-asset-cook` のプロジェクトとして変換する。原本、変換したモデル、NVIDIA のライブラリ、撮影画像は Git・配布用シェーダー・CI に含めない。

Infinite, 3D Head Scan by Lee Perry-Smith（[原配布のクレジット](https://github.com/NVIDIAGameWorks/FaceWorks/blob/1624b67e26b984d393f053fbf2761e5c6207b44e/samples/media/LPSHead/Infinite-Scan_License.txt)、[CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)）。Morgan McGuire と Guedis Cardenas による配布版を FaceWorks 経由で取得し、単位・UV の変換、曲率と材質マップの生成、再描画を行う。

リポジトリ直下で PowerShell を使う。`$work` は課題の生成物フォルダー。別の課題で再実行するときは ID を置き換える。`export` には新しい出力先を使う。既存の `assets` を使うときは `prepare.py` を省略できる。

```powershell
$main = Split-Path (git rev-parse --path-format=absolute --git-common-dir)
$work = Join-Path $main "task-runs/sashiko-xxxxx"
$tools = "examples/renderer-scenes/pipeline/faceworks"
$buildDir = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
$lab = Join-Path $buildDir "release/character-rendering-lab.exe"
$cook = Join-Path $buildDir "release/sashiko-asset-cook.exe"
python -m pip install -r "$tools/requirements.txt"
cargo build --locked --release -p sashiko-asset-cook
cargo build --locked --release -p renderer-scenes --bin character-rendering-lab --no-default-features --features character-lab,d3d12,memory-profiling
python -B "$tools/prepare.py" "$work" --cook "$cook"
python -B "$tools/reference.py" "$work" --build
```

`reference.py` は独立した作業コピーに撮影コードを追加する。参照画像が不要ならこの手順を省ける。NVIDIA 版は D3D11 の SSS と深部散乱を有効にし、テッセレーション、MSAA、GUI を無効にする。両実装とも表示変換の前に線形 RGB を保存する。カメラ、指向性光、一定の環境光、露出、表示変換を固定するが、シャドウ生成や材質実装には違いがある。

### 操作と設定の復元

```powershell
python -B "$tools/studio.py" "$work" --lab "$lab" --width 960 --api vulkan --technique forward
```

プリセットでモデル、カメラと照明を選ぶ。左ドラッグで周回、右ドラッグで平行移動、ホイールで距離を変える。主光源の方位・高さ・強度と環境光を変更できる。`Gaze X°`、`Gaze Y°`、`Pupil` は視線と瞳孔に対応する。`Converge on target` を有効にすると、指定した距離の一点に左右別の角度で視線を合わせる。

| 表示 | 使い方 |
|---|---|
| `A` | `pbr` は標準材質、`skin` は肌と眼球の基本方式、`extended` は角膜屈折とまぶたの遮蔽を追加 |
| `Skin diffusion` / `Sclera diffusion` | 肌と白目の散乱と影のぼかしを部位ごとに切り替える |
| `B` | PBR、事前に撮影した NVIDIA、基本方式のいずれか。NVIDIA はプリセットの位置と照明を保つ |
| `Split` / `Difference` | 左 B・右 A の境界を動かす。差分は表示 RGB の絶対差を 4 倍にしたもの |
| `Reset` / `Save A` | プリセットに戻す。保存は Ctrl+S でも可能。`captures` に PNG、RGBA16F と JSON が残る |

```powershell
$shot = Get-ChildItem "$work/captures/studio-*.json" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
& $lab --assets "$work/assets" --output "$work/replay" --replay $shot.FullName
```

`--replay` は保存時の撮影条件と API を使う。検証の有無は実行ファイルのビルド設定で決まる。リプレイに使うアセットと実行ファイルの版を揃える。

### 48 条件の撮影と比較

[固定条件](../../examples/renderer-scenes/pipeline/faceworks/shots.py)は両モデルの正面、斜め、横顔、耳、会話距離と、Ira の正面・斜めの眼球接写。各構図で主光、側光、逆光、環境光のみを撮る。`--width` の既定値は 1920、アスペクト比は 16 対 9。数値比較には既定解像度を使う。

```powershell
foreach ($variant in "pbr","skin","extended") {
    & $lab --assets "$work/assets" --output "$work/final-$variant" --variant $variant
    if ($LASTEXITCODE -ne 0) { throw "撮影失敗 $variant" }
}
python -B "$tools/evaluate.py" "$work" final-pbr final-skin final-extended --output "$work/metrics-final.json" --review
```

`evaluate.py` は集計前に参照画像の条件表と各撮影の JSON を読み、カメラと照明が固定条件に一致するか調べる。`--lamp` を使った撮影や別の解像度は別フォルダーに出力する。`metrics-final.json` は線形 RGB と輝度の誤差、表示輝度 SSIM、角膜の明点の位置を全画面・前景・部位別に記録する。

`$work/review.html` を開くと、参照画像と各方式の PNG を切り替えて比較できる。同じフォルダーにある画像を読み込むため、HTML と各撮影フォルダーは一緒に保管する。

`--shot ira-eye-key` のように名前の先頭で絞り込める。`--api` は `vulkan` または `d3d12`、`--technique` は `forward`、`forward-plus`、`deferred` を指定する。`--mask` で眉とまつ毛を半透明からマスクに変更する。`--lamp` は局所光を 1 個加え、`--no-shadows` は太陽の影を無効にする。

### 実機の計測と回帰試験

```powershell
foreach ($api in "vulkan","d3d12") {
    foreach ($mode in "forward","forward-plus","deferred") {
        $dest = Join-Path $work "perf-$api-$mode"
        & $lab --assets "$work/assets" --output $dest --api $api --technique $mode --bench
        if ($LASTEXITCODE -ne 0) { throw "計測失敗 $api $mode" }
        python -B "$tools/performance.py" $dest --require-zero
        if ($LASTEXITCODE -ne 0) { throw "計測結果を確認 $dest" }
    }
}
```

`--bench` は読み戻しと表示を外し、カメラ・主光源・視線・瞳孔を動かす。`--warmup 120 --frames 600 --repeats 3` が既定値。接写、会話距離、3 人の比較と、接写で各効果を 1 つずつ無効にした計 15 条件を測る。`--shot close-extended` で接写の拡張方式を選べる。`close-no-diffusion` は肌だけ、`close-no-sclera-diffusion` は白目だけ散乱を無効にする。`benchmark.json` に各フレームとメモリカウンター、`summary.json` に分位点と同じ構図の差を出力する。`--require-zero` には `memory-profiling` が必要。

原本を取得せずに実行できるテストもある。最後の 2 コマンドは Windows の実機で Vulkan と D3D12 の両方を使う。

```powershell
python -B "$tools/test_cook.py"
cargo test --locked -p renderer-scenes --no-default-features --features character-lab --bin character-rendering-lab
cargo test --locked --release -p sashiko-renderer --no-default-features --features vulkan,d3d12,development-validation --test pbr_gpu character_surfaces -- --ignored --test-threads=1
cargo test --locked --release -p sashiko-renderer --no-default-features --features vulkan,d3d12,memory-profiling --test pbr_gpu character_surfaces -- --ignored --test-threads=1
```

[材質の使い方](tooling.md#character-materials)・[マップと照明の設計](../design/asset-pipeline.md#character-materials)・[画質・性能の結果](../verification/renderer.md#character-rendering-lab)

<a id="pbr-forward-example"></a>

**標準 PBR を小さなシーンで確認する**

`pbr_forward`はサンプル内で用意した小さなシーンを、公開レシピでオフスクリーン描画します。
型付きPBR頂点を使い、テクスチャを省略した材質を太陽光で照らします。
同じシーンを `--technique forward`（既定）、`forward-plus`、`deferred` で描き分けられます。
このサンプルのForward+では点光源を1灯追加します。標準レシピは3方式ともビューごとの点光源入力を扱います。Deferredは1×のみ選べます。
色と1×の深度を読み戻し、`--output`を指定するとSDRをPPMに保存します。
`--msaa 4`はカラーをリゾルブしてから出力し、`--msaa 1`は既定の1×を選びます。
`--bloom`は明るい三角形に標準のBloomを適用します。`--reuse-shadows`は連続する2フレームを投入して、
初回の描画と次フレームの全カスケード再利用を表示します。
`--copy-hdr`はシーン描画と出力の間にアプリ独自のコピーパスを追加します。

```sh
cargo run --locked -p sashiko-renderer --no-default-features --features vulkan --example pbr_forward -- --api vulkan
cargo run --locked -p sashiko-renderer --no-default-features --features vulkan --example pbr_forward -- --api vulkan --technique deferred
cargo run --locked -p sashiko-renderer --no-default-features --features d3d12 --example pbr_forward -- --api d3d12 --technique forward-plus --msaa 4 --bloom --reuse-shadows --output pbr-forward-plus.ppm
```

D3D12はWindowsで実行できます。準備とパスの接続は[PBRレシピの使い方](tooling.md#pbr-forward-recipe)を参照してください。

**Vulkanで画像に描画する**

`headless`はウィンドウを作らず、indexed mesh、深度、Compute、readbackを通してPPMを保存します。
次の構成はValidation Layerを使い、Graphの診断を表示します。

```powershell
New-Item -ItemType Directory -Force .tools | Out-Null
cargo run --locked -p sashiko-renderer-core --no-default-features --features vulkan,development-validation,graph-diagnostics --example headless -- .tools/headless.ppm
```

**Windowsで描画する**

`windowed`は標準Graphと独自Graphを切り替えられます。WASDとQ/Eで移動し、右ボタンを押して視点を操作します。
Windowsでは `Runtime::for_window` に `HasWindowHandle` を実装するウィンドウ所有者を渡し、`WindowPresenter` を受け取ります。
この例はwinitを使います。エンジン独自のウィンドウとイベントループからも呼べます。
同じデバイスに追加のウィンドウを接続するときは `Runtime::create_presenter` を使います。
画面操作と検証手順は[Windows表示](development.md#windows-presentation)を参照してください。

```powershell
cargo run --locked -p sashiko-renderer-core --no-default-features --features vulkan,presentation --example windowed -- --api vulkan
cargo run --locked -p sashiko-renderer-core --no-default-features --features d3d12,presentation --example windowed -- --api d3d12
```

<a id="bistro-daylight"></a>
<a id="bistro-lighting-debug"></a>
<a id="bistro-awning-reference"></a>
<a id="bistro-upper-probe"></a>

Bistro の描画・撮影は[標準ビューアーの手順](#standard-daylight)を参照してください。

## Windows版に含めるバックエンドを選ぶ

配布ビルドでは、アプリのCargo featureで利用できるバックエンドを指定します。
`windowed`をVulkan専用、D3D12専用、両対応でビルドする例です。
`--target-dir`で各構成の出力を個別に保持します。

```powershell
$main = Split-Path (git rev-parse --path-format=absolute --git-common-dir)
$isolated = Join-Path $main "target/isolated/sashiko-xxxxx"
cargo build --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,presentation --example windowed --target-dir "$isolated/dist-vulkan"
cargo build --locked --release -p sashiko-renderer-core --no-default-features --features d3d12,presentation --example windowed --target-dir "$isolated/dist-d3d12"
cargo build --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation --example windowed --target-dir "$isolated/dist-dual"

& "$isolated/dist-dual/release/examples/windowed.exe" --api vulkan
& "$isolated/dist-dual/release/examples/windowed.exe" --api d3d12
```

単独版は対応形式のシェーダーを埋め込みます。両対応版は同じ実行ファイルで起動時にAPIを選びます。
`--api`を省略するとVulkanが利用可能なビルドではVulkanを、D3D12専用ビルドではD3D12を選びます。
ここでの利用可否はビルド構成に基づき、実機への適合は起動時に確認します。

## ターゲット一覧

| ターゲット | 確認できること | 実行条件 |
| --- | --- | --- |
| `graph_composition` | 利用側のRasterパスの合成と不要分岐の除去 | CPU。追加feature不要 |
| `rust_pipeline` | [準備APIとパス合成](tooling.md#rust-pipeline)、標準レシピへの独自パスの接続 | CPU。追加feature不要 |
| `pbr_forward` | [標準 PBR Forward](tooling.md#pbr-forward-recipe)で型付き頂点・既定の材質テクスチャ・1×／4×・Bloom・シャドウ再利用・独自HDRパスの接続を確認 | `vulkan`またはWindowsの`d3d12` |
| `headless` | offscreen描画とPPMへの書き出し | `vulkan` |
| `windowed` | Windowsの表示ループ、標準／独自Graph、カメラ操作 | Windows、`presentation` と `vulkan` または `d3d12` |
| `scene-viewer` | パッケージ済みシーンの表示と撮影 | Vulkan または Windows の D3D12 |
| `frame_loop` | [フレーム進行、履歴、アセット更新](development.md#frame-loop) | `vulkan`。計測モードはrelease |
| `engine_workloads` | [大メッシュ、マルチView、アセット差し替え](development.md#engine-workloads) | `vulkan`。計測モードはrelease |
| `profile_workload` | [CPUプロファイル用のヘッドレス転送負荷](development.md#cpu-profile-workload) | Windows、`vulkan` または `d3d12` |
| `frame_memory` | [フレーム全体のallocationとnative資源イベントの計測](development.md#frame-memory) | release、`memory-profiling`。GPUモードは対象backendも指定 |
| `raster_draw_scaling` | [indexed draw数に対するCPU/GPUスケーリング](development.md#raster-draw-scaling) | Windows、release、`vulkan,d3d12` |
| `raster_batches` | 順序付きRaster batchと複数color attachment | Windows、release、`vulkan,d3d12` |
| `indexed_indirect` | GPUで生成したindexed draw引数と可視性判定 | Windows、release、`vulkan,d3d12` |
| `indexed_instancing` | 共有index bufferの部分範囲とinstance入力 | Windows、release、`vulkan,d3d12` |
| `msaa` | 同じGraphの1×と4× MSAAの比較 | Windows、release、`vulkan,d3d12` |

Bistroの全シーン以外の実行には、リポジトリに含まれる小さな入力を使います。
二APIの受入条件と測定コマンドは[開発手順](development.md)に、
実行済みの結果は[検証状況](../verification/current.md)に置いています。

通常のCIでは、小さなCPU fixtureで準備APIとGraph構築を検証します。
`scene-viewer` は Linux の Vulkan 構成と Windows の Vulkan・D3D12 構成でビルドします。
ほかの入口は`crates/sashiko-renderer-core/examples/`にあり、試験や計測と共用するfixtureのRustコードは`crates/sashiko-renderer-core/fixtures/`にあります。

`renderer-scenes` の既定は `scene-viewer,vulkan` です。Windows では `--features d3d12` で両 API を組み込み、`--api` で選べます。D3D12 だけを使う場合は次のようにします。

```powershell
cargo build --locked --release -p renderer-scenes --bin scene-viewer --no-default-features --features scene-viewer,d3d12
```

`scene-film` が追加するレイトレーシング撮影には Vulkan が必要です。
[固定カメラの可視性試験](../../examples/renderer-scenes/tests/visibility.rs)は `SASHIKO_VISIBILITY_PACKAGE` にクック済みシーンのディレクトリを指定して実行します。
`view-0` の 3840 × 2160 画像から左上 (930, 1340) の 128 × 128 領域を使います。
画面外から影を落とす配置と、描画から除ける配置の両方があるシーンを選んでください。
元の Landscape の overview に加え、Sponza の回廊でも確認できます。後者は試験用コピーの `scene.json` で
`settings.views.gallery` と同じカメラを `settings.views.view-0` にも設定します。確認時の `shadow_resolution` は 1024 です。

```powershell
cargo test --locked --release -p renderer-scenes --no-default-features --features scene-viewer,vulkan,development-validation --test visibility -- --ignored --test-threads=1
```


<a id="camera-display"></a>

## ゲームカメラの露出

シーンビューアの既定の 3D ウィンドウは、自動露出、補正 0 EV、Khronos PBR Neutral で起動する。シーンビューアの `E` は現在の露出を固定・解除し、`[` と `]` は補正を 1/3 EV ずつ変える。`F12` で画像と同名の `.display.json` を保存する。撮影時の測光方式・固定状態・補正・実効倍率と、同じ露出を再現する固定 EV が入る。

標準材質はシーン色を RGBA16F に格納する前に露出を掛ける。自動露出の範囲は −24〜+4 EV。線形フィルムの撮影・測光は格納倍率 1 で描画する。既存のシーンパッケージを使う場合は、標準シェーダーを更新してから開く。

パッケージ直下の `display.json` でプロジェクトの表示を指定できる。次の例は AgX で自動測光する。固定するときは `"fixed_ev": 1.0` のように倍率の対数を指定する。+1 EV は倍率 2 に相当する。エンジンからはカメラの `StandardConfig.display` に `CameraDisplay` を渡す。

```json
{"curve":"agx","compensation_ev":0}
```

AgX の参照は Blender 4.5 の AgX Base sRGB、追加 Look なし。AgX の原案は Troy Sobotka、Blender の構成は Zijun Eary Zhou らによる。原本 LUT はプロジェクトの素材として指定する。Blender の配布データにある `AgX_Base_sRGB.cube` を次のように変換する。パッカーが原本、レンダラーが生成物の SHA-256 を確認する。読み込みは初期化時に一度だけ行う。原本に独立した再配布ライセンスを確認できなかったため、このリポジトリはパッカーとシェーダーを配布する。[固定した Blender の設定](https://github.com/blender/blender/blob/v4.5.0/release/datafiles/colormanagement/config.ocio)・[対応する LUT](https://github.com/blender/blender/blob/v4.5.0/release/datafiles/colormanagement/luts/AgX_Base_sRGB.cube)

```powershell
python tools/sashiko-asset-cook/shaders/pack_agx.py AgX_Base_sRGB.cube PACKAGE/agx-base.rgba16f
scene-viewer PACKAGE a --display-capture game.png
scene-viewer PACKAGE a --display-capture game.display.json reproduced.png
```

線形 RGBA16F の測光画像は `scene-viewer --api vulkan PACKAGE VIEW --meter WIDTH HEIGHT OUTPUT forward|deferred [TIMED_FRAMES [DISPLAY_RECIPE.json]]` で保存できます。
比較撮影には従来の `--capture`、物理量には `--film` または `scene-viewer` の `--meter` を使える。歩行中の露出と GPU 時間は `--display-route route.json fps forward|deferred recipe.json report.json` で採取できる。GPU 時間だけを比較するときは同じ引数の `--timing-route` を使い、フレーム別の露出レポートを省く。`--display-route-rgba route.json fps` は同じ経路のゲーム表示を動画エンコーダーに渡す。各フレームの時刻と順応の経過時間は指定した fps で決まる。[実機検証](../verification/renderer.md#camera-display)
