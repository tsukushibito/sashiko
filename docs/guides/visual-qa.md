# 画素から描画品質を調べる

「残響の谷」で気になる画素を選び、配置 ID、LOD、太陽の影、TAA の履歴まで追います。人と AI エージェントは同じ Rust 製 CLI を使います。検査は全フレーム、原寸データの保存は指定区間と異常候補の前後に限ります。色調、密度、演出の良し悪しは制作者が判断します。

## 準備

実機での収録は Windows の D3D12 または Vulkan を使います。リポジトリのルートで [谷の素材](examples.md#echoes-of-the-valley)と [課題の出力先](development.md#task-outputs)を用意してください。素材を新しく作るときは `python -B tools/echoes/prepare.py $taskRun` を実行します。以下は PowerShell 7 で `$taskRun/game` にゲーム用データがある場合です。

```powershell
cargo build --locked --release -p sashiko-qa-cli -p echoes-of-the-valley --features echoes-of-the-valley/visual-qa
$qa = (Resolve-Path target/release/sashiko-qa.exe).Path
$env:SASHIKO_VALLEY_ASSETS = (Resolve-Path "$taskRun/game").Path
$env:SASHIKO_QA_ISSUE = Split-Path -Leaf $taskRun
& $qa doctor --api vulkan
& $qa list
```

`list --session ID` は接続したゲームが宣言する操作と経路を返します。`doctor` は実行ファイル、データ、対象 API の外部シェーダーを読み、ハッシュを返します。別のゲームでは `doctor --scenario FILE.toml` に `run` と同じ設定を渡すと、対象ゲームと経路に加えてファイルのハッシュを確認できます。GPU の利用可否とゲームが提供する操作は起動時に確認します。隣の `echoes-of-the-valley.exe` 以外を使う場合は `--exe` で**信頼する検証ビルド**を明示します。`--assets` と `--issue` は環境変数より優先します。出力先は全 worktree 共通の `task-runs/<課題 ID>/qa-<セッション ID>` です。`--output` で指定する場合はゲームの素材フォルダーの外に新しいディレクトリを使います。

素材は同じ課題で固定入力から用意します。別の課題の `task-runs` に依存しないでください。課題を閉じる前に、必要な結論・数値・再現条件は [検証記録](development.md#verification-retention)に、依頼された成果物は一時領域の外に残します。

## カメラカットを 10 枚で確認する

最初は [短い TOML](../../examples/echoes-of-the-valley/qa/step.toml) で、カメラを切り替えた直後に前の視点の履歴が残っていないかを確認できます。640×360 で 10 枚を検査し、カットと復帰の前後を含む 7 枚を指定しています。保存枠は 1 GiB です。

```powershell
$sample = & ./tools/bistro/exclusive_work.ps1 -Issue $env:SASHIKO_QA_ISSUE -Work {
    & $qa run --scenario examples/echoes-of-the-valley/qa/step.toml --api vulkan
} | ConvertFrom-Json
$sample | Select-Object verdict,checked,saved_count,missing_count
$cut = & $qa inspect $sample.run --frame 4 --pixel 350,275 --view weight --around 1 | ConvertFrom-Json
$cut.sample.taa
$cut.context.image
```

4 枚目は `reasons` に `no_history` があり、`weight` は 0 になります。`context.image` は 3～5 枚目の重みを並べた PNG のパスです。重みは 0 が紺、0.5 が赤紫、1 が黄で、この例では中央の画像全体が紺になります。画面全体は `& $qa timeline $sample.run --from 4 --to 5` の `metrics.mean_history_weight` と `metrics.history_reasons` で調べます。[両 API の実測値](../verification/runtime.md#visual-qa)も参照してください。

## 一括検査

```powershell
& ./tools/bistro/exclusive_work.ps1 -Issue $env:SASHIKO_QA_ISSUE -Work {
    & $qa run valley-forest --api vulkan --frames 24 --save 120,123 --save 142,144 --limit-mib 8192
}
```

返った JSON の `run` を `$run` に控えます。既定は 1920×1080、起動後 120 フレームの準備と 60 フレームの観察です。`--warmup` と `--frames` で変更できます。番号は準備を含む 1 始まりの絶対値で、区間は両端を含みます。上の例では 144 フレームすべてを検査します。プリセットで区間を省くと、準備直後の最大 3 枚を指定した扱いです。上の例は指定分と確認候補の前後を合わせて実測で約 5.1 GiB を使ったので、保存枠を 8 GiB としています。

| プリセット | 動き |
|---|---|
| `valley` | Enter で開始し、通常カメラから静止中の変化を見る |
| `valley-walk` | 準備後に W を押して歩く |
| `valley-forest` | 既存の森林配信テストと同じ視点を使い、ワールド時刻を 1 枚で 2 tick 進める |
| `valley-lod` | 林内を往復し、樹木の切り替わりを追う |
| `valley-terrain` | 地面を見下ろしながら区画を横切る |

専用の移動ルートは最初の 120 フレームを起点付近で過ごします。`--warmup` はフレームの呼び方と既定の保存位置を決めます。ルートの時刻やゲームの時計は変更しません。プレイ用の入力テープは `run valley --tape FILE.json` で指定できます。

独自のシナリオは TOML で作成し、`run --scenario FILE.toml` と `open --scenario FILE.toml` の両方で使えます。`game`、`route`、`extent`、`warmup`、`frames`、`save`、`around`、`limit_mib`、`save_events`、`checks` と `actions` が指定できます。`list` で既定値を取得できます。TOML の `save = []` は明示区間なしを表します。入力は [仮想入力のコマンド](development.md#input-inspector)を `kind = "input"` に入れ、同じ tick 内では記載順に送ります。`kind = "camera"` の `pose` はワールド座標の eye と forward、履歴を切る cut です。pose の省略でゲームのカメラに戻します。`kind = "track"` の `object` には配置 ID を指定できます。省略すると追跡を解除します。

`checks` は既定で `values`（色と深度）、`identity`（配置）、`motion`（動き）、`shadow`（影）、`history`（履歴）、`stability`（時系列と全面黒・白）の全項目を使います。検査を絞ると判定は指定した範囲に限られます。1 回の実行は準備も含め 30,000 tick、保存する前後の範囲 `around` は片側 8 枚が上限です。

## 判定と次の操作

| 結果 | 読み方 |
|---|---|
| `FAIL` | 非有限値、範囲外の深度、配置表にないトークン、履歴のない画素への重みなど、技術的条件の違反あり |
| `UNVERIFIED` | 必要な履歴の不足、保存枠超過、中断などで確認しきれない。`notes` と `missing` を調べる |
| `REVIEW` | 真っ黒・真っ白な画面、急な変化、比較差など。該当時刻を画像と数値で確認する |
| `PASS` | 選択した検査の範囲で違反も確認候補も検出されなかった |

CLI は原則 1 回につき標準出力に JSON を 1 件返します。`run`、`close`、`summary` が返す `saved` と `missing` はそれぞれ先頭 64 件までです。`saved_count` と `missing_count` が総数で、`summary.json` に全件を記録します。終了コードは `PASS` と `REVIEW` が 0、`FAIL` と `UNVERIFIED` が 2、起動・引数・通信・読み取りのエラーが 1 です。複数の条件が重なると表の上のものが優先されます。進行中の応答は暫定値です。ゲームと書き出しの終了を確認した `run` または `close` の結果を使います。

```powershell
& $qa summary $run
& $qa issues $run --limit 10
& $qa timeline $run --from 121 --peak lod_changes --limit 3
& $qa timeline $run --from 144 --to 144
& $qa objects $run --frame 144 --prefix forest/ --limit 5
& $qa inspect $run --frame 144 --view color --pixel 595,539 --around 2
& $qa inspect $run --frame 144 --view sun --crop 455,385,390,300
& $qa inspect $run --frame 144 --view weight --crop 455,385,390,300
& $qa texel $run --frame 144 --view shadow0 --pixel 768,768
& $qa analyze $run
```

`timeline` は原寸を保存しなかったフレームを含む記録を読みます。`--from` と `--to` は両端を含む絶対番号で、省略時は検査した全区間が対象です。`--peak` で `list` の `metrics` にある数値項目を選ぶと、大きい順にフレームと値を取得できます。例えば `lod_changes` は前回と同じ配置で LOD が変わった画素数です。`--peak` を外すと時刻順に追跡結果と全指標を表示し、`next` を次の `--from` に使えます。既定は 5 件、上限は 64 件です。`saved` が false のときは `replay` で該当区間を収録します。

`issues` は `total` に確認候補と技術的な違反の合計件数を返します。`next` があれば `--offset` で続きを読みます。収録中は一覧が確定していないため、対話中は `status --session ID` の `reviews` と `failures` を使います。`run` または `close` の完了後にフレーム、原因、代表座標を確認し、`objects` で可視面積の大きい配置から絞り込みます。`pixel` はその配置が実際に見える 1 点、`bounds` は両端を含む矩形です。`next` があれば `--offset` に渡せます。

LOD が切り替わる途中では同じ配置に複数の `levels` が出ます。`objects` に `--lod N` を追加すると、その段階が実際に見える部分だけの面積と矩形、代表座標が得られます。`--prefix` と組み合わせ、`pixel` を `inspect --pixel` または停止中の `pick --pixel` に渡します。たとえば [歩行時の実測](../verification/runtime.md#visual-qa)では、同じ木を `--lod 2` と `--lod 3` で調べると、メッシュと遠景用の表現をそれぞれ選べます。

遠景の `forest/stand/…` は複数の木から作った樹群です。`members $run --object ID` で元の配置と姿勢を取得できます。樹群の輪郭に特定の 1 本を割り当てることはできません。

`inspect` は原寸 PNG と `view.json` を新しいディレクトリに作ります。`--around 2` は前後各 2 枚までを並べた縮小画像を添え、保存しなかった番号を `missing` に記します。`--crop x,y,width,height` は各画像の原寸座標です。`--pixel x,y` は常に左上原点、切り出し前のシーン座標です。UI や半透明合成の下にある不透明・マスク材質を調べます。`token` はそのフレームだけで有効で、追跡には `object` を使います。

色の変化が字幕や HUD に沿っているときは、同じ座標と `--crop` で `--view color` と `--view scene` を開き、文字の下を動く物体を確認します。画面に固定された文字を背景の動きで前のフレームに投影すると、描画が正常でも `reprojected_color_change` の候補になり得ます。

### 画像と画素値

| `--view` | 元のデータ |
|---|---|
| `color` | UI 合成後の線形 RGBA8。PNG では RGB を sRGB に変換 |
| `scene` | 時間再構成直前の線形 RGBA16F。プレビューは RGB を `x / (1 + x)` で圧縮 |
| `depth`、`linear_depth`、`motion` | D32、モーションの W に入る線形深度、前フレーム座標から現座標を引いた XY。Z は予測した前フレームの深度。`depth` の表示は `(1 − D32)^(1/4)` |
| `id`、`lod` | 実際に残った断片のトークンから求める配置と LOD。色は識別用。`part` に出所、部品、被覆率、影を落とす部品かどうか、地形の変形段階を記録 |
| `shadow0` ～ `shadow3` | 太陽の近側から遠側までの 4 枚の D32。`info.reused` は各カスケードの再利用 |
| `sun`、`cascade`、`blend` | 影の計算後の太陽光の可視率、参照したカスケード、次との混合率。`sun` の白は可視、黒は影、暗紫は未参照。`sun.sampled` で参照の有無を判別 |
| `history`、`previous` | TAA が今回書いた色と線形深度、入力した前回の色と深度。カット直後に `previous` は存在しない |
| `statistics`、`previous_statistics` | RGBA8 の累積数、残差、ちらつき、深度幅。PNG の RGB は順にちらつき、累積数、深度幅 |
| `weight`、`reason` | 今回の実効履歴重みと判断フラグ。複数の判断が同時に立つため、`taa.reasons` を併読 |

`texel` に限り `--pixel` を選んだ画像の格子で解釈し、格納値と元のバイトを返します。たとえば `shadow0` ではカスケード 0 の深度を直接読めます。停止中は run と `--frame` を `--session` に置き換えます。

`taa.pixel` はジッターと解像度差を考慮した出力側の画素です。輪郭では手前の物体からモーションを選ぶことがあります。`motion_tap` と `tap_part` を確認してください。`previous_at_same_pixel` は前回の同じ格子点です。再投影や補間を経た採用量は `weight` で確認します。

`samples.ndjson` の `history_reasons` は順に `no_history`、`invalid_depth`、`offscreen`、`depth_rejection`、`reactive`、`clamped`、`recovered`、`lighting_change`、`divergence`、`partial_coverage` の画素数です。たとえば深度で一度棄却し、別の候補を回収した場合は `depth_rejection` と `recovered` が併記されます。

## 同じゲームを別の CLI から操作する

実機は他の計測と重ねず、`open` から `close` まで一つのセッションとして扱います。`open` は準備と 1 フレームの収録を終え、停止してから返ります。次の例は `exclusive_work.ps1` の `-Work` 内で実行できます。`session` の値を別のターミナルで使うこともできます。

```powershell
$s = & $qa open --scenario examples/echoes-of-the-valley/qa/step.toml --api d3d12 | ConvertFrom-Json
$id = $s.session
try {
    & $qa list --session $id
    & $qa status --session $id
    & $qa objects --session $id --prefix terrain/ --limit 2
    & $qa texel --session $id --view shadow3 --pixel 99,105
    & $qa preview --session $id --view id --crop 100,90,300,230
    $p = & $qa pick --session $id --pixel 350,275 | ConvertFrom-Json
    & $qa track --session $id --object $p.object
    & $qa step --session $id --ticks 1
    & $qa input --session $id --command '{"op":"input.key","key":"W","down":false}'
    & $qa camera --session $id --eye=0,2,198 --forward=0,-0.2,-1 --cut
    & $qa capture --session $id --frames 2
    & $qa camera --session $id --reset
    & $qa resume --session $id
    & $qa pause --session $id
    & $qa recapture --session $id --from 3 --frames 3
} finally {
    & $qa close --session $id
}
```

- 停止中は OS イベントと検証用通信だけを処理し、シミュレーション、描画、TAA 履歴の更新を止めます。「残響の谷」では自動露出やタイトル画面の雲も検証用の時計で進むため、停止時間が次の描画に加算されません。`step`、`capture`、`recapture` は指定したフレームまで進んでから戻ります。連続再生の `resume` は `pause` で止められます。
- `preview` は現在の `preview.png` を置き換えます。`objects`、`members` は保存先の代わりに `--session` で利用できます。`track` は以降の各フレームの可視面積、矩形、LOD を記録します。画面外なら面積 0、`--object` を省くと追跡を解除します。
- `input` と `camera` は停止中に次の tick へ追加します。`capture --frames N` は今のフレームと続く N 枚を指定します。`recapture` は同じプロセスとウィンドウを使い、ゲーム、配信状態、レンダラーを作り直して先頭から再生します。結果は `recapture-0001` などの新しいサブディレクトリに保存し、指定区間の末尾で停止します。以後の `run` フィールドで対象を確認します。
- 各プロセスの標準入出力は一つのブローカーが所有します。同一マシンの所有者に絞った名前付きパイプで接続し、15 分間無操作なら終了処理に入ります。終了時には `close` を使ってください。個人セーブを読み書きせず、制作データの編集や任意のファイルパスを受け付けません。

## 容量、再収録、比較

1 枚の原寸データ量は各格子で異なります。谷の 1080p、1536 角の 4 カスケード、履歴ありなら生データだけで約 170 MiB です。保存枠は `.bin`、`.json`、`.png` の組に対し既定 4096 MiB です。実行ログ、索引、プレビュー、派生画像は別です。既定で確認候補の前後 2 枚を含め、重なる番号は重複保存しません。指定区間の将来分を見積もって確保し、収まらなかった番号は `missing` に残します。`--only` で検査を続けたまま保存を指定区間だけにできます。

```powershell
& $qa replay $run --from 142 --frames 3 --limit-mib 1024
# 新しい run のパスを $again に設定
& $qa compare $run $again
```

`replay` は終了済みの run に対し入力、カメラ、追跡の履歴を先頭から再現し、指定区間だけを残します。保存枠を超えたときは `replay $run --missing --limit-mib 8192` で不足した番号だけを一度の再生で収録できます。元の `checked` を超える区間は指定できません。`compare` は同じゲーム、ルート、フレーム、tick、ゲーム時刻、カメラ行列、ジッター、格子で対応する画像を比較します。`skipped` には片方しか保存していない番号と条件が合わない番号が入ります。最初の 8 枚の結果は標準出力で、全件は `comparison.json` で確認します。最大の線形 RGB 差が出た場所は `peak_pixel` です。表示色の変化がある先頭 8 枚には sRGB の差を 8 倍に強調した PNG も付きます。

`changed_planes` に差があれば、`differences` の各要素から `view` と `first` を取り、両方の収録に対して同じ `texel --view` と `--pixel` を指定します。`count` は元の画像の全チャンネルを対象に、格納値が異なる画素を 1 画素につき 1 回数えた値です。`changed_pixels` は表示色の RGB だけを比較します。片方がカメラカットで前回の履歴を持たないときは `absent` が `before` または `after` になります。`weight` では履歴の重み、判断フラグ、モーション参照点の X と Y のずれの 4 値を比較できます。

API、データ、シェーダー、配信状態、診断値の違いは検討材料です。比較結果の判定は両実行の一致に関するもので、元の判定も別に残ります。

`analyze` は保存した原寸データを再検査し、連続する番号だけで時間比較を行います。`rescan` に再検査の判定、検査枚数、比較した組数と検出内容を返します。直前の統計を取り直せない区間では、収録中の候補が再検査で現れないことがあります。`online_verdict` は `summary` と同じく準備区間を含む実行全体の判定です。最上位の `verdict` にはこの二つのうち優先度の高い方を残します。カメラカット、隠れ、別の物体への切り替わりは時間差の解釈に注意します。判定とファイル形式の設計は [ライブインスペクタ](../design/live-inspector.md#visual-qa)、検証した範囲は [実機の結果](../verification/runtime.md#visual-qa)を参照してください。処理時間には読み戻しと検査が入ります。速度の評価には [通常のフレーム計測](tooling.md#frame-profiling)を使います。
