# Animation Lab

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

<a id="animation-lab"></a>

## 人型と四足型の動き、固定目標への補正を比べる

[animation-lab](src/main.rs) は [4 体の GLB](../../fixtures/characters/CREDITS.txt) と、それぞれの骨格に合わせた動作を使います。画面を開かずに接地、目標との距離、障害物での停止を調べるには `cargo run --locked --release -p animation-lab -- --check` を実行します。骨格と動作は Git に入っているので、クック、Python、Git LFS は不要です。

Windows で起動するには Python と[シェーダーの制作環境](../../../docs/development/shaders.md#sample-cook)を用意します。次の 1 行でモデルとシェーダーをクックして起動します。既定は D3D12 です。`--run` の後ろに `--vulkan`、`--human --bones`、`--warp --clip 1` などを指定できます。

```powershell
python verification/scenes/animation/cook.py "$taskRun/lab" --run
```

ZIP を作る場合も次の 1 行でクックから行います。新しい出力先を指定します。

```powershell
cargo sashiko --project verification/scenes/animation package --output "$taskRun/package"
```

`animation-lab-win64.zip` はカタログと描画用のオブジェクト、表示に使う 14 本のクリップ、シェーダー、書体、クレジットと操作説明を含みます。すべて展開して `animation-lab.exe` を開くと、同じ場所の `motion-lab` から読み込みます。

クックと起動を分けるときは次のようにします。素材を更新したり、成果物が足りなかったりする場合は先頭のコマンドを再実行します。`--check-models` は両 API の描画準備をウィンドウなしで調べます。表示するにはこの引数を外します。

```powershell
cargo sashiko --project verification/scenes/animation cook --output "$taskRun/lab"
cargo run --locked --release -p animation-lab --features desktop -- --cooked "$taskRun/lab" --check-models
```

| キー | 1 | 2 | 3 |
|---|---|---|---|
| Q で四足型 | 見回す | 歩く | 走る |
| H で人型 | 待機 | 歩く | 走る |
| T で固定目標 | 石碑に触れる | 踏み込む | 半回転 |

四足型は Fox（24 関節）の動作をシェパード（31 関節）にも適用します。人型では同じ 100STYLE の実測動作を Quaternius（62 関節）と Motion Lab の MakeHuman モデル（53 関節）に移しています。B で骨格を重ね、F で二体の接地補正を切り替えます。固定目標では W で接近・踏み込みの進路に壁を置き、C で残りの補正を取り消せます。Space で一時停止、左右キーで 1 tick ずつ移動、S で速度を 0.25・0.5・1・2 倍に変更、R で先頭に戻ります。視点の変更はドラッグまたは A / D、リセットは Home、終了は Esc です。

`--clip 1` から `--clip 3` で動作を指定します。`--frame 97` は先頭を 0 とする 97 tick 目で停止します。撮影するときは `desktop` に代えて `capture` を有効にします。次の例は接触時の PNG 1 枚と、四足型の 1 周分を別々に保存します。連番は描画速度にかかわらず毎秒 60 枚分です。既存ファイルや既存の連番ディレクトリは上書きしません。

```powershell
$run = Join-Path $taskRun "animation-lab"
New-Item -ItemType Directory -Path $run -Force | Out-Null
cargo run --locked --release -p animation-lab --features capture -- --cooked "$taskRun/lab" --warp --frame 97 --shot "$run/contact.png"
cargo run --locked --release -p animation-lab --features capture -- --cooked "$taskRun/lab" --clip 2 --sequence "$run/walk"
```

<a id="preview"></a>

### Blender から書き出したモデルを開く

`--model` にクック済みフォルダーと `.meta.json` の `asset_id` を渡します。境界に合わせて視点を置き、モデルに収録したクリップを名前順の 1 番から選びます。`--clip 2` なら 2 番目です。指定を省くと最初の動作を再生し、動作がなければ基準姿勢で表示します。Space、左右キー、R で再生を操作できます。

顔や手を近くで見るときは、次の引数を組み合わせます。ドラッグで視点を回し、ホイールで近づいたり離れたりできます。Home で関節の追跡を解除し、角度と距離を全身が見える初期値に戻します。

| 引数 | 見え方 |
|---|---|
| `--view 0,0` | 横と縦の角度を度で指定します。横は 0 で正面、90 で本人の左、−90 で右、180 で背面です。縦は −89〜89 で、0 なら水平、正なら見下ろします。 |
| `--focus head` | 現在の姿勢で指定した関節を追います。名前が見つからないときは関節名の一覧を表示します。省略するとモデルの境界の中心を見ます。 |
| `--distance 0.7` | 注目点からの距離を m で指定します。 |
| `--fov 6.5` | 縦の画角を 1〜120 度で指定します。既定は 28 度です。距離を省くと、画角に合わせて全身が入る位置まで離れます。 |
| `--light overcast` | `sun` は左斜め上からの日差しと弱い空の光、`overcast` は柔らかな空の光のみ、`evening` は低い夕日と青い空の光です。省略すると従来の照明を使います。 |

```powershell
$id = (Get-Content source/actor.glb.meta.json -Raw | ConvertFrom-Json).asset_id
cargo run --locked --release -p animation-lab --features desktop -- --model "$taskRun/actor" $id
cargo run --locked --release -p animation-lab --features capture -- --model "$taskRun/actor" $id --view "90,0" --focus head --distance 0.7 --light overcast --frame 0 --shot "$taskRun/profile.png"
```

最初に[モデルを取り込み](../../../docs/development/asset-tools.md#equipment-cook)、次の手順で表示用の材質を用意します。モデルの単位や繰り返すクリップ名は `.meta.json` の `scale` と `loops` で指定できます。

```powershell
cargo run --locked --release -p sashiko-asset-cook -- import source/actor.glb
cargo run --locked --release -p sashiko-asset-cook -- cook source "$taskRun/actor" --cache "$taskRun/actor-cache"
python verification/scenes/animation/cook.py "$taskRun/actor" --materials
```

材質の構造が [Lab の承認値](materials.sha256) と異なる場合は、[シェーダーの審査手順](../../../docs/development/shaders.md#合成材質をコンパイルする)に従って両 API の出力を確認します。承認した値を `vulkan 空白 SHA-256`、`d3d12 空白 SHA-256` の 2 行で制作側のファイルに保存し、起動コマンドの前に `$env:SASHIKO_LAB_PREVIEW_PINS = Get-Content approved.sha256 -Raw` としてビルドに渡します。配布先のファイルからは承認しません。確認後に `Remove-Item Env:SASHIKO_LAB_PREVIEW_PINS` で元に戻します。

<a id="retarget"></a>

### 別の骨格から動作を移す

モデル本体は先にクックします。次の例の `$taskRun/lab` は上のクック先です。Python 3.11 で、`--fetch` は選択した[動作の原本](../../../tools/sashiko-asset-cook/python/motion/sources.json)だけを取得して SHA-256 を照合します。取得済みなら外せます。FBX の動作には bpy 4.2.0 が必要です。

```powershell
$tool = "tools/sashiko-asset-cook/python/motion"
python -m pip install -r "$tool/requirements.txt"
python -B "$tool/test_motion.py"
python -B "$tool/cook.py" "$taskRun/source" "$taskRun/one" --catalog "$taskRun/lab" --fetch --targets primary --clips walk
python -m pip install bpy==4.2.0
python -B "$tool/cook.py" "$taskRun/source" "$taskRun/all" --catalog "$taskRun/lab" --targets primary traveller fox shepherd --fetch --bpy (Get-Command python).Source
```

[recipes.json](../../../tools/sashiko-asset-cook/python/motion/recipes.json) の `targets` に、例えば `"actor": {"model":"actor.glb","profile":"human","clips":["walk"]}` を追加します。`model` はレシピから見た相対パスです。別のレシピは `--recipe`、対象は `--targets actor`、そのモデルのクック先は `--catalog` で指定します。骨名が違う場合は `profiles` に関節列と別名、接地点、基準方向を設定します。`sockets` は装備や指先の役割、`postures` は動作にない関節の回転ベクトル（度）、`clips` は区間、同期点、イベントとルート移動の指定です。`base` で設定を引き継ぎ、`overrides` で動作を差し替えられます。同じ骨格で収録した動作を `shared_rig` に列挙すると、親と基準位置を照合して指まで移します。

出力は版 2 の JSON と、カタログからそのまま複製した `.srig`、動作ごとの `.sclip` です。`AnimationLibrary::open` で JSON を開き、`DrawableModel::load` に `Some(set.rig())` を渡します。モデルの骨格を変更したら動作も作り直します。

接地する脚は `profiles` の `contacts` に末端の関節名を登録します。各クリップの `stance` は変換後の周期を 1 とした「開始位置、長さ」の組です。例えば `"hind_l": [0.76, 0.32]` は左の後ろ脚が周期の 76% から次の周期の 8% まで接地する指定です。姿勢の鏡映や開始位相の調整後に適用されます。ループしない動作で終端を超える設定や、同じ関節に複数の区間を指定することはできません。

入力側の `motion-cache` は制作時だけ使います。出力先は同じ内容のデータを共有し、選択から外した旧ファイルも残します。配布量を比べるときは空の出力先を使ってください。配布には対象素材の作者、出典、ライセンス、変更点を記載したクレジットも含めます。[保存と共有の仕組み](../../../docs/design/animation.md#animation-library)・[検証と性能](../../../docs/verification/animation.md#character-motion)

準備時間を比べるには生成した JSON ファイルを渡します。次の例では 1 本、全件、同じ骨格で全件を再利用、1 本ずつ順に追加する場合を測ります。ファイルの読み込みとメッシュの準備は計測に含みません。

```powershell
cargo xtask bench -p animation-lab --features memory-profiling --bench library -- "$taskRun/all/primary.json"
```
