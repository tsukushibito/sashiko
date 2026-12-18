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
| 左クリック | レイが最初に当たった箱の表面に力積を加える |
| 右ドラッグ、↑ / ↓、Home | 視点を回転、ズーム、初期視点に戻す |
| Space、→、S | 一時停止と再生、停止して 1 tick 進める、1/4 速と等速を切り替える |
| R、Esc | 現在のシーンを初期状態に戻す、終了する |

下部には休止していない動的剛体数、リセット以降に接触が始まった累計回数、経過 tick を表示します。[物理更新](src/lab.rs)は CPU で 60 Hz 固定です。描画は標準で D3D12、末尾に `-- --vulkan` を付けると Vulkan になります。

### 同じシーンを再現する

`desktop` を外すとウィンドウを開かず、既定で全 3 シーンを各 480 tick 実行します。`--scene` には `stack`、`domino`、`rain` を指定できます。表示版の `--ticks N` は最初に表示する tick です。`--frames N` を付けると手動操作を止め、指定枚数を 1 tick 刻みで表示して終了します。次の 2 行はともに 180 tick 目の状態ハッシュを出力します。

```powershell
cargo run --locked --release -p physics-lab -- --scene rain --ticks 180
cargo sashiko --project verification/scenes/physics run -- --scene rain --frames 181
```

`desktop,memory-profiling` で起動すると最初の 20 枚を除いた計数を終了時に表示します。静止画を残す場合は `--frames` を外し、`--features capture -- --scene domino --ticks 185 --shot <新規PNGのパス>` を指定します。
