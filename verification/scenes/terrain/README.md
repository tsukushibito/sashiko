# Terrain Lab

[操作ガイド](../../../docs/guides/terrain-lab.md)に沿って、ルートから PowerShell 7 で
`$project`、`$taskRun`、`$assets` を準備する。初期地形は [ravine.json](ravine.json)。
地形、ロードするモデル、環境の時系列をそろえた独立プロジェクトで、サンプルゲームの素材やセーブは使わない。
GPU を占有する検証は[実機を共有する手順](../../../docs/development/testing.md#shared-gpu)に従う。

<a id="ravine-surveys"></a>

## 渓谷の断面と定点

`cargo run --locked --release -p terrain-lab --example sections -- $project/ravine.json`
で、右岸の岩壁、左手前、林道の横断・終端、浅瀬を 0.5 m ごとに CSV に出力する。
`step_m` は前の点との詳細面の高低差、`angle_deg` はその区間の傾斜角。先頭は両方 0。
地盤の変化を追うため、独立した岩や植生を含めない。

同じ原本の地表と構造物を比較するには、ネイティブ版で次の引数を使う。
各出力先は新しいディレクトリにする。動画は `ravine-pass` の 1〜241 枚目を 60 Hz で読む。

```powershell
$route = @('--assets', $assets, '--source', "$project/ravine.json", '--width', '1920',
    '--scene', 'terrain-rain-gi', '--bare-ground', '--mute', '--ground-vt', '960',
    '--ground-source-cache', "$taskRun/cache")
foreach ($view in 'valley','east-wall','west-spur','road-cut') {
    & $lab @route --survey $view --shots "$taskRun/$view" --dry --sun-minute 720 --still
}
& $lab @route --survey ravine-pass --shots "$taskRun/pass" --dry --sun-minute 855 --all-frames
& $lab @route --survey valley --rain-mm-h 24 --present-mode fifo --frame-thread high-qos --frames 661 --profile-warmup 60 --memory-start 60 --frame-profile "$taskRun/valley.json" --cpu-times "$taskRun/valley-cpu.json"
```

`valley` はカメラ 5 と同じ俯瞰。移動は俯瞰から `east-wall` へ進み、定常降雨では終点で止まる。
夕方は太陽時 1030 分。曇天と雨天の定点では `--dry` をそれぞれ `--rain-mm-h 0` と
`--rain-mm-h 24` に替える。雲量をそろえ、定常の水分を準備して 2 秒経過した画像を保存する。
測定には `native,memory-profiling` でビルドした実行ファイルを使い、
Vulkan では `--vulkan` を付けて出力名を変える。静止画と動画の保存時間は計測に含めない。
動画は PyAV、NumPy、OpenCV のある環境で
`python verification/scenes/terrain/ravine_video.py "$taskRun/pass.mp4" "$taskRun/pass"`。
末尾に 2 本目のディレクトリを加えると、視点・露出・時刻・雨量を照合して左右に並べる。
出力をデコードして 241 枚そろうことも確認する。

### 林道の断面

`cargo run --release --locked -p terrain-lab --example cutting -- $taskRun` で
従来の地盤に法面を加えた `graded.json` と、さらに岩盤の段差を有効にした
`rocky.json` を作る。末尾に任意の原本を指定できる。川の水位と流向、道路中心の高さが維持され、
法面が変化する渓谷で使う。`grading.json` と `relief.json` は元の地形からの差分で、
面積は外周の格子点を半分、四隅を 1/4 として換算する。
各原本で `sections` を実行し、`road` の横断と `end` の縦断を比べる。
同じフォルダーに `base.csv`、`graded.csv`、`rocky.csv` として保存し、
`python verification/scenes/terrain/section_review.py $folder` を実行すると
5 断面の対応する点を選べる `sections.html` ができる。
同じ 36 個の岩を置いた描画の確認は、各原本ごとに出力ディレクトリを作り、
`cargo run --release --locked -p terrain-lab --example walls -- $dir $source` で
地盤からの高さを保った `walls.json` を作る。比較ページを同じフォルダーに
出力した後で断面図を作り直すと、両方のページから相互に移動できる。

### 地質図

`cargo run --locked --release -p terrain-lab --example bedrock -- "$taskRun/bedrock.html"`
で地質図を新規作成し、ブラウザで開く。最後に任意の地形原本のパスを指定できる。
設定のない原本ではメモリ上の複製で標準の `bedrock` を有効にする。左の地図をクリックして座標を選び、
右の項目で岩盤露出、風化、運ばれた土砂、造成、集水、地質、保護範囲を切り替える。
色の範囲を超えても選択した地点の値は読み取れる。長辺 768 区間を超える原本は間引き、外周も表示する。

### 岩の試験場

平らな地面に同寸法の列ごとに風化度の異なる花崗岩を並べる。出力する地形原本を
通常の `--source` に渡す。任意の第 2 引数の CSV には 3 段階の三角形数、
簡略化時の原型に対する最大変位、衝突と間接光の三角形数を記録する。

```powershell
cargo run --locked --release -p terrain-lab --example granite -- "$taskRun/specimens.json" "$taskRun/lod.csv"
& $lab --scene terrain-rain-gi --assets $assets --source "$taskRun/specimens.json" --bare-ground --ground-vt 960 --ground-source-cache "$taskRun/cache" --mute --width 1920 --survey specimen --dry --sun-minute 720 --still --shots "$taskRun/specimen"
```

`--survey quarry` は原型 12 個の全体、`specimen` は節理と接地、`mineral` は近接した鉱物の粒と
割れ目を写す。夕方は 1030 分、夜は 1320 分にする。雨天は `--dry` を `--rain-mm-h 24` に変える。
出力先を分け、同じ設定で `--vulkan` も確認する。
`--rock-lod 0`〜`3` は表示用の形状を固定する。3 は通常、投影直径が約 16 px 以下で使う
遠景用の 24 三角形。接写での品質は 0 と自動選択で確認する。衝突面と間接光用の形状は変えない。

### 岩壁の試作

`cargo run --locked --release -p terrain-lab --example walls -- $taskRun` で
基準の渓谷から `material.json`、`shape.json`、`walls.json` を作る。
右岸の岩棚、左手前の岩塊、林道終端の支持点と保護域の判定を `support.csv` に残す。
接地しない場合や保護域に重なる場合は原本の出力前に停止する。
下と上の床、天井、カメラの停止高さ、歩行距離は `contact.csv` に残す。
この試作での `--bare-ground` は植生と小物を外し、地質設定で配置した岩を残す。
`--survey under-shelf` と `--survey on-shelf` は同じ XZ の岩棚の下と上を確認する追加の固定視点。
上記の定点と動画の `--source` だけを切り替え、静止画を
`$taskRun/版-視点-天候`、動画の連番を `$taskRun/版-ravine-pass-pass` に出力する。
基準の `ravine.json` には版名 `base` を使う。

```powershell
New-Item -ItemType Directory -Force "$taskRun/review"
python verification/scenes/terrain/ravine_video.py "$taskRun/review/before-after.mp4" "$taskRun/base-ravine-pass-pass" "$taskRun/walls-ravine-pass-pass"
python verification/scenes/terrain/survey_review.py --ravine $taskRun "$taskRun/review" "base=現行" "material=材質のみ" "shape=形状のみ" "walls=岩壁と材質"
cargo test --release --locked -p terrain-lab shelf_keeps
```

岩棚の下から見える対岸は反復模様も確認する。正午固定、1920 × 1080、左上原点で
`under-shelf` の X 365〜1169、Y 346〜645 を OpenCV のグレースケールで読み、
float32 に変換する。標準偏差 1.4 と 9 ピクセルのガウス平滑化の差を取り、四辺を
76 ピクセルずつ除いた部分をテンプレートに `TM_CCOEFF_NORMED` で元の差分画像を検索する。
移動距離 20〜76 ピクセルの最大相関と変位を残す。近景の細部は `west-spur` の
X 585〜825、Y 120〜387 から標準偏差 1.45 ピクセルの平滑化を引いた残差の標準偏差を使う。
構図・光源・配置を維持して材質の変更前後を比べる指標で、実写真との一致度は示さない。

### 渓谷全域の岩群

同じ課題の作業フォルダーで地盤と固定岩を作り、地質に応じた群を加える。

```powershell
cargo run --release --locked -p terrain-lab --example cutting -- $taskRun
cargo run --release --locked -p terrain-lab --example walls -- $taskRun "$taskRun/rocky.json"
cargo run --release --locked -p terrain-lab --example groups -- $taskRun "$taskRun/walls.json"
```

最後のコマンドに任意の [配置規則](../../../docs/design/terrain.md#節理に沿う岩壁と転石)
1 件の JSON ファイルを追加できる。比較する原本は固定岩だけの `walls.json` と
群を加えた `groups.json`。後者の個別の支持点は `groups.csv`、親子と越境の集計は
`distribution.json`、道路・河道と岩棚の上下の再検査は `contact.csv` に出す。

上記の定点撮影の手順で `manual` に `walls.json`、`groups` に `groups.json` を使い、
各 4 視点・4 天候を収録したら、配置図付きの比較ページを生成できる。
配置図では岩を選んで親子関係と地盤の上下への張り出しを調べる。
隣の所有区画に属する子は「区画をまたぐ子」の一覧で確認できる。

```powershell
python -B verification/scenes/terrain/survey_review.py $taskRun "$taskRun/review" "manual=手置き36個" "groups=渓谷全体" --ravine --groups
```

標準は岩壁が規則 1（16 m、確率 0.72、子 8 個まで）、転石が規則 2
（9 m、確率 0.91、子 6 個まで）。任意の規則を渡したときはその 1 件だけを使う。
`--survey ravine-pass` は 241 フレーム目で停止し、`--survey ravine-loop` は
同じ経路を 480 フレームごとに往復する。`--rock-lod 0` から `3` はカメラの
形状を固定する比較用で、衝突や DDGI の形状を変更しない。
`rock draws` は最終視点の CPU 選別後の件数。カメラの合計には遷移中の両方が含まれる。
GPU 側の追加の選別と実際の処理時間はフレーム記録で調べる。

```powershell
$flags = @('--scene','terrain-rain-gi','--assets',$assets,'--width','1920','--mute',
    '--bare-ground','--ground-vt','960','--ground-source-cache',"$taskRun/cache",
    '--rain-mm-h','24','--frame-thread','high-qos','--present-mode','fifo',
    '--frames','661','--profile-warmup','60','--memory-start','60')
foreach ($api in 'd3d12','vulkan') {
    $backend = @()
    if ($api -eq 'vulkan') { $backend = @('--vulkan') }
    foreach ($v in 'valley','ravine-loop') {
        foreach ($variant in 'walls','groups') {
            $out = "$taskRun/$variant-$api-$v"
            & $lab @flags @backend --source "$taskRun/$variant.json" --survey $v --frame-profile "$out.json" --cpu-times "$out-cpu.json" *> "$out.log"
            if ($LASTEXITCODE) { throw $out }
        }
    }
}
```

<a id="rock-authoring"></a>

### 岩棚の誘導と編集の検査

上記の `cutting`、`walls`、`groups` から作った同じ作業フォルダーを使う。
`ledges` は [共通の岩編集](../../../docs/design/terrain.md#岩壁の制作と再生成)を使い、決めた位置に
線を引く。元の地盤と水系、固定岩を維持し、再生成結果の全件、接地、上下の歩行を調べる。
集計は `art.json`、個々の岩は `ledges.csv`、上下の通過は `ledge-contact.csv`。

```powershell
cargo run --release --locked -p terrain-lab --example ledges -- $taskRun "$taskRun/groups.json"
$flags = @('--scene','terrain-rain-gi','--assets',$assets,'--mute','--bare-ground')
foreach ($api in 'd3d12','vulkan') {
    $backend = @()
    if ($api -eq 'vulkan') { $backend = @('--vulkan') }
    & $lab @flags @backend --width 1440 --source "$taskRun/rocky.json" --studio-check "$taskRun/edit-$api" --rock-edits
    if ($LASTEXITCODE) { throw "studio $api" }
}
foreach ($v in 'groups','ledges') {
    & $lab @flags --width 1920 --source "$taskRun/$v.json" --ground-vt 960 --ground-source-cache "$taskRun/cache" --survey ravine-pass --dry --sun-minute 855 --all-frames --shots "$taskRun/moving-$v"
    if ($LASTEXITCODE) { throw "pass $v" }
}
python -B verification/scenes/terrain/ravine_video.py "$taskRun/group-ledges.mp4" "$taskRun/moving-groups" "$taskRun/moving-ledges"
```

`--rock-edits` は Terrain Lab の `--studio-check` 専用。未編集の `rocky.json` を与える。
64 フレームの履歴で、最初の岩の公開拒否、手置き、取り消し、やり直し、3D 選択、
移動・回転・拡縮、誘導、固定、除外、地質、全域生成、再読込を調べる。
`workflow.json` に操作したフレーム、岩の数、操作時間（ms）、原本と公開物のダイジェスト、
再公開の書込量を記録する。製品と `development-validation` で出力先を分ける。
単体の `terrain-editor` は `--assets $assets --source "$taskRun/ledges.json" --workspace <新規案件> --mute --bare-ground --ddgi --width 1440 --frames 24` で開く。

定点は `valley`、`grazing`、`east-wall`、`bank`、`west-spur`、`road-cut` で
`--dry --sun-minute 720 --still` を使い、停止後の `rock draws` を記録する。
周回は上記の雨天の手順で `ledges.json`、`ravine-loop` を選び、D3D12 のみ
`--max-fps 60 --present-offset-us 8000` を加える。静止と移動で同じ画質設定を使う。

<a id="sector-atlas"></a>

### 64 m 区画の配信

上記の `groups.json` を生成し、公開先が空の作業用ディレクトリで実行する。
4,096 m の区画は約 6.55 GB、地表被覆の入力は約 579 MB。完成した索引を上書きしない。

```powershell
$out = "$taskRun/travel"
foreach ($m in 256,384,1024,4096) {
    cargo run --release --locked -p terrain-lab --example atlas -- "$taskRun/groups.json" $out $m
    if ($LASTEXITCODE) { throw "atlas $m" }
}
cargo test --release --locked -p sashiko-asset --features terrain,world-encode terrain::atlas
```

`tiles-<m>/atlas.json` が現行版を指す。256 m は編集済みの渓谷。384 m 以上は同じ地質と岩の規則で、
局所的なスタンプ、侵食、編集、河川、固定配置を外し、傾斜を (0.003, −0.004)、波長を 106 m、
起伏を 18 m にした連続地形を使う。384 m では全面を一括計算した結果とも全区画を照合する。

`atlas-<m>.json` に公開した版、サイズ、岩数、再読込の集計を、
`travel-<m>-<幅>.csv` に窓を移すごとの読み込み量、常駐量、到着までの時間を記録する。
起動直後に対角の隅へ飛び、対角線と外周を 16 m 刻みで進んでから、隅と中心に飛ぶ。
各移動先で到着を待ち、共有辺の高さを照合する CPU の配信試験。GPU の時間は含めない。

同じ公開版から衝突と描画を検査する。下の例は `native,memory-profiling` でビルドした
実行ファイルを使う。ゲーム向けには `bake-ground` の出力も配布する。
Lab は入力がない場合に限って起動前に生成する。クックの時間は表示時間に含めない。

```powershell
foreach ($m in 256,384,1024,4096) {
    $tiles = "$out/tiles-$m"
    & $lab --source "$taskRun/groups.json" bake-ground $tiles "$out/cache-$m"
    if ($LASTEXITCODE) { throw "bake-ground $m" }
    cargo run --locked --release -p terrain-lab --example sector_collision -- "$taskRun/groups.json" $tiles "$out/contacts-$m.json"
    if ($LASTEXITCODE) { throw "contact $m" }
}
$profiles = @()
foreach ($api in 'd3d12','vulkan') {
    $backend = @('--max-fps','60','--present-offset-us','8000')
    if ($api -eq 'vulkan') { $backend = @('--vulkan') }
    foreach ($case in @('256 walk 241','384 turn 661','1024 drive 661','4096 jump 831','1024 loop 4101')) {
        $m,$motion,$frames = $case.Split(' ')
        $p = "$out/$m-$motion-$api"
        $check = @()
        if ($motion -eq 'walk') { $check = @('--memory-start','60') }
        & $lab --source "$taskRun/groups.json" --assets $assets --scene terrain-rain-gi `
            --atlas "$out/tiles-$m" --ground-vt 960 --ground-source-cache "$out/cache-$m" `
            --width 1920 --rain-mm-h 25 --wind-mps 3 --bare-ground --mute `
            --grass-route diagonal --wide-route $motion --frames $frames --profile-warmup 60 `
            --present-mode fifo --frame-thread high-qos @backend @check `
            --frame-profile "$p.ndjson" --cpu-times "$p.json" *> "$p.log"
        if ($LASTEXITCODE) { throw $p }
        $profiles += "$p.ndjson"
    }
}
python -B verification/scenes/terrain/sector_report.py --warmup 60 --output "$out/results.json" @profiles
```

D3D12 の比較では `--present-offset-us 8000` を付けた場合と外した場合を別に収録する。
指定は予定した更新開始から提示を試みるまでの最短時間（µs）。上限の半周期を超える指定は
半周期に丸める。描画が遅れたら待たずに提示する。実際の待ち時間は `draw` 内の `present_delay`。
[提示タイミングの設定](../../../docs/design/game-engine.md#frame-pacing)を参照。

集計には 3 ファイルの拡張子を除く名前を揃える。全フレームでのフォーカス、
GPU 計時の回収、描画資源の寿命、読込失敗と岩の上限を検査する。
`passed` は FPS、合算した GPU 時間と提示要求の受理間隔の判定。
`complete` は最終視点への到着を表す。高速移動の途中で停止すると
未着の区画が残ることがある。区画の準備と解放を含む期間の CPU ヒープ操作は、
入れ替えのない歩行と分ける。

### 同じ構図で比べる

調査画像の出力先を `$taskRun/版-視点-天候`（例 `before-east-wall-noon`）とし、
次のコマンドに出力先と版名を渡す。版のキーは半角小文字、数字、下線を使う。

```powershell
python verification/scenes/terrain/survey_review.py $taskRun "$taskRun/review" "before=変更前" "after=変更後"
```

各視点の最終フレームと撮影条件を照合し、PNG をそのまま複製する。出力先の `index.html` を開き、
枠内をドラッグするか、左右の矢印キーで境目を動かす。下のリンクから各画像を原寸で確認できる。
天候名は `noon`、`dusk`、`cloud`、`rain`、`night` を使う。動画用の `pass` は除く。

## 固定シナリオ

| 経路 | 枚数 | 観察するもの |
|---|---:|---|
| `terrain-generation` | 65 | 上空から見た峰、渓流、林道、生成の再現性 |
| `terrain-erosion` | 65 | 32 枚目で侵食を適用した斜面と土砂収支 |
| `terrain-edit` | 65 | 18 枚目で 2 区画に盛り土、49 枚目で取り消し。見た目と接地を照合 |
| `terrain-seam` | 65 | 33 枚目に区画の交点を通過。CPU では共有辺の頂点にレイを照射 |
| `terrain-walk` | 65 | 西から東へカプセルで渡河。足元の地表高と水深 |
| `terrain-water` | 241 | 水辺で降雨、斜面流出、浸透、貯水、乾燥と波紋 |
| `terrain-rain` | 241 | 通常照明で雨粒、飛沫、濡れ、雨音と風音を観察 |
| `terrain-rain-gi` | 241 | 同一カメラ・天気・音で、濡れが DDGI の反射率にも影響する版と比較 |

```powershell
cargo test --locked --release -p terrain-lab
cargo run --locked --release -p terrain-lab -- --headless
cargo sashiko --project $project qa list --json
```

`--headless --scene terrain-walk` のように 1 経路を選べる。
CPU の固定入力は表示やデバイス出力の確認を含まない。画質検査は地形と歩行が 640×360、水と雨の 3 経路が 960×540。一般の不透明面の SSR は無効で、水面独自の反射追跡は有効。
固定検査も制作画面・表示色の収録・速度計測と同じ仮想シャドウマップ（VSM）を使う。
表示用の構成では SSR を有効にする。API ごとに同じ実行物と素材で一組を収録する。
[検査用の出力](../../../docs/guides/visual-qa.md)の `sun`、`vsm_level`、`vsm_fallback` は保存したフレームでも確認できる。
QA の標準出力は通信に使うため、起動時間や描画統計は標準エラーに出し、収録先の `host.log` に残す。
川底の小石は `stream-bed`、橋などの構造物は `structures`、外周の地形は `surround` として水面から区別する。

```powershell
$api = 'vulkan'  # または d3d12
$routes = 'generation','erosion','edit','seam','walk','water','rain','rain-gi'
$runs = foreach ($name in $routes) {
    $path = "$taskRun/$api-$name"
    cargo sashiko --project $project qa run "terrain-$name" --assets $assets --api $api --output $path --json | Out-Host
    if ($LASTEXITCODE) { throw "terrain-$name" }
    $path
}
python -B "$project/check.py" @runs
```

[check.py](check.py) は 8 本の PASS と枚数を要求する。全フレームの観測値で接地、降雨時の水収支・音・波紋、
通常照明と DDGI のカメラと気象の一致を調べる。保存した代表画像で盛り土や取り消しの前後、
照明を変えたときの画素差を検査する。
`terrain-water` は川と窪みの識別子で水面を抽出し、移動ベクトル用の奥行きと解像した深度の一致、VSM 受光、水面の出現と消失も確認する。
36〜38・54〜56・186〜189 枚目では窪みを世界座標で切り出す。水が新たに覆った画素に古い履歴がなく、
以前から水があった位置では前回の水位へ投影し直した移動量と 0.02 画素以内で一致することを要求する。
全フレームで VSM の要求・割り当て・有効深度・参照結果を検査する。隣接ページは同じ位置の外周と内側を
比較し、正規化深度差が 0.001 を超える点が 1% 以上あれば失敗とする。輪郭の丸め差は許容する。
編集前後はジッターが一致する 16・33 枚目の太陽光の可視率が変化し、取り消し直後とその後の
49・65 枚目の太陽光の全チャンネルが 17 枚目に戻ることを検査する。

## 制作画面と表示色の収録

```powershell
cargo sashiko --project $project run --assets $assets -- --width 1920 --studio-check "$taskRun/editor" --frame-thread high-qos --vulkan
cargo sashiko --project $project run --assets $assets -- --scene terrain-rain-gi --shots "$taskRun/gi" --width 1280 --all-frames --vulkan
```

出力先は未作成のディレクトリにする。D3D12 は `--vulkan` を外す。
`--width` で 640〜3840 の 16 の倍数を指定すると画面は 16:9 になる。省略時は
`--frames` による計測が 1920×1080、編集と撮影が 1280×720。Visual QA はシナリオの指定を使う。
`--studio-check` は新しい案件で実際のパネルとポインター処理を通し、別の読者が返した提案の比較、
部分採用、保存・再読込、照明と時刻の切替、UI を隠した歩行、地上 40 cm への移動を行う。
降雨中に止めて保存し、同じ原本から開いた水系の状態・時刻・濡れと収支を照合する。
区画境界をまたぐ道を描き、再びディスクから読み込んだ詳細面と比較して取り消す。
116 枚目には DDGI 使用中に外部から案件を更新し、地形の差し替えと草地の塗装の両方を拒否させる。
165 枚目には面数上限を超える掘削を再現し、
失敗した編集で表示中の原本や保存済みの取り消し・やり直し履歴が変わらないことを調べる。
166〜181 枚目では苔の湿地を塗って保存・再読込し、自動配置へ戻して 2 回取り消し、元の版を確認する。
`workflow.json` と代表画像を保存し、`--all-frames` を付けると全フレームを保存する。
基本は 181 枚、プロジェクトの草本を含む場合は 197 枚、立体草のある草原では 208 枚まで操作する。
ススキの主群落がある場合は 209〜212 枚目で季節変更、取り消し、やり直し、再度の季節変更を検査する。
小物を外した検査では `--bare-ground` を加える。
ブラシの位置は画面上の座標で決まる。編集後の原本を突き合わせるときは表示解像度も揃える。
チャットへの送信、クリップボード、個人の制作データには触れない。
追加検証は `cargo build --locked --release -p terrain-lab --features native,development-validation` で作った
`target/release/terrain-lab.exe` に同じ `--assets` 以下の引数を渡して実行する。

### 編集時間の反復計測

`--studio-check` に `--edit-samples 21` を加えると、指定した照明のまま盛り土、取り消し、
苔の湿地の塗装、取り消しを繰り返す。最初の 1 周を除き、指定した 1〜200 周を集計する。
各操作で原本の切り替えを確認し、最後に案件を開き直して開始時の原本と照合する。
立体草がある場合は予熱中に盛り土と塗装の確定時、各取り消し時の配置を全体再生成と照合する。
同じ操作の再適用と新しい形状の計算を分けるには、別の出力先で `--vary-brush` も指定する。
盛り土の筆跡を幅 2 m の帯で毎回ずらし、直前の確定と異なる原本になったことを確認する。
この場合は毎回、盛り土の確定と取り消しの後に立体草の配置を全体再生成と照合する。照合時間は集計に含めない。
`workflow.json` の `update_ms` は元の操作番号と時間の組で、10 はブラシの押下、14 は盛り土確定、
20 はその取り消し、170 は塗装確定、178 はその取り消し。`p95_ms` は操作別の昇順で
⌈0.95 × 周回数⌉ 番目。計測は入力の取得から更新完了までで、その後の描画・提示を含まない。
画像は保存せず、`--all-frames` と併用できない。[実測と起動例](../../../docs/verification/world.md#terrain-editing)を参照。

#### 編集中の長い停止を調べる

`--edit-samples` では `workflow.json` の `backend` と `edit_timings` も残す。
各記録にはフレーム番号、周回、操作番号、終了時刻（`completed_unix_ms`）、合計時間と区間の列が入る。
周回 0 は予熱で、`update_ms` と p95 には含めない。次の例で予熱後の遅い 5 操作を調べる。

```powershell
$report = Get-Content -Raw -Encoding utf8 "$taskRun/edits/workflow.json" | ConvertFrom-Json
$report.edit_timings | Where-Object { $_.cycle -gt 0 } |
    Sort-Object total_ms -Descending | Select-Object -First 5 | ConvertTo-Json -Depth 5
```

`steps_ms` の各組は区間名と経過ミリ秒。編集スレッド上で時間順に並び、合計は `total_ms` と一致する。
同じ操作の通常時と比べてどの区間が延びたかを見る。外部の記録とは終了時刻で照合する。

- `cook`、`history_read`、`history_cook` は筆跡の適用、履歴の原本読み出し、履歴からの地形生成。
- `wait_idle` は描画の完了待ち。`surface` と `paint_surface` は地表の準備と画像転送を含む。
  `mesh_join`、`worker_join`、`drainage_join` は並行作業を待つ区間で、作業自体の全時間とは異なる。
- `prepare_scene` は間接光を含む描画準備。GPU 処理の時間だけを示す値ではない。
- `case_lock` から `history` までが案件の保存。`file_sync` は書き込んだファイルの同期。
  新しい原本も書く場合、`file_create` から `file_rename` の列が原本と案件の 2 回現れる。
  区間名をキーにして片方を落とさない。

`--shots` は表示色を sRGB の PNG として出力する。既定で代表フレームのみ、`--all-frames` で全枚。
`audio.f32` は 48 kHz、左右交互、リトルエンディアン、60 Hz の 1 tick あたり 800 ステレオサンプル。
`--present-mode fifo|immediate|mailbox` と `--max-fps N` は対話操作と `--frames` 計測で使える。
提示モードの既定は `fifo`。`mailbox` は Vulkan の対応 Surface でだけ選べる。`--no-vsync` は `immediate` の短縮指定。
対話操作は指定がなければ従来どおり上限 60 FPS で、入力と雨の固定ステップは 1 枚ごとに進む。
計測時の既定は上限なし。[共通の計測設定](../../../docs/guides/profiling.md)を参照。

`--camera 0`〜`5` は操作ガイドの `1`〜`6` に対応する。`6`〜`9` は轍、路肩、川岸、窪みの地表から 40 cm。
`--scene terrain-rain-gi-fixed` は反射率を固定し、`--indirect` は DDGI 成分を分離する。
`--no-ssr` で画面空間反射を外せる。収録は毎フレーム GPU の完了を待つので速度の計測には使わない。

<a id="satoyama"></a>

## 初夏の里山

[草原の目標図](../../../docs/design/satoyama.md#草原から見上げる林縁)に合わせ、768 m 四方に踏み跡、混交林、二つの岩峰を配置します。
[地形の設計](src/lab/satoyama.rs)、[アカマツ](satoyama-pine.json)、[穂の出たチガヤ](early-summer.json)、
[四種の原木](../../../docs/development/production-tools.md#woodland)からゲームと検証用のデータを生成できます。
上記の `$assets` は地表素材に使います。植物とシェーダーは作業中のリビジョンから別途組み立てます。
新しい出力先で作業してください。原本と比較用モデルは配布データの外に残ります。

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$bin = Join-Path ($env:CARGO_TARGET_DIR ?? 'target') 'release'
$meadow = Join-Path $taskRun 'Satoyama'
$lab = "$bin/terrain-lab.exe"
cargo build --locked --release -p terrain-lab --features native,memory-profiling
cargo build --locked --release -p sashiko-vegetation-studio --features desktop,capture
python -B "$project/satoyama.py" --assets $assets --bin $bin --out $meadow --publish
$opts = @('--scene','terrain-rain-gi','--assets',"$meadow/assets",
          '--width','1920','--ground-vt','960','--source',"$meadow/Satoyama.json",
          '--landscape-sectors',"$meadow/Sectors",'--frame-thread','high-qos',
          '--present-mode','fifo','--rain-mm-h','0')
& $lab @opts --satoyama meadow
```

- 右ドラッグで向きを変え、WASD で移動、Q/E で上下、Shift で加速、Esc で終了します。
  1～9、0 で以下の定点に戻ります。
- `--vulkan` で別の API を使います。雨では `--rain-mm-h` の値を 24 に変えます。
  時刻、雲、風は原本の `scene.daylight` を使います。個別に指定した場合は引数が優先されます。
- `satoyama-source` は原本だけを書き出します。`landscape-sectors` で原本に対応する
  [区画](#sector-atlas)を作成し、`satoyama-inspect` で接地、踏み跡、区画境界、幹の衝突と樹種の構成を確認します。
  `grounded_gravel` は接地を確認した小石の数、`max_gravel_shift_m` は区画の面に合わせた最大の高さ補正です。
  原本の内容を変更した場合は別の出力先に区画を作り直してください。
- `--publish` を省くと検証用環境までを準備できます。配布時は `player` を
  [Terrain Walk](../../../docs/guides/terrain-runtime.md) の入力にします。

| キー | 視点 | 確認箇所 |
| --- | --- | --- |
| 1 | `meadow` | 主木、林縁と尾根、足元の草、踏み跡 |
| 2・3 | `oak`・`bark` | コナラ全景と幹 |
| 4 | `granite` | 岩峰の奥行きと尾根のアカマツ |
| 5 | `trail` | 踏み跡の横断面、小石、曲がり角 |
| 6 | `crown` | 日なたの広葉と枝先 |
| 7・8 | `woods`・`verge` | 林内の遮光と林縁の低木 |
| 9・0 | `cedar`・`canopy` | 谷筋のスギ、広葉樹の混じる尾根 |

スギの針葉は `T` キーで接写できます。直接起動する場合は `--satoyama cedar-tip` を使います。終了時の
`woodland draws` の `shoots` は原木から描いた小枝の数です。
`branch_shadows` は近距離で立体の枝葉を使って影を描く木の数です。切替中を含めて最大 2 本です。

```powershell
& $lab @opts --satoyama meadow --satoyama-check
& $lab @opts --satoyama gallery --shots "$meadow/Views"
& $lab @opts --satoyama path --frames 1200 --profile-warmup 600 --memory-start 600 --foreground --frame-profile "$meadow/path.ndjson" --cpu-times "$meadow/path.json" --mute
python -B "$project/ground_pages.py" "$meadow/path.ndjson" --warmup 600
cargo sashiko --project examples/terrain-walk package --assets "$meadow/player" --output "$taskRun/SatoyamaGame"
& "$taskRun/SatoyamaGame/terrain-walk.exe" --check
& "$taskRun/SatoyamaGame/terrain-walk.exe" --ddgi
```

`--satoyama-check` は定点切替、6 段の描画、スギの接写で原木の小枝が描画されること、影と移動を検査します。
`gallery` は毎秒 60 刻みで 1 秒ずつ 10 地点を回り、撮影時に `060.png`～`600.png` を残します。
`--shots` または `--frames` の移動経路には `approach`（草原を 5 m 前後）、
`walk`（林縁の方向へ往復）、`path`（踏み跡を毎秒 1.55 m で前進）、`flight`（樹冠の上を往復）、
`oak-travel`（同じコナラを中心に水平距離 146 m から 5.95 m まで近づき、角度を変えながら戻る）があります。
いずれも 600 刻みです。`--shots` に `--all-frames` を加えると途中の画像も保存します。
`path` の終点と始点の間にはカットが入るため、連続した一回の歩行の計測では 600 の倍数だけ準備します。

<a id="satoyama-valley"></a>

### 草原から谷全体を見る

[谷の全景](../../../docs/design/satoyama.md#谷全体の配置)を基準にした、1,024 m 四方の別の原本です。
主木と踏み跡は元の草原と同じ座標にあります。右ドラッグと WASD、Q/E で飛び回れます。
Shift を押すと 60 fps で毎秒約 34 m 進みます。数字キーと T は上の草原と同じです。

| キー | 視点 | 見る方向や目印 |
| --- | --- | --- |
| F1 | `valley` | 二つの岩峰の奥から橋、草原、下流の集落へ |
| F2 | `ridge` | 岩峰の間から谷底へ |
| F3 | `stream` | 上流側のアカマツの根元から渓流へ |
| F4 | `bridge` | 水際から橋桁と対岸へ |
| F5 | `forest-road` | 上流に続く林道 |
| F6 | `fields` | 草原の先の段畑と家並み |
| F7 | `village` | 集落の道から家屋へ |
| F8 | `downstream` | 集落の上から草原と岩峰を振り返る |
| F9 | `pool` | 淵から下流へ。木陰の映り込みと日なたの川底 |
| F10 | `shallows` | 低い視点で浅瀬と川底の集光模様を確認 |
| F11 | `rapids` | 落差のある瀬で岩の左右に分かれる流れ |
| F12 | `deck` | 橋の上から上流と欄干を見渡す |

F5 の林道を上り、川の方へ曲がる細い踏み跡を下ると、人道橋の先に登山道が続きます。
沢をたどり、岩壁の下をつづら折りに登って岩峰の裏を回ると、草原を見下ろす鞍部に出ます。
林道では道の縁に寄った小石と落ち葉、登山道では崩れた岩の下に広がる角礫と、その脇に根付く草木が目印です。
[『雨を曳く鹿』の三人称カメラ](../../../examples/rainbound-hart/README.md#三人称で岩峰まで往復する)でも同じ谷を往復できます。
古い原本を使っている場合は、下の手順で原本と区画を一緒に作り直してください。

H を押すたびに次の順で移動し、最後まで進むと登山口に戻ります。
`--satoyama lookout` のように各地点を直接指定することもできます。

| H の回数 | 視点 | 目印 |
| --- | --- | --- |
| 1 | `trailhead` | 林道から川の方へ曲がる踏み跡 |
| 2 | `footbridge` | 本流を渡る板張りの人道橋 |
| 3 | `confluence` | 西の沢と本流の合流点、河口の転石 |
| 4 | `tributary` | 登山道に沿う沢の水際 |
| 5 | `switchback` | 岩壁の下の折り返し |
| 6 | `granite-pass` | 岩峰の裏にある岩棚とアカマツ |
| 7 | `lookout` | 鞍部から谷底の草原と集落へ |
| 8 | `headwaters` | 小尾根を挟んで本流に注ぐ二つの支流 |
| 9 | `cascade` | 東の沢の岩間を流れる急流 |
| 10 | `gully` | 西の岩峰の麓の涸れ沢 |

P で上流から木橋の手前まで水面すれすれを進みます。60 fps なら約 10 秒です。
途中でもう一度 P を押すか、自分で移動または回転すると、その位置から自由に操作できます。
定点キーでも移動を中断できます。`--satoyama stream-run` なら起動と同時に同じ経路を進みます。
谷の自由移動中は風と水の音も聞こえます。`--mute` で消音しても連番収録の `audio.f32` には
同じ場面のステレオ音声が入ります（48 kHz、32 ビット浮動小数点）。
里山では撮影しないときも `--sun-minute`（午前 0 時からの分）と `--cloud-cover`（雲量の百分率）を指定できます。
時刻と雲量は移動中も定点を切り替えた後も同じです。

上のビルド手順の後で `--valley` を付け、新しい出力先を指定します。配布ゲームが不要なら
`--publish` は省けます。谷の原本を作るコマンドは `& $lab satoyama-source --valley <出力先>` です。

```powershell
$valley = Join-Path $taskRun 'SatoyamaValley'
python -B "$project/satoyama.py" --assets $assets --bin $bin --out $valley --valley --publish
$opts = @('--scene','terrain-rain-gi','--assets',"$valley/assets",
          '--width','1920','--ground-vt','960','--source',"$valley/Satoyama.json",
          '--landscape-sectors',"$valley/Sectors",'--frame-thread','high-qos',
          '--present-mode','fifo','--rain-mm-h','0')
& $lab @opts --satoyama valley
& $lab @opts --satoyama shallows --sun-minute 845 --cloud-cover 17
& $lab @opts --satoyama valley --satoyama-check --mute
& $lab @opts --satoyama valley-gallery --shots "$valley/Views" --mute
& $lab @opts --satoyama mountain-gallery --shots "$valley/Mountain" --mute
& $lab --source "$valley/Satoyama.json" satoyama-inspect "$valley/Sectors"
```

`mountain-gallery` は H の順に `060.png`～`600.png` を保存します。
午後の光で岩壁と道の凹凸を見たい場合は `--sun-minute 844 --cloud-cover 20` を加えます。
`satoyama-inspect` の `valley.gullies` で涸れ沢の落差、`valley.tributaries` で合流点と両岸の高さを、
`valley.hike` と `valley.sector_hike` で一括読み込みと区画配信の往復結果を確認できます。
`valley.grounded_rock_lods` は、一括読み込みで地表の上と下の両方に頂点があった岩の形状数です。
岩 1 個につき近景から遠景まで 3 段階を検査し、地表から離れるか完全に埋まると岩の ID と段階を報告します。

`valley-gallery` は F1～F12 の順に `060.png`～`720.png`、最後に草原の `780.png` を保存します。
[渓流と木橋の目標図](../../../docs/design/satoyama.md#stream-reach)と同じ構図は F3 と F4 です。
二つの橋の材質と地面の継ぎ目は `--satoyama bridge`、`--satoyama deck`、`--satoyama footbridge` に
`--still --mute --shots <新しい保存先>` を付け、晴天と `--rain-mm-h 24` の各 120 枚目で確認します。
下流では丸太の桁、石の積み方、二股の木と縄、上流では片側だけの手すりと縦の板の継ぎ目を見ます。
[部材の原本と番号](crossing/README.md)は二つの橋で共有します。
斜め上から、太い幹と細い枝の間で横木の端を縄が押さえることを確認します。
低い視点では床板に沿う地覆木で柱が止まり、横栓の小口と、少し離れた縦栓の頭が見えます。
`cargo test --locked --release -p terrain-lab --features native structures` で配置とほぞの位置を検査できます。
神鹿の通った板の濡れと猟師の接地は[ゲームの往復](../../../docs/verification/current.md#hart-bridges)で調べます。

水面だけを続けて確認する場合、次のコマンドで F3、F10、F9、F11、F4、F12 の順に 6 枚を撮影できます。
晴天の 6 視点では浅瀬の画面下端で同じ石が二重に見えていないかを検査します。
また左右の音が途切れず、淵より瀬の方が大きく聞こえることを確認します。
流れの向きは、F11 の岩の間の水面を固定視点で 10 秒撮影し、泡や光の模様が
上流から手前へ進むかを調べます。同じ F11 の接触表示では、600 枚すべてで反射の傾きと
濡れ跡が隣接するかを調べます。さらに左右の岩の水際を追跡し、それぞれの帯の下端の中央値が
全体で 2 px 以上動き、隣り合うフレームで 3 px を超えて飛ばないことを確かめます。
最後の `stream-run` は水面の少し上を瀬から木橋まで移動する連続撮影です。
全フレームを残す 3 本は 1 本あたり約 3 GB の空きが目安です。

```powershell
& $lab @opts --satoyama stream-gallery --shots "$valley/StreamViews" --mute
python -B "$project/check_water.py" --stream-gallery "$valley/StreamViews"
& $lab @opts --satoyama stream-gallery --sun-minute 845 --cloud-cover 17 --shots "$valley/Afternoon" --mute
python -B "$project/check_water.py" --stream-gallery "$valley/Afternoon"
& $lab @opts --satoyama rapids --shots "$valley/Rapids" --all-frames --mute
python -B "$project/check_water.py" --rapids "$valley/Rapids"
& $lab @opts --satoyama rapids --water-view contact --shots "$valley/RapidsContact" --all-frames --mute
python -B "$project/check_water.py" --rapids-contact "$valley/RapidsContact"
& $lab @opts --satoyama stream-run --shots "$valley/DownToBridge" --all-frames --mute
```

川底と映り込みを見分けにくいときは `--satoyama bridge --water-view reflection` で水面の
反射成分だけを表示できます。F3、F4、F9～F12 や P の操作はそのまま使えます。
`transmission` は水中で減衰した後に残る光の割合、`refraction` は屈折後の方向、
`depth` は河床までの水深の平方根に応じて明るくなります。上限は川で 1.5 m、水たまりで約 33 cm です。
通常表示に戻すには `--water-view` を外して起動します。
撮影時の `grass.ndjson` にも `water_view` の値が入ります。

岩際は `--satoyama rapids --water-view contact` で確認できます。赤は波や飛沫が届く岩肌、
緑は表面張力により水面の傾きを補った部分、青は泡です。緑はごく細いので、岩に近寄って確認します。
F10 の浅瀬と F11 の瀬では岩の上流と下流で泡の出方が変わります。色は効いている範囲を示すもので、
水位や輝度の測定には使いません。水面自体の反射は `--water-view reflection` で見比べてください。

晴天の `StreamViews` の直下に、同じカメラで撮影した成分別の画像を保存できます。
6 回の撮影で全 360 フレームのカメラ、太陽、草と水の状態、音が一致することを照合し、
各地点で水面に絞って表示の切り替えを検査します。F11 の手前の岩では、緑の接触線の 90% 以上が
赤い濡れ跡から縦または横に 6 px 以内にあり、周囲に青い泡が出ることも確認します。
表示用の色から光量や深さを逆算する検査は含みません。

```powershell
foreach ($mode in 'depth','reflection','transmission','refraction','contact') {
    & $lab @opts --satoyama stream-gallery --water-view $mode --shots "$valley/StreamViews/$mode" --mute
}
python -B "$project/check_water.py" --stream-optics "$valley/StreamViews"
```

`satoyama-inspect` は川の連続性と流向、道、木橋の往復、橋下の遮蔽と家屋の屋根も調べます。
`valley.decks` には里の木橋と人道橋の床面と地形の最小の高低差、検査点数と通路の衝突点数が出ます。
床板が土に埋もれたり、草の根元が橋の上に残ったりした場合は検査に失敗します。
原本と区画を一緒に更新してください。家屋は外形と通行の確認用です。段畑には作物や田面水を置いていません。
`walk` は草原の Z = 18.85 m から −11.15 m までを往復し、Z = 0 の区画境界を 2 回通ります。
同じ区画内を移動したときのメモリ使用は `approach` で調べます。
[実機での検査記録](../../../docs/verification/world.md#satoyama-valley)も参照してください。

### 同じルートの時間を比べる

歩行は `path`、10 地点の切替は `gallery`、接写は `cedar-tip`、樹冠の連続した切替は `oak-travel` です。
木の裏側と岩峰は `--satoyama outlook --shots <出力先> --still` で確認できます。
時間を測るときは `--shots` を外し、ルートと API ごとに別のファイルへ記録してください。
区画の入替を伴う `gallery`、`flight`、`oak-travel` は、全体の確保件数を記録しつつ
定常時のゼロ件を要求する `--memory-start` を外して測ります。

この測定の FIFO は 60 Hz の画面に同期します。更新頻度の違う画面では上限も変わります。
アプリ側でも制限するには `--max-fps 60` を加えます。同期を外して測るには `$opts` の `'--present-mode','fifo'` を
`'--present-mode','immediate'` に置き換えます。測定中は画面を最前面に保ちます。
`ms.combined_gpu` は描画グラフ、地表ページ、区画転送、提示の GPU 時間をフレームごとに足した値です。
平均 fps は 1,000 を `ms.interval.mean` で割ります。

[雨の渓流から木橋までの描画時間](../../../docs/verification/vegetation.md#rain-stream-budget)は、
谷の `$opts` の雨量だけを 24 mm/h に替え、2 周の準備後に 1 周分を測ります。
Vulkan では `--vulkan` を追加します。定点の `stream` と `bridge` は総数を 1,200、
準備とメモリ計測の開始を 600 にします。撮影は別の起動で行い、時間の集計には含めません。

```powershell
$wet = $opts.Clone()
$wet[[array]::IndexOf($wet, '--rain-mm-h') + 1] = '24'
& $lab @wet --satoyama stream-run --frames 1800 --profile-warmup 1200 --memory-start 1200 --foreground --frame-profile "$valley/rain.ndjson" --cpu-times "$valley/rain-cpu.json" --mute
python -B "$project/ground_pages.py" "$valley/rain.ndjson" --warmup 1200 --through 1800
& $lab @wet --satoyama stream-run --shots "$valley/RainFrames" --all-frames --mute
```

里山では `--shadow-quality lightweight` が既定です。`--shadow-quality standard` と比較する場合は
`--virtual-lod-bias` を外します。バイアスの指定は段だけを上書きし、中間段の要求方針を残します。
`--local-light` を加えると、視点に追従する 80 cd、半径 5 m の点光源を 1 灯使います。
光源なしの予算と分けて計測し、`--satoyama stream-gallery` の同じ地点で点灯前後を比べます。

`ground_pages.py` の `combined_gpu` は各フレームに属する地表生成、区画転送と提示を含めてから分位点を求めます。
`depth` は共有または専用受光深度と追加のカメラ深度、`foliage` は草と樹冠の材質、
`shadows` はページ要求とアトラス更新を含む影処理、`temporal` は草の動き補正と時間方向の処理です。
分割時の照明とフォワードの葉は `scene_opaque` に入ります。内訳と親の値を二重に足さないでください。
`foliage_paths` は材質を先に書く `early`、深度の確定を待つ `split_late`、局所光の `forward_local`、
個別の補助光や診断用の `forward_fill`、他のフォワード描画の `forward_other`、
可視性バッファの `visibility` を記録ごとに数えます。複数ビューや再記録ではフレーム数より多くなります。
経路やカウンターが変わる版を比べるときはそれぞれを集計し、同じ負荷を要求する `--against` は使いません。

[渓流の回帰比較](compare_stream.py)では `$before` と `$after` に同じ API、天候、解像度で取得した出力を指定します。
`profiles` は計測区間の 600 件をすべて使います。定点には `--fixed` を加えます。点灯時は `--require-budget` を外します。
`--require-budget` は背景 GPU p95 が 13.70 ms 以下で、変更前からの増加も 0.20 ms 以下なら通ります。
`draws` は全描画数、`woodland` は樹木の段別本数、三角形数、影の三角形数などの合計です。
1 フレームあたりの値は `frames` で割ります。`ms.terrain_woodland_cpu` と `ms.submit_cpu` に
木の選択と送信の時間を、`ms.shadow_requests` と `ms.shadow_atlas` に影のページ要求と更新の時間を記録します。
`images` は `grass.ndjson` の視点・空・水分と連番を照合し、8 ビット RGB の平均絶対差、PSNR、
8 階調超の画素率を求めます。移動では連続フレームの符号付き変化の差も求め、定点間のカットは含めません。

```powershell
python -B "$project/compare_stream.py" profiles "$before/rain.ndjson" "$after/rain.ndjson" --require-budget
python -B "$project/compare_stream.py" images "$before/RainFrames" "$after/RainFrames"
python -B "$project/compare_stream.py" images "$before/Gallery" "$after/Gallery" --gallery
```

GPU の詳細計測を外して提示間隔を調べる場合は次のようにします。最後の 600 区間だけが比較対象です。

```powershell
& $lab @opts --satoyama path --frames 1200 --profile-warmup 600 --memory-start 600 --foreground --frame-intervals "$meadow/intervals.json" --cpu-times "$meadow/cpu.json" --mute
$intervals = (Get-Content -Raw -LiteralPath "$meadow/intervals.json" | ConvertFrom-Json)[-600..-1]
$ordered = $intervals | Sort-Object
[pscustomobject]@{
    fps = 1000 / ($intervals | Measure-Object -Average).Average
    p95_ms = $ordered[569]
    p99_ms = $ordered[593]
    over_18_ms = @($intervals | Where-Object { $_ -gt 18 }).Count
}
```

[実機での時間と制約](../../../docs/verification/vegetation.md#woodland-performance)も参照してください。

### 単木の樹冠を照合する

```powershell
foreach ($tree in 'konara','arakashi','sugi-ravine','yamatsutsuji') {
    & "$bin/vegetation.exe" edit --preset $tree --seed 42 --clean --study --out "$meadow/Studio/$tree"
}
python -B "$project/woodland_coverage.py" "$meadow/Studio" --max-area-error 0.08 --max-residual 0.24 --lighting
```

Pillow と NumPy が必要です。正面、側面、背面で原木とゲーム用 6 段を比べます。
`--lighting` を付けると、昼、順光、横光、逆光で樹木が写った画素の平均輝度も出力します。
明るさは表示画像の RGB から求めた比較値です。面積と空間分布の判定からは独立しています。
木橋とアカマツの岸では `stream-gallery` の 300 と 060、移動中は `stream-run` と `oak-travel` を確認します。
`--lod 2` と `--lod 3` の単木で主枝の曲がりと葉の隙間を、`--lod 4` と `--lod 5` では樹冠の輪郭を比較します。
[葉の GPU 展開実験](branchlets/README.md)には `$meadow/Models` を使えます。
[実機での結果と制約](../../../docs/verification/vegetation.md#woodland)も参照してください。

<a id="susuki"></a>

<a id="akamatsu-meadow"></a>

## 草原のアカマツ

[アカマツのゲーム用モデル](../../../docs/development/production-tools.md#akamatsu-meadow)を生成し、
[夏と秋の草](#ススキの夏と秋)の手順で `$assets` に草のデータを入れます。
草原の地形と配置は [固定の試験区](src/lab/pine.rs)から起動時に作ります。編集案件や谷の地形は使いません。

```powershell
foreach ($ext in 'tree','bark') {
    Copy-Item -LiteralPath "$pine/model.$ext" -Destination "$assets/plants/akamatsu-field.$ext"
}
$opts = @('--scene','terrain-rain-gi','--width','1920','--ground-vt','960','--frame-thread','high-qos')
cargo sashiko --project $project run --assets $assets -- @opts --pine meadow --max-fps 60
foreach ($mode in 'normal','detail') {
    cargo sashiko --project $project run --assets $assets -- @opts --pine bark --pine-mode $mode --dry --sun-minute 845 --cloud-cover 38 --shots "$taskRun/pine-$mode" --still
}
```

自由移動では右ドラッグで視線、WASD で移動、Q/E で上下、Shift で加速、Esc で終了します。
1〜8 で `meadow`（草原）、`whole`（一本の全体）、`bark`（幹の基準点から 30 cm）、`rake`（斜め）、`roots`（根元）、`crown`（樹冠）、`woods`（林内）、`collar`（根元正面）に移動します。
根元を調べるときは 2 で全景を見て、8 で同じ方向から付け根に寄ります。8 のまま B で薄片を消すと、焼き込んだ樹皮を近くで確認できます。
樹形の比較にはカメラを固定した `whole` と `meadow` を使います。接写と接近経路の終点は草原の松の設計から地上 1.55 m の幹の位置と向きを求めるため、幹の傾きや太さに追従します。
9 で梢の接写（`--pine needles`）、0 で樹冠正面（`--pine canopy`）、N で GPU 針葉とカードを切り替えます。
`--pine sprig` は同じ梢の少し離れた視点、`--pine crown-flight` は接写から樹冠の外へ退き、元へ戻る収録・計測用の経路です。
`--pine-mode cards` を指定すると立体樹皮を保ったままカードだけに固定して撮影できます。
B で焼き込みの幹と立体の樹皮を比較できます。遠くはどちらも焼き込みです。
`--pine meadow --pine-check` はこの順に視点移動、接写の切替、前進を検査し、描画結果を確認して終了します。

`--pine-mode off` で木なし、`normal` で通常の三段、既定の `detail` で接写の薄片も描きます。
`--shots` または `--frames` での `--pine approach` は幹に近づいて戻る経路、`--pine walk` は林内の往復です。
カメラは 60 Hz で一周 600 刻みです。定常の雨と風は `--rain-mm-h 24 --wind-mps 5` で指定します。
[同じ経路の計測条件と結果](../../../docs/verification/vegetation.md#akamatsu-meadow)も参照してください。

#### 針葉の投影面積を照合する

`--pine canopy --pine-mode detail --width 1920 --rain-mm-h 0 --wind-mps 0 --sun-minute 845 --cloud-cover 38 --sky-exposure --shots <dir> --still`
で撮った `120.png` のパスを `SASHIKO_PINE_CANOPY` に渡します。
`cargo test --release -p terrain-lab --features native master_canopy_coverage -- --ignored --nocapture` で
原木を同じ視点で各画素 2×2 点に投影し、上端から 432 行の左右各 768 列の被覆率を照合します。
この時刻と露出では B が 75 を超え、R と G の両方を 10 より大きく上回る画素を空と判定します。
許容差は各領域 4 パーセントポイントです。カードは比較用で、目標値には使いません。
画像を指定しなければ原木の測定のみを実行します。任意の `SASHIKO_PINE_MASK` に未使用のファイル名を渡すと
原木の上部 432 行を白地に黒のシルエットとして保存します。

中景のカードは上記の撮影引数で `--pine whole` に替え、`120.png` のパスを `SASHIKO_PINE_WHOLE` に渡します。
`cargo test --release -p terrain-lab --features native master_whole_coverage -- --ignored --nocapture` は
主木の上部中央（横 576〜1343、縦 0〜431）を同じ方法で照合します。朝夕は空の色も変わるため、数値判定は 845 分の画像で行います。

### アカマツの試験区をゲームへ配布する

前の手順で用意した `$assets` と新しい出力先を使います。コマンドはリポジトリのルートで実行します。
`pine-source` は 29 本の配置を含む地形原本を書き出します。既存のファイルは上書きしません。
地形原本の `scene.grove.asset` と各配置の `asset` は同じ原型を指します。
`scene.grove.stem` は初期設計から生成した幹の断面列です。樹形を変更した場合は同じ原型の `tree.json` の `stem` で更新します。
公開データから到達できるオブジェクトと承認済みシェーダーだけを[既存の配布手順](../../../tools/sashiko-asset-cook/python/terrain_project.py)で取り出します。

```powershell
cargo build --release --locked -p terrain-lab --features native
$targetDir = $env:CARGO_TARGET_DIR ?? 'target'
$lab = "$targetDir/release/terrain-lab.exe"
$doc = "$taskRun/pine.json"
$caseDir = "$taskRun/pine-case"
$data = "$taskRun/pine-player"
& $lab pine-source $doc
& $lab --source $doc --workspace $caseDir review publish --maps $assets
python -B -c "import sys; from pathlib import Path; sys.path.insert(0,'tools/sashiko-asset-cook/python'); import terrain_project; terrain_project.emit(*map(Path,sys.argv[1:]))" "$caseDir/world" $assets $data
cargo sashiko --project examples/terrain-walk package --assets $data --output "$taskRun/pine-game"
& "$taskRun/pine-game/terrain-walk.exe" --check
& "$taskRun/pine-game/terrain-walk.exe" --ddgi --rain
```

開始時の向きのまま W で前進すると、主木の当たり判定を確認できます。
ゲームの移動と天候の操作は [Terrain Walk](../../../docs/guides/terrain-runtime.md) を参照してください。

## ススキの夏と秋

[地形の作例](../../../docs/guides/terrain-runtime.md#ノシバとチガヤを配置する)で取り込んだ
`$meadow/assets` と、Terrain Lab 専用にクックした `$assets` を使う。
単株と群落の設計から両季節の草を生成しておき、切替時は地形の主群落だけを差し替える。
`--susuki` は新規案件と撮影で初期状態を指定する。既存案件の編集には **Y** を使う。

```powershell
cargo build --locked --release -p sashiko-vegetation-studio
$targetDir = $env:CARGO_TARGET_DIR ?? 'target'
$env:SASHIKO_VEGETATION = (Resolve-Path "$targetDir/release/vegetation.exe").Path
$env:SASHIKO_TERRAIN_MATERIALS = (Resolve-Path "$meadow/assets").Path
$env:SASHIKO_TERRAIN_LIBRARY = (Resolve-Path tools/sashiko-asset-cook/python/terrain_library.py).Path
python -B $env:SASHIKO_TERRAIN_LIBRARY $assets --plants turf cogon susuki-summer susuki-autumn
$opts = @('--source',"$meadow/terrain.json",'--scene','terrain-rain-gi','--frame-thread','high-qos')
foreach ($season in 'summer','autumn') {
    cargo sashiko --project $project run --assets $assets -- @opts --susuki $season --width 1920 --dry --camera 0 --shots "$taskRun/$season"
}
cargo sashiko --project $project run --assets $assets -- @opts --width 1280 --susuki summer --studio-check "$taskRun/susuki-edit"
```

撮影時は `--dry` を外して雨天、`--camera 5` で全景を確認できる。
`--studio-check` の代わりに `--workspace` と新しい案件のパスを渡せば、対話的に切り替えられる。

### 草の光と影を同条件で撮る

林道西側の同じ群落を、`--camera 17` は地上 30 cm の株の中から、
`--camera 18` は地上 1.35 m で穂に向かって、`--camera 19` は地上 60 cm の道側から見る。
地上高と個々の葉までの距離は異なる。葉をカメラから 30 cm で見るには、
[植生エディタ](../../../docs/development/production-tools.md)を `--features capture` でビルドし、
`edit --preset susuki-summer --camera near --gpu-grass --lod 0 --clean --out DIR --shot DIR/frame.png` を使う。

`--shots` に `--sky-exposure` を加えると、水平面の基準照度から露出を決める。
同じ天気・太陽時なら、画面内の草の色や量が変わっても同じ EV を使う。
通常の撮影と同じ自動露出も別に確認するには、この指定を外す。
`--sun-minute` は太陽時を午前 0 時からの分数で指定する。撮影の既定は全視点で 585 分（09:45）。
対話画面では `--camera 18` と `--camera 20` の初期時刻を 15:10 にしている。保存した時刻と `--night` は優先する。
撮影で同じ逆光にするには `--sun-minute 910` を付ける。
`--dry --cloud-cover 95` では乾燥時の風と降水量を保ったまま雲量を 95 % にする。

```powershell
$lighting = @('--susuki','autumn','--width',1920,'--sky-exposure','--dry')
cargo sashiko --project $project run --assets $assets -- @opts @lighting --camera 19 --shots "$taskRun/verge"
cargo sashiko --project $project run --assets $assets -- @opts @lighting --camera 17 --cloud-cover 95 --shots "$taskRun/cloud"
cargo sashiko --project $project run --assets $assets -- @opts @lighting --camera 18 --sun-minute 910 --shots "$taskRun/back"
```

各フォルダーの `grass.ndjson` に視点、太陽方向、雲量と、`--sky-exposure` 指定時の基準 EV を記録する。
雨は `--dry` と `--cloud-cover` を外し、120 枚目の強雨と 168 枚目の雨上がりを比べる。

同じ原本を使い、変更前後で出力先を分ける。比較する PNG の隣に `grass.ndjson` を置いたまま、
[草の比較スクリプト](grass_distance.py)にカメラ 17 は `thicket`、19 は `verge`、
秋の 18（15:10）は `backlight` を指定する。以下は `$before` と `$after` に各版の撮影先を指定した例。

```powershell
python -B verification/scenes/terrain/grass_distance.py backlight "$before/back/168.png" "$after/back/168.png" --check-lighting
```

`--check-lighting` は 1 枚目から指定した番号までの撮影記録と露出を照合する。画像は 1920 × 1080 の原寸を使う。
明るさは表示色の RGB に重みを掛けた値で、各成分が 5 以下、250 以上の画素の割合も出力する。
比較領域には葉や穂の隙間に見える土や岩も含まれる。草だけを抽出した測定ではない。

遠景は変更前後で群落をそれぞれ再クックし、同じ地形、視点、季節で撮影する。
比較の基準は `--susuki $season` を `--without-grass` に替えて撮影する。
全景では [grass_distance.py](grass_distance.py) に
`valley <変更前の168.png> <変更後の168.png> --without-grass <草なしの168.png>` を渡す。
林道では `valley` を `road` に替える。入力は 1920 × 1080 の原寸。
`greener_percent` は草なしに比べて緑の比率が 0.035 より大きく増えた画素の割合、
`changed_rgb_percent` は RGB のいずれかが 18 階調以上変わった画素の割合で、秋の穂や黄葉も拾える。
どちらも地表の投影色や陰影を含む。[葉幅と本数の実測](../../../docs/verification/vegetation.md#blade-width)と併せて比較する。

### 草の LOD と道に落ちる影を調べる

`--grass-route` 単独または `diagonal` は従来の斜め移動を使う。
次の経路は小さな渓谷の林道専用で、`--wide-route`、対話編集、`--grass-demo` と併用しない。
最初の 48 枚は同じ視点で影、TAA、間接光を準備する。移動は 241 枚目で止まる。

| 経路 | 確認する場所 |
|---|---|
| `verge` | 林道を 6.4 m 前進する。草の影と日なたの土を同時に見る |
| `retreat` | 同じ群落から 14 m 後退し、カメラを 1.12 m 上げる。近景の株から中景までの移行を見る |
| `rise` | 同じ区画を見下ろしながら 14〜108 m まで遠ざかり、LOD 3、4、地表への移行を見る |
| `inside`、`outside` | 西側の区画中心からの距離が 4.5 m をまたぐよう、Z 方向に 2 mm だけ離した静止視点 |

手動で見るには新しい作業フォルダーを指定し、`--camera 20` で起動する。標準の渓谷では
`inside` と同じ視点から 15:10 の林道を前後に移動できる。保存済みの天候と夜間指定を優先する。

同じ地形、夏のススキ、晴れ、15:10、1920 × 1080 で各版の `$shots` を分けて実行する。
移動中の全フレームを保存するには `--all-frames` を加える。

```powershell
foreach ($route in 'inside','outside','verge','retreat','rise') {
    cargo sashiko --project $project run --assets $assets -- @opts --susuki summer --width 1920 --mute --dry --sky-exposure --sun-minute 910 --grass-route $route --shots "$shots/$route"
}
python -B verification/scenes/terrain/grass_boundary.py "$before/inside/168.png" "$before/outside/168.png" "$after/inside/168.png" "$after/outside/168.png"
```

[境界の検査](grass_boundary.py)は同じ番号までの視点、太陽方向、雲量、露出と移動の履歴を照合する。
旧版で影が途切れる路面と、その隣の日なたを別々に集計する。表示階調の差には 2 mm の視差も含む。
向かいの草むらでは、画面に固定された [LOD マスク](../../../crates/sashiko-renderer-pbr/shaders/geometry/lod.hlsli)
の値が 0.5 未満の画素とそれ以外で、平均表示輝度の差を求める。網目の強さの目安であり、
葉や背景自体の模様も含むため、同時に出力する範囲全体の明るさと原寸画像も確認する。
投影用の形状を変える場合、通常の静止画の比較にも `--check-lighting` の代わりに
`--changed-casters` を使える。両方で投影数と三角形数が正であることを確かめ、これらの値の差だけを許す。

## 草地 5 種の比較

立体の草は通常表示を含めて生成しない。以下は木・置き石・その影や間接光も外した地上 40 cm からの同条件比較。
種類の指定は撮影地点に手描きと同じストロークを作る。省略時は地形に応じた自動配置になる。
`$taskRun` は作業中の課題の出力先。以下の撮影コマンドはそれぞれ新しい出力先を使う。

```powershell
$opts = '--bare-ground','--width','1920','--scene','terrain-rain-gi'
$surveys = foreach ($style in 'meadow','green','dry','moss','litter') {
    $path = "$taskRun/cover-$style"
    cargo sashiko --project $project run --assets $assets -- @opts --shots $path --survey meadow --ground-style $style | Out-Host
    if ($LASTEXITCODE) { throw $style }
    $path
}
python -B "$project/check_cover.py" @surveys
cargo sashiko --project $project run --assets $assets -- @opts --shots "$taskRun/strip" --survey strip --ground-style strip --dry --still
cargo sashiko --project $project run --assets $assets -- @opts --shots "$taskRun/sweep" --survey sweep --ground-style strip --dry --all-frames
```

[check_cover.py](check_cover.py) は 5 本のカメラ、時計、雨、水量、音声を照合し、代表 4 枚の全ペアで
材質の取り違えや同じ画像の使い回しを検出する。任意の `--road OLD NEW` は旧版と新版で
`--survey road` を撮影した場合の対照。林道中央を保つので代表 4 枚の RGB 平均絶対差が各 1 以下であることを求める。
変化を期待する通常の地表比較は次節の検査を使う。見た目は等倍で確認する。

## 小物なしの地表比較

同じ地形の原本を使い、川と水たまりを残す。地表に沿うカメラは轍を変更すると位置が動くため、
比較収録の `--survey` は絶対座標を使う。既定では直射と天空光を合わせた水平面照度から露出を決め、
制作画面と同じ上限 +4 EV を適用する。最初の天候で 48 枚描画してから
241 枚のカメラ、光、時刻、雨量、貯水量を `survey.ndjson` に記録する。次は D3D12 の例。
Vulkan は各起動の末尾に `--vulkan` を加える。収録先は API、版ごとに分ける。

```powershell
$output = "$taskRun/survey"
New-Item -ItemType Directory -Path $output | Out-Null
$surveys = foreach ($lighting in 'gi','ibl') {
    $scene = if ($lighting -eq 'gi') { 'terrain-rain-gi' } else { 'terrain-rain' }
    foreach ($site in 'approach','road','shoulder','bank','pool','stream','east','west') {
        $folder = "$output/$lighting-$site"
        $camera = $site
        $extra = @()
        if ($site -eq 'approach') { $extra += '--dry' }
        if ($site -in 'east','west') {
            $camera = 'shoulder'
            $minute = if ($site -eq 'east') { 532 } else { 908 }
            $extra += @('--sun-minute', $minute, '--dry')
        }
        cargo sashiko --project $project run --assets $assets -- --bare-ground --width 1920 --scene $scene --shots $folder --survey $camera @extra | Out-Host
        if ($LASTEXITCODE) { throw $site }
        $folder
    }
}
python -B "$project/check_ground.py" @surveys
```

動画用には `--all-frames` を追加する。乾燥、豪雨、雨上がり、乾燥途中の代表フレームは 1、120、168、241。
同じ構成の比較元があれば `check_ground.py --before $reference @surveys` で時系列と音の一致、画像の変化を調べる。
比較用のコードは `8d771e7b`（従来材質・基準格子）、`0692fa28`（材質変更時点）、`a0ab34de`（詳細面と VSM、水面変更前）。
追加の撮影位置と夜間の比較には両版で同じ視点・測光を使う。
各版の原本、素材一覧、レビュー済みシェーダーに従い、別の出力先に構築する。

シャドウアクネを見分けるには、**同じ詳細地形と材質**のまま影だけを切り替える。
下の検査は日向に現れる偽の暗点と、崖による実際の影が消えていないかを別々に調べる。

```powershell
$output = "$taskRun/shadows"
New-Item -ItemType Directory -Path $output | Out-Null
foreach ($site in 'shoulder-532','road-585','shoulder-508') {
    $camera,$minute = $site.Split('-')
    foreach ($kind in 'vsm','off') {
        cargo sashiko --project $project run --assets $assets -- --bare-ground --width 1920 --scene terrain-rain-gi --shots "$output/$site-$kind" --survey $camera --sun-minute $minute --dry --still --shadows $kind
        if ($LASTEXITCODE) { throw $site }
    }
}
python -B "$project/check_ground.py" --shadows $output
```

## 水面と水際の比較

`--survey overhead` は浅瀬を真上から、`grazing` は低い位置から、`pan` は川に沿って移動しながら撮る。
`bank` は岸の湿り、`stream` は歩行視点での林道と渓流、`pool` と `rut` は窪みと轍を観察する。
`ford` と `wade` はカメラと独立した接地判定で浅瀬と林道の水たまりを歩く。
`--dry` は無降雨、`--sun-minute` は午前 0 時からの分数。朝・昼・夕・夜の静止画は
`--dry --still` と 390、720、1020、1260 を組み合わせる。比較には入射照度に基づく固定露出を使う。
上限は制作画面と同じ +4 EV、共通の補正は −0.33 EV。通常の測光と比較するには `--auto-exposure` を加える。
この場合 `survey.ndjson` の `ev` は当該フレームの完了後に取得した自動露出で、補正値はヘッダーに記録する。

```powershell
$output = "$taskRun/water"
New-Item -ItemType Directory -Path $output | Out-Null
foreach ($site in 'grazing','pan','ford','wade','stream','stream-terrain') {
    $opts = @('--survey',($site -replace '-terrain$',''))
    if ($site -in 'grazing','pan','ford') { $opts += '--dry' }
    if ($site -notlike 'stream*') { $opts += '--all-frames' }
    if ($site -eq 'stream-terrain') { $opts += '--no-ssr' }
    cargo sashiko --project $project run --assets $assets -- --bare-ground --width 1920 --scene terrain-rain-gi --shots "$output/d3d12-gi-$site" @opts
    if ($LASTEXITCODE) { throw $site }
}
python -B "$project/check_water.py" --sequence $output --fallback $output
```

[連続画像の検査](check_water.py)はカメラ移動と歩行で画面端の明るさが急に変わらないこと、
固定視点で水面に動きがあり全体が明滅しないこと、歩数や飛沫の有無を調べる。
`--fallback` は画面空間の反射を外しても水量・視点・音が変わらず、地形と空による補完が黒く抜けないかを調べる。
検査に使う閾値はこの地形と露出での表示値。物理量の測定やすべての残像の検出には使えない。

```powershell
$diag = "$taskRun/water-views"
New-Item -ItemType Directory -Path $diag | Out-Null
foreach ($site in 'pool','bank','stream') {
    foreach ($view in 'shaded','depth','moisture','film','turbidity','reflection','refraction','transmission','shore') {
        $opts = @()
        if ($view -ne 'shaded') { $opts += @('--water-view',$view) }
        cargo sashiko --project $project run --assets $assets -- --bare-ground --width 1920 --scene terrain-rain-gi --shots "$diag/$site-$view" --survey $site @opts
        if ($LASTEXITCODE) { throw "$site $view" }
    }
}
python -B "$project/check_water.py" --diagnostics $diag
```

各地点の通常表示と 8 成分でカメラ・露出・天気・水量・音を照合する。
水深、含水、表面水膜、濁り、反射、屈折、透過、水際を切り替え、
水の広がりと後退、水膜より長く残る湿り、川の濁りと透過率の変化を調べる。
[水槽試験](../../../crates/sashiko-renderer-pbr/src/passes/water/gpu.rs)は
同じ光学関数に水深 0、5 mm、5 cm、29 cm、1.5 m を与え、独立に計算した CPU の値と比較する。
視線と鉛直の角度は 0、50、82 度で、清水と濁水の双方を使う。透過率と反射率、屈折と
水底の交点に加え、水中の拡散面から空気側へ出る放射輝度の比も検査する。
D3D12 と Vulkan を備えた実機で次を実行する。

```powershell
cargo test --release --locked -p sashiko-renderer-pbr --features vulkan,d3d12,quality-capture,development-validation --lib passes::water::gpu -- --ignored --nocapture --test-threads=1
```

### 満月と自動露出の照合

制作画面では `--night` で晴れた 22:00 に川を見渡す。`--moonless` なら月の円盤・直射・天空への寄与を外す。
次の固定構図では同じ自動露出を使い、`sky` で月の投影と星、`grazing` で川面の光、`bank` で岸の照明を調べる。

```powershell
foreach ($api in 'd3d12','vulkan') {
    $night = "$taskRun/moon-$api"
    New-Item -ItemType Directory -Path $night | Out-Null
    foreach ($mode in 'moon','moonless') {
        $opts = @('--auto-exposure','--dry','--still','--sun-minute','1320')
        if ($mode -eq 'moonless') { $opts += '--moonless' }
        if ($api -eq 'vulkan') { $opts += '--vulkan' }
        foreach ($site in 'sky','bank','grazing') {
            cargo sashiko --project $project run --assets $assets -- --bare-ground --width 1920 --scene terrain-rain-gi --shots "$night/$mode-$site-1320" --survey $site @opts
            if ($LASTEXITCODE) { throw $site }
        }
    }
    python -B "$project/check_water.py" --moon $night
    if ($LASTEXITCODE) { throw $api }
}
```

`cargo test --release --locked -p terrain-lab --features native moon` は月の効果が昼に残らないことと、
満月の模様・角直径から計算した照度を主光に合わせていることを調べる。
月の輪郭は表示変換と時間的 AA の影響を含む。白い画素の数と角直径は別に記録する。

## 雨量と表示周期の比較

固定雨量は 0〜90 mm/h。風の設定は 0〜15 m/s、既定は 3。1 時間分の水収支を事前に進めて水位を保ち、
10 秒間の雨粒、風、波紋と音を 60 Hz で更新する。0 mm/h も同じ曇天にする。通常の `--dry` は晴天。
`--rain-hz` は収録の表示周期で、処理速度の測定には使わない。120 Hz では同じ状態を 2 回描く。
時刻、カメラ、露出、雨量を固定し、5 秒後の画像は順に 150、300、600 枚目。

```powershell
$exe = 'target/release/terrain-lab.exe'
$common = '--assets',$assets,'--scene','terrain-rain-gi','--bare-ground','--width','1920','--survey','stream'
$series = foreach ($hz in 60,30,120) {
    $rates = if ($hz -eq 60) { 0,2,8,24,50,90 } else { 90 }
    foreach ($rate in $rates) {
        $dir = "$taskRun/rain-$rate-$hz"
        & $exe @common --rain-mm-h $rate --wind-mps 3 --rain-hz $hz --shots $dir
        if ($LASTEXITCODE) { throw $dir }
        $dir
    }
}
python -B "$project/check_rain.py" @series
```

上記の 09:45 の渓流では画面左の斜面の前で RGB が 8 階調を超えて変わる画素の割合も比較する。
水面と空を除いた固定範囲で、降雨強度とともに画素の変化が増えることを確かめる。

`check_rain.py --compare OLD NEW` で通常の 241 枚の降雨シナリオも比較できる。
同じ視点で `--all-frames` を付けた小物なしの収録を指定する。カメラ、露出、水、足の接触、音声が一致し、
開始時に差が少なく、豪雨時に RGB のいずれかが 8 階調を超えて変わる画素があることを検査する。
これは差分の検出であり、雨筋の連続性、飛沫の形や明滅は等倍の静止画と動画で判断する。

<a id="wide-terrain"></a>

### 広域地形の入力と描画を分けて測る

[wide.rs](examples/wide.rs) は 256、1,024、2,048、4,096 m 四方で二つの検査を行う。
地形は同じ種、同じメートル単位の起伏で、原点を中心とする。侵食、河道の掘削、ブラシは使わない。GPU 版では降雨用の排水網を作る。

- 50 cm 間隔の全域を 64 m 四方ずつ生成する。斜度の計算用に外側を 1 サンプル広げ、
  共有辺の全頂点で高さ・材質を含む `TerrainSample` を比較する。各辺の両端を含む。
  中央 256 m も単独生成した 511² 個の内点と照合する。単独生成の外周には隣の試料がないので除く。
  この検査に描画、細分化、流域計算や移動時の読み込みは含まない。
- GPU 用の JSON では全域を 512² セルに固定し、格子間隔を 0.5、2、4、8 m に変える。
  VT の密度、視野角、描画距離、地面からの視点の高さと経路を揃える。地表や影の形、
  光線用メッシュの密度は一致しない。50 cm 間隔の全域同時描画とは区別する。

[初回の準備](../../../docs/guides/terrain-lab.md#初回の準備)で作った Terrain Lab の `$assets` と
新しい出力先を使う。実機計測は[排他手順](../../../docs/development/testing.md#shared-gpu)に従う。

```powershell
cargo test --release --locked -p terrain-lab --example wide
cargo run --release --locked -p terrain-lab --example wide -- "$taskRun/wide"
cargo build --release --locked -p terrain-lab --features native,memory-profiling
$lab = 'target/release/terrain-lab.exe'
$common = @('--assets',$assets,'--scene','terrain-rain-gi','--grass-route','--without-grass',
    '--width','1920','--mute','--no-vsync','--frame-thread','high-qos','--ground-vt','960',
    '--terrain-only','--frames','541','--profile-warmup','60','--memory-start','60')
foreach ($pass in 'd3d12-a','vulkan-a','vulkan-b','d3d12-b') {
    $api,$take = $pass.Split('-')
    $flags = @()
    if ($api -eq 'vulkan') { $flags = @('--vulkan') }
    $sizes = @(256,1024,2048,4096)
    if ($pass -in 'vulkan-a','d3d12-b') { [array]::Reverse($sizes) }
    foreach ($m in $sizes) {
        $out = "$taskRun/$api-$m-$take"
        & $lab @common @flags --source "$taskRun/wide/$m.json" --frame-profile "$out.json" --cpu-times "$out-cpu.json" *> "$out.log"
        if ($LASTEXITCODE) { throw $out }
    }
}
foreach ($api in 'd3d12','vulkan') {
    foreach ($m in 256,1024,2048,4096) {
        python -B verification/scenes/terrain/ground_pages.py "$taskRun/$api-$m-a.json" "$taskRun/$api-$m-b.json"
        if ($LASTEXITCODE) { throw "$api $m" }
    }
}
```

生成時の標準出力は 1 行 1 条件。50 cm 間隔でのバイト数は**全域分を展開した場合の計算値**。
実測は各ログ末尾の `ground VT final` の `resident_bytes`・`chart_bytes` と
`renderer memory` の `native.registered_bytes`・`native.device_local_process_usage_bytes` を使う。
[結果と適用範囲](../../../docs/verification/world.md#wide-terrain)を参照。

<a id="ground-inputs"></a>

### 全域 VT 960 の固定入力と区画配信を比較する

上の `wide` は 384 m 四方、50 cm 間隔の `384.json` も生成する。64 m 区画が 6×6 個あり、
24 枠を使い切った後の入れ替えと全域常駐を同じ地形で比較できる。
`--wide-route` は `--grass-route` と組み合わせ、中央から各軸に一辺の 3/8（最大 224 m）ずつ
離れた 2 点の間を、地表から 2 m の高さで 240 フレームごとに往復する。
以下は上の `$lab`、`$common` と入力を使う。実機の排他枠内で実行する。

```powershell
foreach ($pass in 'd3d12-a','vulkan-a','vulkan-b','d3d12-b') {
    $api,$take = $pass.Split('-')
    $sizes = @(384,1024,4096)
    $modes = @('fixed','tiles')
    if ($take -eq 'b') {
        [array]::Reverse($sizes)
        [array]::Reverse($modes)
    }
    foreach ($m in $sizes) {
        foreach ($mode in $modes) {
            $out = "$taskRun/$api-$m-$mode-$take"
            $flags = @('--wide-route','--source',"$taskRun/wide/$m.json")
            if ($api -eq 'vulkan') { $flags += '--vulkan' }
            if ($mode -eq 'tiles') { $flags += @('--ground-source-cache',"$taskRun/cache") }
            & $lab @common @flags --frame-profile "$out.json" --cpu-times "$out-cpu.json" *> "$out.log"
            if ($LASTEXITCODE) { throw $out }
        }
    }
}
foreach ($api in 'd3d12','vulkan') {
    foreach ($m in 384,1024,4096) {
        foreach ($mode in 'fixed','tiles') {
            $out = "$taskRun/$api-$m-$mode"
            python -B verification/scenes/terrain/ground_pages.py "$out-a.json" "$out-b.json"
            if ($LASTEXITCODE) { throw $out }
        }
    }
}
```

変更前の配信版を含める場合は `c59a97dc` の実行ファイルと同じ版でクックした資産を別に用意する。
同じ地形、往復経路、解像度で API・地形ごとに「旧配信、固定、新配信」「新配信、固定、旧配信」の順で
各 541 枚実行し、方式ごとに先頭 60 枚を除いた 2 走をまとめる。固定版と配信版や変更前後では
ページ要求が変わるため個別に集計する。`ground VT final` の `inputs` が
区画の統計。GPU の入力容量は `site_bytes` と `chart_bytes` の和で、固定版の画像 2 枚は
セル総数 × 128 バイトを別に加える。`transferred` は初期転送後の全走行分、
フレームログの `ground_vt.source_bytes` は各描画での入力転送分。
各方式の `counters.generated` を `frames` で割ると描画当たりの生成枚数になる。
転送量を比較するときは同じ期間の `transfer_bytes` と `source_bytes` を足す。
`ground_vt.transfer_bytes` は合成したページと表の分で、`ground_vt.gpu_ns` は両種の投入を含む。

開発検証は `native,development-validation` で再ビルドし、`--memory-start` を外す。
配信版だけを各 API で 145 枚、`--profile-warmup 8` で実行する。
`ravine.json` は `--wide-route` を外し、近接経路で追加確認する。
`ground_pages.py --warmup 0` の `counters.source_bytes`（省略時は 0）が `inputs.transferred` と、
`counters.submissions` が `gpu_samples` と一致することを調べる。

分割転送用には次の 2 入力を追加する。幅 960、上の開発検証と同じ設定で
`--wide-route` と `--ground-source-cache` を付け、谷は 301 枚、林道は 146 枚で確認する。
谷は 50 cm 格子のまま 320 m に広げる。林道は 384 m の入力に 1 本だけ追加し、
最初の 16 区画の外に細分セルを集中させる。PowerShell 7 を使う。

```powershell
$project = 'verification/scenes/terrain'
$valley = Get-Content "$project/ravine.json" -Raw | ConvertFrom-Json
$valley.recipe.grid.origin = @(-320,-320)
$valley.recipe.grid.tile_cells = 160
$valley | ConvertTo-Json -Depth 99 -Compress | Set-Content -Encoding utf8NoBOM "$taskRun/wide/detailed.json"
$stress = Get-Content "$taskRun/wide/384.json" -Raw | ConvertFrom-Json
$stress.layers = @( (Get-Content "$project/ravine.json" -Raw | ConvertFrom-Json).layers[1] )
$stress.layers[0].strokes = @($stress.layers[0].strokes[0])
$road = $stress.layers[0].strokes[0]
$road.area.points = @(@(96,-54),@(96,54))
$road.area.radius = 5.4
$road.area.spline = $false
$road.effect.elevations = @(0.1,-0.2)
$stress | ConvertTo-Json -Depth 99 -Compress | Set-Content -Encoding utf8NoBOM "$taskRun/wide/stress.json"
```

画像の比較は `$common` の `--terrain-only` 以降と計測用の引数を外し、同じ `$flags` で
`--shots <新しい出力先>` を指定する。停止時はさらに `--settle-at 210` を加える。
両方の `210.png` 同士、`hold-120.png` 同士を [qa diff](../../../docs/guides/visual-qa.md#単独の-png-を検査する)
で比較する。旧配信と新配信の停止後は `--channel-tolerance 2 --changed-fraction 0.01` で、
いずれかの色が 2 階調を超えて変化する画素の割合を確認した。谷は `ravine.json` と
`--grass-route` を使い、`--wide-route` を外す。
[結果と制約](../../../docs/verification/world.md#ground-inputs)を参照。

<a id="ground-motion"></a>

### 速度と視点の変化に対する区画配信の負荷を調べる

[広域地形](#wide-terrain)と同じ `$lab`、`$assets`、`wide` の出力を使う。
`--grass-route --wide-route <経路>` は地表から 2 m、1 描画を 1/60 秒として視点を動かす。
実機のフレームレートで移動量は変わらない。経路名を省略すると従来の `sweep` になる。

| 経路 | 視点の動き |
|---|---|
| `walk`、`run`、`drive` | 1.5、6、24 m/s。中心から +X に 72 m の直線を −Z 方向に進み、301 枚目で Z 方向の中央を通過。601 枚目で引き返す |
| `turn` | 6 m/s で走り、90 度の脇見と 180 度の反転。181 枚目で引き返し、361 枚目で急停止、482 枚目から再旋回 |
| `jump` | 中心から X、Z 各方向に一辺の 3/8 離れた対角の 2 点を往復。121、361 枚目に飛び、描画履歴を切り替える。地表キャッシュは維持 |
| `loop` | 半径が一辺の 3/8 の円を 36 m/s で周回し、視点を進行方向に向け続ける |

`--rain-mm-h 24` で降水と雲量を一定にし、1 時間分の水を計算した状態で水系を固定する。
風と雨粒は進む。以下は実機の排他枠内で車両を 1 走計測する例。Vulkan は `--vulkan` を加える。

```powershell
$motion = @('--assets',$assets,'--scene','terrain-rain-gi','--grass-route','--without-grass',
    '--width','1920','--mute','--no-vsync','--frame-thread','high-qos','--ground-vt','960',
    '--ground-source-cache',"$taskRun/cache",'--rain-mm-h','24')
$path = @('--source',"$taskRun/wide/384.json",'--wide-route','drive')
$out = "$taskRun/d3d12-384-drive-a"
& $lab @motion @path --terrain-only --frames 600 --profile-warmup 60 --memory-start 60 `
    --frame-profile "$out.json" --cpu-times "$out-cpu.json" *> "$out.log"
if ($LASTEXITCODE) { throw $out }
python -B verification/scenes/terrain/ground_pages.py "$out.json"
```

- 地形は直進と旋回で 384 m、周回と瞬間移動で 1,024 m 四方を使う。`$path`、`$out` を走行ごとに替える。
  長時間は `loop` を 36,000 枚実行する。[実測](../../../docs/verification/world.md#ground-motion)と同様に
  実行ログの初期値、最終値、常駐量、メモリ操作と、`--warmup 0` の全区間の合計を照合する。
  格子間隔による違いを見るときは、384 m 四方で 9,600 枚、4,096 m 四方で 18,000 枚走らせる。
  詳細計測を外した提示間隔は、同じ経路で `--frame-profile "$out.json"` を
  `--frame-intervals "$out-intervals.json"` に替え、出力先を走行ごとに分けて測る。
- 比較の基準は `dccfe9ea` にこの試験の `src/desktop.rs` と `src/desktop/route.rs` の経路変更を適用し、
  `Pages::request` に予測ごとの要求・再利用・入力待ちの計数だけを加えたもの。
  予測、区画の準備判定、転送順は当時の処理を使う。両版を同じ条件でビルドし、各 API・経路で
  変更前、変更後、変更後、変更前の順に走り、先頭 60 枚を除いた同じ版の 2 走をまとめる。
- 異なる制御は生成枚数も変わるので、`--against` を使わず方式ごとに集計する。
  `hit_rate` は予測を更新したときの延べ要求のうち、その段が既に公開済みだった割合。
  親による代用は含まない。`blocked_requests` は外周までの合成元が揃わなかった延べ要求数。
- `jump` の初回は集計に `--warmup 120 --through 360`、戻りは `--warmup 360 --through 600`、
  `turn` の停止から 120 枚は `--warmup 360 --through 480` を指定する。末尾も含む。
  `events.published.last` から着地または停止したフレーム番号を引くと最後の公開指示までの描画数になる。
- 開発検証は[配信版の検査](#ground-inputs)と同じビルドと予熱で、384 m の `turn` を 481 枚、
  1,024 m の `jump` と 4,096 m の `loop` を各 241 枚、384 m の `loop` を 225 枚実行する。
  別に分割転送用の谷と林道、`ravine.json` の近接往復を上記の検査と同じ設定で追加する。
- 画像確認には `& $lab @motion @path --shots "$out-images" --settle-at 210` を使う。
  `turn` は 361、`jump` は 121 で止める。以降は視点と天候を固定し、`hold-120.png` と比べる。
  `--all-frames` を加えると途中の画像もすべて残る。撮影は毎回完了を待つため、通常描画の時間は
  フレーム計測から求める。計時の `--terrain-only` は水面と配置物の描画を外し、撮影では残す。
- 移動中は `--all-frames` で撮影し、同じ経路の 2 走を `$before`、`$after` に指定する。
  `python -B verification/scenes/terrain/check_ground_pages.py $before $after --motion-through 210`
  で 1 枚目から指定した番号まで 6 枚ごとに比較する。旋回は 361 を指定する。
  `lowest_bottom_ratio` は画面下端 236 行の細部コントラストの後者 / 前者の最小値、
  `lowest_bottom_frame` はその番号。前者の細部が 1.5 階調以下のときは比だけを省く。
  `bottom_samples` は比を取れた枚数。0 枚なら最小値と番号は `null`。停止後の画像は含まない。
- 画像の復帰は `--settle-at 121 --all-frames` の `jump` の 2 走を下記に渡して調べる。
  各版で着地を 0、停止後の 119 枚目までを対象に、同じ版の `hold-120.png` と RGB の平均絶対差を取る。
  `full` は全景、`near` は停止試験と同じ左下 960×432 画素。`stable_from` は以降ずっと
  0.5 階調以内になる最初の描画で、参照画像より前に収まらなければ `null`。
  `endpoint` は停止 120 枚後の 2 版間の比較。収束速度と最終画質を分けて確認する。

```powershell
python -B verification/scenes/terrain/check_ground_pages.py $before $after --recovery-at 121
cargo sashiko qa diff "$before/hold-120.png" "$after/hold-120.png" "$taskRun/hold-diff" `
    --channel-tolerance 2 --changed-fraction 0.01
```

<a id="ground-stripes"></a>

#### 土と砂利の反復模様を撮る

[変更前と変更後の比較](../../../docs/verification/world.md#ground-stripes)には、両版の実行ファイルと
それぞれでクックした `$assets` を使う。基準 `597c22b1` で停止中の全枚を記録するときは
`src/desktop/capture.rs` の停止中の保存条件だけに `options.all_frames ||` を加える。
以下は 1,024 m 四方での例。版ごとに別の空の出力先を指定する。384 m 四方は入力を
`384.json` に換え、谷では `ravine.json` を使い `--wide-route` を外す。Vulkan では `--vulkan` を加える。

```powershell
& $lab --assets $assets --scene terrain-rain-gi --grass-route --without-grass --width 1920 `
    --mute --no-vsync --frame-thread high-qos --ground-vt 960 --ground-source-cache "$taskRun/cache" `
    --wide-route --source "$taskRun/wide/1024.json" --shots "$taskRun/stripes" --settle-at 210 --all-frames
```

動画では各版の中央 960×1080 画素を同じフレーム番号で左右に並べる。移動中 210 枚に
停止後の 120 枚を続ける。60 fps が等速、30 fps が半速。画質の測定には動画圧縮前の
`210.png` と `hold-120.png` を使い、以下の手順で斜面の縞と手前の細部を分ける。

1. [経路](src/desktop.rs)の 210 枚目の視点を原点とし、X 方向に −7 m 以上 8 m 未満、
   −Z 方向に 3 m 以上 20 m 未満を 3 cm 刻みで取る。[広域地形](examples/wide.rs)の 2 m 格子の頂点で
   [UV1](../../../crates/sashiko/src/landscape/render/geometry.rs) を計算し、高さと UV1 を三角形内で線形補間する。
2. 各点を[カメラ](../../../crates/sashiko/src/landscape/render.rs)で画面に投影する。
   OpenCV の `IMREAD_GRAYSCALE` で読み、浮動小数点に変換して双線形補間した値を L とする。
   左上原点で `10 < x < 1910`、`202 < y < 635`、−Z 方向に画面の y が減る点を 1、ほかを 0 とするマスク M を作る。
3. G(s) を標準偏差 s サンプルのガウスぼかしとする。地表の格子上で
   `D = G(1.2)L − G(10)L`、`W = M × G(4)M` を計算する。UV1 の V を使うと、
   `2 × |Σ W D exp(2πi V)| / Σ W` が反復模様の基本波の振幅になる。画面上の縞の間隔は遠近で変わる。
4. 手前の細部は元の画面で測る。グレー画像から標準偏差 2 画素のガウスぼかしを引き、下端 236 行の標準偏差を取る。

<a id="ground-pages"></a>

## 地表被覆の VT 比較

固定した地形の撮影と計測では `--ground-vt 960` で
[地表被覆の GPU 合成](../../../docs/design/terrain.md#ground-pages)を有効にする。値は 1 m あたりの希望テクセル数。
省略時は直接描画。`--ground-vt 480 --ground-hybrid` で最近景を直接合成し、それ以外を VT で描く。
`--ground-hybrid` 単独では使用できない。両 VT 版とも制作画面、盛り土、侵食によって地形を入れ替えるシーンとは併用できない。

[立体草の作例](../../../docs/guides/terrain-runtime.md#ノシバとチガヤを配置する) の `$meadow` と、
[材質診断の準備](../../../docs/guides/profiling.md#material-diagnostics) で作った計測用の
`$assets`、比較用の `no-cover`、実行ファイルを使う。[共有 GPU の排他](../../../docs/development/testing.md#shared-gpu)
の中で下の例を実行する。Vulkan では `$api` を変えて `$common` に `--vulkan` を追加する。

```powershell
$api = 'd3d12'
$lab = 'target/release/terrain-lab.exe'
$common = @('--source',"$meadow/terrain.json",'--assets',$assets,'--scene','terrain-rain-gi',
    '--grass-route','--without-grass','--width','1920','--mute','--no-vsync','--frame-thread','high-qos')
$profile = @('--terrain-only','--frames','541','--profile-warmup','60','--memory-start','60')
try {
    foreach ($run in 'direct1','vt1','off1','off2','vt2','direct2') {
        $out = "$taskRun/$api-$run"
        $extra = @()
        $env:SASHIKO_MATERIAL_DIAGNOSTIC = $null
        if ($run.StartsWith('off')) { $env:SASHIKO_MATERIAL_DIAGNOSTIC = 'no-cover' }
        if ($run.StartsWith('vt')) { $extra = @('--ground-vt','960') }
        & $lab @common @profile @extra --frame-profile "$out.json" --cpu-times "$out-cpu.json"
        if ($LASTEXITCODE) { throw $run }
    }
} finally {
    $env:SASHIKO_MATERIAL_DIAGNOSTIC = $null
}
foreach ($mode in 'direct','vt','off') {
    python -B verification/scenes/terrain/ground_pages.py "$taskRun/$api-${mode}1.json" "$taskRun/$api-${mode}2.json"
}
& $lab @common --shots "$taskRun/$api-direct" --all-frames
& $lab @common --shots "$taskRun/$api-vt" --all-frames --ground-vt 960
python -B verification/scenes/terrain/check_ground_pages.py "$taskRun/$api-direct" "$taskRun/$api-vt"
```

#### 同じ描画内容で GPU 時間差を調べる

[API 別の内訳](../../../docs/verification/world.md#ground-api)の再現では、基準 `56cf510c` で
上記の `@common @profile --ground-vt 960` を使う。D3D12、Vulkan、Vulkan、D3D12 の順に実行し、
各 API の出力に走行順で 1、2 を付ける。Vulkan の走行時だけ `--vulkan` を追加する。

```powershell
$left = @("$taskRun/d3d12-1.json", "$taskRun/d3d12-2.json")
$right = @("$taskRun/vulkan-1.json", "$taskRun/vulkan-2.json")
python -B verification/scenes/terrain/ground_pages.py @left --against @right
python -B verification/scenes/terrain/ground_pages.py @left --against @right --interval-under-ms 10
```

`--against` は同じ順のファイルと同じフレーム番号を対応させ、右から左の時間を引く。
各組のドロー数、パスとその順序、VT の作業量が異なる場合は集計を中止する。
同じ名前のパスが複数あれば 1 枚ごとに合算する。`pass_mean_delta_ms` は該当パスのないフレームを
ゼロとして含む。描画の末尾と分類外のパスは `other` に含める。`combined_gpu` は表示と別投入の
VT 更新を含み、各分類の平均差を足した値が合計の平均差になる。
`--interval-under-ms 10` は両方の提示間隔が 10 ms 未満の組だけを残す。通常の集計は全組を使う。
パス内の切り分けは [Vulkan の追加計測](../../../docs/guides/profiling.md#vulkan-pass-split)を参照。

#### 全域 VT 960 の変更前後を比較する

[全域 VT の計測結果](../../../docs/verification/world.md#ground-vt-960)の再現では、変更前の
`e2a7e241` と比較対象の両方で同じ地形から実行ファイルと承認済みのシェーダーを用意する。
各版の実行ファイルと `--assets` を組にして、上の `@common @profile --ground-vt 960` で
変更前、変更後、変更後、変更前の順に走らせる。[下地法線の補間](../../../docs/verification/world.md#ground-bed)の比較では変更前に `56cf510c` を使う。
`ground_pages.py` には同じ版・同じ API の 2 回分を渡す。
撮影は両版で `@common --ground-vt 960 --shots <出力先>` とし、全 241 枚は `--all-frames`、
停止試験は別の出力先に `--settle-at 210` を加える。`check_ground_pages.py` の 2 引数に変更前後の
出力先を順に渡す。停止試験は比較時にも `--settle-at 210` を指定する。細部の比率の分母は変更前の全域 VT になる。

[受光・影・画面空間の比較](../../../docs/verification/world.md#terrain-lighting)は
`e3305fda` を一括比較の変更前とする。個別試験と負荷の切り分けには `76af2ac0` を使い、
[材質診断](../../../docs/guides/profiling.md#material-diagnostics)の `no-ddgi`、
`no-directional`、`no-shadow` を個別に適用し、全条件で `--ground-vt 960` を保つ。
変更前後の本計測では `SASHIKO_MATERIAL_DIAGNOSTIC` を解除し、両方を
`cargo build --release --locked -p terrain-lab --features native,memory-profiling` でビルドする。
変更前→後→後→前の組と、順序を入れ替えた後→前→前→後の組を走らせ、各版の 4 走を集計する。
前半は最初の 2 走で D3D12 → Vulkan、次の 2 走で Vulkan → D3D12 の順とし、後半は API の順も逆にする。
Vulkan の垂直同期ありは別の比較として `--no-vsync` を外し、前→後→後→前の順に走らせる。
`ground_pages.py` の `--against` で不透明描画 `scene_opaque` と画面空間の処理 `ao_ssr` を分けて確認する。
通常集計の `ms.shadow_requests` は受光点から仮想シャドウの必要ページを登録するパスの時間。
`ms.ao` と `ms.ssr` はそれぞれの処理時間、`ms.ao_ssr` はフレーム内で両方を足してから求めた分位点を示す。
同じパス名が複数回現れる深度の縮約も合算に含む。

初期化の切り分けでは、通常版の承認済み標準シェーダー一式と地形用の材質一式を別々に扱う。
標準側は `standard-reviewed.json` と各 API の標準モジュール、
地形側は本シーンと `crates/sashiko/src/landscape/render` の両方の `materials.sha256`、
`materials-<api>.review` と一覧内のモジュールを同じ版で揃える。
作業用の別チェックアウトで 4 通りの組み合わせの実行ファイルを作り、
対応する資産で 841 枚ずつ計測する。初期化は標準出力の `terrain renderer open` を読む。

実行履歴による変動は、各走に未使用のファイル名を割り当て、同じ 2,941 枚の同期なしの比較を繰り返して調べる。
起動順の確認では、未使用の実行ファイル名二つで、片方は前→後→後→前、もう片方は後→前→前→後と
各 91 枚ずつ走らせる。初期化の内訳は調査用ビルドだけで、Vulkan バックエンドの
`program/creation.rs` の `create_graphics_pipelines` と `managed.rs` の `create_compute_pipelines`
の直前と成功直後に `Instant` で経過時間を取り、起動時のログまでの回数と合計を集計する。
表示用のパイプラインは集計外。実行ファイル名を `terrain-lab.exe` に戻し、
前→後→後→前の順、各 91 枚の 2 走ずつの平均を取る。

間接光の拡大による細部の変化を再現するには、同じ `@common` の `--width` を 1920、960 の順に設定し、
各回で `--ground-vt 960 --indirect --shots <出力先>` を使う。代表 10 枚の 960×540 画像を
OpenCV の `INTER_LINEAR` で 1920×1080 に拡大し、元の 1920×1080 画像と
[`check_ground_pages.py`](check_ground_pages.py) の `measure` で輝度の SSIM を比べる。
210 枚目の細部は停止試験と同じく左下 960×432 の輝度から `blur` を引いた標準偏差の比で確認する。
表示画像の縮小・拡大だけの影響は、元の 1920×1080 画像を `INTER_AREA` で縦横半分にしてから同様に測る。
この試験は材質と合成した後の画像を使う。照度だけを半解像度で計算し、材質を原寸で適用する場合の負荷や誤差は測れない。

Vulkan の長時間試験では両版を順番に同じパスの `terrain-lab.exe` にコピーし、
それぞれ対応する `--assets` を用い、`--frames 2941` で前→後→後→前と走らせる。
垂直同期ありでは同じ順で `--no-vsync` を外し、提示間隔でのフィルターも使わない。
`ground_pages.py` には同じ版の 2 走を渡す。`ms.combined_gpu` の `p95` と `p99` は
それぞれ昇順で枚数の 95%、99% を切り上げた順位、`max` は最大値。
上記の `$left` に同じ版の 2 走のパスを設定して、遅延の枚数と最長のパスを確認する。しきい値は GPU 合計に適用する。

```powershell
@'
from collections import Counter
from pathlib import Path
import sys
sys.path.insert(0, "verification/scenes/terrain")
from ground_pages import samples

slow = Counter()
missed = 0
for path in sys.argv[1:]:
    for times, _, draw in samples(Path(path), 60):
        ns = times["combined_gpu"]
        if ns >= 10_000_000:
            label, _ = max(draw["passes"], key=lambda p: p[1]["ns"])
            slow[label] += 1
        missed += ns * 60 > 1_000_000_000
print(sum(slow.values()), slow, missed)
'@ | python -B - @left
```

実機検査では、[試験用材質](../../../docs/development/shaders.md#合成材質をコンパイルする)の出力に
`SASHIKO_MATERIAL_FIXTURE` を設定し、次のコマンドを共有 GPU の排他内で実行する。

```powershell
cargo xtask test --release -p sashiko-renderer-pbr --features vulkan,d3d12,development-validation --test virtual_shadow --test camera_exposure --test material_graph -- --ignored --test-threads=1
cargo xtask test --release -p sashiko-lighting --features vulkan,d3d12,development-validation --test ddgi_camera --test ddgi_portable -- --ignored --test-threads=1
cargo xtask verify webgpu --channel chrome --development-validation --material-fixture $env:SASHIKO_MATERIAL_FIXTURE
cargo xtask verify webgpu --channel chrome --development-validation --ddgi
```

Terrain Lab の開発検証には `cargo build --release --locked -p terrain-lab --features native,development-validation`
を使う。通常の `@common` に `--frames 72 --profile-warmup 8`、`--frame-profile` と `--cpu-times` の
出力先を指定する。`--terrain-only` で `--ground-vt 960`、`--ground-vt 30001`（80 枚）、
`--ground-vt 480 --ground-hybrid`、`--ground-vt 960` で幅 1904 の 4 条件を実行する。
5 条件目は幅 1920、全域 960 に戻して `--terrain-only` と `--without-grass` を外す。
`ground_pages.py --warmup 0` で開始時から全投入の GPU 時間を確認する。

#### 最近景の画質と負荷を比較する

上記の `$api`、`$lab`、`$common`、`$profile` を使う。通常版だけで比較できる。
両 API で先に時間を測り、画質は別起動で確認する。次の例は未使用の出力先で実行する。

```powershell
$modes = @{
    direct = @()
    vt = @('--ground-vt','960')
    h480 = @('--ground-vt','480','--ground-hybrid')
    h240 = @('--ground-vt','240','--ground-hybrid')
}
foreach ($tag in 'direct1','vt1','h4801','h2401','h2402','h4802','vt2','direct2') {
    $extra = $modes[$tag.Substring(0,$tag.Length-1)]
    $out = "$taskRun/$api-$tag"
    & $lab @common @profile @extra --frame-profile "$out.json" --cpu-times "$out-cpu.json"
    if ($LASTEXITCODE) { throw $tag }
}
foreach ($mode in 'direct','vt','h480','h240') {
    python -B verification/scenes/terrain/ground_pages.py "$taskRun/$api-${mode}1.json" "$taskRun/$api-${mode}2.json"
    $extra = $modes[$mode]
    $out = "$taskRun/$api-$mode"
    & $lab @common @extra --shots "$out-motion" --all-frames
    if ($LASTEXITCODE) { throw $mode }
    & $lab @common @extra --shots "$out-stop" --settle-at 210
    if ($LASTEXITCODE) { throw $mode }
    if ($mode -ne 'direct') {
        python -B verification/scenes/terrain/check_ground_pages.py "$taskRun/$api-direct-motion" "$out-motion"
        python -B verification/scenes/terrain/check_ground_pages.py "$taskRun/$api-direct-stop" "$out-stop" --settle-at 210
    }
}
```

`--settle-at N` は `--shots` と `--grass-route` で N 枚目まで移動し、視点・天候のシミュレーションを止める。
ページの要求・生成・公開と描画は 120 枚分続ける。既定では 1、10、30、60、120 枚後に
`hold-*.png` と公開数を記録する。`--all-frames` を併用すると停止後も 120 枚すべてを記録する。
比較スクリプトは各時点で同じ位置の左下 960×432 画素を切り出し、輝度からぼかしを引いた値の標準偏差を直接版で割る。
値が 1 に近くても同じ模様とは限らないので SSIM と原画を併用する。

#### その他の視点と計測項目

固定視点の計測では `--grass-route` を `--camera 6` に換え、別の出力先で実行する。
乾いた地表の 5 素材を並べて見るには、撮影の `$common` から `--grass-route --without-grass` を外し、
`--bare-ground --survey strip --ground-style strip --dry --still` を加える。
別の出力先に `--all-frames` なしで撮り、比較スクリプトに `--still` を付ける。

`ground_vt` は CPU 区間、`ground_vt.gpu_ns` は生成・コピー・ページ表の更新を含む別投入の GPU 時間。
完了を回収した時点で投入元のフレームに記録する。`combined_gpu` は描画 Graph、別投入、表示処理の時間を
各フレームで合計してから集計する。並行実行があり得るため、実時間は `interval` も確認する。
`ground_vt.transfer_bytes` は GPU 内のページコピーと表のパッチの合計。ロード中の転送は含まない。
`graph_build_cpu` と `compile_cpu` は描画用 Graph の構築とコンパイル、
`draw_*_cpu` は同じ投入に対応するネイティブの準備・記録・投入・回収。区間が重なるので合計しない。
撮影は毎回 GPU 完了を待つ。移動中の画質とタイミングは別に記録する。

`check_ground_pages.py` は全 241 枚、代表 10 枚または静止画 1 枚の同じ組で、RGB の平均絶対差と輝度の SSIM を集計する。
輝度からガウスぼかし（11×11、σ=1.5）を引き、画面下端を基準に重複しない 32×32 画素ごとに標準偏差を測る。
直接版で 1.5 階調を超えた区画のうち、VT 版で 20% 未満または 45% 未満に下がった数を示す。
全フレームがあるときは連続する 2 枚で輝度の変化量の差も測る。いずれも見直す場所を探す指標なので、
候補の前後を含め、継ぎ目、急なぼけ、濡れと反射を目視で確認する。

GPU の検証は計測と別に行う。上の撮影・計測用の `$common` をそのまま使い、API ごとに実行する。
併用版の検査では下のループを `foreach ($rate in 480,240)` に変更し、`$n = 72` として
`--ground-vt $rate` に `--ground-hybrid` を追加する。
同じ 256 m 四方に対して、960 では 1 辺 2,048 ページ、30001 では 64,003 ページを扱う。
後者は仮想アドレスの端数と容量を調べる設定で、実用向けの解像度ではない。

```powershell
cargo build --release --locked -p terrain-lab --features native,development-validation
foreach ($rate in 960,30001) {
    $n = if ($rate -eq 960) { 72 } else { 80 }
    $out = "$taskRun/$api-validate-$rate.json"
    & $lab @common --terrain-only --frames $n --profile-warmup 8 --ground-vt $rate --frame-profile $out --cpu-times "$taskRun/$api-validate-$rate-cpu.json"
    if ($LASTEXITCODE) { throw "ground VT $rate" }
    python -B verification/scenes/terrain/ground_pages.py --warmup 0 $out
    if ($LASTEXITCODE) { throw "missing GPU timing at $rate" }
}
```

## 定常計測

```powershell
$names = 'terrain-water','terrain-rain','terrain-rain-gi','terrain-rain-gi-fixed','terrain-ground','terrain-ground-gi','terrain-close','terrain-close-gi'
$profiles = foreach ($name in $names) {
    $path = "$taskRun/profile-$api-$name"
    cargo sashiko --project $project profile run $name --assets $assets --api $api --mode frame --frames 301 --warmup 60 --cpu high-qos --no-vsync --output $path --json | Out-Host
    if ($LASTEXITCODE) { throw $name }
    $path
}
python -B "$project/report.py" @profiles
```

[report.py](report.py) は同じ計測条件の 241 枚を対象にする。
CPU は水系更新、飛沫・雨粒、濡れと水面マップの更新を、GPU は影・深度・葉の材質・不透明描画を
フレームごとに足してから p95 を取る。
`water_layer` は名前が `water ` で始まる GPU パスの合計。影や地表描画の増分はシーン全体の GPU 時間でも比較する。グラフの構築・コンパイル、描画の準備・記録・投入・回収は
それぞれの p95 を別に示す。`terrain-ground` と `terrain-ground-gi` は地形の格子だけを
描画対象にして同じ気象・水系・照明更新を続ける。影には受光深度の描画からページ表の格納までの全処理を含める。
この計測では太陽の向きと地形範囲が一定なので、降雨シナリオが先頭に戻る 242 枚目を含めて
準備後に VSM の全ページを初期化した場合はエラーとする。初回のアトラス更新時間は別に調べる。
路肩の近接表示は `terrain-close` と `terrain-close-gi`、シーン全体は `terrain-rain` 系で確認する。
メモリは別の出力先で `--memory` を付けて収録する。実測値と制限は
[地形の検証記録](../../../docs/verification/world.md#terrain-lab)にある。
