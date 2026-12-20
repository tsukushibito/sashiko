# ゲームプロジェクトと CLI

地形プロジェクトの `terrain edit`、`terrain validate`、`vegetation edit` と `vegetation validate` は[地形をゲームに組み込む](terrain-runtime.md)にまとめています。

## まず使える操作を調べる

Sashiko のソースを取得し、[Rust と必要な外部ツール](../development/repository.md#必要なツール)を準備します。以下はリポジトリのルートで実行する例です。`cargo sashiko` はここでビルドした開発用コマンドです。[配布用 SDK](../design/sdk.md) は設計段階です。

```sh
cargo sashiko list
cargo sashiko list --verification
cargo sashiko qa --help
cargo sashiko profile --help
```

新しく収録するときは、`list` で対象の操作を提供するゲームを探し、`DIR` にそのプロジェクトのパスを指定します。手元の収録を読むときは `RUN` に収録ディレクトリを指定します。

| 目的 | プロジェクトの設定を調べる | 保存済みの結果を読む |
|---|---|---|
| [画質検査](visual-qa.md) | `cargo sashiko --project DIR qa list --json` | `cargo sashiko qa summary RUN` |
| [性能計測](profiling.md) | `cargo sashiko --project DIR profile list --json` | `cargo sashiko profile summary RUN` |

- ルートの `list` は `examples/` のゲームを、プロジェクト内の `list` はそのプロジェクトを表示します。`list --verification` では現在のプロジェクトにかかわらず、`verification/` のうち `sashiko.toml` を持つワークスペースメンバーを表示します。`--project` との併用はできません。
- `--json` を付けると `commands` に各操作の説明、`projects` に各プロジェクトの `root`、`operations`、QA のシナリオ、計測プリセットが入ります。
- `--project` はプロジェクトのディレクトリまたは設定ファイルのパスです。指定しなければ呼び出したディレクトリから上へ `sashiko.toml` を探します。指定したパスが誤っている場合はエラーになります。別リポジトリのゲームには、Sashiko 側から `--project` で場所を渡します。
- `cargo sashiko --project DIR doctor --json` は設定、参照先、Cargo と Python の検出結果を返します。素材、シェーダー、GPU、計測環境は対応する `qa doctor`、`profile doctor`、実機の起動で確認します。Python の実行形式は `PYTHON` で指定できます。
- `--json` の標準出力は 1 操作につき JSON 1 件です。ビルドや変換のログは標準エラーに出します。配列の結果は `items` に入ります。終了コードと `ok`、操作固有の `verdict` や `conditions_changed` を確認します。CLI の引数解析に失敗した場合も JSON でエラーを返します。Cargo 自体の起動失敗はこの契約の外です。
- `--help` でコマンドの使い方を確認できます。`run`、`cook`、`package` と `inspect` の末尾の `--` より後はゲームやスクリプトに渡します。`qa` と `profile` は各制御ツールの引数を受け取ります。

プロジェクトのビルド、起動、素材作成はそのプロジェクトのコードを実行します。信頼するプロジェクトを選んでください。一覧の取得でプロジェクトのスクリプトは実行しません。シナリオと過去の収録ファイルに実行形式や保存先を指定する仕組みはありません。

## GPU を使わずに試す

[小さな検証用ゲーム](../../verification/hosts/inspector-door/)で、通常実行とインスペクタへの接続を試せます。次の 2 行目は、新しいゲームに `hello` を送り、初期状態を返して終了します。

```sh
cargo sashiko --project verification/hosts/inspector-door run -- --ticks 69
cargo sashiko --project verification/hosts/inspector-door inspect --json
```

対話する場合は `inspect` を引数なしで起動し、[NDJSON の入力インスペクタ](../development/inspector.md#input-inspector)へ 1 行ずつ送ります。各応答を `id` で対応付け、標準入力を閉じて終了します。単発の問い合わせには `inspect --request` に JSON オブジェクトを渡せます。`--json` だけを指定すると `hello` を使います。

```json
{"id":"1","op":"hello"}
{"id":"2","op":"step","ticks":2}
```

## 描画機能を個別に調べる

物体の移動、カメラカット、LOD、影には、[検証用プロジェクトの手順](examples.md#frame-scene)を使えます。ゲームを起動せず、同じ入力で画質検査と計測を別々に実行できます。

## 残響の谷の素材作成から描画品質の調査まで

PowerShell 7 で [作業ディレクトリ](getting-started.md#出力を分ける)の `$taskRun` を用意します。[谷の素材とライセンス](../../examples/echoes-of-the-valley/docs/play.md#echoes-of-the-valley)を確認し、必要な Git LFS ファイルと Python 依存を取得します。初回の素材準備にはネットワークを使います。

```powershell
$project = "examples/echoes-of-the-valley"
$prepared = cargo sashiko --project $project cook --output "$taskRun/valley" --json | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Asset preparation failed" }
$game = $prepared.assets
cargo sashiko --project $project qa doctor --assets $game --api d3d12 --json
```

ゲームを遊ぶ場合は `cargo sashiko --project $project run --assets $game` を実行します。下見には、プレイする人のセーブと独立した検査環境を使います。実機を共有する場合は [GPU を使う試験](../development/testing.md#shared-gpu)に従って収録します。

```powershell
cargo sashiko --project $project qa quick --assets $game --output "$taskRun/scan" --json
if ($LASTEXITCODE) { throw "Check the QA verdict" }
cargo sashiko --project $project qa replay "$taskRun/scan" --from 36 --frames 2 --assets $game --output "$taskRun/detail" --json
cargo sashiko qa summary "$taskRun/detail" --json
cargo sashiko qa issues "$taskRun/scan" --limit 5 --json
```

`qa run step` では[カメラ切り替えのシナリオ](../../examples/echoes-of-the-valley/qa/step.toml)を実行できます。`qa open` は対話セッションを開きます。`qa status --session ID` などで続け、最後に `qa close --session ID` を呼びます。`--output` には素材の外の新しいディレクトリを使います。リポジトリ内では `--issue ID` で課題別の保存先も使えます。

`REVIEW` は観察が必要な候補です。`FAIL` と `UNVERIFIED` は終了コード 2 です。判定・未観察の項目と比較条件を併せて確認します。[画素からの調査](visual-qa.md)と [PNG の許容差による合否判定](../development/testing.md#png-diff)を用途に応じて使います。`qa diff BEFORE.png AFTER.png OUT` は後者を実行します。

同じ素材を[性能計測](profiling.md)や[配布](packaging.md)にも使えます。

## プロファイルを収録する

```powershell
cargo sashiko --project $project profile run valley-tour --assets $game --api d3d12 --frames 240 --warmup 60 --output "$taskRun/frames" --json
cargo sashiko profile summary "$taskRun/frames" --json
cargo sashiko profile slow "$taskRun/frames" --top 3 --json
cargo sashiko profile timeline "$taskRun/frames" --json
```

`profile run NAME` は既定の `frame`、比較用の `--mode baseline`、ゾーン収録の `--mode tracy` を選べます。`--memory` は別収録で使います。`profile compare RUN_A RUN_B` の `conditions_changed` が空かを確認してから数値を比較します。収録済みのデータはプロジェクトを指定せずに読めます。独自のゲームが出力した FrameReport は [`profile index`](profiling.md#frame-profiling) に渡せます。

## ゲームの配布物を作る

```powershell
cargo sashiko --project verification/scenes/animation package --output "$taskRun/lab" --json
cargo sashiko --project $project package --output "$taskRun/release" --json
```

`artifact` は配布ファイルまたはディレクトリです。上の二つの Windows 用レシピは素材の準備、ビルド、内容検査と ZIP の作成まで行います。既存の配布物を上書きしないよう、新しい出力先を選びます。前回の入力を再利用するときは、同じ課題で保存した固定入力のある場所に `-- --offline` を指定できます。

## 自分のゲームに設定を追加する

ゲームの `Cargo.toml` と同じ場所に `sashiko.toml` を作ります。既定では `name` と同名のバイナリを `cargo build --release --locked` でビルドするため、ゲーム側にもロックファイルを用意します。異なるバイナリ名は `binary` で指定できます。各操作の設定は必要なものだけ追加します。

```toml
version = 1
name = "my-game"

[run]
features = ["desktop"]
args = ["--assets", "{assets}"]

[inspect]
features = ["live-inspector"]
args = ["--inspect-stdio"]

[cook]
target = "game"

[package]
features = ["desktop"]
backends = ["d3d12", "vulkan"]
```

| 項目 | 契約 |
|---|---|
| `run`、`inspect` | `features` はゲームの Cargo 機能、`args` は引数の配列。`{assets}` という要素を `--assets` の絶対パスに置換します。実行時の作業ディレクトリはプロジェクトのルートです。 |
| `cook.target` | [素材グラフ](../design/asset-pipeline.md)は `sashiko-assets.toml` で管理します。`--target` と `--profile` で選択できます。`result` は出力内の素材ディレクトリです。[音声デモの例](../../verification/scenes/audio/sashiko.toml)があります。 |
| `package.features` | `--assets DIR` 内の `package.json` が列挙したファイルとゲームをコピーし、ハッシュ付きの `sashiko-package.json` を作ります。`backends` はレシピの `backend_files` を選びます。 |
| `cook.script`、`package.script` | 独自の準備が必要な場合、プロジェクト相対の Python ファイルを指定します。固定引数 `args`、出力ディレクトリ、追加引数の順に渡し、`result` が出力内に存在することを確認します。 |
| `qa` | `features`、`default`、`scenarios` の名前と TOML の対応を宣言します。`quick`、`tape` は任意です。ホストは QA の検査・保存・再生プロトコルに対応する必要があります。 |
| `profile` | `modes` はモードごとの Cargo 機能、`presets` は名前と入力レシピの対応です。レシピの `args` はゲーム固有引数、`inputs` は追加ファイルです。`assets = "package"` は配布一覧、既定の `tree` は素材ツリーを識別します。 |

[谷の設定](../../examples/echoes-of-the-valley/sashiko.toml)を参照してください。ゲーム固有の QA 入力や計測引数をツール本体に追加する必要はありません。映像を出す QA ホストと計測用ホストにはそれぞれ専用のプロトコルがあります。制作ツールをビルドしただけで任意のゲームに計装が加わることはありません。

Sashiko のチェックアウト外で素材グラフを使うと、実体のある入力からプロジェクト内の `.sashiko/` にキャッシュを作ります。Git ワークツリー間の共有は Sashiko のソース内で使い、`cook --local` でローカルに限定できます。プロジェクトのソース、外部ツールを置く `.tools/`、生成物の `target/`・`task-runs/` は分けて管理します。
