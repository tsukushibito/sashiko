# Terrain Lab で地形を作る

Terrain Lab は 256 m 四方の渓谷で、地形の生成、直接編集、提案の比較、歩行、雨水の流れを試すプロジェクトです。
画面の左で地形を編集し、右で環境と Codex の依頼を切り替えます。
「残響の谷」のゲームデータには書き込みません。
標準素材の取り込みと独立した歩行ゲームの作り方は[地形をゲームに組み込む](terrain-runtime.md)を参照してください。

## 初回の準備

画面は Windows x64 の D3D12 または Vulkan で動作します。DDGI を使う場合はハードウェアの Ray Query が必要です。
[開発環境](getting-started.md)に加えて、素材の準備には Python の NumPy、Pillow、OpenCV が必要です。
初回とシェーダー変更時に[描画プログラムを準備](../development/shaders.md#sample-cook)します。

```powershell
cargo xtask shaders cook
cargo xtask shaders materials --project terrain
```

リポジトリのルートで PowerShell 7 を開き、[課題用の出力先](getting-started.md#出力を分ける)の
`$taskRun` を設定してから実行します。最初の素材取得はネットワークを使います。
[固定した原素材](../../verification/scenes/terrain/sources.json)が同じ出力先にそろっていれば、末尾に
`-- --offline` を付けて再構築できます。制作中の案件は一時出力の外に保存します。

```powershell
$project = 'verification/scenes/terrain'
$prepared = cargo sashiko --project $project cook --output "$taskRun/terrain" --json | ConvertFrom-Json
$assets = $prepared.assets
$case = Join-Path $env:LOCALAPPDATA 'Sashiko/terrain-lab'
cargo sashiko --project $project run --assets $assets -- --workspace $case --frame-thread high-qos
```

標準は D3D12、表示は 1280×720 です。太陽の影には仮想シャドウマップ（VSM）を使います。
`--vulkan`、`--width 1920`、`--mute` を選べます。
幅は 640〜3840 の 16 の倍数で、縦横比は 16 対 9 です。
`--workspace` に新しいディレクトリを指定すると[初期地形](../../verification/scenes/terrain/ravine.json)から始まります。
同じ場所なら編集中の原本と提案を開きます。画面を使わずに動作を確認するには、素材の準備なしで
`cargo run --release --locked -p terrain-lab -- --headless` を実行します。

## まず林道に小さな丘を作る

1. `5` で林道を見下ろし、`B` で編集に入ります。左の「手作業」層で「盛り土」を選びます。
2. ホイールで半径を調整し、地面を左ドラッグします。輪と軌跡で範囲を確認し、離すと地形、接地、植生、水系が更新されます。途中で `Esc` を押すと中止できます。
3. `Ctrl+Z` で元に戻し、`Ctrl+Y` でやり直します。別の変更を重ねるときは「追加」で新しい層を作ります。「表示」で層を切り替え、「固定」で誤編集を防げます。
4. `Ctrl+S` で確定した区画を保存します。`1` で渓流に戻り、`G` で歩きながら土の道と川底の高低差を確かめます。

「掘る」「ならす」「平坦化」「岩肌」「土」「草地」「復元」も同じ操作です。平坦化は押し始めた位置の標高が基準です。
「道」「川」は始点から終点までドラッグします。川は上流から下流の順で描き、「高さ」で深さを指定します。
「再生成」はシードを一つ進め、「侵食」は侵食処理を切り替えます。どちらも層を保ち、取り消せます。

| 操作 | 効果 |
|---|---|
| `B` / `F` / `G` | 編集 / 飛行 / 地表のカプセル歩行 |
| `H` | 地表から 40 cm の高さで低速移動。歩行に戻すには `G` |
| 右ドラッグ、`WASD`、左 `Shift` | 視線の回転、移動、高速移動 |
| `Q` / `E` | 飛行中に下降 / 上昇 |
| `1`〜`6` | 渓流、上空、水辺、浅瀬、林道、全景へ移動 |
| `7` / `8` / `9` / `0` | 轍、路肩、川岸、水たまりの撮影位置へ移動 |
| `M` / `J` | 地上 40 cm の草地 / 5 種を並べる場所の全景 |
| `F1`〜`F5` | 比較用の 5 地点を地上 40 cm から順に見る |
| `C` | 環境パネルと Codex パネルの切り替え |
| `Tab` / `Esc` | UI の表示切替 / 入力や描画の中止、隠した UI の復帰、終了 |

歩行の当たり判定は地表と川底が対象です。装飾の木や岩は地面に合わせて再配置しますが、固体としては扱いません。

## 地面だけを観察する

次の例では、植生や配置した岩を影・間接光からも外します。川、水たまり、土に混ざった砂利は残ります。
専用の案件に分けると、通常表示用の地形を変えずに道の位置や深さを試せます。

```powershell
$ground = Join-Path $env:LOCALAPPDATA 'Sashiko/terrain-ground'
cargo sashiko --project $project run --assets $assets -- --bare-ground --workspace $ground --scene terrain-rain-gi --width 1920 --frame-thread high-qos
```

1. `8` で路肩を開き、`H` で地面に沿って進みます。`Tab` で操作パネルを隠せます。
2. `0` で林道の窪みへ移り、右の雨量で「90」を選びます。水面に反射と波紋が出たら `Space` で止め、`L` で間接光を切り替えます。
3. 再生に戻し、`R` を 1 回押して水際が引く様子を観察します。`T` で時刻を変えると、横から光の当たる轍と砂利を比較できます。

数字キーは撮影時の位置を再現します。地形を変更した後は `H` で現在の地面から高さを取り直せます。
雨の途中で `Ctrl+S` を押すと、水の状態、時刻、雨、風、停止状態も保存します。
同じ案件と地形の版で再起動すると、轍の形と水位が戻ります。

### 草地を比較して塗る

通常は同じ渓谷の中で地形に応じて 5 種が混ざります。立体の草は生成しません。
上の起動コマンドに `--camera 10` を加えると、最初から地表に近づいて観察できます。

5 種を並べて見たいときは、次のように新規案件を作ります。既存の案件を開く場合は保存した配置を優先します。

```powershell
$strip = Join-Path $env:LOCALAPPDATA 'Sashiko/terrain-grass-strip'
cargo sashiko --project $project run --assets $assets -- --bare-ground --workspace $strip --scene terrain-rain-gi --width 1920 --ground-style strip --camera 11
```

1. `J` で全体を見て、`F1`〜`F5` で自然草地、緑の草原、乾燥草地、苔の湿地、落ち葉の林床を順に見ます。
   カメラの切り替えだけでは地表は変わりません。雨を降らせて、葉の間の暗さと水膜の反射も見比べられます。
2. `B` を押し、地形ブラシの「草地」で見本を選びます。ポインターの位置で各種類の割合を確認し、
   半径、強度、ぼかしを調整して左ドラッグで塗ります。川底には草地が出ません。
3. 「自動に戻す」で塗った範囲は地形に応じた配分に戻ります。上の「地形ブラシ」で道や土の編集に戻れます。
   `Ctrl+Z` で取り消し、`Ctrl+S` で地形と一緒に保存できます。

### 満月の川を見る

上の起動コマンドの末尾に `--night` を加えると、晴れた 22:00 の川を水面近くから見渡せます。
`Tab` でパネルを隠し、右ドラッグで空を見上げると、月と明るい星が見えます。
`9` で川岸へ移ると、月が画面に入らない構図で濡れた砂利の光沢を確認できます。
`--camera` を同時に指定するとそちらの位置を使います。

- `--night` は保存した地形と水を読み込んだあと、開始時刻と降雨だけを切り替えます。
  通常の起動でも `T` で 22:00 にすると満月が昇っています。雨雲や山に遮られると光は弱まります。
- `--night --moonless` で同じ時刻と位置から月を外せます。星は残ります。地面はほとんど見えなくなります。
  どちらも通常の自動露出と同じ上限を使います。[測定結果](../verification/world.md#terrain-lab)も参照してください。

## Codex に依頼して一部を採用する

1. `C` で Codex パネルを開き、地表をクリックして中心を選びます。ホイールで半径を合わせます。
2. 入力欄に「林道の西に低い丘を作り、岩肌の塗り分けは別の案にして」のように書き、「依頼を作成」を押します。日本語入力と `Ctrl+V` を使えます。
3. 「指示をコピー」を押し、同じチェックアウトを扱えるチャットに貼り付けます。指示には案件の絶対パス、原本の版、中心と半径、視点、提案を返すコマンドが含まれます。送信は手動です。
4. ローカルの案件に返信が届くと、画面が約 0.5 秒ごとに変更を検知し、先頭の候補を表示します。「場所を表示」で移動し、「変更前」「変更後」で比べます。
5. 矢印で案を巡り、採用したいものを選びます。前提になる案は自動で含まれます。「選択した案を採用」で表示中の組だけを確定し、`Ctrl+S` で保存します。

案の選択と一覧での移動は別操作です。見送りや再提案は一覧で開いた案に対して行います。
未採用分は元の版に残ります。原本を変更したら新しい版で依頼します。「再読込」はディスクの最新の案件を読み直します。

### 提案の例で部分採用を試す

チャットを使わずに、[丘と岩肌の 2 案](../../verification/scenes/terrain/examples/proposal.json)を試せます。
次の例では `$taskRun` の下に使い捨ての案件を作ります。初期地形の手作業層が空であることを前提にしているので、
`terrain-example` は未使用の名前にします。

```powershell
$demo = Join-Path $taskRun 'terrain-example'
$review = 'run', '--locked', '-p', 'terrain-lab', '--', '--workspace', $demo, 'review'
$request = cargo @review request --x -7 --z 0 --radius 16 '丘と対岸の岩肌を別々に提案して' | ConvertFrom-Json
cargo @review propose $request.key --base $request.base --file "$project/examples/proposal.json"
cargo sashiko --project $project run --assets $assets -- --workspace $demo --frame-thread high-qos
```

「場所を表示」で渓流の両岸を見下ろします。丘の `t001` だけを選び、`t001.2` の岩肌は外したまま採用します。
保存後、画面を閉じて `cargo @review status` を実行すると採否の記録と地形の版を確認できます。

## 雨と間接光を見比べる

起動引数に `--downpour` を加えると、保存した地形と水はそのままに 90 mm/h で再生を始めます。
`--bare-ground --camera 9 --downpour` で小物なしの窪みから観察できます。
`H` で地上 40 cm に合わせ、`Tab` でパネルを隠します。土に当たって低く散るしぶきと、
水がたまってからの冠状の飛沫、広がる波紋を見比べます。`9` で川岸、`7` で轍に移れます。
同じ雲量と時刻で比較するには[固定雨量の収録](../../verification/scenes/terrain/README.md#雨量と表示周期の比較)を使います。

`3` で水辺に移動し、右の雨量の「90」を選びます。林道の窪地に水がたまったら `Space` で止め、`L` で照明を切り替えます。
DDGI を最初に選ぶと、光線追跡の準備で画面が一時停止します。[RTX 3060 での計測](../verification/world.md#terrain-lab)を参照してください。
切り替え後はプローブが更新されるまで数フレーム待ちます。水位、雨粒、風を同じ時点に保ったまま比較できます。

| 操作 | 条件 |
|---|---|
| `T` | 06:30、09:45、16:30、22:00 |
| `R` | 晴れ → 2 → 8 → 24 → 50 → 90 mm/h → 乾燥 |
| `V` | 無風、3 m/s、9 m/s の風の設定 |
| `L` | 通常の環境マップ照明、濡れを反映する DDGI、ヒット面の反射率を乾燥時に固定した DDGI |
| `Space` / `N` | 停止と再生 / 停止して 1 ステップ進める |
| 雨音・風音 / 初期化 | 音の個別切替 / 水と雨を初期状態へ戻す |

降雨と水の計算は 1 ステップ 30 秒です。風や雨粒の表示は 60 Hz で動きます。「乾燥」は観察用に蒸発を加速します。
川は同じ水位を保ちます。晴れたら `9` で岸に近づき、視線を下げると水底、浅い角度にすると周囲の映り込みが見えます。
雨が強くなると川が濁り、雨が止むと徐々に澄みます。林道の窪みでは、水面が消えた後も元の輪郭に沿って土が湿っています。
`G` で歩行に切り替え、川や水たまりを横切ると、足元に波紋と飛沫が生じます。DDGI の対象は中央の渓流周辺です。視点や時間をそろえた収録には
[固定シナリオ](../../verification/scenes/terrain/README.md)を使います。

## 案件の保存と CLI

編集するたびに原本を `sources/` に追記し、`review.json` に現在の版と履歴を記録します。
「保存」はその時点の地形から実行時用の `world/terrain.json` と区画を作ります。
制作画面では同じ案件の `water.json` に水量、濡れ跡、濁り、地表の濡れ具合と天候設定を保存します。
地形を編集して版が変わった後は、もう一度保存してください。版の異なる水量は読み込みません。
雨粒・波紋・飛沫・音は再開時に作り直します。制作原本やゲーム用区画には含めません。
旧形式の読込や自動変換はありません。

```powershell
cargo run --locked -p terrain-lab -- --workspace $case review status
cargo run --locked -p terrain-lab -- --workspace $case review --help
```

- `request`、`propose`、`preview`、`accept`、`reject` で画面と同じ依頼を扱えます。`preview` のトークンは案件、版、選択した組と結果が一致するときにだけ使えます。
- `edit` は [TerrainOperation](../../tools/crates/sashiko-terrain-cook/src/document.rs) の JSON 配列を適用します。`undo` と `redo` は確定した編集を戻したり進めたりします。
- `height-out` と `height-in` は 513×513 の標高を扱います。`.f32` はリトルエンディアンの m、16 ビットの `.png` は `--low` と `--high` で標高範囲を指定します。取り込みは生成元と既存の層を置き換えます。取り込み後は「追加」で編集層を作れます。
- `publish`、`export`、`import`、`rollback` は公開区画を操作します。公開区画の巻き戻しは編集中の原本を変えません。

[地形と水系の設計](../design/terrain.md)と[実測結果](../verification/world.md#terrain-lab)も参照してください。
