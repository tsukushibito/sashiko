# ゲームを外部から操作する

<a id="live-inspector"></a>

## 実行中のゲームを NDJSON で調べる

ヘッドレスの「扉と鍵」を次のコマンドで起動する。初期状態は tick 0、一時停止中である。端末からは JSON を一行ずつ入力する。LLM やテストは同じ子プロセスの標準入力と標準出力を開いたまま使う。ログと Cargo の出力は標準エラーへ出る。標準入力の EOF でセッションを終了する。

```sh
cargo run --quiet --release --locked -p inspector-door --features live-inspector -- --inspect-stdio
```

最初に以下の三行を送る。各応答には要求と同じ文字列の `id` があり、成功時は `ok:true` と `result`、失敗時は `ok:false` と `error.code` が返る。この接続の版・セッション・ワールド・対応操作は `hello` に含まれる。検索結果の ID は、その起動でのみ有効な不透明な文字列として扱う。

```jsonl
{"id":"h","op":"hello"}
{"id":"types","op":"schema","kind":"Door"}
{"id":"doors","op":"find","kind":"Door","limit":1}
```

次の二行で解錠拒否を待ち、更新を再開する。待機は `registered` を返した時点で有効になる。待機中も同じ接続で質問できる。`w` の終了通知には、イベントの `self`（扉）、`actor`（プレイヤー）、判定に使った `facts`、その tick 終了時のスナップショットが入る。小例では最初の拒否で止まる。

```jsonl
{"id":"w","op":"wait","event":"unlock_denied","pause":true,"capture":{"self":["state"],"actor":["held_key"]},"timeout_ms":30000}
{"id":"play","op":"resume"}
```

拒否時に提示した鍵は `result.event.facts.presented_key`。tick 終了時に持っていた鍵は、次の要求例の `SNAPSHOT` と `PLAYER` を通知の `result.snapshot.id` と `result.event.actor` に置き換えて読む。その後の `step` はちょうど 1 tick 進める。描画や OS のデバッガを必要としない。[外部クライアントの実装例](../../verification/hosts/inspector-door/verify.py)

```jsonl
{"id":"key","op":"read","snapshot":"SNAPSHOT","object":"PLAYER","fields":["held_key"]}
{"id":"next","op":"step"}
```

| 操作 | v1 の要求と寿命 |
|---|---|
| `schema` / `find` | `kind` を省略すると全型が対象。`find` は 1〜128 件（既定 32 件）。次ページには前の `revision` と `next_offset` を `offset` として渡す。版が変われば `STALE_PAGE` を返す。 |
| `read` / `snapshot` | 一括採取は `{"id":"s","op":"snapshot","objects":{"OBJECT":["field"]},"ttl_ms":60000}`。投影は合計 64 項目まで、同時保持は 16 件、寿命は採取から 1〜60,000 ms。未収録は `NOT_CAPTURED`、期限切れは `SNAPSHOT_EXPIRED`、消滅した個体への現在値要求は `OBJECT_GONE`。 |
| `wait` | `event` はスキーマのイベント ID。`object` は任意の発生元フィルタ。`capture` の役割は `self` と任意の `actor`。`pause` は既定 false。期限は 1〜86,400,000 ms（既定 60,000）。`TIMEOUT` は実時間で判定する。 |
| `watch` / `cancel` | `watch` は指定した種類のイベントを継続購読する。過去分は `since` に最後に読んだ sequence の文字列を渡す。過去 64 イベントを越えたら `gap` と欠落区間、その後に保持中の記録を返す。待機と購読は合計 16 件。`cancel` に `subscription` を渡すと取消応答と元の購読 ID の終了通知が返る。 |
| `pause` / `step` / `resume` | 停止中も要求処理は続く。停止中に `step` で 1〜600 回（`ticks` 省略時 1）進める。`wait` の `pause:true` が成立したらその tick で止まる。確定版は完了した tick に一致する。 |

要求 ID はセッション中の未完了操作間で一意にする。応答の tick・revision・sequence は十進文字列。要求 1 行は改行を除き 16 KiB まで、入出力のキューは各 32 件とする。遅い読者がいる間はゲームを進め、カーソルの欠落を通知する。スナップショット枠の不足は `CAPACITY` を返し、期限内の既存の投影は保持する。イベント発生後に当事者が消滅しても判定時の事実を保存し、終了時に取得できなかった当事者を `missing` に示す。

<a id="input-inspector"></a>

### 仮想入力を送る

`hello.operations` に `input.devices` があるホストで利用できます。次の列は W を 120 tick 保持し、121 回目に解放します。

```jsonl
{"id":"1","op":"input.devices"}
{"id":"2","op":"input.bindings"}
{"id":"3","op":"input.record"}
{"id":"4","op":"input.key","key":"W","down":true}
{"id":"5","op":"input.key","key":"W","down":false,"tick":121}
{"id":"6","op":"step","ticks":121}
{"id":"7","op":"input.stop"}
```

イベントの `tick` はセッション開始からの整数です。省略時は受付の次の tick。順序を固定するには停止中に予約します。`scheduled_tick` は受理した時刻で、適用結果は `step` 後に `read` で確認します。過去の指定は `PAST_TICK`、上限超過は `CAPACITY` です。

| 操作 | 引数と意味 |
|---|---|
| `input.key` | `key` は USB HID usage の整数、英数字 1 文字、または Enter、Escape、Backspace、Tab、Space、矢印名、Ctrl、Shift。`down` は押下で true、解放で false。 |
| `input.mouse` / `input.cursor` | ボタンは `button`（左 0、中 1、右 2）と `down`。位置は `position:[x,y]`。 |
| `input.motion` / `input.wheel` | 相対移動は `delta:[x,y]`。スクロールは `lines:[x,y]` と `pixels:[x,y]`（各省略時はゼロ）。 |
| `input.gamepad` | `state` は `{"buttons":1,"left":[0,-1],"right":[0,0],"triggers":[0,0]}` のような全状態。ボタンは標準配置のビットマスク。切断は null。 |
| `input.action` | `input.bindings` に列挙したデジタル操作の `action` と `down`。キーを共有する別の操作には届かない。 |
| `input.reset` | 保持中の操作、予約と再生を解除。ゲームの状態は維持する。 |
| `input.record` / `input.stop` / `input.replay` | 予約のない状態で記録を開始。`stop` の `result` を保存し、同じ初期状態で `replay` の `tape` に渡す。再生の予約後は `ticks` 回進める。記録は操作の相対時刻と順序を保存する。 |
| `capture` / `job` | 対応ホストで停止中に `{"id":"c","op":"capture","request":{"action":"screenshot"}}` を送り、`job` に応答のジョブ ID を指定する。終了まで `step` と `resume` は `CAPTURE_PENDING` になる。 |

記録の `version` は 1。`hz` と `ticks` は記録全体の更新周波数と長さ、`events` の各 `tick` は記録開始から数えて 1 以上です。`input.stop` は確定済みの範囲だけを返し、未来の予約は残ります。記録中の `input.reset` は次の tick にリセットを記録します。再生中は追加入力を `INPUT_BUSY` で拒否し、最終 tick の消費後にデバイスを中立に戻します。

『残響の谷』の `qa,capture` と `--inspect-stdio --qa-media` では、`capture` の `sequence` と `media.history`・`media.clip`・`media.read`・`media.clear` も使えます。[メモリ内の履歴と時刻](../design/live-inspector.md#valley-media)・[対話プレイと QA レポート](../../examples/echoes-of-the-valley/docs/inspection.md#valley-media-qa)

再生要求が 16 KiB を超える場合は `tape.events` を分割し、各要求に同じ `version`、`hz`、`ticks` を含めます。`input.replay` の `tape` と同じ階層に送信済みのイベント数 `offset`（初回 0）と後続の有無 `more` を指定します。途中の応答は次の `offset` を返します。`more:false` で全件の検査に成功した時点で予約が確定し、`end_tick` を返します。中断した受信は `input.reset` で破棄できます。[「残響の谷」の送信例とゲーム状態の照合](../../examples/echoes-of-the-valley/docs/inspection.md#valley-input-qa)

### ビルドと受け入れ

`live-inspector` は最適化や Renderer の開発用検証とは独立した Cargo feature である。通常版は同じコミット・アセットでこの feature を外す。検査版でも `--inspect-stdio` を省略した実行はセッションを開かない。通信、セッション、記録は開発用の [inspector-core](../../tools/crates/sashiko-inspector-core/) が担当する。ゲームを組み込むときは `sashiko::inspect::World` に検索・スキーマ・読取・単一 tick の更新を実装する。個体 ID はゲームがセッション内で再割当を防ぎ、判断理由はルールが実際にそれを決めた箇所で記録する。[ゲームとの接続例](../../verification/hosts/inspector-door/src/inspection.rs)・[観測 API](../../crates/sashiko-inspect/src/lib.rs)

```sh
cargo xtask test -p sashiko-inspect
cargo xtask test -p sashiko-inspector-core
cargo build --release --locked -p inspector-door --features live-inspector
python -B verification/hosts/inspector-door/verify.py target/release/inspector-door
cargo run --quiet --release --locked -p inspector-door --features memory-profiling -- --measure 100000
cargo run --quiet --release --locked -p inspector-door --features live-inspector,memory-profiling -- --measure 100000
cargo run --quiet --release --locked -p inspector-door --features live-inspector,memory-profiling -- --measure-observed 100000
```

Windows の検証スクリプトには `target/release/inspector-door.exe` を渡す。独立にビルドした通常版があれば `--shipping` にそのパスを渡すと、通常版の機能除外と同一 tick の結果も照合する。[計測結果と測定範囲](../verification/gameplay.md#live-inspector)
