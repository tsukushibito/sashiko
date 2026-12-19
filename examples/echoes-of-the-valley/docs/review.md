# 谷のワールド編集と提案の確認

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

[谷の素材](play.md#echoes-of-the-valley)を作成し、同じ `$run` で操作します。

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

初回は配布された谷の造成と手置き配置から始めます。保存済みの地形と配置は、意図的に空にした場合も含め、次回起動時にそのまま使います。未保存の状態で L を押しても編集中の内容は消えません。

<a id="world-review"></a>

### ワールドレビューで Codex に修正を依頼する

**人が撮影して指示を残し、Codex が案を作り、人が採用分を確認して確定します。** 「残響の谷」では[地形の造成・道・川](#terrain-routes)、手置き、生成した木・岩・低木の個体、草花の密度、バイオームや散布の規則を変更できます。

#### Windows で開く

[ソースから起動する](play.md#ソースから起動する)と同じ環境で、地表のアトラスと仮想ページを含むゲーム素材を作ります。素材が準備済みなら [インストール](../pipeline/install-review.ps1) から実行してください。

```powershell
$run = Join-Path $taskRun "valley"
python -m pip install -r examples/echoes-of-the-valley/pipeline/requirements.txt
cargo sashiko --project examples/echoes-of-the-valley cook --output $run
& ./examples/echoes-of-the-valley/pipeline/install-review.ps1 $run
& "$run/World-Review.cmd"
```

次回からは `World-Review.cmd` をダブルクリックします。標準は Direct3D 12 です。Vulkan は `& "$run/World-Review.cmd" --backend vulkan` で選べます。インストール時に Rust の実行ファイルとシェーダーを更新します。制作原本の場所はビルドしたチェックアウトに結び付きます。作業場所を変えた場合はその場所で再ビルドしてください。

画面上部の案件名から既存の案件を開くか新規作成します。保存先は `$run/reviews-v2/<ID>/review.json` です。特定の案件は `--review <review.json のパス>`、別の保存先は `--inbox <フォルダー>` で指定します。画面全体を一度だけ PNG で保存するには `--capture-ui <出力ファイル>` を使います。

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

[谷の CLI](../src/review.rs) と画面は一つの指示ボックスを共有します。以下は PowerShell 7 での例です。自分のレビューを指定し、`show` の `directory` を起点に `frames` の元画像と、`instructions` の注釈画像・本文・対象を照合します。数値は例です。区画境界の丘を下げる I001 に対し、書き込み前に読み取った版を渡します。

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

別の指示で同じ格子点を `sculpt` と `grade`、または複数のブラシで変更する場合は、後の提案で先行指示への依存を指定してください。ブラシの外周ぴったりの点には効果がなく、競合判定にも含めません。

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

**人は「断面」と「比較」で採否を決めます。** 左右の矢印で道、川、指示線を切り替えます。縦断のほか、道・川の延長の 25・50・75 ％地点で横断を確認できます。黄は変更前、緑は変更後、青は水位です。「保護区域」「道と川」「水深 (m)」「標高 (m)」「傾斜 (°)」の分布を確かめ、通常の地表に戻して水面と岸のつながりを見ます。削除案は元の中心線で比較できます。[計算の範囲と制約](../../../docs/design/open-world-action.md#terrain-routes)

#### ゲーム独自のバイオームを作る

谷の例では [カタログ](../world/biomes/catalog.json) に素材と散布規則、同じフォルダーの各 JSON にバイオームを定義します。既存の材質と規則を使う場合は JSON を 1 ファイル追加できます。例えば `world/biomes/wet_forest.json` を次の内容にすると、[針葉樹林](../world/biomes/forest.json) の気温条件、地表や草花を引き継いだ「湿潤林」ができます。

```json
{
  "name": "湿潤林", "parent": "forest", "priority": 6, "color": [35, 94, 99],
  "conditions": {"moisture": {"min": 0.85, "max": 2.0, "falloff": 0.05}},
  "scatter": {"fir": 0},
  "properties": {"mist": 0.9, "echo": 0.65}
}
```

湿度が 0.85 以上の場所を中心に、針葉樹林より優先して割り当てます。モミの密度は 0 で、境界では隣のバイオームの密度が混ざります。谷は `mist` を霧に使います。追加した `echo` はゲームのコードから `sample.property("echo")` で混合後の数値を取得できます。音に反映する処理は作品側で用意します。

森を濃くするには、各バイオームの `scatter.tree` と `scatter.fir` を増やします。値の単位は本/m² です。カタログの `candidates_per_m2` で候補の密度、`spacing_m` で最小間隔を調整します。実際の本数は傾斜、間隔、道や遺跡の保護領域によって変わります。100 m 四方の木・岩・低木を合わせた 64 件の制限は撤廃しました。配信用のメモリ枠を超えた場合は、表示された必要バイト数と利用可能量を見て密度や間隔を見直してください。[密度別の実測](../../../docs/verification/vegetation.md#forest-density)

作業中の案件は開始時の原本を参照します。新しい定義を試すときは、別の制作コピーで原本を変更してから `valley-review prepare --assets <素材フォルダー>` でクックし、新しい案件の俯瞰図で分布を確認してください。材質の種類や生成モデルも増やすときは、作品の素材と描画・衝突の対応を更新します。[分布、継承、仮想ページの仕組み](../../../docs/design/open-world-action.md#biome)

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

[データと確定処理の設計](../../../docs/design/open-world-action.md#world-review)・[検証条件と結果](../../../docs/verification/world.md#world-review)
