# Terrain Lab

[操作ガイド](../../../docs/guides/terrain-lab.md)に沿って、ルートから PowerShell 7 で
`$project`、`$taskRun`、`$assets` を準備する。初期地形は [ravine.json](ravine.json)。
地形、ロードするモデル、環境の時系列をそろえた独立プロジェクトで、「残響の谷」の素材やセーブは使わない。
GPU を占有する検証は[実機を共有する手順](../../../docs/development/testing.md#shared-gpu)に従う。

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
CPU の固定入力は表示やデバイス出力の確認を含まない。画質検査は 640×360、SSR 無効。
固定検査も制作画面・表示色の収録・速度計測と同じ仮想シャドウマップ（VSM）を使う。
表示用の構成では SSR を有効にする。API ごとに同じ実行物と素材で一組を収録する。
[検査用の出力](../../../docs/guides/visual-qa.md)の `sun`、`vsm_level`、`vsm_fallback` は保存したフレームでも確認できる。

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
全フレームで VSM の要求・割り当て・有効深度・参照結果を検査する。隣接ページは同じ位置の外周と内側を
比較し、正規化深度差が 0.001 を超える点が 1% 以上あれば失敗とする。輪郭の丸め差は許容する。
編集前後はジッターが一致する 16・33 枚目の太陽光の可視率が変化し、取り消し直後とその後の
49・65 枚目の太陽光の全チャンネルが 17 枚目に戻ることを検査する。

## 制作画面と表示色の収録

```powershell
cargo sashiko --project $project run --assets $assets -- --studio-check "$taskRun/editor" --frame-thread high-qos --vulkan
cargo sashiko --project $project run --assets $assets -- --scene terrain-rain-gi --shots "$taskRun/gi" --width 1280 --all-frames --vulkan
```

出力先は未作成のディレクトリにする。D3D12 は `--vulkan` を外す。
`--studio-check` は新しい案件で実際のパネルとポインター処理を通し、別の読者が返した提案の比較、
部分採用、保存・再読込、照明と時刻の切替、UI を隠した歩行、地上 40 cm への移動を行う。
区画境界をまたぐ道を描き、再びディスクから読み込んだ詳細面と比較して取り消す。
116 枚目には DDGI 準備中の外部更新、165 枚目には面数上限を超える掘削を再現し、
失敗した編集で表示中の原本や保存済みの取り消し・やり直し履歴が変わらないことを調べる。
`workflow.json` と代表画像を保存し、`--all-frames` を付けると全 165 枚を保存する。
小物を外した検査では `--bare-ground` を加える。
チャットへの送信、クリップボード、個人の制作データには触れない。
追加検証は `cargo build --locked --release -p terrain-lab --features native,development-validation` で作った
`target/release/terrain-lab.exe` に同じ `--assets` 以下の引数を渡して実行する。

`--shots` は表示色を sRGB の PNG として出力する。既定で代表フレームのみ、`--all-frames` で全枚。
`audio.f32` は 48 kHz、左右交互、リトルエンディアン、1 枚あたり 800 ステレオサンプル。
`--camera 0`〜`5` は操作ガイドの `1`〜`6` に対応する。`6`〜`9` は轍、路肩、川岸、窪みの地表から 40 cm。
`--scene terrain-rain-gi-fixed` は反射率を固定し、`--indirect` は DDGI 成分を分離する。
`--no-ssr` で画面空間反射を外せる。収録は毎フレーム GPU の完了を待つので速度の計測には使わない。

## 小物なしの地表比較

同じ地形の原本を使い、川と水たまりを残す。地表に沿うカメラは轍を変更すると位置が動くため、
比較収録の `--survey` は絶対座標と太陽光から求める露出に固定する。最初の天候で 48 枚描画してから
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
比較用のコードは `8d771e7b`（従来材質・基準格子）、`0692fa28`（材質変更時点）。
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

## 定常計測

```powershell
$names = 'terrain-rain','terrain-rain-gi','terrain-rain-gi-fixed','terrain-ground','terrain-ground-gi','terrain-close','terrain-close-gi'
$profiles = foreach ($name in $names) {
    $path = "$taskRun/profile-$api-$name"
    cargo sashiko --project $project profile run $name --assets $assets --api $api --mode frame --frames 301 --warmup 60 --cpu high-qos --no-vsync --output $path --json | Out-Host
    if ($LASTEXITCODE) { throw $name }
    $path
}
python -B "$project/report.py" @profiles
```

[report.py](report.py) は同じ計測条件の 241 枚を対象にする。
CPU は水系更新、飛沫・雨粒、濡れと水面マップの更新を、GPU は影・深度・不透明描画を
フレームごとに足してから p95 を取る。グラフの構築・コンパイル、描画の準備・記録・投入・回収は
それぞれの p95 を別に示す。`terrain-ground` と `terrain-ground-gi` は地形の格子だけを
描画対象にして同じ気象・水系・照明更新を続ける。影には受光深度の描画からページ表の格納までの全処理を含める。
この計測では太陽の向きと地形範囲が一定なので、降雨シナリオが先頭に戻る 242 枚目を含めて
準備後に VSM の全ページを初期化した場合はエラーとする。初回のアトラス更新時間は別に調べる。
路肩の近接表示は `terrain-close` と `terrain-close-gi`、シーン全体は `terrain-rain` 系で確認する。
メモリは別の出力先で `--memory` を付けて収録する。実測値と制限は
[地形の検証記録](../../../docs/verification/world.md#terrain-lab)にある。
