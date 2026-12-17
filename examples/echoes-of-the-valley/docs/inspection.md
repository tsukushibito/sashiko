# 谷の入力操作と再生

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

[起動手順](play.md#echoes-of-the-valley)で用意した `$run` を使います。通常の起動には `cargo sashiko` を使い、テスト用クライアントには専用のビルドを渡します。

<a id="valley-input-qa"></a>

### Codex から入力を送り、同じ操作を再現する

[QA クライアント](../inspect/valley.py)はタイトルから開始し、キーで移動、マウスで視点変更、アクションでジャンプ、ゲームパッドで回避した後、休息画面から音量を変えてプレイに戻ります。回避では `wait` を使い、動き始めた瞬間に停止してスナップショットを採ります。次の例は GPU、素材、実デバイスなしで動きます。出力先は実行ごとに新しい名前にします。

```powershell
$qa = Join-Path (Split-Path (git rev-parse --path-format=absolute --git-common-dir)) "task-runs/sashiko-xxxxx"
$game = "./target/release/echoes-of-the-valley.exe"
cargo build --locked --release -p echoes-of-the-valley --features qa
python -B examples/echoes-of-the-valley/inspect/valley.py $game "$qa/cpu"
python -B examples/echoes-of-the-valley/inspect/valley.py $game "$qa/cpu" --replay-only
```

初回は `tape.json` に入力、`checks.json` に 8 地点の状態を保存し、別プロセスで再生して全項目を比較します。`--replay-only` は保存済みの 2 ファイルを使い、比較だけを繰り返します。Linux では実行ファイル名の `.exe` を外してください。記録にはデバイスの操作、アクション、無操作の時間が含まれます。再生では初期状態、割り当て、感度を揃えます。下の通しプレイの `--record` はゲーム用に変換した操作と地形・配置を保存する別の形式です。 画面付きの記録に `--assets` を指定したときは、直後の CPU 再生も同じフォルダーから読み込みます。後で再生する場合は `--replay-only --assets <同じ版のフォルダー>` を使います。`Player` の `terrain_samples` と `placements` で起動中の編集点数と手置き数を確認できます。

Windows で画面も確認するには、[ソースから起動する](play.md#ソースから起動する)の手順で作成した `$run/game` を指定します。

```powershell
cargo build --locked --release -p echoes-of-the-valley --features qa,capture
python -B examples/echoes-of-the-valley/inspect/valley.py $game "$qa/d3d12" --assets "$run/game"
python -B examples/echoes-of-the-valley/inspect/valley.py $game "$qa/vulkan" --assets "$run/game" --vulkan
```

各出力先の `window` に専用のセーブと 4 枚の PNG を保存し、同じ入力をヘッドレスで照合します。画面の保存中は入力 tick を固定し、描画・転送と読み戻しを進めます。クライアントは `--qa-wait-scene` で現在の tick までに公開された周辺区画と共用モデルの準備を最長 120 秒待ちます。転送途中を調べたいときは直接起動し、この引数を省略します。

映像による QA は `--qa-media` で実行します。次のコマンドは入力記録の tick 40 から 100 までを
15 fps で取り出します。48 kHz ステレオのゲーム音を含む MP4 を検査し、音声の長さ、最大値、実効値、クリップ数も表示します。無音を検証する場合は `--mute` を追加します。Python の依存は `examples/echoes-of-the-valley/inspect/requirements.txt` にあります。

```powershell
python -B examples/echoes-of-the-valley/inspect/media.py $game --assets "$run/game" --tape "$qa/d3d12/tape.json" --start 40 --ticks 60
```

通常はゲームの個人データ、フレーム、MP4 のいずれもディスクに保存しません。
必要な 1 本を残す場合だけ `--output <未使用のファイル名.mp4>` を指定し、確認が済んだら削除します。
`--vulkan`、`--fps 30`、区画の準備中を含める `--immediate` も選べます。
[区間とデータ形式](../../../docs/design/live-inspector.md#valley-media)

<a id="valley-media-qa"></a>

#### 画面と音から次の操作を選ぶ

Python 3.11 と `python -m pip install -r examples/echoes-of-the-valley/inspect/requirements.txt` を使います。
ゲームとアセットは上の手順と同じです。次の例は専用の Inspector を起動して、1 行ごとに判断を受け取ります。

```powershell
python -B -u examples/echoes-of-the-valley/inspect/play.py $game --assets "$run/game" --view frames --goal "共鳴で道を調べる"
# 状態を読む自動検証は別セッションで実行
python -B examples/echoes-of-the-valley/inspect/play.py $game --assets "$run/game" --qa --auto
```

起動時は描画とシーンの準備を待ちます。画面付きの初回 `hello` は最大 180 秒、以後は 1 応答あたり最大 60 秒です。
最初の `ready` で使える操作名を確認します。標準入力から JSON を 1 行送り、次の応答を待ちます。
Astra などから使うときは親プロセスが標準入出力をパイプでつなぎ、応答のデータ URL を
画像・動画・音声の入力に渡します。Base64 を会話本文やログに出しません。
このツール自体は AI サービスへの接続もモデルの自動起動もしません。

```json
{"op":"observe"}
{"op":"act","ticks":16,"tap":["confirm"],"reason":"はじめからを選択"}
{"op":"act","ticks":60,"hold":["up","run"],"tap":["echo"],"look":[-80,0],"reason":"左の光の方向に走りながら共鳴"}
{"op":"rewind","start":16,"end":76}
{"op":"finish","verdict":"inconclusive","start":16,"end":76,"summary":"共鳴後の反応を確認中"}
```

- `observe` は現在の静止画、`act` は次の 1 区間を返します。`hold` は保持したい操作の**全体**で、
  省いたものは次の区間の最初に離します。`tap` は同じ tick に押して離す操作、
  `look` は相対マウス移動です。1 区間は既定で 24 tick、15 fps。最大 300 tick。
- 既定の `--view mp4` は音声付き MP4、`--view frames` はその動画から取り出した
  時刻付き JPEG（`--pictures` で 1～12 枚）と全区間のステレオ WAV です。
  `rewind` は直近 5 秒の完了済み区間を再表示します。操作は進みません。
- プレイヤー視点ではゲームの内部状態・イベントを問い合わせません。
  `--qa` を指定したときだけ各判断後の状態とイベントを付け、履歴にも操作とイベントを加えます。
  `--qa --auto` では接地・移動距離・回避・ポーズ・再開と音声を調べるフィードバックテストを実行できます。
- `finish` で `pass`、`fail`、`inconclusive` のいずれか、判定根拠と対象の tick を報告します。
  最大 128 判断・4096 入力です。新しいヘッドレスプロセスで入力記録を最後まで再生し、
  QA モードでは各判断後の公開フィールドも照合します。プレイヤー視点での再生確認は
  入力の完走までで、画面の一致を保証しません。
- JSON レポートは標準出力の `report` に返します。`--report <未使用のファイル名.json>` の場合だけ
  入力記録を含むレポート 1 件（最大 2 MiB）を保存します。映像や音声は含めません。
  再調査時は上の `media.py --tape` にこのファイルを渡し、同じビルドとアセットで必要な区間だけ再取得します。
  標準入力を閉じると、明示的に保存していない履歴はセッションとともに消えます。

独自のシナリオではゲームを `--headless --inspect-stdio` で起動し、停止中に標準入力へ [Live Inspector の要求](../../../docs/development/inspector.md#input-inspector)を 1 行ずつ送ります。画面付きなら `--inspect-stdio --qa-dir <新規フォルダー> --assets <game> --small --mute` を指定します。親フォルダーは先に作成してください。実デバイスのゲーム入力を止め、通常のセーブと設定を使わずに開始します。標準入力を閉じて終了します。

次の例の `PLAYER` は `find` の応答にある `result.objects[0].id` に置き換えてください。

```jsonl
{"id":"1","op":"hello"}
{"id":"2","op":"find","kind":"Player"}
{"id":"3","op":"input.key","key":"Enter","down":true}
{"id":"4","op":"input.key","key":"Enter","down":false}
{"id":"5","op":"step","ticks":13}
{"id":"6","op":"input.action","action":"jump","down":true}
{"id":"7","op":"input.action","action":"jump","down":false}
{"id":"8","op":"step","ticks":8}
{"id":"9","op":"read","object":"PLAYER","fields":["page","clock","y","grounded"]}
```

入力は 60 Hz で、タイトルや休息中も `step` の回数だけ進みます。ゲーム内の `clock` は休息中に止まります。`schema` で `Player` の項目を調べ、`page_changed` と `dodge_started` を `wait` や `watch` で観測できます。入力の予約と記録は合計 4,096 イベントまでです。`qa` を外した配布用ビルドは操作要求を受け付けません。[入力の設計](../../../docs/design/game-engine.md#fixed-input)・[検証結果](../../../docs/verification/world.md#valley-input-qa)

### 通しプレイを再現する

GPU なしで以下を実行できます。自動操作はプレイヤーと同じ固定更新に移動・共鳴などの入力を渡します。二度目は保存した入力を読み、帰還と完了 tick を確認します。`--record` は新規ファイルを指定します。`--layout --record` なら地形の差分と追加物の配置も記録します。再生時は `--replay` だけで記録時の地形と配置を復元し、ディスク上の配置には書き込みません。`--layout` も指定した場合は、現在の配置と記録が一致しなければ開始前に停止します。

```powershell
New-Item -ItemType Directory -Force $run
cargo run --locked --release -p echoes-of-the-valley -- --assets "$run/game" --record "$run/route.json"
cargo run --locked --release -p echoes-of-the-valley -- --assets "$run/game" --replay "$run/route.json"
cargo xtask test --release -p echoes-of-the-valley
```

バイオームと生成物を含めて確認するには、あらかじめ素材を準備し、録画と再生の両方で同じ `--assets` を指定してください。採用を確定して起動版が変わると、古い録画は開始前に停止します。素材を用意せず手続き生成の地形だけで試すときは、両方から `--assets "$run/game"` を外します。

Windows の実画面では `cargo run --locked --release -p echoes-of-the-valley --features capture -- --assets "$run/game" --tour` で開始します。逆順なら `--east-first` を付けます。`--tour` の代わりに `--replay "$run/route.json"` も使えます。自動操作では旅の記録を上書きしません。`--stride 16` は 1 描画につき 16 tick 進む短縮試験です。`--skip 10800 --frames 1920` は指定区間を測り、`--at 80 --shot "$run/frame.png"` は画面を保存します。撮影と性能測定は分けてください。[構成と制約](../../../docs/design/open-world-action.md#echoes)・[実機の結果](../../../docs/verification/world.md#echoes)

標準設定と `--fxaa` の両方で、空、遠景の霞、風で動く雲に[共通の大気モデル](../../../docs/design/open-world-action.md#大気散乱)を使います。軽くしたいときは `--clear-sky` で体積雲だけをオフにできます。以前の素材から更新する場合は `prepare.py` を再実行して新しいシェーダーを用意してください。

`capture` ビルドでは `--look-up` でタイトルの視点を空に向けられます。`--gpu-profile --frames 360` を付けると、終了時に各フレームの描画グラフの GPU 時間（ns）と描画回数を出力します。計測専用に提示ごとに完了を待つため、通常のフレームレート測定や撮影とは分けてください。`capture,editor` では `--editor --sculpt-preview` で半径 12 m の隆起を 3 回試せます。自動保存はしません。

初期区画の転送が進むか確認するには、`capture` ビルドを `--small --frames 250 --check-camp` で起動します。タイトル画面を動かさずに待ち、周囲 6 区画と共用の花モデルが揃わなければ失敗します。Vulkan は `--vulkan` を追加してください。
