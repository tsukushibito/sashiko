# 画素から描画品質を調べる

気になる画素を選び、物体の配置 ID、LOD、影、TAA の履歴などを追います。色調、密度、演出の良し悪しは制作者が判断します。

保存済みの収録は、収録ディレクトリを `RUN` に指定して `cargo sashiko qa summary RUN` で読めます。ゲームの起動やプロジェクト指定は不要です。

描画機能を単独で確認する場合は、`cargo sashiko list --verification` から[目的に合うシーン](examples.md#frame-scene)を選べます。物体の移動、カメラカット、LOD、影の検査にゲームの素材は不要です。

新しく収録する場合は、[プロジェクト一覧](projects.md)で `qa` に対応するプロジェクトを確認します。
`DIR` はプロジェクトのパス、`GAME` はそのゲーム用に準備した素材ディレクトリ、`OUT` は新しい出力先です。
`NAME` には、`list --json` が返す `project.scenarios` から選んだシナリオ名を指定します。

```sh
cargo sashiko --project DIR qa list --json
cargo sashiko --project DIR qa doctor NAME --assets GAME
cargo sashiko --project DIR qa run NAME --assets GAME --output OUT
```

対話操作には `run` の代わりに [`open`](#interactive) を使います。`quick` はプロジェクトが短縮検査を提供している場合に使えます。

以下の操作例では「残響の谷」を使います。下見では全フレームを検査して数値と小さな画像を保存し、詳細な収録は気になる時刻とその前後に絞ります。

## 準備

Windows の D3D12 または Vulkan、PowerShell 7 を使います。[出力先](getting-started.md#出力を分ける)を決めて [谷の素材](assets.md#残響の谷)を準備し、`cook` の結果から `$game` を設定してください。実機を他の開発者と共有する場合は [GPU を使う試験](../development/testing.md#shared-gpu)も確認します。

```powershell
$qa = { cargo sashiko --project examples/echoes-of-the-valley --json qa @args }
$env:SASHIKO_QA_ASSETS = (Resolve-Path $game).Path
& $qa doctor --api vulkan
& $qa list
```

`list --session ID` は接続したゲームが宣言する操作と経路を返します。`doctor` は実行ファイル、データ、対象 API の外部シェーダーを読み、ハッシュを返します。別のゲームでは `doctor --scenario FILE.toml` に `run` と同じ設定を渡すと、対象ゲームと経路に加えてファイルのハッシュを確認できます。GPU の利用可否とゲームが提供する操作は起動時に確認します。`cargo sashiko` は [プロジェクト](../../examples/echoes-of-the-valley/sashiko.toml)で指定したゲームを `visual-qa` 付きでビルドします。既存の**信頼する検証ビルド**を使う場合は `--exe` を指定します。`--assets` は環境変数より優先します。`--output` にはゲーム素材の外の新しいディレクトリを指定します。リポジトリの開発では `--issue ID` も使えます。

`qa list` の `project` に[通常の経路](../../examples/echoes-of-the-valley/qa/play.toml)、[短縮検査](../../examples/echoes-of-the-valley/qa/quick.toml)、テープ用の経路とシナリオ名が出ます。`qa run step` は `qa run --scenario examples/echoes-of-the-valley/qa/step.toml` と同じ操作です。`qa summary RUN` などの保存済みデータの解析にはゲームの起動もプロジェクト指定も不要です。

`sashiko-qa` を直接呼ぶ場合、起動には `--exe` と `--assets`（または `SASHIKO_QA_EXE` と `SASHIKO_QA_ASSETS`）、`doctor`・`run`・`open`・`quick` には `--scenario` が必要です。`quick` には `[scenario]` と昇順の `checkpoints`、最後のフレームを含む短縮検査用ファイルを渡します。`--embedded` は外部素材を持たないホストで空の素材・シェーダーディレクトリを許可します。通常は両方にファイルが必要です。

## 見た目を変更する前に

[検証方針](../development/testing.md#image-regression)に沿って、対象が分かっているときはその箇所から始めます。例えば木の密度を変える場合、変更前に枝が重なる位置を選び、カメラと入力を固定して記録します。移動中なら境界を挟む数枚、静止画なら 1 枚で始められます。前後の比較を終えるまで同じ課題で変更前の記録を保ちます。

1. 下の例や [TOML](../../examples/echoes-of-the-valley/qa/step.toml)、[対話操作](#interactive)で変更前の区間を決めます。`--only` を付けると、指定区間だけに原寸の保存を絞れます。
2. 変更前の実行結果 `$before` を残します。変更後に必要なデータを準備し、実行ファイルや素材が変わったときは `$qa` と `$env:SASHIKO_QA_ASSETS` を更新します。
3. 同じ区間を `replay` し、`compare` で意図した変化と予期しない差を確認します。下見と詳細収録で解像度が違う場合、詳細収録同士を比較します。

## 1 回の歩行で下見する

描画方式を固定する場合は `--technique forward-plus` または `--technique visibility-buffer` を
`quick`、`run`、`open` に追加します。省略時はゲームの既定です。指定は `run.json` に記録され、
`replay` でも明示的に変更するまで引き継ぎます。`compare` の `same_technique` は指定が
同じかどうかを表します。実際の設定は `device.json` にあります。

[岩の材質 LOD](../../examples/echoes-of-the-valley/docs/rendering.md#boulder-material)だけを変える場合は
`--material-lod auto`、`full`、`distant` を使います。クックで採用していない版は有効になりません。
この設定も `replay` に引き継がれます。比較結果が `same_material_lod: false` なら、
画素が同じでも異なる条件を比較したため `REVIEW` になります。材質の遷移で描画が一つ増えると、
後続の描画番号が変わります。`compare` の各フレームで `changed_object_pixels` を見ると、
そのフレームの配置表から物体名を引いて、シーン上で見える物体が変わった画素だけを数えられます。
背景との入れ替わりも含みます。配置表で解決できない番号があるときは `null` です。

<a id="camera-occlusion"></a>

「残響の谷」の Forward+ を同じ経路で比較する場合は、`quick --technique forward-plus --occlusion two-pass` で収録し、同じ範囲を `replay` の `--occlusion off` と `--occlusion two-pass` で保存します。指定を省いた再生は元の指定を引き継ぎます。`compare` は指定が異なると `same_occlusion: false` と `REVIEW` を返します。`changed_color`、`changed_evidence`、比較できたフレーム数と各面の差を確認してください。

`samples.ndjson` の `info.state.occlusion` には、先に残した件数 `early`、今回の深度で描画に戻した件数 `recovered`、最終的に省いた件数 `hidden` が入ります。合計が判定対象のインスタンス数です。履歴がないフレーム、対象のないフレーム、判定を無効にした場合は `null` です。読み戻しを含むため、速度は別途[プロファイル](profiling.md)で比較します。

大岩の裏から横へ移動した瞬間の描画漏れを調べるには、[専用の経路](../../examples/echoes-of-the-valley/qa/occlusion.toml)を使います。
同じ実行ファイルと素材で 19～40 枚目を記録します。Vulkan は両方の起動で `--api vulkan` を指定します。

```powershell
& $qa run occlusion --api d3d12 --technique forward-plus --occlusion off --output "$taskRun/rock-off"
& $qa run occlusion --api d3d12 --technique forward-plus --occlusion two-pass --output "$taskRun/rock-on"
& $qa compare "$taskRun/rock-off" "$taskRun/rock-on"
```

30 枚目の大岩の手前から 31 枚目で左へ移動します。カメラの履歴を維持するので、前回の岩に隠れた物体がその場で復帰するかを確認できます。
20、36 枚目はカメラを切り替えるため、判定を休んで深度を作り直します。[実機での判定数と画素差](../verification/renderer.md#two-pass-occlusion)も参照してください。

対象を探したいときは `quick` を使います。既定の D3D12 または `--api vulkan` のどちらかで「残響の谷」を 1 回だけ起動します。通常構成の検証ビルドで、日常の下見を 1 分程度に収めることが目標です。[実測値と対象範囲](../verification/runtime.md#visual-qa)も参照してください。

```powershell
$scan = & $qa quick --api d3d12 --output "$taskRun/scan" | ConvertFrom-Json
$scan | Select-Object verdict,checked,failures,reviews
$scan.quick | Select-Object elapsed_ms,outward_m,return_offset_m,lod_peak,unobserved
$scan.quick.views | ForEach-Object { Join-Path $scan.run $_.image }
& $qa issues $scan.run --limit 10
& $qa timeline $scan.run --from 17 --peak lod_changes --limit 3
```

640×360 で最初の 8 枚の準備を含む 100 枚をすべて検査します。開始直後は静止し、17～52 枚目は W、57～92 枚目は S を押し、前進と後退を行います。16、36、56、76、100 枚目に表示画像、プレイヤー位置、映っている樹木と地形の配置数、それぞれ最大面積の配置と代表画素を記録します。`quick.views` の `image` は run からの相対パスです。全項目の原寸データは保存しません。

`quick.unobserved` には、往復、同じ配置での LOD 変化、木と地形の同時表示のうち、確認できなかった項目が入ります。該当項目があるときは `FAIL` が優先される場合を除き `UNVERIFIED` になります。`lod_changes` にはディザーで表示が入れ替わった画素も含みます。短い往復で見える範囲に限られ、林の奥や長距離の配信、すべての LOD 段階は確認できません。

### 気になるフレームを 1080p で調べる

下見で往復中の `lod_changes` が最大だった 1 枚を、変更前に原寸で収録する例です。問題の発生時刻が分かっていれば、直接その番号を使います。`replay` は先頭から履歴を構築し、指定した範囲のみ書き出します。

```powershell
$n = $scan.quick.lod_peak.frame
$before = & $qa replay $scan.run --from $n --frames 1 --extent 1920,1080 --output "$taskRun/before" | ConvertFrom-Json
& $qa objects $before.run --frame $n --prefix forest/ --limit 3

# ここで変更を行い、必要に応じてビルドと素材を更新する
$after = & $qa replay $before.run --from $n --frames 1 --output "$taskRun/after" | ConvertFrom-Json
& $qa compare $before.run $after.run
```

`lod_peak` が空の場合は `issues` や `timeline` で選んだ番号を使います。`--extent` を省略すると元の解像度を使います。解像度を変えたら `objects` で可視画素を選び直してください。`same_build`、`same_data`、`same_extent` と比較した範囲を確認します。変更前後の両方で差が出ることを想定した箇所は、狙いどおりか画像で判断します。

## カメラカットを 10 枚で確認する

最初は [短い TOML](../../examples/echoes-of-the-valley/qa/step.toml) で、カメラを切り替えた直後に前の視点の履歴が残っていないかを確認できます。640×360 で 10 枚を検査し、カットと復帰の前後を含む 7 枚を指定しています。保存枠は 1 GiB です。

```powershell
$sample = & $qa run step --api vulkan --output "$taskRun/cut" | ConvertFrom-Json
$sample | Select-Object verdict,checked,saved_count,missing_count
$cut = & $qa inspect $sample.run --frame 4 --pixel 350,275 --view weight --around 1 | ConvertFrom-Json
$cut.sample.taa
$cut.context.image
```

4 枚目は `reasons` に `no_history` があり、`weight` は 0 になります。`context.image` は 3～5 枚目の重みを並べた PNG のパスです。重みは 0 が紺、0.5 が赤紫、1 が黄で、この例では中央の画像全体が紺になります。画面全体は `& $qa timeline $sample.run --from 4 --to 5` の `metrics.mean_history_weight` と `metrics.history_reasons` で調べます。[両 API の実測値](../verification/runtime.md#visual-qa)も参照してください。

## 谷の天候を同じ視点で比べる

[`weather`](../../examples/echoes-of-the-valley/qa/weather.toml) は谷の入口から雲と樹冠を見上げます。
最初のフレームでプレイを開始し、その後 60 Hz で 7,200 回進めます。
実行時間は読み戻しや検査の速さで変わります。ゲーム内では[120 秒の一日](../../examples/echoes-of-the-valley/docs/play.md#valley-weather)です。

```powershell
& $qa run weather --output "$taskRun/day"
& $qa timeline "$taskRun/day" --from 4800 --to 4802
```

既定の 640×360 で全フレームを検査し、1・1,201・2,401・3,601・4,801・6,001・7,201 枚目を保存します。
`samples.ndjson` の `info.state.environment` に時計、太陽方向、直射照度の設定、雲の変位、
主人公の位置の雲量・降水強度・風速などを記録します。カメラを動かしても観測地点は主人公です。

## 対象に合わせた一括検査

`run --scenario FILE.toml` は指定した条件で検査します。谷では通常の `play` と、[朝から夕方までの録画](../../examples/echoes-of-the-valley/qa/weather.toml)用の `weather` を選べます。既定は 1920×1080、準備 0 枚、観察 60 枚です。`--warmup` と `--frames` で上書きできます。番号は準備を含む 1 始まりの絶対値で、区間は両端を含みます。`run --tape FILE.json` で仮想入力のテープも使えます。谷の既定シナリオで `run --save 4,6 --frames 6 --only` と指定すると、[play.toml](../../examples/echoes-of-the-valley/qa/play.toml) の Enter 入力でプレイを開始します。

独自のシナリオは TOML で作成し、`run --scenario FILE.toml` と `open --scenario FILE.toml` の両方で使えます。`game` と `route` は必須です。`extent`、`warmup`、`frames`、`save`、`around`、`limit_mib`、`save_events`、`checks` と `actions` が指定できます。`list` で既定値を取得できます。TOML の `save = []` は明示区間なしを表します。入力は [仮想入力のコマンド](../development/inspector.md#input-inspector)を `kind = "input"` に入れ、同じ tick 内では記載順に送ります。`kind = "camera"` の `pose` はワールド座標の eye と forward、履歴を切る cut です。pose の省略でゲームのカメラに戻します。`kind = "track"` の `object` には配置 ID を指定できます。省略すると追跡を解除します。

`checks` は既定で `values`（色と深度）、`identity`（配置）、`motion`（動き）、`shadow`（影）、`history`（履歴）、`stability`（時系列と全面黒・白）の全項目を使います。検査を絞ると判定は指定した範囲に限られます。1 回の実行は準備も含め 30,000 tick、保存する前後の範囲 `around` は片側 8 枚が上限です。

## 判定と次の操作

| 結果 | 読み方 |
|---|---|
| `FAIL` | 非有限値、範囲外の深度、配置表にないトークン、履歴のない画素への重みなど、技術的条件の違反あり |
| `UNVERIFIED` | 必要な履歴の不足、保存枠超過、中断などで確認しきれない。`notes` と `missing` を調べる |
| `REVIEW` | 真っ黒・真っ白な画面、急な変化、比較差など。該当時刻を画像と数値で確認する |
| `PASS` | 選択した検査の範囲で違反も確認候補も検出されなかった |

CLI は原則 1 回につき標準出力に JSON を 1 件返します。`run`、`close`、`summary` が返す `saved` と `missing` はそれぞれ先頭 64 件までです。`saved_count` と `missing_count` が総数で、`summary.json` に全件を記録します。終了コードは `PASS` と `REVIEW` が 0、`FAIL` と `UNVERIFIED` が 2、起動・引数・通信・読み取りのエラーが 1 です。複数の条件が重なると表の上のものが優先されます。進行中の応答は暫定値です。ゲームと書き出しの終了を確認した `run` または `close` の結果を使います。

上のカット試験の出力を調べる例です。

```powershell
$run = $sample.run
& $qa summary $run
& $qa issues $run --limit 10
& $qa timeline $run --from 4 --to 5
& $qa objects $run --frame 5 --prefix forest/ --limit 5
& $qa inspect $run --frame 5 --view color --pixel 350,275 --around 1
& $qa inspect $run --frame 5 --view sun --crop 250,200,200,150
& $qa inspect $run --frame 5 --view weight --crop 250,200,200,150
& $qa texel $run --frame 5 --view shadow0 --pixel 768,768
& $qa analyze $run
```

`timeline` は原寸を保存しなかったフレームを含む記録を読みます。`--from` と `--to` は両端を含む絶対番号で、省略時は検査した全区間が対象です。`--peak` で `list` の `metrics` にある数値項目を選ぶと、大きい順にフレームと値を取得できます。例えば `lod_changes` は前回と同じ配置で LOD が変わった画素数です。`--peak` を外すと時刻順に追跡結果と全指標を表示し、`next` を次の `--from` に使えます。既定は 5 件、上限は 64 件です。`saved` が false のときは `replay` で該当区間を収録します。

`issues` は `total` に確認候補と技術的な違反の合計件数を返します。`next` があれば `--offset` で続きを読みます。収録中は一覧が確定していないため、対話中は `status --session ID` の `reviews` と `failures` を使います。`run` または `close` の完了後にフレーム、原因、代表座標を確認し、`objects` で可視面積の大きい配置から絞り込みます。`pixel` はその配置が実際に見える 1 点、`bounds` は両端を含む矩形です。`next` があれば `--offset` に渡せます。

LOD が切り替わる途中では同じ配置に複数の `levels` が出ます。`objects` に `--lod N` を追加すると、その段階が実際に見える部分だけの面積と矩形、代表座標が得られます。`--prefix` と組み合わせ、`pixel` を `inspect --pixel` または停止中の `pick --pixel` に渡します。同じ木でも境界では画素によって LOD が異なります。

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
| `sun` | 太陽光の可視率。白は可視、黒は影、暗紫は未参照、赤は VSM の参照失敗 |
| `vsm_level`、`vsm_fallback` | VSM 専用。実際のレベル 0〜7 を色分けし、後者では要求より粗いページを使った画素を示す |
| `shadow0` ～ `shadow3` | CSM 専用。太陽の近側から遠側までの 4 枚の D32。`info.reused` は各カスケードの再利用 |
| `cascade`、`blend` | CSM 専用。選択したカスケードと次のカスケードとの混合率 |
| `history`、`previous` | TAA が今回書いた色と線形深度、入力した前回の色と深度。カット直後に `previous` は存在しない |
| `statistics`、`previous_statistics` | RGBA8 の累積数、残差、ちらつき、深度幅。PNG の RGB は順にちらつき、累積数、深度幅 |
| `weight`、`reason` | 今回の実効履歴重みと判断フラグ。複数の判断が同時に立つため、`taa.reasons` を併読 |

VSM の収録では `samples.ndjson` の `info.vsm` に要求・常駐・未割り当て・更新ページ数と
隣接ページの比較結果が入ります。`missing` は要求に対する未割り当てページ数です。
物理枠の上限に達しても粗いページで補える場合があります。`metrics.vsm_fallback` はその画素数、
`metrics.vsm_missing` は代替も見つからなかった画素数です。後者は `shadow` 検査で失敗します。

`texel` に限り `--pixel` を選んだ画像の格子で解釈し、格納値と元のバイトを返します。たとえば `shadow0` ではカスケード 0 の深度を直接読めます。停止中は run と `--frame` を `--session` に置き換えます。

`taa.pixel` はジッターと解像度差を考慮した出力側の画素です。輪郭では手前の物体からモーションを選ぶことがあります。`motion_tap` と `tap_part` を確認してください。`previous_at_same_pixel` は前回の同じ格子点です。再投影や補間を経た採用量は `weight` で確認します。

`samples.ndjson` の `history_reasons` は順に `no_history`、`invalid_depth`、`offscreen`、`depth_rejection`、`reactive`、`clamped`、`recovered`、`lighting_change`、`divergence`、`partial_coverage` の画素数です。たとえば深度で一度棄却し、別の候補を回収した場合は `depth_rejection` と `recovered` が併記されます。

<a id="interactive"></a>

## 同じゲームを別の CLI から操作する

`open` 単独では Enter でプレイを開始して 1 枚目で止まります。指定範囲と `capture` だけを原寸で保存します。`--scenario` を渡したときはその保存条件を使います。

実機は他の計測と重ねず、`open` から `close` まで一つのセッションとして扱います。`open` は準備と 1 フレームの収録を終え、停止してから返ります。`session` の値を別のターミナルで使うこともできます。

```powershell
$s = & $qa open step --api d3d12 --output "$taskRun/interactive" | ConvertFrom-Json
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

1 枚の原寸データ量は各格子で異なります。谷の 1080p、1536 角の 4 カスケード、履歴ありなら生データだけで約 170 MiB です。保存枠は `.bin`、`.json`、`.png` の組に対し既定 1024 MiB です。`quick` の記録を再生するときの枠は 576 MiB で、谷の 1080p の目安は 3 枚です。実行ログ、索引、プレビュー、派生画像は別です。既定で確認候補の前後 2 枚を含め、重なる番号は重複保存しません。指定区間の将来分を見積もって確保し、収まらなかった番号は `missing` に残します。`--only` で検査を続けたまま保存を指定区間だけにできます。

```powershell
$again = (& $qa replay $run --from 3 --frames 3 --limit-mib 512 --output "$taskRun/again" | ConvertFrom-Json).run
& $qa compare $run $again
```

`replay` は終了済みの run に対し入力、カメラ、追跡の履歴を先頭から再現し、指定区間だけを残します。保存枠を超えたときは `replay $run --missing --limit-mib 1024` で不足した番号だけを一度の再生で収録できます。元の `checked` を超える区間は指定できません。`compare` は同じゲーム、ルート、フレーム、tick、ゲーム時刻、カメラ行列、ジッター、格子で対応する画像を比較します。`skipped` には片方しか保存していない番号と条件が合わない番号が入ります。最初の 8 枚の結果は標準出力で、全件は `comparison.json` で確認します。最大の線形 RGB 差が出た場所は `peak_pixel` です。表示色の変化がある先頭 8 枚には sRGB の差を 8 倍に強調した PNG も付きます。

`changed_planes` に差があれば、`differences` の各要素から `view` と `first` を取り、両方の収録に対して同じ `texel --view` と `--pixel` を指定します。`count` は元の画像の全チャンネルを対象に、格納値が異なる画素を 1 画素につき 1 回数えた値です。`changed_pixels` は表示色の RGB だけを比較します。片方がカメラカットで前回の履歴を持たないときは `absent` が `before` または `after` になります。`weight` では履歴の重み、判断フラグ、モーション参照点の X と Y のずれの 4 値を比較できます。

API、データ、シェーダー、配信状態、診断値の違いは検討材料です。比較結果の判定は両実行の一致に関するもので、元の判定も別に残ります。

`analyze` は保存した原寸データを再検査し、連続する番号だけで時間比較を行います。`rescan` に再検査の判定、検査枚数、比較した組数と検出内容を返します。直前の統計を取り直せない区間では、収録中の候補が再検査で現れないことがあります。`online_verdict` は `summary` と同じく準備区間を含む実行全体の判定です。最上位の `verdict` にはこの二つのうち優先度の高い方を残します。カメラカット、隠れ、別の物体への切り替わりは時間差の解釈に注意します。判定とファイル形式の設計は [ライブインスペクタ](../design/live-inspector.md#visual-qa)、検証した範囲は [実機の結果](../verification/runtime.md#visual-qa)を参照してください。処理時間には読み戻しと検査が入ります。速度の評価には [通常のフレーム計測](profiling.md#frame-profiling)を使います。

## 単独の PNG を検査する

収録どうしの比較には `qa compare` を使います。保存済み PNG 2 枚の RGBA 値を直接検査する場合は、未使用の出力先へ結果を書き出します。

```powershell
cargo sashiko qa diff before.png after.png "$taskRun/diff" --channel-tolerance 2 --changed-fraction 0.001
```

この例ではチャンネル差が 2 を超える画素を 0.1% まで許容します。既定は完全一致です。サイズや許容差の不一致では失敗し、`comparison.json` と各画像を残します。サイズが揃っていれば 8 倍に強調した差分も確認できます。
