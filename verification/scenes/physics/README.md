# Physics Lab

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

<a id="physics-lab"></a>

## Physics Lab で剛体を動かす

Windows ではリポジトリのルートから次のコマンドで起動します。箱と床は起動時に生成します。描画には[事前クック](../../../docs/development/shaders.md#sample-cook)したシェーダーとリポジトリの日本語フォントを使います。

```powershell
cargo xtask shaders cook
cargo xtask shaders materials --project renderer
cargo sashiko --project verification/scenes/physics run
```

上部のタブをクリックするか、数字キーでシーンを選びます。積み箱とドミノは開始から 1.5 秒後に自動で動き始めます。箱の中心と角をクリックし、回転の違いを比べてみてください。

| 操作 | 動作 |
|---|---|
| `1` 積み箱 | 42 個を 7 段に積み、下から 2 段目の 4 個を前後へ押す |
| `2` ドミノ | 16 枚ずつ 3 列の先頭を 0.3 秒間隔で倒す |
| `3` 一斉落下 | 256 個の箱を中央に向けて回転させながら落とす |
| `4` 布 | [袖と裾](#cloth)を動かし、骨と細かい布の違いを見る |
| 左クリック | レイが最初に当たった箱の表面に力積を加える |
| 右ドラッグ、↑ / ↓、Home | 視点を回転、ズーム、初期視点に戻す |
| Space、→、S | 一時停止と再生、停止して 1 tick 進める、1/4 速と等速を切り替える |
| R、Esc | 現在のシーンを初期状態に戻す、終了する |

下部には休止していない動的剛体数、リセット以降に接触が始まった累計回数、経過 tick を表示します。[物理更新](src/lab.rs)は CPU で 60 Hz 固定です。描画は標準で D3D12、末尾に `-- --vulkan` を付けると Vulkan になります。

### 同じシーンを再現する

`desktop` を外すとウィンドウを開かず、既定で剛体の 3 シーンを各 480 tick、布を 240 tick 実行します。`--scene` には `stack`、`domino`、`rain`、`cloth` を指定できます。表示版の `--ticks N` は最初に表示する tick です。`--frames N` を付けると手動操作を止め、指定枚数を 1 tick 刻みで表示して終了します。次の 2 行はともに 180 tick 目の状態ハッシュを出力します。

```powershell
cargo run --locked --release -p physics-lab -- --scene rain --ticks 180
cargo sashiko --project verification/scenes/physics run -- --scene rain --frames 181
```

`desktop,memory-profiling` で起動すると最初の 20 枚を除いた計数を終了時に表示します。静止画を残す場合は `--frames` を外し、`--features capture -- --scene domino --ticks 185 --shot <新規PNGのパス>` を指定します。

<a id="cloth"></a>

## 布の垂れ方を比べる

左は 4 列 × 3 本の骨で動かす袖、中央は同じ形を 182 点で解く袖、右は 2 本の脚を囲む 160 点の裾です。上腕は 0.26 m、前腕は 0.23 m、袖口の深さは 0.30 m、面密度は 0.25 kg/m² です。60 Hz の 1 tick を 8 分割し、初めに 24 tick なじませます。並べて比較できるよう、表示ではルートの移動に視点が追従します。

| キー | 起動時の指定 | 見るところ |
|---|---|---|
| L | `--motion lift`（既定） | 腕をゆっくり上げ下げしたときの袖口 |
| F | `--motion swing` | 速く振った腕と布の間隔 |
| B | `--motion bend` | 120 tick で深く曲がる肘の内側 |
| D | `--motion stop` | 3.6 m/s で走り、60 tick で止まった後の揺れ |
| T | `--motion turn` | 30 tick で 180 度回った後のねじれ |
| P | `--motion teleport` | 60 tick の転送時に前の位置から引きずらないこと |
| A | `--motion stance` | 脚を広げて閉じるときの短い裾と目標面 |
| W、G | `--wind 0`、`--wind 5`、`--wind 15` と `--gusts` | 風速（m/s）を切り替える。突風は指定値の 35〜100 % で変動する |

開脚では 8 列 × 4 段の裾を 4 分割で計算します。左の橙色が目標面です。中央は背面制限と長さの追従を両方切った裾で、目標面を格子で重ねます。右は両方を有効にし、背面の深さを 0、変形の慣性を 0.65 にした裾です。どちらも脚のカプセルは表示と計測だけに使います。

初めの 2 秒で脚を開いて閉じ、次の 2 秒で走るように脚を振ります。風速 5 m/s の 60 tick 目で裾の幅、無風の 130 tick 目で引いた脚に対する裾の遅れを比べられます。`peak_behind_mm` は各粒子が目標の接平面より内側に入った最大深さ、`peak_hem_gap_mm` は最下段の粒子が面から外側に離れた最大距離です。

動作を選ぶと先頭から再生し、風の切り替えでは再生を続けます。Space、→、S、R と視点操作は剛体と共通です。
ウィンドウなしでも同じ動作を指定できます。[粒子と面のめり込み、伸び、停止後の動き](../../../docs/verification/physics.md#cloth)を出力します。

```powershell
cargo run --locked --release -p physics-lab -- --scene cloth --motion stop --ticks 240
cargo build --locked --release -p physics-lab --features capture
& ./xtask/verify/exclusive_work.ps1 -Issue (Split-Path -Leaf $taskRun) -Work {
    target/release/physics-lab.exe --scene cloth --motion stance --wind 5 --ticks 60 --shot "$taskRun/stance.png"
    target/release/physics-lab.exe --scene cloth --motion bend --ticks 120 --shot "$taskRun/bend.png"
    target/release/physics-lab.exe --scene cloth --motion lift --wind 15 --gusts --vulkan --frames 5 --stride 20 --shot "$taskRun/gust"
}
```

`--shot` と `--frames` を併用すると新しいディレクトリに tick 番号の PNG を順に保存します。`--stride` は撮影間隔（既定 1 tick）です。撮影では読み戻しを待つため、性能測定とは分けてください。
