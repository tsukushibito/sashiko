# Examplesの実行と選び方

リポジトリのルートでコマンドを実行します。RustとC/C++のセットアップは
[必要なツール](development.md#必要なツール)、GPUの検証設定は
[製品・開発用の検証設定](development.md#validation-settings)を参照してください。

<a id="echoes-of-the-valley"></a>

## 残響の谷を遊ぶ

Windows 11 x64 の短編三人称アクションです。すでに `echoes-of-the-valley-win64.zip` があれば、すべて展開し、`echoes-of-the-valley.exe` を開きます。隣の `valley` フォルダーにデータが入っています。起動時のダウンロードはありません。標準は D3D12、1920×1080 です。`--vulkan`、`--small`（1280×720）、`--fxaa`、`--mute` を組み合わせられます。

キャンプから花道をたどり、どちらの遺跡からでも調べてみてください。道しるべで次の目的地の方角と距離を確認できます。操作方法はタイトルと休息画面からも見られます。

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

Windows の Rust MSVC と Python 3.11〜3.12 を用意し、Git LFS のフォントと標準シェーダーを取得しておきます。以下の PowerShell の例では生成物をメインチェックアウトの課題別ディレクトリに置きます。

```powershell
$run = Join-Path (Split-Path (git rev-parse --path-format=absolute --git-common-dir)) "task-runs/sashiko-h0nu.9"
python -m pip install -r tools/echoes/requirements.txt
python -B tools/echoes/prepare.py $run --run
```

[素材表](../../examples/echoes-of-the-valley/sources.json)の URL から初回のみ取得し、SHA-256 が一致した原本を `source` に保存します。地形・植物には [Poly Haven の CC0 素材](https://polyhaven.com/collections/namaqualand)を使います。加工内容と書体の情報は[クレジット](../../examples/echoes-of-the-valley/CREDITS.txt)を参照してください。再作成時の `--offline` はキャッシュの不足・不一致をエラーにします。UI の文字とシェーダーだけを更新する場合は `--ui-only` を指定します。

```powershell
python -B tools/echoes/package.py $run --with-editor
```

このコマンドで素材の準備、release ビルド、依存ライブラリの表示とライセンスの収録、ZIP 内全ファイルの照合を行います。出力は `$run/windows` と `$run/echoes-of-the-valley-win64.zip` です。既存の成果物を保持するため同名の出力がある場合は新しいディレクトリを指定してください。パッケージ作成時の `--offline` には Cargo の依存クレートも必要です。

<a id="world-drawing"></a>

### 「残響の谷」で植生の描画と区画転送を比べる

以前の素材ディレクトリを使う場合も `prepare.py` を実行して、同じ版の PBR シェーダーと、独立した LOD 履歴を使う植生シェーダーを揃えます。素材の原本があれば `--offline` を使えます。

| 引数 | 追加の草木の扱い |
|---|---|
| `--world gpu`（標準） | GPU で表示範囲、LOD、密度を判定し、材質と LOD ごとにまとめて間接描画します。 |
| `--world cpu` | 同じ草木と描画方式で表示判定を CPU に移します。 |
| `--world hiz` | GPU 判定に現在の深度による遮蔽を追加します。 |
| `--world off` | 追加の植生レイヤーを省きます。既存の草、花、岩、樹木は残ります。 |

```powershell
$run = Join-Path (Split-Path (git rev-parse --path-format=absolute --git-common-dir)) "task-runs/sashiko-h0nu.6.3"
python -B tools/echoes/prepare.py $run
cargo build --release --locked -p echoes-of-the-valley --features capture,editor
foreach ($mode in "cpu","gpu","hiz","off") {
    ./target/release/echoes-of-the-valley.exe --assets "$run/game" --user "$run/player" --mute --tour --stride 2 --frames 360 --gpu-profile --world $mode
}
```

Vulkan では起動引数に `--vulkan` を加えます。配布版の高速移動の比較には `--tour --stride 16 --mute`、等速には `--tour --stride 1 --mute` を使い、同じ API と解像度で提示間隔を比較します。`--gpu-profile` は計測のため提示ごとに GPU を待ちます。通常プレイの体感と長いフレームの調査はこの指定を外します。`capture` では最初の 120 フレームを除いた最長フレームについて、ゲーム更新、シーン・音、描画・提示の時間を表示します。メモリを調べる場合は `memory-profiling` を追加し、`--memory-start 480 --frames 720` のように読み込み後の区間を指定します。[実機での比較](../verification/current.md#world-drawing)

<a id="camera-post"></a>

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

[ゲームへの組み込み](../design/game-engine.md#camera-post)・[実機検証と処理時間](../verification/current.md#camera-post)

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
| 木・岩・低木を選び向きと大きさを調整する | C で種類、Q で 45 度回転、R で倍率 1〜4 |
| 配置する、近くの追加物を消す | Space または Enter、X で 3 m 以内の追加物を一つ削除 |
| 取り消す、やり直す | Z、Y |
| 地形と配置を保存する、再読込する | P、L。終了前に P で保存してください |
| 編集とプレイを切り替える | M。編集中は物語が止まります |
| 区画の状態を見る | V。色の付いたマスが衝突用の地形、水色の下線が詳細な地表などの転送が終わった区画、橙が旅人、白がカーソルと追加物です |

試すときは起動直後に T を押し、Space を何度か押して丘を作ります。Z で直前の状態に戻せます。地形の格子は 2 m 間隔で、最大 8,192 点、元の標高から上下 12 m まで編集できます。遺跡や昇降台の周辺などではブラシの一部または全部が効きません。転送が終わるまでは簡略化した地面が見えます。

木や岩などを追加できるのは 32 個までです。街道や遺跡では木や岩を置けない場所があります。地形と配置の保存先はユーザーディレクトリの `layout/data.json` です。通常版を `echoes-of-the-valley.exe --layout` で起動すると、保存した地形と配置で遊べます。編集した谷の進行は `playtest` に保存し、通常の `journey` と分けています。`--user` を使うときは両方に同じパスを渡してください。

### 通しプレイを再現する

GPU なしで以下を実行できます。自動操作はプレイヤーと同じ固定更新に移動・共鳴などの入力を渡します。二度目は保存した入力を読み、帰還と完了 tick を確認します。`--record` は新規ファイルを指定します。`--layout --record` なら地形の差分と追加物の配置も記録します。再生時は `--replay` だけで記録時の地形と配置を復元し、ディスク上の配置には書き込みません。`--layout` も指定した場合は、現在の配置と記録が一致しなければ開始前に停止します。

```powershell
New-Item -ItemType Directory -Force $run
cargo run --locked --release -p echoes-of-the-valley -- --record "$run/route.json"
cargo run --locked --release -p echoes-of-the-valley -- --replay "$run/route.json"
cargo test --locked --release -p echoes-of-the-valley
```

Windows の実画面では `cargo run --locked --release -p echoes-of-the-valley --features capture -- --assets "$run/game" --tour` で開始します。逆順なら `--east-first` を付けます。`--tour` の代わりに `--replay "$run/route.json"` も使えます。自動操作では旅の記録を上書きしません。`--stride 16` は 1 描画につき 16 tick 進む短縮試験です。`--skip 10800 --frames 1920` は指定区間を測り、`--at 80 --shot "$run/frame.png"` は画面を保存します。撮影と性能測定は分けてください。[構成と制約](../design/open-world-action.md#echoes)・[実機の結果](../verification/current.md#echoes)

標準設定と `--fxaa` の両方で、空、遠景の霞、風で動く雲に[共通の大気モデル](../design/open-world-action.md#大気散乱)を使います。軽くしたいときは `--clear-sky` で体積雲だけをオフにできます。以前の素材から更新する場合は `prepare.py` を再実行して新しいシェーダーを用意してください。

`capture` ビルドでは `--look-up` でタイトルの視点を空に向けられます。`--gpu-profile --frames 360` を付けると、終了時に各フレームの描画グラフの GPU 時間（ns）と描画回数を出力します。計測専用に提示ごとに完了を待つため、通常のフレームレート測定や撮影とは分けてください。`capture,editor` では `--editor --sculpt-preview` で半径 12 m の隆起を 3 回試せます。自動保存はしません。

初期区画の転送が進むか確認するには、`capture` ビルドを `--small --frames 250 --check-camp` で起動します。タイトル画面を動かさずに待ち、周囲 6 区画と共用の花モデルが揃わなければ失敗します。Vulkan は `--vulkan` を追加してください。

<a id="game-vfx"></a>

## GPU パーティクル・軌跡・デカールを試す

「残響の谷」のデスクトップ版は標準で VFX を表示します。歩くと砂埃と足跡が残り、回避中は残光が伸びます。紋章の近くで共鳴すると光が広がり、取得すると HUD にも光が走ります。同じ入力で比較するには起動時に `--no-vfx` を付けます。従来の共鳴範囲と操作案内はどちらでも表示します。

色や粒子数を調整するには準備済みの `game/vfx.json` を編集して再起動します。再配布する値は[元の定義](../../examples/echoes-of-the-valley/vfx.json)に保存してください。古い素材を使っている場合は `python -B tools/echoes/prepare.py $run --offline --ui-only` で定義、アトラスとシェーダーを更新します。アトラスは[準備ツール](../../tools/echoes/prepare.py)が手続き的に生成します。

[検証シーン](../../examples/renderer-scenes/src/bin/vfx.rs)は外部のゲーム素材なしで起動できます。以下は Windows での例です。出力先の `$run` は既存の作業用ディレクトリに合わせてください。

```powershell
cargo run --locked --release -p renderer-scenes --no-default-features --features vfx-scene,d3d12,memory-profiling --bin vfx -- --particles 10000 --shot "$run/vfx.png"
cargo run --locked --release -p renderer-scenes --no-default-features --features vfx-scene,d3d12,memory-profiling --bin vfx -- --screen --d3d12 --shot "$run/ui.png"
```

既定は Vulkan です。正射影の壁への投影、移動するリボン、粒子群を描きます。`--screen` は 3D シーンを用意せず、画面座標の演出だけを描きます。発生数は 1～100,000 の範囲で変更できます。計測は先頭 120 フレームを除いた 240 フレームです。メモリ量を比較するときは画像保存用の読み戻し領域を省くため `--shot` を外してください。

[ゲームに組み込む](../design/game-engine.md#game-vfx)・[性能と検証範囲](../verification/current.md#game-vfx)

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

D3D12 では機能名と引数の `vulkan` をともに `d3d12` にする。`--window` を省くと、固定座標の押下、共有 HP、両画面のラベル変化、遮蔽と満タンを実機で検査する。`--capture-dir <保存先>` を付けると初期画面、HUD 操作後、端末操作後、遮蔽時の PNG を保存する。初版の API と検証範囲は[GUI 設計](../design/gui-framework.md)・[実機結果](../verification/current.md#gui-hud-terminal)を参照。

<a id="budget-scene"></a>

## Lucy と実シーンのライトマップ

新ベイカーは既定で表面照度の各ページに BC6H 圧縮を試す。RGBA32F で比較する場合は `"bc6h": false` を指定する。`max_surface_bytes` を省略すると表面全体の容量上限はなく、必須の `texels_per_metre` と受光面積からページを決める。Namaqualand は 232,755,648 B を上限に指定している。この上限は余白・配置表を含む非圧縮ページの見積もりと、実際に格納する全ページの両方に適用し、超過するとベイクを終了する。アトラスの一時ファイル、描画メッシュ、拡散・反射プローブは別会計。詳細な受光面に使う素材UVは自動判定される。[32 texels/m の容量](../verification/current.md#scaled-lightmap-pages)・[8 texels/m での3視点の画質](../verification/current.md#compact-namaqualand)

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
python tools/lightmap/scene_quality.py $atlas --output "$out/surface-quality.json"
```

4シーンの標準ベイクは1,024サンプルで、間接光と静的直接光の補間誤差をそれぞれ10%まで許容してチャート密度を選ぶ。面積に応じて測定点を追加し、密度決定後に独立系列で再測定する。チャートは90度回転を許してページに詰める。`texels_per_metre` は密度探索の起点で、既定は4 tex/m。標準設定は上記のレシピで有効になる。[Lucyの配置と画質](../verification/current.md#surface-chart-packing)

許容誤差を5%にするには `"surface_error_target": 0.05` を指定する。密度別面積、未達面積、実際に使った判定条件と計測秒数は `atlas.json` の `surface_error_target` に記録する。`max_surface_bytes` を超える場合は、本ベイク前に必要容量・格納見積もり・ページ寸法別の枚数を表示して終了する。[密度と容量の決定方法](../design/lightmap-baker.md#surface-error-target)

比較用に `surface_error_target` を省略し、`"adaptive": false` で面積比例、`"adaptive": true` で従来のページ内探索を選べる。後者と明示的な誤差目標の併用は入力エラーになる。旧版と新版は同じシーン、視点、露出設定で撮影する。カメラ参照は Blender の Python で `tools/lightmap/scene_cycles.py <source.gltf> <package> <output> <view>` を実行する。生成した2枚の線形 EXR とビューアーの PNG を `tools/lightmap/scene_camera_quality.py <package> <capture.png> <seed17.exr> <seed41.exr> --control <previous.png>` に渡すと、共通の AgX 変換を使った前景 RGB の誤差が得られる。[実測値と比較画像](../verification/current.md#four-scene-lightmaps)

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

<a id="standard-daylight"></a>

## 標準ビューアーで Bistro と Sponza を歩く

Namaqualand と同じクッカーと `scene-viewer` で、太陽 VSM、表面ライトマップ、L2 照度プローブ、局所反射、FXAA を使う昼光シーンを作る。表示は Blender AgX Base sRGB と自動露出。クック時に Blender 4.5 の固定 LUT を取得する。オフラインでは環境変数 `SASHIKO_AGX_CUBE` に原本の絶対パスを指定する。Bistro の店先と通り、Sponza の回廊と中庭を撮影した。[4 視点の画像と測定結果](../verification/current.md#standard-daylight)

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
python -B tools/renderer-scenes/prepare_standard.py bistro "$out/bistro" --cook $cook
python -B tools/renderer-scenes/prepare_standard.py sponza "$out/sponza" --sponza-source "$out/khronos/Models/Sponza/glTF" --cook $cook --backend d3d12 --backend vulkan
```

ベイク前のクックだけを反復・計測するには次のコマンドを使う。[Bistro の初回・照明変更時の所要時間と圧縮画質](../verification/current.md#bistro-scene-cook)

```powershell
python -B tools/renderer-scenes/prepare_standard.py bistro "$out/bistro" --scene-only --cook $cook --timings "$out/bistro/timings.json"
```

次回も同じ出力先を使うと、`scene-cache/` からメッシュ・材質・画像を再利用する。`--cache DIR` で別の保存先を指定できる。配布するのは `scene/`。プロジェクト起動では clone の共有変換ストアを使うので、照明を変更して別の作業ツリーでシーンを組み直す際にも利用できる。

シーンの BC1・BC3・BC5 圧縮には既定で GPU を使う。GPU を利用できない環境や圧縮に失敗した場合は CPU に切り替える。画像の並列数はプロセスが利用可能な論理 CPU 数に合わせ、画像数を上限にする。`--image-workers N` でメモリ使用量や並列数を調整できる。GPU 使用時もデコードとミップ生成は CPU で並列実行する。CPU 固定は環境変数 `SASHIKO_TEXTURE_ENCODER=cpu`、GPU 必須は `gpu`、自動選択は `auto`。クッカーの `scene-texture-encoder` コマンドで選択結果を確認できる。

`--gpu-batch-mib N` で、1回の GPU 送信にまとめる画像の作業量を MiB で指定する（既定 128）。入力の全ミップ、圧縮出力、読み戻しを合算し、準備済みの画像から残容量に収まる組み合わせを選ぶ。追加の枚数上限は `--gpu-batch-images N` で指定でき、`1` で画像別送信と比較できる。キャッシュが空のときの実際の送信回数・枚数分布は計測 JSON の `gpu_batches.submissions` と `images_per_submission` に記録する。`peak_working_bytes` は最大バッチの推定作業バイト数、`readback_wait_s` は送信後の読み戻し待ちの合計秒数、`image_wall_s` はキャッシュ処理を含む画像工程の経過秒数。[Bistro のバッチ別計測](../verification/current.md#bistro-gpu-batches)

`timings.json` の `texture_encoder` は実際に使ったエンコーダー、`fallback_reason` は CPU への切り替え理由。`gltf_to_publish_s` は glTF 読み込みからシーン公開までの経過秒数、`stages_s` は工程別の作業秒数で、画像処理ではワーカー間の合計。画像変換 `image` の内訳は `decode`、`mips`、`bc_compress`。変換と再利用の件数は `conversions` に保存する。キャッシュ照合には変換器・入力内容・変換条件を使い、ヒット時に格納済みオブジェクトの内容ハッシュを検証する。

`stages_s.mesh_material_placements_wall` は画像工程が終わってからメッシュ・材質・配置を組み立てる区間の経過秒数。glTF の `scene` に `--timings` と `--cache` を指定すると、`serial_cache_s` にメッシュ・材質別の内訳も出力する。`prepare_inputs` はメッシュ属性・インデックスなどの入力ハッシュ生成を含む。`cache_object_publish`、`recipe_publish`、`output_object_publish` は保存先別の経過秒数で、`write_all`、`sync_all`、`rename` はその内数。実行されなかった操作のキーは省略する。[Bistro の実測](../verification/current.md#bistro-serial-cook)

太陽に正対した面の照度は両シーンとも **100,000 lx**。晴天モデルは Hošek–Wilkie 1.4a、大気混濁度 3、地表反射率 0.2。元の太陽方向を保つため、Sponza の太陽高度は約 69°、Bistro は約 29° になる。円盤の分光放射輝度を CIE 1931 の等色関数で積分し、直射が指定照度になるよう太陽と空の両方に同じ校正倍率を掛ける。下半球は太陽と空に照らされた水平な拡散地面として扱う。背景にだけ太陽円盤を入れ、照明・反射の環境マップには円盤周辺の明るい空を残す。アセットには半精度の格納倍率を記録し、描画・ベイク時に物理単位へ戻す。

通常のクックには同梱のモデル係数を使う。再生成する場合は pbrt-v4 の `20e41fd83789f12550e2c31b2047898c9e20e46c` をチェックアウトし、Clang と NumPy が使える環境で `python tools/renderer-scenes/fit_daylight.py PBRT_CHECKOUT` を実行する。クック後に `python tools/renderer-scenes/verify_daylight.py sponza PACKAGE`（または `bistro`）で背景円盤の直射法線照度と照明マップの水平面天空照度を再測定できる。[モデルの原典](https://cgg.mff.cuni.cz/projects/SkylightModelling/)・[モデルのライセンス](../../tools/renderer-scenes/daylight-LICENSE.txt)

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

レシピは元の三角形と配置を使い、静的受光面を基準密度 32 texels/m でベイクする。
`lighting_bake.rays_per_texel` はライトマップの各テクセルで積分するレイ数（正の整数、既定 1024）。Sponza と Bistro はこの既定値を使う。試作では明示的に小さい値を指定できる。[1024 レイの画像とベイク時間](../verification/current.md#standard-probe-reuse)

ライトマップの密度、照度プローブ、反射プローブは個別に設定する。マスク材質は照度プローブで受光する。Bistro は昼光用に元のローカルライトを外す。変換元の ORM の R が全域で黒いため、Bistro の照明プロファイルに従いマテリアル AO の強度を 0 にして G の粗さと B の金属度を使用する。Sponza は接線が退化した 4 プリミティブの接線を MikkTSpace で再生成する。プレビューの配置別検査は `coverage.json` に保存する。

Lucy、Bistro、Sponza、Namaqualand は同じ自動配置を使う。既定の拡散・反射プローブの合計予算は保存32 MiB、GPU常駐ピーク64 MiB。変更する場合は通常のレシピの `lighting_bake.probe_budget`、面積予算ベイカーのレシピでは直下の `probe_budget` に、たとえば `{"stored_bytes": 16777216, "resident_bytes": 33554432}` を設定する。必要なプローブ数はシーンから求め、反射は描画時に最大32個を常駐させ、各地点で最大4個を混ぜる。

既存の表面ページを保ってプローブを更新するには、元の `lighting-inputs` を持つパッケージで `sashiko-asset-cook bake-probes <package> <lighting-recipe>` を実行する。プローブで受光する不透明物を含むシーンでは、通常のクック時と同じ `probe_primitives` を渡す。初回のログには保存量、GPUペイロード、キャプチャ数と常駐枠数が出る。照明・形状・材質・予算を保って表面設定やカメラだけを変更すると `joint probes: reused` で再利用できる。

`supported` で `repair` を有効にすると、登録視点から見える材質の鏡面反射も評価し、同じ個数予算の中で候補を入れ替える。暗い客席やひさしを重視する場合は、そこが見える視点をシーンに登録して再ベイクする。[Bistro の手調整と自動配置を同じ予算で比較](../verification/current.md#bistro-reflection-fit)

<a id="namaqualand"></a>

## Namaqualand の岩場と花畑を歩く

Poly Haven の Blender シーンから岩場・花畑・遠景の低木を含む区画を作る。素材は CC0。配布ページの「Download the Blender Scene」から取得できる。公式 UE5 ショーケースは景観の比較に使う。[公式素材](https://polyhaven.com/collections/namaqualand)・[ライセンス](https://polyhaven.com/license)・[ショーケースと画像](https://www.fab.com/listings/295ed897-fe78-4711-a583-d9b80fde554a)

### Windows配布版

Windows 11 x64 と D3D12 対応 GPU で、ローカル配布の `Start-Namaqualand.exe` と `namaqualand-v1-win64.zip` を同じフォルダに置き、EXEを起動する。初回は約643 MiBのZIPのSHA-256を照合し、約1.25 GiBのシーンとビューアを `%LOCALAPPDATA%\Sashiko\Namaqualand` に展開する。次回はローカルキャッシュから起動するためZIPは不要。RTX 3060の既存Windows環境で空のキャッシュを指定し、別の作業フォルダから初回の展開と3フレームの表示・終了まで14.34秒、ZIPを置かない場所から再起動して6.59秒だった。初回からネットワーク接続・Python・手動展開は不要。比較機はRTX 3060 12 GB。既定はD3D12で、Vulkanには `Start-Namaqualand.exe --vulkan` を使う。素材の出典・改変・利用条件はZIPの `attribution.json`、依存ライブラリは `notices/` に収録した。

配布担当者は本節の手順で構築した歩行シーンと製品構成のビューアから、次のコマンドでローカル配布用の新規フォルダを生成できる。

```powershell
python -B tools/namaqualand/package_windows.py "$vsm" target/release/scene-viewer.exe namaqualand-v1 "build/tasks/sashiko-ief4.11/Namaqualand-v1"
```

### アプリに組み込む

メッシュと画像を段階的に読む開発用シーンは、固定常駐の歩行パッケージから新しい出力先へ生成する。既定では最低詳細の画像は最長辺512 px、原型の追加予算は768 MiB・40件、転送予算は1回32 MiB。動作の比較には両パッケージに同じカメラ経路を渡す。ストリーミング版への変換と Windows 用 ZIP の作成は、元の `display.json` と、AgX を選んだ場合の `agx-base.rgba16f` を引き継ぐ。

```powershell
python -B tools/namaqualand/prepare_stream.py "$vsm" build/tasks/sashiko-ief4.10/stream --route examples/renderer-scenes/assets/namaqualand/walk.json
target/release/scene-viewer.exe --api d3d12 build/tasks/sashiko-ief4.10/stream rock --walk-route examples/renderer-scenes/assets/namaqualand/walk.json
```

既存アプリが所有するWindowsウィンドウを `DisplayScene::window` に渡す。次のコードは作成済みイベントループの描画ハンドラーで使う公開APIを示す。`pose` はパッケージの名前付きビューまたはアプリから渡した `PerspectiveView`、`extent` はクライアント領域のピクセル寸法。

```rust
let (mut scene, mut renderer) = DisplayScene::window(
    &package, "rock", extent, window.clone(), backend,
)?;
let pose = scene.settings.views["rock"];
renderer.set_camera(pose.camera(extent, [0.02, 1500.0])?.camera);
scene.advance_streaming(&mut renderer, &pose, extent[1], false)?;
renderer.draw(|frame| {
    scene.select_lods(&pose, frame.scene_view().extent[1]);
    scene.draw(frame)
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
& $python tools/namaqualand/export.py "$source/Namaqualand.blend" "$task/gltf"
& $python tools/namaqualand/prepare.py $task "$source/textures/rogland_sunset_8k.hdr" .tools/namaqualand-meshopt/node_modules/meshoptimizer
cargo build --locked --release -p sashiko-asset-cook -p renderer-scenes --features sashiko-asset-cook/bake-vulkan,renderer-scenes/scene-viewer --bin sashiko-asset-cook --bin scene-viewer
$cook = "target/release/sashiko-asset-cook.exe"
& $cook scene "$task/gltf/section.gltf" "$task/scene-only.json" "$task/package"
& $cook bake-budget "$task/package" "$task/budget.json" "$task/atlas"
& $cook attach-budget "$task/package" "$task/atlas"
target/release/scene-viewer.exe "$task/package" rock --walk-route examples/renderer-scenes/assets/namaqualand/walk.json
```

旧方式の全域1024レイ版を再現する場合は生成した `recipe.json` を使い、`sashiko-asset-cook bake-lighting PACKAGE RECIPE`、`python tools/shaders/pack_agx.py --package PACKAGE` の順に実行する。Vulkan 対応クッカーを使い、ベイク済み形状・FXAA・VSM・AgX に対応したシェーダーをパッケージに配置して `scene-viewer --api vulkan PACKAGE rock --display-capture rock.png` で撮影する。

Namaqualand の植物は、太陽の直射光と影を描画時に計算し、間接光の拡散成分を照度プローブから、環境の鏡面反射を反射プローブから受ける。地形と岩は表面ライトマップを使う。植生の受光指定をベイカーに渡し、照度の分割と反射の配置には共通の容量上限を使う。[花・葉の同視点比較](../verification/current.md#namaqualand-vegetation-lighting)

R で30秒の固定経路と自由移動を切り替える。Home で初期視点に戻り、L で通常と最高詳細を切り替える。F12 で現在のカメラの PNG を作業ディレクトリに保存する。自由移動では WASD で前後左右へ移動し、矢印キーで視線を変える。Esc で終了する。静止画の視点名は `rock`、`flowers`、`vista`。最高詳細は書き出した各配置の元形状、通常は同じ位置・材質・テクスチャで距離に応じて簡略形状を使う。どちらも対象資産を起動時に常駐させる。

```powershell
$viewer = "target/release/scene-viewer.exe"
& $python tools/namaqualand/measure.py $viewer $task --mode still
& $python tools/namaqualand/measure.py $viewer $task --mode timing
& $python tools/namaqualand/measure.py $viewer $task --mode profile
& $python tools/namaqualand/measure.py $viewer $task --mode movie
& $python tools/namaqualand/compare.py "$task/evidence"
```

NVIDIA GPU を使い、計測中はほかの GPU 作業を止める。各モードで VSync 無効・1920×1080 のウィンドウを開き、1周ウォームアップした後に3周測る。`profile` は別走行で GPU タイムスタンプを有効にする。動画は同じ時刻を 24 fps で記録する。対話表示のフレーム時間は `timing` に保存する。`package` は再生用で、`gltf` と `*.rgb8` は変換・比較用の中間データ。結果を保存した後は元の ZIP とレシピから再生成できる。[実機検証と成果物](../verification/current.md#namaqualand)

<a id="lighting-bake-volumes"></a>

### ライトマップを全面ベイクし、必要な場所の密度を上げる

シーンのクックレシピに `"lighting_bake": {}` を指定すると、全配置が対象になる。Namaqualand の `prepare.py` は既定でこれを設定し、地形・岩をライトマップ、植生を照度プローブに割り当てる。独自の元設定は `--settings <設定.json>` で渡せる。汎用の設定では不透明面がライトマップ、アルファマスク・ブレンド面がプローブ受光になる。動かす不透明物は `probe_primitives`、地形は `terrain_primitives` に元プリミティブ番号を指定できる。ベイクには静的に配置した形状を用いる。

反射プローブは設定を省略すると、シーン全体の受光面で予測した反射誤差に応じて影響範囲と配置数が決まる。歩行できる建築シーンで登録カメラを優先する場合は、次のように `lighting_bake.reflection_probes` を明示する。

```json
{"lighting_bake":{"reflection_probes":{"method":"supported","spacing_metres":4,"max_probes":96,"resident_probes":32,"blended_probes":4,"repair":true}}}
```

`supported` は上向きの面と頭上の空間を確認し、床・壁・天井への見通しとボックスの混合重みから候補を選ぶ。シーンに登録したカメラ位置から見える面を優先し、カメラが空なら全方向の受光面を対象とする。床と天井の間に薄いスラブを検出した場所では両側のボックスを厚みの中央までに抑える。`spacing_metres` は候補探索のボクセル幅、`capture_height_metres` は床からの高さ（既定 1.5 m）、`blend_distance_metres` はフェード幅の上限（既定 0.5 m）。`max_probes` はシーン全体の配置予算（正の整数、既定 32）。`resident_probes` は描画に使う GPU 常駐枠（1～32、既定 32）、`blended_probes` は各地点の混合数（1～4、既定 4）。キャプチャごとに独立したオブジェクトを保存する。細い通路には小さい間隔を使う。ボックスは軸平行なので、すべての受光点で見通しを保証するものではない。

`floor` は床上の列ごとに配置し、`remedy` は床の有無によらず可視面積で候補を選ぶ。`repair` は独立した受光点で反射の色誤差を調べ、改善した候補を採用する。設定ブロックを省略すると入力に保存された配置を使い、それもなければ `remedy`（8 m、上限 32 個）を使う。ブロックを明示すると、その設定で自動配置する。`preview-lighting` で設定を確認し、`bake-lighting` で適用する。

照度プローブは形状の近傍に粗い八分木を作る。細分化の候補では、実際の面で試算した間接照度と、周囲のプローブから補間した照度を比べる。平面で照度が滑らかなら粗いセルを使い、入り組んだ面や、分割により照度誤差を減らせる受光面に密度を割く。アルファマスク面と `probe_primitives` に指定した面は最細分化の優先対象になる。

照度プローブは `lighting_bake.irradiance_probes` でシーン単位に設定する。`spacing_metres` はジオメトリ近傍の目標間隔（既定 0.75 m）、`sh_order` は方向表現の次数（`"l1"` は RGB 4 係数、既定の `"l2"` は 9 係数）。両方を独立して選べる。大きなシーンで目標間隔に届かない場合は、八分木の `max_depth`（既定 5、範囲 0～10）も調整する。変更後は再ベイクする。`preview-lighting` は省略時の値を補って表示する。

旧方式の `bake-lighting` 用の Bistro・Sponza・Namaqualand レシピは、静的な受光面の光の変化に応じて 8・16・32 texels/m を割り当てる。3シーンとも表面ベイクは 1024 rays/texel を使う。配置後の実表面積を使い、非均一スケールとせん断も反映する。滑らかにつながる面は UV 島を共有する。L 字のように空きが大きい島は、分割後の外接矩形が余白込みで元の半分未満になる場合に面の辺で分ける。細長い島の向きと配置幅を調整し、別の島との間にはフィルター用の3テクセルを確保する。1ページに入らない形状は分割し、元の面に沿って境界を補間する。高さ場には傾斜を考慮した XZ 投影を使い、投影で面が重なる箇所は島に展開する。植生などのプローブ受光指定と材質テクスチャの UV はそのまま使う。

この旧方式では適応密度が既定。`lighting_bake.adaptive_surface_density` を `false` にすると固定密度を使う。実寸密度 `texels_per_metre` を上限に、その 1/4・1/2・等倍を使う。上限32なら8・16・32 texels/m。品質範囲の倍率は上限に掛かる。本ベイクの `rays_per_texel` はどの密度でも共通。適応モードでは `preview-lighting` も予備ベイクを実行し、`adaptive_surface_density.front_area_m2_by_tier` に粗い順の表面積、`pilot_points` と `additional_points` に初回・追加の受光点評価数を出力する。`surface_audit.placements` の目標密度と実測値で局所の割り当てを確認できる。

不透明な面が材質境界をまたいで閉じ、外向きで内部に視点を含まないと判定できる部分は表面だけをベイクする。布・ひさしなど開いた両面材質や判定の曖昧な部分は両面を持つ。反射プローブとレイの遮蔽には分割前の形状を使う。

保存時に間接照度の RGB を BC6H へ圧縮し、24 ビットの方向別遮蔽値を 8×8 テクセル単位で可逆圧縮する。一定値・パレット・生の24ビット値をタイル単位で選ぶ。BC6H の上限を超える受光矩形は、表裏の外周も含めて RGBA32F で保存する。通常の矩形と同居するページは、分けたほうが小さくなるときだけ2ページに分ける。圧縮に利点のないページは RGBA32F を使う。`preview-lighting` は圧縮可能な場合の下限・上限を `surface_min_bytes`・`surface_bytes` に、全ページを非圧縮にした場合の容量を `surface_rgba32f_bytes` に出力する。`surface_audit` で各配置の LOD ごとの面積密度、UV 重なり、表裏の矩形数を確認できる。保存時に分けた分だけページ数はプレビューより増える。ベイクログには、実際のページ数を `Stored surface pages`、保存バイト数を `Surface page objects` として表示する。[3シーンの計測](../verification/current.md#metric-sky-visibility)

新しく生成する表面ページでは、通常クッカーと面積予算ベイカーの両方で `rough_reflection_lightmaps` が既定で有効になる。旧動作と比較する場合は、通常のレシピの `lighting_bake` または面積予算レシピの直下で `false` を指定する。静的面でベイクした間接照度を使い、粗い鏡面反射の明るさを抑える。標準材質の AO 強度と発光係数がともにゼロの面が対象。鋭い反射を保つため、粗さ 0.25 から徐々に補正する。[Bistro 店先での効果と容量](../verification/current.md#bistro-storefront-lighting)

次の例では照度プローブを 1.5 m・L1 にし、歩行エリアの表面ライトマップだけを高精細にする。座標とタイル幅はワールド空間のメートル、Y が上。重複する範囲では最大倍率を使う。密度を省略した場合、適応モードの上限は 32 texels/m、固定モードは 16 texels/m。地形の既定タイル幅は 16 m。地形では交差するタイル、岩などでは交差する配置全体の解像度が上がる。

```json
{
  "lighting_bake": {
    "irradiance_probes": {"spacing_metres": 1.5, "sh_order": "l1"},
    "texels_per_metre": 16,
    "tile_metres": 16,
    "volumes": [{"name": "Walk", "min": [-4, 2, -6], "max": [6, 10, 9], "multiplier": 2}]
  }
}
```

```powershell
$cook = "target/release/sashiko-asset-cook.exe"
$viewer = "target/release/scene-viewer.exe"
& $cook preview-lighting "$task/package" "$task/recipe.json"
& $viewer "$task/package" vista --edit-lighting "$task/recipe.json"
& $viewer "$task/package" vista --preview-lighting "$task/recipe.json" "$task/lighting-preview.png"
& $cook bake-lighting "$task/package" "$task/recipe.json"
```

エディターには Python・Tk と Pillow が必要。左に名前付き視点、右に XZ 平面上の配置境界、下部に表面ページ数と容量を表示する。New で追加し、数値入力または平面図でドラッグして移動、Shift＋ドラッグでサイズ変更できる。Apply で見積もりを更新し、Save で CLI と共通の JSON に保存する。Reload でディスクの設定を読み直す。`surface_budget_bytes` を指定すると、超過時は必要容量を確認して設定を調整できる。単位は表面ライトマップのバイト数で、プローブやメッシュなどは別途常駐する。同じ作業パッケージで再ベイクするときは `lighting-inputs/` と `objects/` を保持する。初回に照度・反射プローブを保存し、以後は入力が一致した種類だけを再利用する。表面のレイ数や密度だけを変えた場合、自動配置ではログに `joint probes: reused` と表示される。Vulkan Ray Query 対応のクッカーは `cargo build --release -p sashiko-asset-cook --features bake-vulkan` で作成できる。

GPU がないビルドマシンや再現試験では環境変数 `SASHIKO_BAKE_BACKEND=cpu` を指定できる。通常ビルドは CPU、`bake-vulkan` 付きのビルドは自動選択を既定とする。GPU の Ray Query を必須とする実機検証では `SASHIKO_BAKE_BACKEND=vulkan-rt` を指定する。

### 近距離の影を比較する

比較用パッケージには、4分割・各1024²、距離60 m、分割係数0.86のCSM、670配置のライトマップ、拡散照度プローブと27個の反射プローブを使う。上でcookした通常LODのパッケージから共通のメッシュとテクスチャを再利用し、ベイク済みデータとカメラを検証用ZIPから復元する。復元先は新しいディレクトリを指定する。ネイティブ1080pの歩行用はFXAA有効、静止画用は4K描画・2×2サンプルの線形平均用にLODの画素しきい値を2倍にしている。

```powershell
$ref = "build/tasks/sashiko-ya35.7"
git lfs pull --include="docs/verification/lighting/shadows/namaqualand-near-csm-evidence.zip"
# 保存済み影ベンチマークの画像ハッシュを再現するため、当時の空と設定を使う。
$archive = "$task/shadow-reference-tools.zip"
git archive --format=zip "--output=$archive" 5ef3142b -- tools/namaqualand assets/namaqualand
Expand-Archive $archive "$task/shadow-reference-tools" -Force
$historical = "$task/shadow-reference-source"
New-Item -ItemType Directory -Force $historical | Out-Null
Copy-Item "$task/gltf" $historical -Recurse -Force
& $python "$task/shadow-reference-tools/tools/namaqualand/prepare.py" $historical "$source/textures/rogland_sunset_8k.hdr" .tools/namaqualand-meshopt/node_modules/meshoptimizer
'{"default":"rgba8"}' | Set-Content -Encoding ascii "$task/reference-textures.json"
target/release/sashiko-asset-cook.exe scene "$historical/gltf/section.gltf" "$historical/recipe.json" "$task/reference-package" --texture-policy "$task/reference-textures.json"
python tools/namaqualand/restore_near_csm.py "$task/reference-package" "$ref/restored-walk"
python tools/namaqualand/restore_near_csm.py "$task/reference-package" "$ref/restored-stills" --mode scene
cargo build --locked --release -p renderer-scenes --features scene-viewer,d3d12 --bin scene-viewer
target/release/scene-viewer.exe --api vulkan "$ref/restored-walk" rock --walk-route examples/renderer-scenes/assets/namaqualand/walk.json
target/release/scene-viewer.exe --api d3d12 "$ref/restored-stills" b --capture "$ref/flowers-4k.png"
```

経路を測る場合は `--benchmark-route examples/renderer-scenes/assets/namaqualand/walk.json 出力.json` を使う。両APIの9視点、UE5の同一経路計測、単体植生の対照を保存している。[比較結果](../verification/current.md#near-csm)

同じベイク・カメラで太陽VSMを表示するには、上で復元した歩行パッケージを使ってVSM用マニフェストを展開する。通常のアプリでは `settings.virtual_shadows` が太陽VSMの切替設定となる。[VSMの画質・速度](../verification/current.md#太陽vsmのページ管理と受光)

```powershell
$vsm = "build/tasks/sashiko-ya35.8/restored-walk"
git lfs pull --include="docs/verification/lighting/shadows/namaqualand-vsm-evidence.zip"
python tools/namaqualand/restore_near_csm.py "$ref/restored-walk" "$vsm" --archive docs/verification/lighting/shadows/namaqualand-vsm-evidence.zip
python tools/namaqualand/partition_shadows.py "$vsm" --primitive 53 --cell-size 4 --shadow-lods 65 38 64 48 --lod-bias 1
target/release/scene-viewer.exe --api vulkan "$vsm" rock --walk-route examples/renderer-scenes/assets/namaqualand/walk.json
```

<a id="namaqualand-ue-sky"></a>

### UE5でNamaqualandの空を照明に使う

9視点の影比較用レベル `/Game/Ya35ShadowAcceptance/Anchors` と固定時刻の歩行レベル `/Game/VSMComparisonCapture/NamaqualandWalk` を用意した参照プロジェクトで実行する。エディターと撮影プロセスを閉じてから、Python Editor Script Pluginを有効にしたUE5のコマンドレットで比較用レベルを作る。

```powershell
$project = (Resolve-Path "build/tasks/sashiko-ya35/NamaqualandReference/NamaqualandReference.uproject").Path
$script = (Resolve-Path "tools/namaqualand/prepare_ue_sky_reference.py").Path
& "C:/Program Files/Epic Games/UE_5.8/Engine/Binaries/Win64/UnrealEditor-Cmd.exe" $project -run=pythonscript "-script=$script" -AllowCommandletRendering -dx12 -RenderOffscreen -unattended -nop4
```

作成直後のレベルは旧比較条件（ドームからのSky Lightキャプチャ、太陽6 lx）を再現する。接地を合わせたレベルも使用する場合は次節の手順を済ませ、最後に下記を実行する。既存の歩行・9視点・vistaレベルが更新される。基本の2レベルは `/Game/Photometry39z5/AnchorsSky` と `/Game/Photometry39z5/WalkSky`。遠景の比較には `/Game/RbzaVista/Vista`、接地を合わせた歩行には `/Game/ContactGeometry/WalkExact` を使う。

```powershell
$env:SASHIKO_NAMAQUALAND_SOLAR = (Resolve-Path "$task/solar.json").Path
$script = (Resolve-Path "tools/namaqualand/apply_ue_solar.py").Path
& "C:/Program Files/Epic Games/UE_5.8/Engine/Binaries/Win64/UnrealEditor-Cmd.exe" $project -run=pythonscript "-script=$script" -AllowCommandletRendering -dx12 -RenderOffscreen -unattended -nop4
```

背景ドームには太陽円盤を含むHDR、Sky Lightの `Specified Cubemap` には円盤を分離したHDRを指定する。Sky Lightの回転は270°で、ドームのキューブ参照方向と一致する。照度の絶対校正は行っていないため、元HDRの1単位を1 cd/m²相当とする共通スケールで比較する。[修正後の実測](../verification/current.md#namaqualand-solar)

<a id="namaqualand-contact"></a>

### Namaqualandの岩と地面を同じ形状で比較する

植物や照明を同じ視点で見比べるときは、上記の空を設定したレベルから、岩・崖・地面の19メッシュを元の詳細度で描く比較用レベルを作る。静止画には `/Game/ContactGeometry/AnchorsExact`、歩行には `/Game/ContactGeometry/WalkExact` を使う。UEでは比較用に複製したStatic MeshとFoliage Typeに元の配置を引き継ぐ。Sashikoでは同じ対象だけ簡略メッシュへの切り替えを外す。

```powershell
$script = (Resolve-Path "tools/namaqualand/prepare_ue_contact_reference.py").Path
& "C:/Program Files/Epic Games/UE_5.8/Engine/Binaries/Win64/UnrealEditor-Cmd.exe" $project -run=pythonscript "-script=$script" -AllowCommandletRendering -dx12 -RenderOffscreen -unattended -nop4
$aligned = "build/tasks/sashiko-bgq3/aligned-sashiko"
python tools/namaqualand/prepare_contact_reference.py build/tasks/sashiko-ya35.12/reduced-walk-vsm build/tasks/sashiko-ya35.5/source/WalkMeshes.gltf $aligned
target/release/scene-viewer.exe --api vulkan $aligned rock
```

Sashikoの生成先には新しいディレクトリを指定する。入力は焼き込み済みのVSMパッケージと、それと同じプリミティブ順を持つ元のglTF。撮影では植物のLOD、マテリアル、ライトマップ、プローブ、太陽とカメラの設定を引き継ぐ。[接地境界の検証と比較写真](../verification/current.md#namaqualand-contact)

生成接線の修正を含む比較には、上記の手順で接地を揃えたパッケージと、現行クッカーで同じ元glTF・レシピから生成したパッケージを使う。検証ZIPの `rebind.py` は、各メッシュについて接線wだけが変わったことを照合してからライトマップ用UVと影メッシュを対応付ける。リポジトリのルートで実行する。

```powershell
$fixed = "build/tasks/sashiko-2064"
target/release/sashiko-asset-cook.exe scene "$task/gltf/section.gltf" "$task/recipe.json" "$fixed/recooked" --texture-policy "$task/reference-textures.json"
git lfs pull --include="docs/verification/assets/namaqualand-tangent-evidence.zip"
Expand-Archive docs/verification/assets/namaqualand-tangent-evidence.zip "$fixed/evidence"
python "$fixed/evidence/rebind.py" $aligned "$fixed/recooked" "$fixed/aligned"
target/release/scene-viewer.exe --api vulkan "$fixed/aligned" b
```

旧CSM・VSM測定を復元するときは、上記の復元ツールが旧マニフェストのSHA-256に一致するメッシュを使う。[再クック前後の通常照明とワールド法線](../verification/current.md#namaqualand-tangents)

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

アセットビルドで、遮蔽・反射に参加する三角形、材質、テクスチャを `BakeScene` に登録します。`StaticReceiver::from_mesh` にインデックス付きメッシュ、元のテクセル寸法、配置の変換を渡すと、ワールド座標と配置の縮尺に対応した寸法を準備します。ワールド座標でクック済みのデータは `StaticReceiver` に直接渡せます。

```rust
let scene = BakeScene::new(occluders, materials, textures)?;
let layout = SurfaceLayout::pack(&receivers, 3)?;
let lights = [day, afternoon, dusk];
let settings = ProbeSettings::default();
let transport = scene.prepare_surface_bake(lights, settings.backend, 128)?;
let selected: Vec<_> = (0..layout.gpu_page_count()).collect();
let mut records = Vec::new();
layout.bake_gpu_pages(transport, &selected, |_, record, bytes| {
    write_blob(record.sha256(), &bytes)?;
    records.push(record);
    Ok(())
})?;
let mut probes = Vec::new();
scene.bake_probes(lights, settings)?.write(&mut probes)?;
let probe_hash = <[u8; 32]>::from(sha2::Sha256::digest(&probes));
write_blob(&probe_hash, &probes)?;
let index = SurfaceLightmapIndex::new(lights.len(), records, probe_hash)?;
publish_index(&index.to_bytes())?;
```

この例の `write_blob` と `publish_index` は配布先に応じてアプリ側が用意します。前者は SHA-256 に対応する不変のバイト列を書き出し、後者は必要なページとプローブの確定後に索引を公開します。ハッシュ計算には `sha2::Digest` を使います。レイアウトを固定してページを再ベイクする場合は `selected` に対象ページの番号だけを渡し、対応する索引レコードを差し替えます。プローブは独立して生成できます。光源や遮蔽物の変更が影響する範囲はビルド側で判定します。

固定照明には `day` を直接渡します。表裏を描く受光面には `double_sided: true` を指定すると、それぞれの向きで焼きます。透過マスクの判定には材質 UV とアルファカットオフを使います。ページの予算を検査する場合は `SurfaceLayout::new(&receivers, 2048, 3, Some(texel_budget))?` を使います。全配置の収録に足りなければ必要なサイズとページ数を返します。単一の配置の UV 矩形は境界を含めて１ページに収めます。巨大なメッシュはクック時にプリミティブを分割してください。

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
cargo build --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,presentation --example windowed --target-dir target/dist-vulkan
cargo build --locked --release -p sashiko-renderer-core --no-default-features --features d3d12,presentation --example windowed --target-dir target/dist-d3d12
cargo build --locked --release -p sashiko-renderer-core --no-default-features --features vulkan,d3d12,presentation --example windowed --target-dir target/dist-dual

& ./target/dist-dual/release/examples/windowed.exe --api vulkan
& ./target/dist-dual/release/examples/windowed.exe --api d3d12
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
python tools/shaders/pack_agx.py AgX_Base_sRGB.cube PACKAGE/agx-base.rgba16f
scene-viewer PACKAGE a --display-capture game.png
scene-viewer PACKAGE a --display-capture game.display.json reproduced.png
```

線形 RGBA16F の測光画像は `scene-viewer --api vulkan PACKAGE VIEW --meter WIDTH HEIGHT OUTPUT forward|deferred [TIMED_FRAMES [DISPLAY_RECIPE.json]]` で保存できます。
比較撮影には従来の `--capture`、物理量には `--film` または `scene-viewer` の `--meter` を使える。歩行中の露出と GPU 時間は `--display-route route.json fps forward|deferred recipe.json report.json` で採取できる。GPU 時間だけを比較するときは同じ引数の `--timing-route` を使い、フレーム別の露出レポートを省く。`--display-route-rgba route.json fps` は同じ経路のゲーム表示を動画エンコーダーに渡す。各フレームの時刻と順応の経過時間は指定した fps で決まる。[実機検証](../verification/current.md#camera-display)
