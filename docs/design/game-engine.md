# Sashiko ゲームエンジン設計

Sashiko は、少人数のチームと AI が同じシーンを編集し、同じ条件で再現して配布するための 3D ゲームエンジンである。敵の既存行動を使う個体の追加、異なる行動の実装、ステージの配置変更を制作上の受け入れ例とする。ゲーム実行の入口は Rust の `sashiko` クレートに置く。シーンの編集と履歴は `sashiko-authoring`、地形や配置の生成は `sashiko-world-cook` が担う。[クレートの分担と依存方向](../development/repository.md#crate-boundaries)に従い、ゲームに編集画面を組み込むときは開発用の機能を選ぶ。独自の描画は引き続き `sashiko-renderer-pbr` と `sashiko-renderer-core` に直接記録できる。

屋外の三人称ゲームに向けた共通機能は[オープンワールド3Dアクションの開発計画](open-world-action.md)に沿って拡張する。Phase 1〜4 では移動、動作と経路、区画の寿命、時間的な画質を優先する。Phase 5〜7 は制作、規模拡大、環境と人物表現を扱う。[3 区画を往復する実行例の確認範囲](../verification/world.md#open-world)

## 人と LLM が同じ場面を使って開発する

人が「二体目の実験体の突進は、予告を見てからでは避けにくい」と指摘したとき、LLM がその場面を再現し、ゲームの設定やエンジンの入力処理まで調べ、修正版を突進の直前から人に渡せることを目指す。入力受付から命中までの時刻は機械で確かめられる。退路を読み取れて、避ける操作が気持ちよいかは人が遊んで決める。開発効率は指摘から採用までの一巡で評価する。

| 層 | 所有するもの | 他の層との受け渡し |
|---|---|---|
| ゲーム | 敵の行動、報酬、ステージ、素材、セーブ形式と移行方針 | 固定更新でゲーム規則を適用し、結果と演出の手掛かりを渡す。ゲーム固有の合格条件もここで定義する。 |
| ランタイム | 時間・入力・個体の寿命、物理・描画・音声、配布データの読み込みとセーブ | 型付きの Rust API と明示した更新順を提供する。プレイ、ヘッドレス再生、画面外描画、負荷計測でゲーム規則を共有する。 |
| 制作ライブラリ | シーンの編集、区画生成、変更の比較・採否、素材変換、検査結果の分析 | CLI と GUI から同じ処理を呼び出し、実行に必要なデータをゲームの形式で出力する。 |
| 開発用の操作・観測 | 場面の指定、入力注入、一時停止、確定 tick の照会、画像・イベント・計測結果の取得 | CLI から自動化できる操作を整え、画面で人が選んだ個体も同じ識別子で扱う。追加する GUI や MCP クライアントも同じ操作契約を利用する。 |
| 制作者と外部エージェント | 意図と採否は人、探索・編集・実行・検証は LLM | モデルの変更はゲームの実行条件に影響しない。新しいセッションはゲームの入口から代表シーン、制作原本、対応するテストを辿れる。 |

探索の入口には、敵を一体追加して実行する最短の例、対象データの所有者、関連テストを置く。本章末尾の研究施設の例をその基準とする。型・依存・登録情報の索引はコードから生成できる情報を使う。独自の検索基盤や汎用プラグイン SDK への投資は、探索の失敗や独立した拡張の需要を測って決める。

## 作品ごとの組み込みとエンジンの共同改修

**共有エンジンと各製品ゲームは独立したリポジトリを基本とし、組み込み方と更新時期はゲーム側が選ぶ。** 開発時には LLM が両方のソースを読んで編集でき、双方の未コミット変更が次のゲーム実行に反映されることを条件とする。Git の履歴と Cargo workspace は別々に管理できる。本リポジトリ内の 「残響の谷」や Physics Labは、共有 API の利用例と統合回帰を兼ねる。

| 作品の開発形態 | 組み込み方の例 | 共有するときの確認 |
|---|---|---|
| エンジン内部の改修が日常的 | エンジンを Git submodule として定位置に置き、ゲームからその crate を Cargo の `path` 依存で使う。 | エンジンのコミットを取得可能にしてからゲームの参照先を更新する。新規チェックアウトで同じ場面を起動する。 |
| 普段は検証済みの版を利用 | Cargo の Git 依存でエンジン専用リポジトリのコミットを固定する。改修時はローカルのチェックアウトへ差し替える。 | 実際に解決したソースを確認して計測する。採用時に参照とロックファイルを更新し、ローカル上書きを外した環境でも再現する。 |

外部ゲームで必要な feature や依存の上書きは消費側のビルド条件に含める。作品固有の素材や別作品へのアクセス権をビルドの前提にしない。[外部ゲームで物理を有効にする](#外部ゲームで物理を有効にする)

ゲーム固有の方針はゲームが所有する。作品 B で大量の敵を処理するために画面外の敵を休止させても、作品 A の巡回者は画面外で目的地まで歩ける。休止対象を選ぶのは B であり、共有層に更新制御を加える場合は A の素材なしで巡回完了を検証できる小さな利用例を用意する。描画結果を保つコピー削減は、敵の多い場面と少ない場面の両方で計測して共有する。互換性のない作品専用版を維持する場合は、他作品からの修正を取り込む費用もその作品が負う。

## 指摘の記録からプレイ評価・保存まで

1. **場面を渡す。** 人が印を付けたときに、実行 ID、ゲームとエンジンの版、作業中の差分を復元できる参照、設定・資産の版、シーン、初期状態、seed、入力列、対象個体と tick を関連付ける。観測した画面・音には提示時点を付ける。入力受付と画面提示が別の時刻でも、突進の予告・回避・命中を順に調べられる。
2. **原因を調べる。** 同じビルド・環境で記録を再生し、症状が現れる最初の tick を絞る。LLM は対象・期間・件数を指定して状態差分、関連イベント、必要なキャプチャを取得する。たとえば止まった敵なら、速度、経路探索の成否、拒否理由の順に見る。スナップショットにはビルドと状態形式の版を持たせ、復元不能なら既知の開始状態と入力列から再生する。固定 tick と seed に加え、更新順、並列処理、物理、実行環境を再現条件に含める。
3. **直して遊び直す。** 修正版では予告から命中までの要求を検証し、人に攻撃の分岐直前から操作を返す。意図して挙動を変えたときも、元ビルドでの再現、修正版の仕様合格、人の採用判断をそれぞれ記録できる。
4. **採用した変更を残す。** 編集時に「このプレイ限り」「この配置だけ」「原型を使う全個体」の保存先を示す。セッション内の個体から配置 ID・原型 ID・正本を辿り、所有者が変更と参照を検査して確定する。派生物は原本から再生成する。セーブデータの互換性は作品の出荷契約として扱う。[ライブインスペクタ](live-inspector.md)・[アセットパイプライン](asset-pipeline.md)

開発用の操作結果には対象、確定時点、成功または失敗理由を返す。製品構成から状態変更用の接続と詳細診断専用の取得・保持処理を除き、入力に必要な保証、寿命管理、容量不足や実行失敗の処理は維持する。現行のライブインスペクタでは標準入出力と tick 単位の観測を実プロセスで検証済みである。画面での個体選択と実行値を正本へ戻す操作は後続設計に含まれる。[ライブインスペクタの検証](../verification/gameplay.md#live-inspector)・[検証方針](../development/validation-policy.md)

## 段階ごとの受け入れと投資判断

最初の場面には研究施設での実験体の突進を使う。Windows の基準機、60 Hz のゲーム更新、実験体 500 体での提示間隔の目標は作品の制作計画に従う。入力と画面を実機で確認し、音が合図になる場面では音の開始も確認する。以下は設計の受け入れ条件であり、実行済みの範囲と実測値は検証記録に集約する。[現在の検証状況](../verification/current.md)

| 段階 | 試す作業 | 合格とする証拠 |
|---|---|---|
| 一場面を作る | 新しいセッションで敵を追加し、既知の初期経験値から撃破する。 | 対象の生成・撃破と報酬の一度だけの増分を照合する。報酬処理を外すと試験が失敗する。画像比較では環境、許容差、変わってよい領域を決め、期待値の変更を仕様変更として扱う。 |
| 人と調整を往復する | 同じ原型の二体のうち一体を人が移動し、別セッションで LLM がもう一体の予告を調整する。 | 人が同じ攻撃を遊び直せる。再起動・再取り込み後に配置と予告の両方が残り、予告だけを戻しても配置が保たれる。 |
| 製品として届ける | クリーンな対象機にパッケージを置き、実入力・配布素材・画面・音を使って場面を完走する。 | 開発用の原本やツールなしで起動・保存・再起動でき、再現報告を配布ビルドと資産世代に結び付けられる。 |
| 別作品で共有する | A の版を固定したまま B とエンジンを手元で同時改修し、B の参照を更新する。 | B は新規取得で性能・挙動を再現でき、A は旧版で動く。A が新版を採用する際は巡回など A 固有の回帰も通す。 |

独自ランタイムへの追加投資は、既存エンジンに場面起動・入力再生・構造化出力を加えた構成とも比較して決める。敵追加、予告調整、性能修正を同じ素材・合格条件・モデル予算で複数回行い、失敗や打ち切りも集計する。初回とキャッシュ利用時を分け、探索量、ビルド、目的場面への到達、自動合格、人による採用までの時間を測る。人が遊びを判断した時間と手動復旧に費やした時間を区別し、エンジンの初期開発・維持、別作品が新版を取り込む工数も含める。独自基盤の優位性やこの一巡の所要時間は今後の比較で確かめる。

## 衝突問い合わせと剛体

Sashiko の [3D 物理エンジン](physics.md)が地形、直立カプセル、回転する箱と距離ジョイントを扱う。ゲームは `sashiko` の `physics` feature を有効にし、位置・変位・力積・命中点・法線に `sashiko::math::Vec3`、剛体の回転に `sashiko::math::Rotation3` を使う。`BodyId` と `ColliderId` はワールドが発行する。

`Pose3` は平行移動と回転を持つ。点には回転と平行移動、方向には回転を適用する。`add_box` はワールド座標の `Pose3` と剛体のローカル軸に沿った半サイズを取り、`pose` は現在のワールド姿勢を返す。箱の掃引・候補判定・重なり問い合わせは、ワールド軸に沿った `Aabb3` を受け取る。`Aabb3::from_center_half_extents` は中心と各軸の半サイズを受け取り、各成分は有限、半サイズはゼロ以上とする。数学層の `contains` と `overlaps` は境界を含む。

ゲームから 物理や数学の実装クレート への直接依存を禁止する。CI は workspace の `examples/` 配下のクレートと、`sashiko` に直接依存するクレートの Cargo マニフェストを検査する。別名・任意 feature・ターゲット別・開発用・ビルド用の依存も対象とする。外部のゲーム workspace でも、そのルートから [依存チェッカー](../../xtask/check_dependencies.py) を実行できる。

`PhysicsWorld::prepare` に固定刻み、重力、決定性、容量を渡す。`add_box` と `step` は `Result` を返す。`Capacity` のときは [準備容量を増やし、失敗した操作だけを再試行する](physics.md#memory)。`set_pose` と `set_translation` は即時配置、`move_platform` は次の tick に床の速度を接触へ反映する。編集後は `synchronize` で、時間を進めずに索引を更新できる。掃引・レイの命中距離は指定した変位に対する割合で、点と法線はワールド座標で返す。

静的三角形の登録には `add_static_mesh`、衝突するカメラの距離制限には `sweep_ball` を使う。`CapsuleMotor::resolve` は直立カプセルの移動結果を返し、ゲームがその変位を一度適用する。プレイヤーの位置はカプセルの下端で表す。物理ワールドにキャラクター自身の剛体を登録する必要はない。

静的メッシュを配信するときは読み込み側で `PreparedStaticMesh::new`、高さ格子には `HeightGrid::prepare_collision` を使う。姿勢の位置、頂点、三角形の添字と縮退を確認し、三角形の境界ボリューム階層（BVH）を含む形状を用意する。準備済みの値は元の配列から独立しており、物理ワールドのハンドルを持たない。シミュレーション側で有効な区画の返信だけを `install` で登録し、剛体の追加と削除を終えてから `synchronize` する。元の準備済み形状を持っていれば、撤去後も索引を再利用できる。同期的に登録する `add_static_mesh` も同じ準備処理を使う。

剛体・コライダーの ID には生成元のワールド識別子を含める。同じプロセスでワールドを作り直すと、その最初の剛体にも以前とは異なる ID が付く。`remove_body` は対応するコライダーも撤去する。`pose`、`set_translation`、`impulse`、`remove_body` は別ワールドまたは撤去済みの剛体 ID に `WrongWorld` を返す。復元するとハンドルが失効する。物理側の安定キーを保存し、[復元後に対応するハンドルを取り直す](physics.md#snapshot)。

現行の[屋外の往復例](open-world-action.md#小規模な往復例の試し方)は、区画を公開した後でカプセルを移動させる。

### 外部ゲームで物理を有効にする

ゲームと Sashiko のチェックアウトが隣接する場合、ゲームパッケージの `Cargo.toml` に依存を追加する。CPU の物理と共通ジョブが有効になる。

```toml
[dependencies]
sashiko = { path = "../sashiko/crates/sashiko", default-features = false, features = ["physics"] }
```

ゲーム側で `cargo build` を実行して `Cargo.lock` を保存する。

[一括処理を GPU に送る](physics.md#execution)場合は `vulkan` または Windows の `d3d12` も有効にする。両方をビルドして起動後に選ぶこともできる。シェーダーは検証済みのバイナリを組み込む。ゲームのビルドや実行に DXC は不要。

## 設計判断

| 制作上の判断 | 背景と採用する契約 |
|---|---|
| 編集用の構造と実行時の集計 | Godot のシーンは一組の部品を配置して再利用できる。外側のツリーへの固定パスは別シーンへの移植を難しくする。配置は安定した ID で参照し、実行時の衝突・経路探索・描画はそれぞれ準備済みの配列を使えるようにする。[Godot のシーン構成](https://docs.godotengine.org/en/stable/tutorials/best_practices/scene_organization.html) |
| 個別設定の説明 | Unity の Prefab は原型を共有しつつ配置ごとに値を変えられる。上書き済みの値は原型を編集しても引き継がれない。Sashiko の編集 API は、個体の値を調べるときに原型と個別設定を辿れるものとする。[Unity の Prefab Overrides](https://docs.unity3d.com/6000.0/Documentation/Manual/PrefabInstanceOverrides.html) |
| 独自機能の編集 | Unreal Engine のネイティブ機能と Blueprint の関係を参考に、ゲームの Rust 型も制作者が編集できる形に登録する。効果の寿命と取消は共通の機能にし、ダメージ・勝敗・報酬の定義はゲームが所有する。[Unreal の Gameplay Abilities](https://dev.epicgames.com/documentation/en-us/unreal-engine/using-gameplay-abilities-in-unreal-engine) |
| 更新順と再現性 | Bevy のシステム登録は Rust からの合成に適するが、相対順に意味がある処理は順序を指定する必要がある。入力を固定ステップで確定し、ゲームが結果を決めた後で表示や音に渡す。表示の再試行で同じ操作を二度適用しない。[Bevy の System ordering](https://docs.rs/bevy/latest/bevy/ecs/system/index.html#system-ordering) |

<a id="startup"></a>

## 起動中のウィンドウとロゴ

Windows では、アプリが起動演出を選ぶ。通常の `WindowHost::open` はロゴを表示しない。
[Terrain Walk の起動例](../../examples/terrain-walk/src/main.rs) と
[最初の描画](../../examples/terrain-walk/src/play.rs) では次の順に呼び出す。

1. 引数を解析し、対話起動なら重いファイル読み込みの前に `Startup::begin` を呼ぶ。
   `StartupOptions` でロゴ、音、スキップの可否を選び、`LoadingScreen` でアプリ名と背景色、差し色を指定する。
   `startup` 機能は `terrain-rendering` に含まれる。
2. `startup.run` の中で読み込みから終了までを実行する。
   まとまった処理の間に `startup.stage("地形を読み込んでいます")?` のように表示を更新する。
   閉じるとウィンドウは隠れ、次の確認点で処理を中止する。実行中のドライバー呼び出しは完了を待つ。
   起動エラーは閉じるまで表示し、呼び出し元にも返す。
3. `WindowHost::attach(Some(&startup), …)` で同じウィンドウに入力処理を接続する。
   `TerrainRenderer::open` と `open_with_content` の先頭引数には `&host` を渡す。
   自動撮影、計測、検査、デモでは起動演出を作らず、必要なら `attach(None, …)` で通常のホストを使う。
4. 独自ループでは最初に提示が成功した時点で `host.finish_startup()` を呼ぶ。
   `WindowHost::run` はこれを自動で行い、待機後に更新時計と FPS 制御をリセットする。

ウィンドウを作ったスレッドが OS からの入力と再描画要求を受け取る。
同じスレッドで長い初期化を行うと、その間は OS に応答できない。
そこで共通ホストは UI 専用スレッドを立て、呼び出し側で地形の読み込み、GPU 初期化、以降のゲーム描画を続ける。
Vulkan と D3D12 の資源を途中で別スレッドへ移す必要はない。
トップレベルのウィンドウは一つで、起動中だけクライアント領域を子コントロールで覆う。
GDI は子にだけ描き、親はゲームの描画先に使う。描画先が解放されるまで UI を維持する。

ロゴが 2.8 秒で消えた後も最初の提示が済んでいなければ、作業名と動く目印を表示する。
先に提示できた場合はロゴの終了まで待つ。Esc、Enter、Space はロゴだけを飛ばし、
押したままのキーも離すまでゲームに渡さない。`--no-splash` は最初から読み込み表示を使う。
プレイ中は最大 256 件の入力をまとめて渡す。連続する相対移動は加算し、カーソル位置とサイズは最新値を残す。
あふれた場合はフォーカスの喪失と復帰で押下状態をリセットする。終了要求は別に保持する。

### ロゴと音の更新

[無音の SVG](../theme/sashiko-intro.svg) の刺し目と字形を変えたら、
`python -B tools/sashiko-intro/prepare.py --bake` で描画データを更新する。
タイミングや色の変更は `sashiko::intro::Intro` の補間や配色も確認する。
実行時は CPU で描き、48 kHz の効果音の再生位置から出力遅延を引いた時刻に合わせる。
消音時や出力を開始できないときは単調時計で進める。スキップ時は短くフェードする。

動画の書き出しは NumPy と PyAV（確認版 14.4.0）を入れて
`python -B tools/sashiko-intro/prepare.py --movie sashiko-intro.mp4` を実行する。
同じ描画処理の 168 枚と、組み込みの FLAC を H.264 と AAC に変換する。
実行ファイルに MP4 は不要。`SASHIKO_STARTUP_TRACE=1` で作業時刻、初回提示、起動中の最大再描画間隔を標準エラーに出せる。
[起動の検証結果](../verification/current.md#startup)を参照。

<a id="frame-pacing"></a>

## ゲームの FPS 上限と提示モード

Windows の `WindowHost` は既定で更新頻度を制限しない。`run` を呼ぶ前に、例えば次のように設定できる。

```rust,ignore
use sashiko_renderer_pbr::core::PresentMode;

host.set_max_fps(std::num::NonZeroU16::new(75));
renderer.set_present_mode(PresentMode::Immediate)?;
```

`set_max_fps(None)` で解除する。起動時の表示方式は `WindowRendererConfig::presentation` の
`present_mode` でも指定できる。既定は `Fifo`。`Immediate` ではティアリングが起こり得る。
`Mailbox` は対応する Vulkan 環境で、次の表示を待つ画像を最新の一枚に更新する。
[未対応時の扱いと設定変更](vulkan.md)は両バックエンドの提示契約に従う。

FPS 上限は新しい更新の開始頻度にだけ適用する。最初の更新はすぐに始め、次回まで `WaitUntil` で
ウィンドウイベントを処理する。早い起床では期限を保つ。待機からの起床遅れが半周期以内なら次の期限で吸収するため、
個々の更新間隔には揺れがある。半周期を超えて起きた場合や更新・描画が期限を過ぎた場合は現在時刻を基準に戻す。
最小化から復帰するときに期限を解除する。提示の再試行中は次の更新や FPS 待ちを挟まない。
独自ループは新規フレームで `pump_frame()`、再試行では `pump(timeout)` を使える。
OS の起床遅れや GPU の負荷で実測 FPS は上限を下回ることがある。提示成功の間隔や表示完了の時刻は保証しない。

より一定の間隔で提示したい場合、更新の開始から提示要求までの余裕をアプリが指定できる。
`WindowHost::run` は FPS 上限を使うとき、更新前に `WindowGame::scheduled` に `FrameSchedule` を渡す。
独自ループでは `pump_frame` の後に `frame_schedule()` で同じ情報を取得できる。
`WindowRenderer::draw_with_pacing` の第 2 引数に、シーン投入後に一度だけ行う処理を渡す。
`FrameSchedule::wait_before_present` は予定した更新開始時刻から指定時間までの残りだけ待つ。
最後の最大 700 μs はタイマーによる起床の遅れを減らすため、スリープから `yield_now` に切り替える。
実行可能な他のスレッドがないときはこの間も CPU を使う。
指定は半周期で頭打ちになり、すでに期限を過ぎていればすぐに進む。提示の再試行には待ちを加えない。
この待ちの間、入力イベントの処理は止まる。前提となる処理時間や表示環境によっては入力から提示までの時間が増える。
通常の `draw` と録画には追加の待ちはない。

<a id="frame-thread"></a>

## Windows のゲームスレッド

プレイヤーがフレームの安定性と電力消費を比べられるよう、ゲームは主スレッドの実行方針を選べる。
既定は OS 自動。Sashiko の設定は `FrameThreadPolicy` として保存できる。
`EngineConfig` の `windows.frame_thread` は起動時の候補で、読み込んだだけでは実行環境を変えない。
アプリが保存値や起動オプションとの優先順を決める。例えば次の設定では CPU Sets を希望する。

```json
{ "windows": { "frame_thread": "cpu-sets" }, "jobs": { "parallelism": "auto" } }
```

| 設定値 | ゲームループを実行するスレッドへの要求 |
|---|---|
| `system` | Sashiko が加えた指定を解除し、Windows と呼び出し元の設定を使う |
| `high-qos` | [SetThreadInformation](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-setthreadinformation) で実行速度の抑制を明示的にオフにする。コアは選ばない |
| `cpu-sets` | [CPU Sets](https://learn.microsoft.com/en-us/windows/win32/procthread/cpu-sets) で最も高速なクラスのコア群を選ぶ。QoS は変えない |

Windows の `presentation` を使うホストは、同じスレッドで `sashiko::window::FrameThread` を一つ保持し、
ゲーム開始時と設定変更時に `set` を呼ぶ。フレームごとの問い合わせは不要。
`status()` には要求と適用値、選択時の物理コア数・論理 CPU マスク、適用できない場合の理由が残る。
終了時に `set(FrameThreadPolicy::System)` で解除エラーも確認できる。途中終了時は Drop でも解除を試みる。

```rust,ignore
use sashiko::{EngineConfig, FrameThreadPolicy, window::FrameThread};

let config = EngineConfig::load(path)?;
let mut thread = FrameThread::default();
let status = thread.set(config.frame_thread)?;
host.run(&mut game, None, timeout)?;
thread.set(FrameThreadPolicy::System)?;
```

CPU Sets は単一プロセッサグループで、[EfficiencyClass](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-system_cpu_set_information) が複数あり、
最高クラスに使える物理コアが 3 個以上あるときに限る。SMT のペアは 1 コアと数える。
[Microsoft のゲーム向け指針](https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/pc-dev/overviews/game-performance-hybrid-cpu-environments?view=gdk-2610)に沿い、
複数コア間の選択を Windows に残す。設定時に休止・予約・リアルタイム用途の CPU を除き、既存のアフィニティ制限や CPU Sets があれば新たに選択しない。
HighQoS はプロセスやスレッドで実行速度の制御が指定済みなら見送る。
いずれも利用できなければ OS 自動で続行する。優先度、プロセス全体のアフィニティ、電源プラン、ワーカーの設定は変えない。
高負荷時の競合、熱や電力制約による変化があり、一定の周波数や FPS は保証されない。
[計測方法](../guides/profiling.md#frame-profiling)と[実機の結果](../verification/runtime.md#frame-thread)を参照。

## 共通 CPU ジョブ

ホストが所有する `JobSystem` に、参加スレッドの総数を指定する。1 ならホストだけで実行する。`scope` から戻ると、投入したすべての仕事とその子孫が完了し、結果の領域を再び借用できる。

`sashiko::EngineConfig` が `jobs.parallelism` を読む。[設定例と探索順](../development/testing.md#cpu-jobs)を参照。ネイティブでは `physics` または `animation` が有効なら、起動時に `create_jobs()` でチームを作れる。`SharedJobs` に変換し、同じチームを[剛体とレイ](physics.md#execution)、アニメーション、描画へ渡す。物理ワールド単独の既定値は逐次実行。ワールドやフレームごとにワーカーを生成しない。

```rust
use sashiko::{EngineConfig, jobs::SharedJobs, physics::PhysicsWorld};

fn attach_jobs(config: &EngineConfig, world: &mut PhysicsWorld) -> std::io::Result<SharedJobs> {
    let team = SharedJobs::new(config.create_jobs()?);
    world.set_workers(Some(team.clone()));
    Ok(team)
}
```

短い同期を繰り返すときは [`JobSystem::batch`](../../crates/sashiko-jobs/src/lib.rs) を使える。外側のスコープで連続する `scope` を呼び、各段階で子の完了を待つ。例えば[回転する剛体の解法](physics.md#temporal)では、同じ剛体を書き換えない接触をまとめ、次の組に移る前に全員の処理を完了する。

ネイティブの[共通ワーカー](../../crates/sashiko-jobs/src/scheduler.rs)は `batch` 中に仕事を終えた直後や合流時、待機に入る前に最大 320 回、次の仕事や完了を再確認する。参加者が 9 人以上のとき、この再試行中だけ他の参加者が取得中のキューを待たずに次のキューを探す。待機を決める前にはロックを取って再検査する。短い待ちのための起床を減らす代わりに、この間 CPU を使う。打ち切り後は通常と同じ条件変数と再検査で待つ。ヒントの解除は巻き戻し時も行い、取得済みの残りの再試行だけが残り得る。通常の `scope`、逐次実行、Web、実験用 Rayon はこのヒントを必要としない。[処理時間とヒープ操作の比較](../verification/physics.md#physics-rigid-bodies)を参照。

`scope` 本体は呼び出し元で実行し、`Rc` などの `!Send` な値を使える。補助ワーカーに渡すジョブには `Send` を要求する。入れ子のスコープでも同じ参加者を使う。unwind 構成の panic は合流後に伝播し、本体と子の両方が panic した場合は本体の panic を返す。

`inline`、ネイティブの `new`、Web の `start_web` が製品の入口である。比較用には `sashiko-jobs/experimental-rayon` を有効にし、`new_rayon` または共有メモリ Web の `start_web_rayon` を明示的に選べる。利用側の `JobScope`、チャンクの位置・長さ、合流の契約は共通。Rayon では `in_place_scope` がホストに本体を残し、N−1 人のプールが子ジョブを受け取る。`scheduler_counts` は独自スケジューラのイベントを数えるため、Rayon では全項目が 0 になる。[バックエンド別の実測](../verification/runtime.md#job-backends)

ハンドルをクローンしてもワーカーは増えない。`with` の呼び出しが別の処理や入れ子の呼び出しと重なると、後から入った処理は呼び出し元のスレッドで完了する。ゲームからは `sashiko::jobs`、描画ホストからは `sashiko_renderer_pbr::core::jobs` を通じて同じ型を利用できる。

「残響の谷」は起動時に用意したチームを配置処理と標準レンダラーで共有する。主スレッドが森林を更新する間に、ワーカーは区画ごとに岩や草花の LOD と描画候補を求める。カメラ、光源、時刻は同じフレームの値を共有し、LOD 履歴と予約済みの出力は区画ごとに分ける。合流後は区画の走査順、森林の順で結合し、描画 ID と検査用の対応を保つ。配置の比較画面は選択対象の記録を含めて直列で処理する。

`prepare_scene_jobs` で指定した件数以上のビューでは、オブジェクトごとのカメラと影の可視判定を分担する。前から順に描くカスケードシャドウのビューで矩形光源の影がなければ、主スレッドが影の再利用を調べる間に、全カスケードを候補として描画順を作る。元の添字で同順位を決め、再利用する影だけに寄与する描画を合流後に除く。Graph の資源登録、履歴の確定、送信と提示は主スレッドに残る。[設定方法](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/play.md)と[実測](../verification/runtime.md#valley-render-jobs)

```rust,ignore
system.scope(|s| {
    s.spawn(|| visibility.update(&scene, &mut visible));
    s.spawn(|| audio.prepare(&listeners, &mut mix));
    s.for_each_mut(&mut particles, |p| p.advance(dt));
});
```

投入順・実行スレッドは任意で、その場で実行する場合もある。兄弟をチャネルで待つ処理やブロッキング I/O は別に扱う。途中で結果を使うサブシステムは `s.scope` で子孫の完了を待てる。巻き戻し可能な構成では残る仕事を完了してから panic を再送出する。

ホストと各ワーカーに準備済みの有界両端キューを持たせる。所有者は直近の仕事、空いた参加者は他のキューの古い仕事を取得する。各キューに個別の mutex を用い、空のキューは atomic の状態を見てスキップする。スコープごとの未完了数は実行関数の終了後に減らす。仕事がなければ待機登録後にキューと完了条件を再確認して眠る。通常フレームのスケジューラは汎用ヒープを使わない。現在は各キューに 16 件分を準備し、128 バイト・64 バイトアラインメント以内のクロージャを所有できる。満杯または格納できないキャプチャは呼び出し元で実行する。これらの値は内部の選択である。

`for_each_mut` は各要素を排他的に借用する。`for_each_chunk_mut` は最終端を除き指定サイズの論理チャンクと開始位置を渡す。ホストを含む参加者が 3 人以上で、参加者あたり平均 4 チャンク以上ある場合は、バッチを参加者数の最大 2 倍の連続範囲に分ける。投入元も計算に参加し、各参加者は担当範囲が終わるたびに次の範囲を取得する。補助ジョブの投入は最大でワーカー数と同じ回数で済む。範囲の取得にはそのバッチ専用の mutex とスコープ上のイテレータを使い、コールバックを実行する前にロックを解放する。

それより小さいチーム・バッチでは、参加者数以下の連続範囲にまとめ、分割したスレッドが 1 範囲を直接処理する。盗まれた範囲は元のキューが空で待機中の参加者がいれば追加分割する。どちらの方式も同じワーカーのローカルキューを利用する。[負荷別の実測](../verification/runtime.md#job-range-profile)

`PhysicsWorld::set_workers` で指定したチームは、剛体の組の探索、接触の生成、島または端点を共有しない接触ごとの制約反復とレイの一括処理に使う。`PhysicsBatch::set_workers` は CPU で処理する独立箱のチームを選ぶ。既定値 `None` では呼び出し元だけで処理する。[解法の選択と制約の順序](physics.md#solver)は並列度に依存しない。

大量の剛体を扱う場合は、まず一つのチームで物理と姿勢評価を順に実行し、両方の終了までを測る。並行させる場合はホストも含めて枠数をそろえ、同じチームを共有する場合と物理用・姿勢用に枠を分ける場合を比較する。[検証方法](../verification/physics.md#physics-jobs)

Web は専用ホスト Worker と同じ共有メモリで動作する子 Worker を使用する。初期化失敗時は部分起動したチームを回収する。通常の破棄では子がループから戻り、Wasm のスタックと TLS を解放して終了する。実行中の Wasm trap はホストとそのメモリ単位で回復する。サンプルはホストに一意の名前を付け、ページが `BroadcastChannel("sashiko-jobs:" + hostName)` で子の trap を受け取る。応答の途絶はページ側の期限で検出する。

借用ジョブは投入先の `scope` 内で完了する。将来、所有ジョブや依存グラフを追加する際は、依存が解決した仕事を同じワーカーに渡せる。[検証手順](../development/testing.md#cpu-jobs)

## ゲーム作者との境界

ゲームは[処理ごとのメモリ規約](memory.md)に沿って初期予約量、上限、変更時の時間目標と処理の重要度を指定する。エンジンが準備、保留、再試行と回収を管理する。低水準の物理・描画 API を直接使う場合は、呼び出し側が同じ境界を管理する。

キャラクターの固定 tick、ECS との受け渡し、表示用ポーズの並列評価と GPU 変形の分担は[キャラクターアニメーションの設計方針](animation.md)に従う。

ゲームは行動の条件と結果を定義する。「狙う相手が近づくと、予告の後に突進する」はゲームの規則で、予告時間・使用クリップ・速度はその規則が読むデータである。範囲を調べる、位置を更新する、経過時間からクリップを評価する、個体の消滅に合わせて再生を終了する操作はエンジンから提供する。

| 系統 | 正本と寿命 |
|---|---|
| 編集・配置 | シーンと原型が制作上の配置・参照を所有する。配置 ID で変更対象を特定し、保存前に参照と編集値の整合性を確かめる。GUI と CLI が同じファイルを書き戻せることを検証する。 |
| 固定更新 | ゲームの状態は CPU 上で進む。更新ごとの入力、初期配置、開始状態、seed を記録すると、同じ実行ファイルとコンテンツで同じ更新結果を再生できる。 |
| 描画 | 更新結果から見える対象の姿勢・材質を抽出する。静的な部分は再利用し、通常の描画数をあらかじめ予約する。GPU ハンドルの有効期間はデバイスが管理する。 |
| 素材・配布 | 素材 ID は配布物でも解決できる。配置 ID・生存中の個体・GPU ハンドルとは寿命が異なる。変換元と実行時データの契約は[アセットパイプライン](asset-pipeline.md)に従う。 |

## アプリへの組み込み

`sashiko` の固定更新、入力、シーン、保存を使うヘッドレスホストは、Cargo の依存宣言で `default-features = false` を指定できる。たとえば次の構成は、描画、音声、アニメーションのクレートをビルドせずに実行中の状態を検査できる。

```toml
[dependencies]
sashiko = { path = "../sashiko/crates/sashiko", default-features = false, features = ["live-inspector"] }
```

| 機能 | 利用できる API |
|---|---|
| 常時 | `sashiko::input`、`math`、`streaming`、`environment` とゲームループ・シーン・保存。 |
| `terrain` | `sashiko::terrain` の高さ格子、標高差分、法線、LOD 遷移。 |
| `vegetation` | `sashiko::vegetation` の樹木・草花カタログと形状の読み込み。描画なしで使える。 |
| `forest` | `vegetation`、`asset`、`rendering` と森林の表示・配信管理。 |
| `asset` | アセット ID、カタログ、配布オブジェクトの読み込み。 |
| `physics` | `sashiko::physics` の剛体と衝突、空間照会との連携。 |
| `animation` | `asset` に加え、クリップのタイムライン、ポーズ、キャラクター制御。 |
| `rendering` | Renderer と接続するビューと UI。`animation` と併用するとスキン付きモデルのロードと描画用パレットの準備も使える。 |
| `vfx` | 固定 tick の演出制御と JSON 読み込み。`rendering` と併用すると GPU パーティクル、軌跡、投影デカール、画面演出を使える。 |
| `audio` | 独立した `sashiko-audio` の制御、ミックス、空間音響、常駐 PCM と FLAC の再生。 |
| `audio-output` | CPAL による Windows、Linux、macOS のデバイス出力。Web では JS の AudioWorklet ホストを使う。 |
| `audio-metrics` | コールバック時間、期限超過、キュー残量の読み出し。 |
| `capture` | 画面・オフスクリーンの取得。生の RGBA を受け取り、保存形式は呼び出し元が決める。 |
| `live-inspector` | `sashiko::inspect` の観測、入力、イベントの受け渡し。 |

既定では `animation`、`audio`、`rendering` が有効になる。物理と Inspector はそれぞれ `physics`、`live-inspector` で追加する。ウィンドウの提示には `presentation`、GPU バックエンドには `vulkan`、`d3d12`、`webgpu` を選ぶ。

ホストは描画先、イベントループ、ゲーム操作を受け付けるビューを所有する。Sashiko の標準ホストを使うとゲームを単体で起動できる。組み込み時はホストが経過時間で進める更新、単一 tick の更新、現在の状態の描画を個別に呼ぶ。停止中の編集や提示の再試行でも tick は進まない。

<a id="save"></a>

### セーブと設定

[`sashiko::save`](../../crates/sashiko/src/save.rs) の `SaveData` に現在の `VERSION`、旧版を変換する `migrate`、値を調べる `validate` を定義する。
`read_optional::<T>()` は記録なしで `Ok(None)`、成功で `Ok(Some(value))`、破損・非対応の版で `InvalidData` を返す。従来の JSON も読める。新規書き込みでは版とデータの CRC32 を付ける。

- **ネイティブ**　`SaveSlot::new(directory)` で開き、読み込み後に `let mut writer = slot.writer::<T>()?;` でワーカーを作る。終了時は `writer.close()?` で最後の記録まで待つ。複数プロセスの編集を反映するには [`slot.update`](../../crates/sashiko/examples/open_world.rs) を使う。読み込みからファイルの置き換えまでロックする。
- **ブラウザー**　`SaveSlot::open("example/slot1").await?`、`slot.read_optional::<T>().await?`、`let mut writer = slot.writer::<T>();` の順に使う。配布時は wasm-bindgen の `snippets/` も含める。IndexedDB は同じオリジン内で作品ごとにキーを分ける。別のブラウザーやプロファイルとは共有されず、ブラウザーが消すこともある。

両方とも `writer.submit(snapshot)?` で写しを渡す。書き込みは丸ごとの置き換えで、未着手の写しは最新の一つにまとめる。失敗は `writer.take_error()` または `close` で受け取る。
ブラウザーでは同じスレッドで JSON に変換し、非同期で保存する。通常の終了は `writer.close().await?` で待てる。
`visibilitychange` で非表示になったときや `pagehide` では `writer.submit_on_hide(snapshot)?` でその場で取引を始める。離脱時の完了は保証されないため、プレイ中にも保存する。

<a id="browser-host"></a>

### ブラウザーの画面更新

Windows の [`WindowHost`](../../crates/sashiko/src/window.rs) と同様に、ブラウザーでも
標準のループを使うか、既存のループから駆動するかを選べる。
[`browser-host.mjs`](../../crates/sashiko/web/browser-host.mjs) をアプリと一緒に配布する。
この ES モジュールは PBR、Wasm の生成コード、特定の UI に依存しない。

```js
import { BrowserHost } from "./browser-host.mjs";

const host = new BrowserHost({
  update: seconds => game.advance(seconds),
  draw: () => scene.draw(),
  ready: () => scene.ready(),
  error: error => showError(error),
});
host.run();
```

`run()` は `requestAnimationFrame` に合わせて 1 回に最大 1 枚描く。
`stop()` で自動更新を外すと、ホストアプリから `host.frame(now)` に同じ単位の
時刻（ミリ秒）を渡せる。描画を提出したときだけ `true` が返る。
`host.needsFrame` が偽なら、再生か次の変更まで呼び出しを休める。
自動実行中に手動で駆動することはできない。

| アプリが渡す同期処理 | ホストの動作 |
| --- | --- |
| `update(seconds)` | 前の更新からの秒数を渡す。開始、再生再開、自動更新でのタブ復帰の初回は 0。固定 tick、入力の消費、補間、長時間停止後の扱いはゲームが決める。 |
| `draw()` | 完了分を回収して最新状態を描く。未提出なら `false` を返す。次の機会に `update` を重ねず再試行する。 |
| `ready()` | 描画しない回も未完了の提出を回収する。すべて回収したら `true` を返す。 |
| `error(error)`（任意） | 自動実行時に例外が起きると、ループを止めてから通知する。手動実行時は呼び出し元に例外が伝わる。 |

`host.playing = false` で時間を止めても、`host.invalidate()` で編集結果を再描画できる。
複数の変更は次の描画にまとめ、再試行と回収を終えると自動更新は休止する。
`host.setMaxFps(30)` で新しい更新を毎秒 30 回に制限し、`null` で解除する。
上限は生成時にも第 2 引数の `{playing: false, maxFps: 30}` のように指定できる。
再描画、再試行、回収は上限を待たない。

`stop()` は GPU の完了を待たない。保存やサイズ変更の前に自動更新を外し、
[提出済みの描画を回収](renderer-pipelines.md#frames-in-flight)してから処理する。
完了後は `invalidate()` と `run()` で再開できる。
[Watercolor Lab の組み込み例](../../verification/scenes/watercolor/web/lab.js)では、
アプリが再生時刻、カメラ、画材の設定と UI を受け持つ。

### 固定更新と表示時刻

経過した整数回だけ進めるホストは従来どおり `App::elapsed_ticks` を使う。
直近の 2 状態を補間して表示する場合は、同じ更新頻度で独立した時計を一つ作る。

```rust
let mut clock = app.frame_clock(max_ticks); // NonZeroU32、1 枚で追いつく上限
clock.set_refresh(refresh_millihertz); // Option<u32>、画面の変更時にも設定する
presenter.set_frame_pacing(clock.presentation_budget());
// 新しい画像ごとに、休止中を除く前回の開始からの時間を渡す。
let count = clock.advance(elapsed);
app.advance(count, next_input, update);
let previous_weight = clock.previous_weight();
```

更新頻度との差がその 1/120 以内なら画面の 1 周期ずつ進め、通常は実時間からの遅れを 1 tick、先行を 1.25 tick までに抑える。
不明な周期や範囲外では実時間を使う。長い停止で上限を超えた分は次の画像以降に繰り越す。
更新回数は描画時刻まで切り上げ、直前の状態を `previous_weight`、最新の状態を `1 - previous_weight` の割合で描く。整数 tick では最新だけを使う。
提示を再試行するときは時計も入力も進めない。次の新しい画像で再試行中の時間も含める。

<a id="fixed-input"></a>

### 固定更新の入力

[sashiko-input](../../crates/sashiko-input/src/lib.rs) はウィンドウ、描画、OS に依存せず、ゲームからは `sashiko::input` で使う。ホストが物理キーを USB HID usage、パッドを標準配置の `PadState` に変換する。Windows は XInput のスロットを選ぶ。ボタンは複数の割り当てを合成し、最後の入力が離れたときに解放する。`DeviceInput::sample` は次の固定更新まで保持した押下・解放を一度だけ消費する。スティックには半径方向のデッドゾーンを適用する。[残響の谷の操作](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/src/controls.rs)・[操作の記録と状態の照合](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/inspection.md#valley-input-qa)

マウス位置はクライアント領域の物理ピクセルで、未取得時は `None`。相対移動は `motion()`、行とピクセルを別々に累積したスクロールは `wheel()` で読む。`sample` のコールバックは読み取り専用で、終了時に `actions()` の押下・解放と両方の移動量をまとめて消費する。ドラッグを扱う UI は `PointerCapture` に対象と開始ボタンを保存し、同じボタンの解放または `Cancel` まで領域外でもその対象に送る。フォーカス喪失時は UI のキャプチャをキャンセルし、デバイス側も保留中の変化・位置・軸値を破棄する。

ゲームは `bindings()` と `axes()` で割り当てを列挙できる。設定変更時に `rebind(buttons, axes)` で全体を置き換え、旧状態を破棄して容量を再準備する。変更・フォーカス復帰直後の最初のパッド観測で押下中のボタンは解放まで抑制する。通常更新は準備した配列を再利用し、無効な相対移動で累積値が非有限にならないよう入力時に扱う。

開発時は `sashiko-input/automation` の `VirtualInput` が独立したデバイス状態を所有する。実入力と同じ読み取り関数で固定更新ごとに一度サンプルし、提示の再試行では読み直さない。キーと直接指定したデジタルアクションは独立に保持する。たとえば同じキーが「決定」「ジャンプ」に割り当てられていても、直接指定は一方だけを押せる。

予約先は次回以降の入力 tick。パッドの軸範囲、有限値、アクション、記録済みと予約分を合わせたイベント数を受付時に検査する。同一 tick は受付順。`record` は中立状態から始め、`stop` は消費済みイベントと無操作の時間を含む相対 tick 列を返す。`replay` は形式版、更新周波数、順序、時刻範囲、容量、イベント全体を確認してから予約する。再生中は追加操作を拒否し、完了・リセットで保持を解除する。デバイス列の再現には同じ初期状態、割り当て、感度設定を用いる。ゲームに渡した操作を保存する既存の自動巡回は別経路である。製品には仮想入力の列、直接指定の状態と通信を含めない。

WinForms の `SashikoView` は UI スレッドで子 HWND に接続し、破棄前に描画セッションを閉じる。Web の `attach` は Canvas に入力リスナーを登録し、ホストからのフレーム呼び出しと標準のアニメーションループに対応する。サンプルの Web 表示は WebAssembly 内のゲーム状態から生成する Canvas 2D の俯瞰図である。

<a id="camera-post"></a>

## カメラのポスト処理

ゲームは `sashiko` の `rendering` で [`sashiko::post_process`](../../crates/sashiko-renderer-pbr/src/passes/post.rs) を利用できる。標準のカメラ表示と独自の RenderGraph で同じプログラムと設定を共有する。[残響の谷の実装](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/src/desktop/scene.rs)と[画質の比較方法](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#camera-post)を参照。

1. `PostProcessSettings` と `PostProcessVolume` を Rust で指定するか、`profile-serde` を有効にした Renderer の型へ JSON を読み込む。`PostProcessProfile::new` が有限値、レンズと露出の範囲、領域寸法を検査する。領域は優先度の小さい順、同順位なら入力順に適用する。球と軸平行ボックスの内側は重み 1、外側は表面から `blend` m まで滑らかに 0 に落とす。領域ごとに色調、露出補正、ブルーム強度を上書きできる。
2. 準備時に `PostProcessPrograms::import` へプロファイル、形式、シェーダーの読み込み関数を渡す。`SceneAssets::with_post_programs` と `with_display_programs` を使う。GTAO、SSR、被写界深度、ブラーとフレアには透視投影・1 サンプルの深度を使う。ブラーにはさらに `with_temporal_programs` が必要で、時間的 AA が不要なら `TemporalPrograms::atmosphere_only` を選べる。
   [時間的 AA](open-world-action.md#時間的-aa)のときは描画寸法と復元先が異なる場合がある。`SceneAssets::with_render_scale` で初期の `RenderScale` を指定し、`with_render_scale_options` に追加の候補を渡す。準備後は `Renderer` または `WindowRenderer` の `set_render_scale` で候補を選ぶ。3D の寸法は `render_extent()`、HUD は `Frame::output_extent()` を使う。`set_scene_extent(Some(size), assets)` で正確な寸法を指定した場合は、`None` で解除するまで倍率の切り替えはできない。独自 Graph では `PostProcessExtents` に描画、復元、表示の各寸法を渡す。すべてが同じなら `PostProcessExtents::native` を使える。再投影には `CameraMotion` で直前のカメラ、現在の描画画素でのジッター差、位相と現在のずれを伝える。

3. 描画前に `frame.set_post_process(profile.camera(eye))?` を呼ぶ。`CameraEffects::focus` では被写体までの距離と重みを指定できる。焦点距離は mm、被写体距離は m、錯乱円の半径上限は描画解像度の画素数で、重み 0 なら被写界深度を省く。シャッター角は 360° を 1 フレームとして、物体とカメラに別の強度を指定する。
4. 読み直したプロファイルが `programs.supports(&profile)` を満たす場合は準備済みの範囲で差し替える。新しい種類のパス、補助面やより深いブルーム階層が要るときは準備の境界で作り直す。比較時にパスを省略しても、既に確保した補助面や容量は残る。

明るさは露出調整済みの線形 HDR を使う。`adaptation` は最小 EV、最大 EV、暗くする速さ、明るくする速さの順で、速さは EV/秒。色温度とティントによる RGB 補正、リフト・ガンマ・ゲイン、コントラスト、彩度は表示曲線より前に適用する。`sun_flare`、`grain`、`chromatic_pixels`、`vignette` は独立した任意指定で既定は 0。フレアは太陽方向と画面上の遮蔽を利用する。粒子、メニューや字幕は測光の対象外とし、HUD はシャープニングとレンズ処理の後に描く。

自動露出の初回とカメラカット直後は、測光結果が得られるまでの事前露出を `CameraEffects::with_exposure_estimate(ev)` で指定できる。
値は露出補正を加える前の EV（−24～24）。指定がなければ太陽光から推定する。測光目標や固定露出の値は変えない。
[『雨を曳く鹿』の林内](rainbound-hart.md#林の奥の影と露出)では、直射と天空光を合わせて初期値を決める。

<a id="game-vfx"></a>

## ゲームの視覚効果

省略できる演出は `VfxWorld::play_optional` を選ぶ。再生枠が埋まっていれば `rejected` に加算して `Ok(None)` を返し、その演出を後から再生しない。未知の名前、無効な位置、ハンドル世代の使い切り（`Exhausted`）はエラーとして返す。発生が必要な演出には `play` を使い、`Full` を呼び出し側で扱う。

ゲームは発生条件と所有者 ID を決め、[`sashiko::vfx`](../../crates/sashiko-vfx/src/lib.rs) に固定 tick で指示する。
描画側はその時刻の発生記録を読む。提示の再試行、同じ時刻の複数カメラ、停止中の再描画で二重に発生しない。
GPU の結果をゲームの判定やセーブには使わない。従来の `Effects` は任意の値の寿命を管理する独立した API である。

1. `VfxAsset` を Rust で作り `VfxLibrary::new` に渡すか、[残響の谷の定義](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/vfx.json)と同じ JSON を `from_json` に渡す。1 ライブラリにつき 1 枚の RGBA アトラスを使う。ロード時に `validate_atlas` で素材 ID と寸法を確認する。`rect` は正規化した左上と幅・高さで、`frames` 枚を横に並べる。
2. 共有するライブラリ、`VfxCapacity`、1 秒の tick 数から `VfxWorld` を作る。`play(名前, 所有者, 位置, seed)` は遅延ゼロの発生をその場で処理する。`set_transform` と `set_angle` で位置と角度を渡す。移動を反映した後に `tick` を 1 回呼ぶ。ワールドと UI は別々に進められる。
3. `stop` で新規発生を止め、既存の粒子は寿命まで残す。`cancel_owner` で所有者の演出を即時に消す。画面遷移で全てを消すには `clear` を使う。古いハンドルや別ワールドのハンドルは再利用した枠に作用しない。
4. `VfxPrograms::import` で使用 API の検証済みシェーダー 5 個とワールド、画面レイヤーごとの容量を渡し、`SceneAssets::with_vfx_programs` で予約する。各ワールドを `VfxLayer` に預け、常駐アトラスをフレームの Graph に取り込む。シーンは `Frame::draw_scene_vfx`、画面は `draw_vfx_overlay` で描く。HUD を挟む場合は前後の順にレイヤー容量を指定する。独自 Graph には `VfxPrograms::reserve` と `VfxLayer::draw_world`、`draw_screen` を使う。

`delay`、`interval`、`lifetime` は tick 数、速度と加速度は秒基準。`interval = 0` は単発、正数は繰り返し。各回の `count`、初期位置・速度のばらつき、重力、風、抵抗を設定する。風への追従には正の `drag` が要る。`VfxWorld::set_wind` で発生位置の風速（m/s）を指定すると、その時刻と以後に生まれる粒子に適用される。以前に生まれた粒子は発生時の値を保つ。色・直径・回転角は寿命に沿って始点と終点を線形補間する。色は線形 RGBA、回転はラジアン。ワールドの発光はシーンの露出を受ける。

`local` で発生済みの粒子を発生源の移動に追従させる。リボンはワールド座標の過去の位置を結び、同じ位置の連続標本は省く。各線分と各デカールは粒子枠を 1 つずつ使う。容量の既定値は再生 128 件、発生記録 128 件、粒子 4,096 個。再生枠不足なら `PlayError::Full`、発生記録・粒子枠不足なら新しい発生分を制限する。`stats()` の `rejected` と `dropped` で区別できる。`recorded_draws()` は GPU で可視数がゼロになる間接コマンドも数える。

この演出の投影は照明後に色を重ねる。濡れた足跡の反射や路面の凹凸を照明に反映する場合は、
受け面のグラフに [PBR マテリアルデカール](materials.md#material-decals)を指定する。こちらは粒子枠を使わない。

[描画と同期の設計](vulkan.md#game-vfx)・[実装例と調整](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#game-vfx)・[計測結果](../verification/renderer.md#game-vfx)

<a id="game-audio"></a>

## ゲームのオーディオ

ゲームは `sashiko::audio`、描画のないツールやホストは `sashiko_audio` から同じ実装を呼べる。
以下が汎用の再生・制作で扱う機能と分担である。[試聴と配布](../development/production-tools.md#game-audio)・[検証範囲](../verification/gameplay.md#game-audio)

| 段階 | ゲームと制作で使う機能 |
|---|---|
| 1 発音と寿命 | 予約再生、停止、一時停止、再開、シーク、フェード、パン、音量、同時数・連打制限、優先順位と警告音の予約枠、仮想音源、開始・終了通知、所有者単位の停止 |
| 2 素材と時間 | WAV、Ogg Vorbis、Opus、MP3 の取り込み、共通 FLAC とシーク索引、直接 WAV、事前展開、圧縮常駐、ストリーム、区間ループ、速度と音程の独立制御 |
| 3 ゲーム連携 | 固定 tick、移動マーカー、接触点と材質、2D・3D の音源とリスナー、距離と指向性、ドップラー、言語別テイク、字幕・警告の位置、乱数種と連続重複回避 |
| 4 ミックス | 階層バス、センド、ソロ・ミュート、スナップショットと保存設定、ピーク計、低域・高域通過、EQ、コンプレッサー、ダッキング、ディレイ、残響、リミッター |
| 5 制作と運用 | 検索、波形と区間編集、試聴、音源差し替え、ミキサー、プロファイラー、オフライン WAV、アセット配布、CLI と Inspector |
| 6 出力と演出 | 出力先の選択と復帰、Web の共有メモリ出力、HRTF、障害物による遮蔽、残響ゾーン、拍・小節とマーカー、レイヤー間のクロスフェード |

### コードの分担

`crates/sashiko-audio/src/lib.rs` は公開型を再エクスポートする。再生処理の入口は `control.rs` と `render.rs` に分かれる。

| 変更の対象 | 実装箇所 |
|---|---|
| 容量、ID、再生パラメーター | `config.rs`。制御側と音声側をつなぐ指示と通知は `command.rs`、共有する計測値は `status.rs` |
| 素材の登録と読み出し | `asset.rs` で索引と読み込み方式を扱い、`asset/` 内で FLAC の復号とストリームの先読みを分離。[clip.rs](../../crates/sashiko-audio/src/clip.rs) が再生用の PCM とストリームを保持する |
| 波形編集とレポート | [Audio Studio](../../tools/sashiko-audio-studio/src/wave.rs) が WAV を読み、作業用のコピーを編集する。[Inspector](../../tools/crates/sashiko-inspector-core/src/audio.rs) が制御側の計測値を集計する |
| クリップの公開と回収 | `control/publication.rs` で公開名、世代の交代、回収待ちを管理 |
| 発音の選択と合成 | `render/priority.rs` で実発音と HRTF の枠を配分し、`render/voice.rs` で個々の再生位置と信号を更新。速度と音程の処理は `stretch.rs` |
| ミックス | `mix.rs` に設定とスナップショット、`mix/` に経路の構築と処理、エフェクト、フェード |
| 空間と音楽 | `spatial.rs` と `spatial/` に定位、HRTF、残響ゾーン。`scene.rs` にゲームの時刻と発音条件、`music.rs` に拍と小節の計算 |

### 制御と再生の境界

`AudioController::new` は制御側と `AudioRenderer` を組で返す。初期化時に発音、コマンド、返却用の固定容量を確保する。
既定は論理 512、実発音 64、うち警告優先 2、HRTF 上限 16、登録 1,024、コマンド 2,048、クリップのデータ予算 128 MiB。
最後の値は PCM 容量、圧縮常駐データ、ストリーム窓とデコード作業領域などの見積もりで、プロセス総量やスレッドスタックは含まない。
各ストリーム登録は一つの読取位置を持つ。同じ長尺素材を別時刻から重ねる場合は別々にロードする。重複再生は `StreamBusy` を返す。

常駐 FLAC は索引と各パケットを検査して復号し、全パケットの成功後に PCM の余剰容量を縮めてから登録する。索引が申告した全長だけを根拠に先に全量を確保しない。[「残響の谷」の音楽](open-world-action.md#valley-audio)は同期を保つ複数のステムを常駐させ、アプリ側で登録予算を 192 MiB に設定する。素材の更新はゲームの再準備時に反映する。通常の発音では登録済みのクリップ ID を使う。

制御側は準備時に `register` し、固定更新で `play` などを送る。ID はエンジン・枠・世代に属する。
再生開始時に設定を検査し、変更時は入力された値と対象の ID を検査する。
`voices()` はキューに入った指示を含む設定を返す。`QueueFull` で拒否された変更は設定に反映しない。
音声側はブロックの処理前に指示を取り出し、制御側と同じ更新処理で設定を反映する。
実発音枠を超えた音源も時間を進める。論理枠、コマンド、予算の不足は呼び出し元に返す。
ゲームの一時停止中も UI バスとデバイス時計は進む。区画破棄・個体消滅時は `stop_owner`、全体の停止には出力の `close` を使う。
制御側で毎更新 `poll_start` と `poll` を空になるまで読み出す。開始通知の取りこぼしは `missed_starts` に残る。
終了通知は論理枠ごとに 1 件分を保証し、制御側が回収するまで枠を再利用しない。
音声側はクリップの参照を終了通知と一緒に返す。

名前で差し替えるクリップは `AudioController::publish` で登録し、同じ制御側の `published_clip` で解決する。
公開中の名前に対して同じ素材世代・ダイジェストなら登録を再利用し、旧世代や同一世代の別内容は拒否する。
新版の登録枠や予算が足りなければ旧版を維持する。`unpublish` は名前を外し、差し替えと同じく旧版を回収待ちにする。
制御側で `poll` を読み切ってから `collect_retired` を呼ぶ。指示・発音・終了通知が参照する版は次回に持ち越し、
それ以外の失敗は対象を保持して呼び出し側へ返す。手動の `unload` は成功時にだけ該当 ID を公開先・回収待ちから外す。

ミキサーは 48 kHz、ステレオ f32、最大 128 フレームのブロックで動く。再生と停止の予約、フェードはこの時計を使う。
カーソル、ループ、切り出しは元音源のフレーム単位で終端を含まない。区間ループは先頭から導入部を一度再生してから区間を繰り返す。
可変速度は 0.5～2 倍、音程は ±12 半音。左右共通の波形照合と重ね合わせを行い、窓付き sinc で補間する。短い過渡音や端部には変化が生じうる。
ゲーム側は `TickClock::commit` で確定した更新を一度だけ発音へ渡す。提示の再試行では再送しない。
`MusicTransport` は原点と BPM の千分の一単位から拍、小節、指定拍からのオフセットを整数で計算する。
先読みして `Play::at` と `crossfade` を予約する。到着時点で過去の指定なら次の処理境界から始める。

### 空間音響とミックス

`Space::Flat` は左右を保ち、`Plane` は XY 上、`World` は 3D で定位する。空間音源はモノラルにまとめる。
座標と速度は m、m/s。物理同期後に `occlusion` がリスナーから音源までの固定物体を調べる。遮蔽量は減衰と低域通過を制御する。
ヘッドホン向けの音源は `binaural` を指定する。MIT KEMAR の測定値を左右対称の格子で補間し、各耳に 140 タップの FIR を適用する。枠外はパンに戻る。
残響はセンド先に `Reverb(1.0)` を置き、`ReverbZone` が境界からの距離で戻り量を変える。

既定のバスは Master、Music、Effects、Gameplay、Warning、Voice、UI、Ambience の順で、Gameplay と Warning は Effects の子。
構築時に 8～32 バスの親・センド先、循環、各バス最大 8 個のエフェクトとパラメーターを検査し、信号の流れる順に確定する。
スナップショットで音量とソロ・ミュートを移行し、プレイヤー設定は `AudioSettings` と `SaveSlot` で保存する。
音声コールバックではファイルを開かず、トポロジーも作り直さない。プロファイルの JSON は `metrics` を有効にした制御側で要求時に組み立てる。

### 素材と配信

制作時に形式、チャンネル数、区間を検査し、FLAC を先に、索引 JSON を最後に公開する。
公開フィールドを持つ `Asset` は呼び出し間に書き換えられるため、`load`・`load_with`・`decode`・`streaming` の各入口で
版、ハッシュ名、チャンネル、フレーム数、区間とパケット境界を検査する。`load_with` は確認したファイル名だけを開く処理へ渡す。
索引を一度走査してファイル末尾と最大パケット長を求め、前者は実ファイル長の照合に、後者はストリームの予算と読み込み領域に使う。
以後は不変の借用または所有権の移動で索引を引き継ぐ。入力バイトの長さ、SHA-256、復号結果の長さ・チャンネル・振幅はパケットごとに確認し、
常駐化の最後に全 PCM を再走査しない。単独の `packet` と `AudioClip::pcm` はそれぞれ渡された形式・データを検査する。
ストリームはループ先 2 ページを固定し、残り 10 ページの窓で先読みする。読み取り中に置き換わったページは世代タグで検出する。
不足時は該当音源を無音にしてそのカーソルを待機させ、`underruns` を加算する。ネイティブの読み込み失敗は `StreamError` で回収する。
ネイティブでは圧縮常駐・ストリーム登録ごとに読み込みスレッドを設ける。Web は Worker が `StreamPump` に HTTP Range 応答を渡す。
AudioWorklet は共有リングから PCM を取り出し、消費を Worker に通知する。Web では AudioContext と先行 PCM の遅延も考慮する。

公開・回収と読み込みの変更は、既定機能と `output,metrics` の双方で通常・最適化ビルドの CPU 試験を行った。
常駐・圧縮常駐・ストリームの再生と破損データの拒否、Studio のオフライン書き出し、
「残響の谷」の常駐音源を使う 1,200 tick の再生区間でのヒープ確保・再確保・解放ゼロを確認した。
この変更では出力デバイスの連続再生とブラウザーでの実再生は再測定していない。[検証記録](../verification/current.md)

### 提示フレームの計測

Windows の固定長計測では表示予定数を `WindowTimings` に渡す。`poll` は回収した Graph のうち最新の GPU 計測を返す。描画と提示が返した GPU 時間を退役時に回収し、最後に両方の完了を待って提示数と照合する。描画準備や終了時の明示的な観測には renderer_memory と working_set を使う。GPU の資源量、論理容量、プロセスの現在・ピークのワーキングセットを区別して保存する。敵や弾などの負荷の意味とリプレイ区間はゲーム側が定義する。[計測API](../../crates/sashiko/src/profiling.rs)
