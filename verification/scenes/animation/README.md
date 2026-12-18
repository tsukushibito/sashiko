# Animation Lab

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

<a id="animation-lab"></a>

## 人型と四足型の動き、固定目標への補正を比べる

[animation-lab](src/main.rs) は [変換済みの素材](../../fixtures/characters/CREDITS.txt) を使います。画面を開かない `--check` には Python や原本の取得は不要です。描画と ZIP 作成には[シェーダーの事前クック](../../../docs/development/shaders.md#sample-cook)が必要です。最初のコマンドは画面を開かずに全動作の接地、目標との距離、障害物での停止を調べます。下の三つは Windows の実機用です。既定の D3D12 から Vulkan に切り替えるときは引数に `--vulkan` を加えます。

Windows 版の ZIP は `cargo sashiko --project verification/scenes/animation package --output "$run/lab"` で作成できます。`$run` は下の撮影例の課題別ディレクトリです。ビルド済みの依存クレートを使う場合は `--offline` を指定できます。配布用の `animation-lab-win64.zip` は 4 体の表示に使う 14 本のクリップ、シェーダー、書体、クレジットと操作説明を含みます。すべて展開して `animation-lab.exe` を開くと、同じ場所の `motion-lab` フォルダーから読み込みます。

```powershell
cargo run --locked --release -p animation-lab -- --check
cargo xtask shaders cook
cargo xtask shaders materials --project renderer
cargo sashiko --project verification/scenes/animation run
cargo sashiko --project verification/scenes/animation run -- --human --bones
cargo sashiko --project verification/scenes/animation run -- --warp --clip 1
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
cargo run --locked --release -p animation-lab --features capture -- --warp --frame 97 --shot "$run/contact.png"
cargo run --locked --release -p animation-lab --features capture -- --clip 2 --sequence "$run/walk"
```

### クリップを選んで制作時に変換する

Python 3.11 用の環境で次のように実行します。初回の `--fetch` は選択に必要な[原本](../../../tools/sashiko-asset-cook/python/motion/sources.json)だけを取得し、SHA-256 を照合します。全組の再生成には動作・モデルの原本と、FBX 用に bpy 4.2.0 を入れた Python を使います。再実行時は `--fetch` を外してオフラインで処理できます。

```powershell
$tool = "tools/sashiko-asset-cook/python/motion"
python -m pip install -r "$tool/requirements.txt"
python -B "$tool/test_motion.py"
python -B "$tool/cook.py" "$run/source" "$run/one" --fetch --targets primary --clips walk
python -m pip install bpy==4.2.0
python -B "$tool/cook.py" "$run/source" "$run/all" --targets primary traveller fox shepherd --fetch --bpy (Get-Command python).Source
```

[recipes.json](../../../tools/sashiko-asset-cook/python/motion/recipes.json) の `profiles` で骨格の系統、関節列と別名、接地点、基準方向を定義します。`clips` で原本の区間、同期点、イベントとルート移動を設定し、`targets` でメッシュと必要な動作を選びます。装備や指先の役割は `sockets`、未対応の関節に与える姿勢は `postures` で指定します。後者はローカル軸と角度を表す回転ベクトルで、長さの単位は度です。`base` で既存の対象のメッシュや姿勢を引き継げます。`valley` の `overrides` はゲーム側の名前を保ったまま、待機や移動などの素材を差し替えます。モデルと同じ GLB に収録されている動作は関節回転を直接読み取ります。別の設定ファイルは `--recipe` で指定します。

接地する脚は `profiles` の `contacts` に末端の関節名を登録します。各クリップの `stance` は変換後の周期を 1 とした「開始位置、長さ」の組です。例えば `"hind_l": [0.76, 0.32]` は左の後ろ脚が周期の 76% から次の周期の 8% まで接地する指定です。姿勢の鏡映や開始位相の調整後に適用されます。ループしない動作で終端を超える設定や、同じ関節に複数の区間を指定することはできません。

入力側の `motion-cache` は制作時だけ使います。出力先は同じ内容のデータを共有し、選択から外した旧ファイルも残します。配布量を比べるときは空の出力先を使ってください。配布には対象素材の作者、出典、ライセンス、変更点を記載したクレジットも含めます。[保存と共有の仕組み](../../../docs/design/animation.md#animation-library)・[検証と性能](../../../docs/verification/animation.md#character-motion)

準備時間を比べるには生成した JSON ファイルを渡します。次の例では 1 本、全件、同じ骨格で全件を再利用、1 本ずつ順に追加する場合を測ります。ファイルの読み込みとメッシュの準備は計測に含みません。

```powershell
cargo xtask bench -p animation-lab --features memory-profiling --bench library -- "$run/all/primary.json"
```
