# サンプルゲームと機能別の検証

リポジトリのルートで `cargo sashiko list` を実行すると、サンプルと対応する操作が分かります。
`cargo sashiko list --verification` では検証用プロジェクトを探せます。どちらも一覧を表示するだけです。

## 雨を曳く鹿

[初夏の里山で神鹿を追うゲーム](../design/rainbound-hart.md)の[プロジェクト](../../examples/rainbound-hart/README.md)です。
猟師を操作して蹄の跡を追い、神鹿の角に刺さった黒い矢を祓います。画面は Windows x64 の D3D12 と Vulkan に対応しています。
[間接光に DDGI を使う](../design/rainbound-hart.md#谷の間接光)ため、描画にはハードウェアの Ray Query が必要です。
本編は[遠景の木々の影と自動露出](../design/rainbound-hart.md#林の奥の影と露出)を使い、AgX で画面に表示します。
最初に[里山の生成手順](../../examples/rainbound-hart/README.md#ソースから起動する)で `$assets` を用意します。

```powershell
cargo sashiko --project examples/rainbound-hart doctor --json
cargo sashiko --project examples/rainbound-hart run --assets $assets
cargo sashiko --project examples/rainbound-hart run --assets $assets -- --check
```

WASD で移動し、F で注目、J を押して離すと射ます。[遊び方と全操作](../../examples/rainbound-hart/README.md#遊び方)。
`--check` は画面なしで通し検査、`--demo` は画面付きの自動操作です。
`--trek` では林道から人道橋を渡り、岩峰の鞍部を往復してから神鹿を追います。
[三人称での撮影手順](../../examples/rainbound-hart/README.md#三人称で岩峰まで往復する)と
[視点、接地、描画の検証結果](../verification/current.md#三人称の往復)も参照してください。

ゲームは公開データを読み取るだけです。[Terrain Lab](terrain-lab.md) で地形の制作を、[terrain-walk](terrain-runtime.md) で歩行の確認を続けられます。
描画の QA や性能計測には、以下の検証用プロジェクトを使います。
<a id="frame-scene"></a>

## 描画機能を一つだけ調べる

[frame-scene](../../verification/scenes/frame/) は Windows の D3D12 と Vulkan に対応し、板と背景をその場で生成します。個別の機能を短い入力で再現できます。ゲームの素材、Git LFS の取得、シナリオの通しプレイは不要です。

| 調べるもの | QA と計測で共通の名前 | 変化を確認する場所 |
|---|---|---|
| 物体の移動 | `motion` | 左右に移動する板のモーションベクトル |
| カメラカット | `cut` | 5 枚目の履歴破棄と 6 枚目の再利用 |
| LOD の切り替え | `lod` | 色の同じ二つの LOD の被覆と画素の所属 |
| 太陽の影 | `shadow` | 固定した板から背景に落ちる影の変化 |

### 準備

初回とシェーダー更新時に [共通ステージと材質をクック](../development/shaders.md#sample-cook)します。`cargo xtask shaders cook`、`cargo xtask shaders materials --project frame` の順で実行します。次に PowerShell 7 で[作業ディレクトリ](getting-started.md#出力を分ける)の `$taskRun` を用意し、共通シェーダーを照合して配置します。同じ課題で入力が変わらない間は `$assets` を使い回せます。

```powershell
$project = "verification/scenes/frame"
$prepared = cargo sashiko --project $project cook --output "$taskRun/frame" --json | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Shader preparation failed" }
$assets = $prepared.assets
```

### 画質を確認したいとき

次はカメラカットだけを 256×160 で 8 枚検査する例です。シナリオ名を省略したときも `cut` を使います。別の機能なら `cut` を表の名前に、Vulkan なら `d3d12` を `vulkan` に替えます。収録ごとに新しい出力先を使います。実機を共有する場合は[共有 GPU の利用手順](../development/testing.md#shared-gpu)に従います。

```powershell
$out = "$taskRun/cut"
cargo sashiko --project $project qa run cut --assets $assets --api d3d12 --output $out --json
cargo sashiko qa summary $out
```

[収録から対象の変化を確かめる](../../verification/scenes/frame/check.py)には、標準の 8 枚に対して `python -B verification/scenes/frame/check.py $out` を使います。変化が欠けた場合や収録不足はエラーになります。`REVIEW` は元の判定のまま表示されます。移動や影の境界で変化を検出したら、`cargo sashiko qa issues $out` と[該当画素の調査](visual-qa.md)で内容を確認できます。

<a id="env-scene"></a>

### 屋外で昼夜・天候・星空を確認する

上の準備で作った `$assets` を使います。小屋、丘、樹木、草、18% グレー、白、黒、金属と陶器を同じ照明で見比べられます。手動操作では 1280×720 のウィンドウが開きます。タイトルには日付と時刻、太陽と選択中の月の高度、月の照射率、直射と天空光の lx、露出を表示します。

```powershell
$sky = (Resolve-Path "$project/sky/twins.toml").Path
cargo sashiko --project $project run --assets $assets -- --scene env-moons --sky $sky
```

| キー | 操作 |
|---|---|
| Space、← →、↑ ↓、T | 停止・再開、30 分戻す・進める、翌日・前日、時刻の倍率を 1 / 60 / 600 / 3600 で循環 |
| C、H、Esc | 地表・空・試料・天頂の視点切替、タイトル情報、終了 |
| W、B、F | 風速を 0 / 5 / 12 / −8 m/s に切替、雲量を 25% 刻みで切替、霧の濃淡 |
| M、V、P、[ と ] | 対象の月を選択、表示、月相を 1/8 周ずつ変更、直径を縮小・拡大 |
| S、G | 星の密度を 25% 刻みで切替、天の川の表示 |
| 1、2、3、R | 配置済みの標準・二つの月・巨大な月を選択、現在のファイルを再読込 |
| E、− と =、A | 固定 / 自動上限 +4 / 自動上限 +9 EV、固定値を 1 EV ずつ調整、自動追従速度 |
| I | `env-gi` と雨の DDGI 対応シーンで環境マップと DDGI を切替 |

`--sky` には編集する TOML の絶対パスを指定します。省略時や数字キーではクック済みのコピーを使います。月はそれぞれ異なる `id` を付け、主月以外に `primary = false` を指定してください。`texture` は TOML からの相対パスで 512×512 の PNG を選べます。RGB を線形反射率として読み、アルファは使いません。設定に誤りがあると元の空を保ちます。[各パラメーターと照度](../design/environment.md#sky)

固定シナリオでは次の名前を `qa run` と `profile run` の両方に指定できます。QA は降雨が 241 枚、ほかは 65 枚です。天の川は 1280×720、ほかは 640×360 で収録します。手動での起動時は自由に時刻を進められます。

| シナリオ | 確認する変化 |
|---|---|
| `env-cycle` | 低い朝日、正午、日没、薄明、夜、翌朝。時刻を飛ばすと履歴を破棄 |
| `env-weather`、`env-wind` | 原点を通る降水帯・雲量・霧と照度、静穏・突風・風向反転。雨粒と濡れは対象外 |
| `env-rain` | 降り始め、強雨、着水と飛沫、濡れ、止んだ後の波紋と乾燥、雨音と風音 |
| `env-rain-gi` | 同じ降雨で DDGI の反射光に濡れを反映 |
| `env-rain-gi-fixed` | 比較用。画面の材質は濡れ、DDGI の交点の反射率は乾燥時のまま |
| `env-night` | 月なしで自動上限 +4 と +9、月ありで自動上限 +9 と固定 +4 EV |
| `env-moon`、`env-moons` | 新月から満月を経て新月、二つ目の月の大きさ |
| `env-stars`、`env-galaxy` | 点の密度 0〜100%、天の川と星の回転 |
| `env-gi` | 環境マップから DDGI へ。レイクエリ非対応時の代替表示だけでは検査未完了 |

```powershell
$out = "$taskRun/galaxy"
cargo sashiko --project $project qa run env-galaxy --assets $assets --api d3d12 --output $out --json
python -B verification/scenes/frame/check.py $out
cargo sashiko qa issues $out
```

計測用に `stars-0`、`stars-1000`、`stars-10000`、`stars-65536`（天の川と個別配置を除く）、`env-fxaa`（昼夜の FXAA）も選べます。[検証結果](../verification/runtime.md#env-scene)

<a id="rain-scene"></a>

### 雨を降らせて濡れと音を確認する

手動では正午、雨量 18 mm/h、天候時計 60 倍で始まります。タイトルに水膜の飽和度、水深、雨音と風音の利得、反射の方式が出ます。機器がないときや `--mute` を付けたときは、音声をメモリ上だけで合成します。

```powershell
cargo sashiko --project $project run --assets $assets -- --scene env-rain
```

| キー | 雨のシーンでの操作 |
|---|---|
| D | 雨量を 0 / 3 / 10 / 18 / 24 mm/h の順に切り替え、雲量も変える |
| Y | 天候時計を 1 / 60 / 600 / 3600 倍に変更。雨粒と波紋は実時間で動く |
| X | 地面と受け面を乾かし、雨粒・飛沫・波紋を消す |
| N、O | 雨音、風音をそれぞれオン・オフ |
| I | `env-rain-gi` と `env-rain-gi-fixed` で DDGI と環境マップを切替 |
| K | `env-rain-gi` で DDGI の交点の反射率を濡れ連動／固定に切替。履歴を保つので変化は徐々に現れる |
| U | 画面空間反射（SSR）を切替。`--no-ssr` 指定時は常に無効 |
| C | 水面の前、小屋の下など 6 視点を巡回 |

水がたまったら D で雨を止め、Y で乾燥を早めます。岩と葉、土の色の戻り方、水たまりに残る波紋、屋根の下の乾いた部分を見比べてください。W で風向を変えると、新しく生じた雨筋の傾きが変わります。

自動検査では乾いた状態から同じ 241 枚を再生します。音声の出力、着水、遮蔽、乾燥に加えて、日照が近い 29 枚目と 211 枚目の岩・葉・草の濡れ、波紋が静まる前後の地面の画素を調べます。品質収録では識別子と日照の記録先を使うため、反射には環境マップを使います。通常描画の画面空間反射は次の 2 回の収録で比較できます。出力先は毎回新しいディレクトリを指定します。

```powershell
$out = "$taskRun/rain"
cargo sashiko --project $project qa run env-rain --assets $assets --api d3d12 --output $out --json
python -B verification/scenes/frame/check.py $out
cargo sashiko --project $project run --assets $assets -- --scene env-rain --rain-captures "$taskRun/ssr"
cargo sashiko --project $project run --assets $assets -- --scene env-rain --rain-captures "$taskRun/ibl" --no-ssr
```

通常描画は 1280×720 の PNG を保存します。`090.png` は雨中、`173.png` は最後の飛沫が消えた直後、`205.png` は水面が静まった状態、`241.png` は乾燥後です。[計算方法](../design/environment.md#rain)と[測定結果](../verification/runtime.md#rain-scene)

<a id="rain-gi"></a>

#### 濡れた地面からの反射光を見比べる

`cargo sashiko --project $project run --assets $assets -- --scene env-rain-gi` で起動します。
タイトルの `DDGI wet` が濡れ連動、`DDGI fixed` が固定、`IBL` が環境マップです。
レイクエリ非対応の機器では手動操作は `IBL (DDGI unavailable)` になり、DDGI の自動収録はエラーで終了します。

中央の白い板は直接濡れません。水がたまってから時間を止め、K で切り替えると、周囲から戻る光の違いを見られます。
両 DDGI 版とも[粗い鏡面反射](../design/ddgi.md#ddgi-rough-reflections)を有効にします。水面の鮮明な映り込みは SSR と環境マップで表現します。U で SSR だけを切り替えられます。

`--fixed-gi` には同じ実行ファイル・アセット・API で収録した固定版を渡します。
2 回の収録で時刻・視点・天候を揃え、乾燥時、雨上がり、再乾燥時の白い板を比較します。
日照や露出の変化も除くには `--rain-indirect` を使います。太陽、空、風、カメラと露出を固定し、粒子と SSR を止め、間接光のみを撮影します。
各状態を 192 枚描き、16 枚ごとに PNG を保存します。`192.png`、`384.png`、`576.png` が各状態の最後です。

```powershell
foreach ($route in 'env-rain-gi-fixed','env-rain-gi') {
    cargo sashiko --project $project qa run $route --assets $assets --api d3d12 --output "$taskRun/$route" --json
    cargo sashiko --project $project run --assets $assets -- --scene $route --rain-captures "$taskRun/$route-light" --rain-indirect
}
python -B verification/scenes/frame/check.py "$taskRun/env-rain-gi" --fixed-gi "$taskRun/env-rain-gi-fixed"
```

Vulkan では `--api vulkan` を使い、`run` の `--` より後に `--vulkan` を加えて出力先を変えます。
性能比較は `env-rain` と上の 2 つのプリセットで行います。K で固定にしても濡れ用の転送とシェーダは残るため、費用の基準には専用の固定版を使います。[測定結果](../verification/runtime.md#rain-gi)

### フレーム時間を測りたいとき

同じ動作を反復し、画像の読み戻しを行わずに計測できます。次の例はウォームアップ 8 枚を含む 36 枚です。比較用の提示間隔だけが必要なときは `--mode baseline` を使えます。

```powershell
$out = "$taskRun/motion"
cargo sashiko --project $project profile run motion --assets $assets --api d3d12 --no-vsync --frames 36 --warmup 8 --output $out --json
cargo sashiko profile summary $out
```

両方の操作で CLI が必要な Release ビルドを用意します。同じビルドを繰り返し使うときは `cargo build --locked --release -p frame-scene --features native` で用意した実行ファイルを `--exe` に指定できます。コードや設定を変更したら再ビルドしてください。[実測時間と範囲](../verification/runtime.md#frame-scene)は起動を含む例です。ゲーム全体の負荷や操作の確認には対象ゲームの[計測プリセット](profiling.md)や [QA シナリオ](visual-qa.md)を選びます。

<a id="physics-lab"></a>

## 物理とアニメーション

画面を開く場合は、初回とシェーダー更新後に Windows で[シェーダーの事前クック](../development/shaders.md#sample-cook)を行います。

画面を開かずに確認する場合は、次のうち対象のコマンドを選びます。

```sh
cargo run --locked --release -p physics-lab -- --scene rain --ticks 180
cargo run --locked --release -p animation-lab -- --check
```

表示する場合は次のコマンドを使います。

```sh
cargo sashiko --project verification/scenes/physics run
python verification/scenes/animation/cook.py "$taskRun/lab" --run --human --bones
```

[Physics Lab](../../verification/scenes/physics/README.md) で箱をクリックすると衝突や回転を観察できます。[Animation Lab](../../verification/scenes/animation/README.md) では人型と四足型のクリップ、骨格、目標位置への補正を切り替えます。

## 音とブラウザーのジョブ

音の空間配置は [Audio Demo](assets.md#audio-demo) で確認できます。ブラウザーのジョブを試すには [Jobs Web をパッケージ化](packaging.md)します。

<a id="character-rendering-lab"></a>

## 描画シーン

[標準ビューアー](../../verification/scenes/renderer/docs/viewer.md)では Bistro を起動できます。Sponza の取得、Lucy の[ライトマップとプローブ](../../verification/scenes/renderer/docs/baking.md)、[Namaqualand の生成と配信](../../verification/scenes/renderer/docs/namaqualand.md)、[FaceWorks の肌と目](../../verification/scenes/renderer/docs/faceworks.md)は、シーンごとの固定入力と専用レシピを使います。

描画機能を一つずつ試すには、[小さな PBR シーンやヘッドレス描画の例](../development/renderer-examples.md)を使います。
