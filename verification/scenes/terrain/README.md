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
CPU の固定入力は表示やデバイス出力の確認を含まない。画質検査は 640×360、影 512、SSR 無効。
通常の比較画像は影 1536、SSR 有効。どちらも自動露出を使う。API ごとに同じ実行物と素材で一組を収録する。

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

## 制作画面と表示色の収録

```powershell
cargo sashiko --project $project run --assets $assets -- --studio-check "$taskRun/editor" --frame-thread high-qos --vulkan
cargo sashiko --project $project run --assets $assets -- --scene terrain-rain-gi --shots "$taskRun/gi" --width 1280 --all-frames --vulkan
```

出力先は未作成のディレクトリにする。D3D12 は `--vulkan` を外す。
`--studio-check` は新しい案件で実際のパネルとポインター処理を通し、別の読者が返した提案の比較、
部分採用、保存・再読込、照明の切替、UI を隠した歩行を行う。`workflow.json` と代表画像を保存し、
`--all-frames` を付けると全 151 枚を保存する。
チャットへの送信、クリップボード、個人の制作データには触れない。
追加検証は `cargo build --locked --release -p terrain-lab --features native,development-validation` で作った
`target/release/terrain-lab.exe` に同じ `--assets` 以下の引数を渡して実行する。

`--shots` は表示色を sRGB の PNG として出力する。既定で代表フレームのみ、`--all-frames` で全枚。
`audio.f32` は 48 kHz、左右交互、リトルエンディアン、1 枚あたり 800 ステレオサンプル。
`--camera 0`〜`5` は操作ガイドの `1`〜`6` に対応する。
`--scene terrain-rain-gi-fixed` は反射率を固定し、`--indirect` は DDGI 成分を分離する。
`--no-ssr` で画面空間反射を外せる。収録は毎フレーム GPU の完了を待つので速度の計測には使わない。

## 定常計測

```powershell
$names = 'terrain-rain','terrain-rain-gi','terrain-rain-gi-fixed','terrain-ground','terrain-ground-gi'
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
描画対象にして同じ気象・水系・照明更新を続ける。シーン全体の性能は `terrain-rain` 系で確認する。
メモリは別の出力先で `--memory` を付けて収録する。実測値と制限は
[地形の検証記録](../../../docs/verification/world.md#terrain-lab)にある。
