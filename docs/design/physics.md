# Sashiko 独自の 3D 物理エンジン

[`sashiko-physics`](../../crates/sashiko-physics/src/lib.rs) はゲームの移動、衝突問い合わせ、相互作用する箱を CPU で解く。大量のレイと独立して動く箱には、CPU と GPU を切り替えられる `PhysicsBatch` を使う。描画デバイスのない環境でもゲームを再生できる。Rapier は[比較ツール](../../tools/worker-budget/Cargo.toml)だけに残している。

| やりたいこと | 使う API | 確認する条件 |
|---|---|---|
| 地形上を歩く、カメラのめり込みを防ぐ | `CapsuleMotor::resolve`、`sweep_ball` | ゲームが変位を一度だけ適用する。[屋外の往復](../verification/current.md#open-world)で接地と費用を確認する。 |
| 箱を積む、押す、動く床に載せる | `PhysicsWorld::step` | [固定 tick](#world) で接触とジョイントを同じ順序で解く。 |
| レイをまとめて投げる、破片を動かす | `PhysicsBatch::rays`、`advance` | [実行先](#execution)と[決定性](#determinism)の組み合わせを選ぶ。 |
| リプレイの途中から再開する | `snapshot`、`write_snapshot`、`restore_bytes` | [ゲームと物理の同じ tick を保存する](#snapshot)。 |
| 定常時に確保・再確保・解放を避ける | `PhysicsCapacity`、`reserve` | [容量の単位と再試行](#memory)を決め、[実測](../verification/current.md#physics)を確認する。 |

<a id="world"></a>

## ゲームと物理の境界

[外部ゲームの設定](game-engine.md#外部ゲームで物理を有効にする)で `physics` を有効にする。座標は Y 上向き、距離は m、時間は秒、回転角は rad。姿勢と変位は [Sashiko の数学型](implementation-policy.md#math-library-policy)を使う。以下は床と落下する箱だけの最小構成である。

```rust
use sashiko::math::{Pose3, Vec3};
use sashiko::physics::{BodyKind, PhysicsCapacity, PhysicsConfig, PhysicsError, PhysicsWorld};

fn scene() -> Result<PhysicsWorld, PhysicsError> {
    let mut w = PhysicsWorld::prepare(PhysicsConfig {
        capacity: PhysicsCapacity { bodies: 2, pairs: 1, contacts: 1, joints: 0 },
        ..Default::default()
    })?;
    w.add_box(Pose3::from_translation(-Vec3::Y), Vec3::new(8., 1., 8.), BodyKind::Fixed)?;
    w.add_box(Pose3::from_translation(Vec3::Y * 3.), Vec3::ONE * 0.5,
              BodyKind::Dynamic { lock_rotation: false })?;
    w.synchronize();
    Ok(w)
}
```

1. **入力を確定する。** 既定は重力 `(0, −9.81, 0)`、刻み 1/60 秒、同一環境での決定性。ゲームが tick、安定した個体 ID、個体内の命令順で生成・撤去、配置変更、速度や力積を適用する。API は呼び出し順に反映する。編集後の `synchronize` は時間を進めずに索引を更新する。未同期の問い合わせも最新の形状を使うが、上位の候補を総当たりで探す。
2. **剛体を進める。** `set_pose` と `set_translation` は即時の配置変更で、予約した床の移動を取り消す。`move_platform` は固定した箱やメッシュの次の位置を指定する。`step` の成功までは前の位置が見え、計算時には床の速度を摩擦と反発に使う。動的な箱には `set_velocity`、重心への `impulse`、作用点を指定する `impulse_at` が使える。
3. **結果を消費する。** `pose`、`velocity`、`angular_velocity`、`sleeping` と `events` は確定した結果を返す。接触の開始と終了は剛体の組ごとにまとめる。各サブステップで終了を先に、次に開始を安定キー順に並べる。同じ tick 内の反発で始まり、すぐ終わった接触も残す。描画の補間や提示の再試行で入力やイベントを重複させない。

広域では区画の整数座標と局所位置を分ける。`shift_origin` は全姿勢と床の移動先から指定量を引き、原点に `f64` で加算する。移動する tick と量を再生入力に含め、キャラクターなどワールド外の位置もゲームが合わせる。[`HeightGrid`](../../crates/sashiko-physics/src/backend/terrain.rs) は描画と同じ境界サンプルと対角線を使う。衝突と経路を同じ tick に公開し、所定の区画が間に合わなければゲームが手前の足場と入力を保持する。旧世代の読み込み結果は公開しない。

## 衝突判定と剛体の解法

- **空間検索**　静的メッシュは三角形の境界ボリューム階層（BVH）を読み込み側で構築し、ワールドは形状ごとの上位 BVH を持つ。通常の移動後は境界を更新し、編集時と 64 tick ごとに再構築する。剛体の候補には各サブステップの移動を含めた別の木を使う。
- **問い合わせ**　`ray`、`rays`、`sweep_ball`、`sweep_box`、`overlaps_box` は `Bodies` で固定・動的・両方を選べる。箱の問い合わせ側は軸に平行で、対象は回転する箱と両面の三角形。命中点と法線はワールド座標、`fraction` は変位に対する割合。箱の内側からのレイは距離と法線が 0。`box_path_may_hit` は候補の有無だけを返す。
- **[カプセル移動](open-world-action.md#移動経路足の接地)**　足元の位置と、重力・ルート移動・床の変位を合わせた要求を渡す。直立カプセルの初期の重なりを最大 4 回解消し、最大 8 回の掃引で残りを面に沿わせる。段差では頭上と着地点の支持幅を調べる。移動後に支持面を取り直し、上昇中、急斜面、崖を離れた後は接地を維持しない。ゲームは返された実移動量を一度適用し、支持面、天井との接触、滑りを消費する。カプセル自体は剛体に力積を返さない。
- **[剛体](../../crates/sashiko-physics/src/backend/solver.rs)**　箱は半寸法を指定し、動的な箱は密度 1 で質量と慣性を求める。1 tick を 2 分割し、分離軸で並進中の衝突区間を調べる。接触面を切り取り、最大 4 点の接触を保持する。前回の力積を初期値に、法線方向の補正、摩擦、反発と重心間の距離ジョイントを 16 回反復する。摩擦係数は幾何平均、反発係数は大きい方を使う。高速の並進では到達前の制動と衝突前の速度を使った反発を分ける。接触やジョイントでつながった動的な箱をまとめて休止・復帰させる。

連続衝突判定はサブステップ内で向きを固定した相対並進に適用する。回転だけで横切る薄い形状、任意の凸形状の動的剛体、変形体は対象外。球とカプセルは掃引・移動用である。

<a id="execution"></a>

## CPU・GPU の選択と切り替え

`PhysicsWorld` は常に CPU 上にある。[`PhysicsBatch::prepare`](../../crates/sashiko-physics/src/backend/batch.rs) に `BatchConfig { backend, determinism, capacity }` を渡す。既定は `Cpu`、`Local`、4,096 件。GPU は `vulkan` または Windows の `d3d12` feature が必要。API は `GpuApi::Vulkan`、`GpuApi::D3D12` のいずれかを指定する。

| `Backend` | `rays` での一括レイ | `advance` での独立した箱 |
|---|---|---|
| `Cpu` | CPU の空間索引 | CPU で逐次または並列更新 |
| `Gpu(api)` | GPU で各レイと全形状を照合 | GPU で並列更新 |
| `Hybrid(api)` | CPU の空間索引 | GPU で並列更新。演出からゲームへの力積やイベントは発生しない。 |
| `Auto` | 準備時に Vulkan の併用、D3D12 の併用、CPU の順で選択 | 左と同じ方針で選んだ実行先を維持 |

`config()` で実行先を確認する。`Auto` が候補を見送った場合は `fallback_reason()` に理由が残る。速度の予測は行わない。明示した実行先が使えなければ準備は失敗する。CPU の並列化には `set_workers(Some(team))` で[ホストの共通ジョブ](game-engine.md#共通-cpu-ジョブ)を渡す。剛体の接触計算とレイはワールドのチーム、独立した箱はバッチのチームを使う。`None` は呼び出し元だけで処理する。

**結果の所有権。** `rays` と `advance` は出力を借用する `PendingBatch` を返す。CPU は呼び出し中に完了する。GPU は入力の転送、Compute、読み戻しまでを [RenderGraph](rendergraph.md) に宣言し、`finish(timeout)` が `Ok(true)` を返したときだけ出力を公開する。`Duration::ZERO` で待たずに確認できる。`Ok(false)` なら同じ要求を保持して再確認する。`Hybrid` では独立した箱を投入した後、完了までの間に `world.rays` でゲームの問い合わせを進められる。

**切り替え。** 完了後に結果を受け取り、借用を終えてから `reconfigure(backend, capacity)` を呼ぶ。独立した箱の位置、速度、境界、係数、衝突面は呼び出し側の配列にそろう。移行先の準備が失敗すれば旧設定と配列を保持する。実行中の GPU 要求を破棄すると公開は取り消される。`discard_pending(timeout)` で処理の完了と領域の返却を確認するまで、再投入と切り替えは `Busy` になる。

[GPU 実装](../../crates/sashiko-physics/src/backend/batch/gpu.rs)はバッチ専用の画面外 Runtime と 1 件の処理枠を使う。各 64 要素を 1 グループとして端数を埋め、実際の件数分だけ返す。GPU レイは箱 1 個または三角形 1 枚を 1 要素として最大 4,096 要素。各投入で形状を安定キー順に転送する。独立した箱は 1 個 64 バイト、一括レイは 1 本 32 バイト、結果は各 32 バイト。GPU 常駐の描画連携は行わず、[計測時間](../verification/current.md#physics)には読み戻しと待機を含める。

<a id="determinism"></a>

## 決定性の保証範囲

同じ物理規則の版、固定刻み、重力、初期状態、衝突資産、入力のビット列と適用順、区画の公開履歴を前提にする。描画の補間や処理時間は対象外。要求と演算が両立しなければ、ワールド準備時に `UnsupportedExecution`、バッチ準備時または該当する操作で `UnsupportedDeterminism` を返す。

| `Determinism` | 比較する範囲 | 制約 |
|---|---|---|
| `None` | ビット一致を要求しない | 浮動小数点レイを含む切り替えが可能。 |
| `Local` | 同一マシン、ビルド、実行先での再現。CPU ジョブの並列度は変更可能。 | レイを実行したバッチでは、その計算を別の GPU や CPU へ移す変更を拒否する。 |
| `CrossPlatform` | 対応する CPU 間での再現。実装の対象は x86-64、AArch64、wasm32。 | [試験を通過した環境](../verification/current.md#physics)に限定する。ワールドかバッチの一方でもこの指定なら GPU の浮動小数点レイは使えない。CPU または併用を選ぶ。 |
| `CrossBackend` | CPU と対応 GPU 間で独立した箱の整数状態が一致 | `IndependentBox` の更新に限定し、ワールドとレイには使えない。 |

CPU では候補を剛体の安定キーと三角形番号で並べる。同距離の命中にもこの順序を使う。接触面の計算は別の出力枠へ並列に書き、制約の解決順と反復回数を固定する。回転の積分では四元数の成分を固定した順に正規化する。入力を作る側も同じビット列を渡す。異なる三角関数で生成した姿勢、演算の再結合を許すビルド、浮動小数点の丸めや非正規化数の扱いを変えた環境には一致を拡張しない。

[独立した箱](../../crates/sashiko-physics/src/backend/independent.rs)は各自の軸平行な囲いの中で並進する。位置と速度は 1/65,536 m 単位、係数は 1/256 単位で、入力の端数は近い整数へ、丁度半分なら 0 から離れる側へ丸める。箱の半寸法を差し引いた中心の範囲は ±8,192 m。初速度は各軸 ±64 m/tick、Y 方向の加速度は ±64 m/tick² まで。重力の適用後に速度を制限する。境界に到達した軸で反射し、床では接線速度を減らす。係数との積は最大 2³⁰、整数除算は 0 方向へ切り捨てる。`fixed_motion` と `impact_faces` で整数の位置・速度と 6 面の衝突を取得する。箱同士は干渉しない。

<a id="snapshot"></a>

### スナップショットとロールバック

- **通常の履歴**　`snapshot()` で必要な tick 数だけ保存枠を準備する。静的メッシュとそのスロットが同じ間は `WorldSnapshot::capture` で再利用し、`restore` で戻す。準備済みメッシュの参照は履歴が保持する。資産を交換するときは履歴の保持期間を決め、新しい組み合わせの枠を準備する。
- **別プロセスでの再開**　`snapshot_size()` で現在の必要量を調べ、`write_snapshot` で呼び出し側のバイト列へ書く。容量不足時は出力を変更しない。読み込み時に `restore_bytes(bytes, assets)` へ対応する `PreparedStaticMesh` を渡す。内部で候補を準備し、形式、規則、決定性、刻み、重力、資産、容量、参照と値を確認する。失敗時には既存の状態とハンドルを維持する。
- **ハンドル**　復元が成功すると以前の `BodyId`、`ColliderId`、`JointId` は失効する。保持したキーから `body_id` と `joint_id`、保存した通し番号から `body_by_serial` と `joint_by_serial` を使って対応付け直す。キーの意味は同じワールドの履歴内に限る。巻き戻しで棄却した未来のキーは破棄する。

[保存形式](../../crates/sashiko-physics/src/backend/archive.rs)は `SKPH` 版 1、物理規則は `sashiko-physics/1`。リトルエンディアンで整数幅を固定し、浮動小数点はビット列を保存する。[`state_hash`](../../crates/sashiko-physics/src/backend/digest.rs) と共通の順序で tick、原点、通し番号、全スロットと空き順、形状・姿勢・速度・床の移動先・材質・休止状態、接触点と力積・反発予定、距離ジョイント、接触中の組と直近のイベントを符号化する。メッシュは三角形列の内容ハッシュで参照し、空間索引は再構築する。ハンドルの発行元、ワーカーと予約容量は比較から除く。FNV-1a 64 ビットのチェックサムは破損検出に使う。認証機能は持たない。

ゲーム側の入力キュー、乱数、区画、操作キャラクターの状態、演出配列、消費済みイベントの位置はゲームが同じ tick で保存する。再生で確定済みの通知を二重に届けない。差を探すときは、最初に `state_hash` または問い合わせの結果が異なる tick まで戻って保存内容を比較する。

<a id="memory"></a>

## 定常時のメモリと容量不足

[通常フレームのメモリ規約](implementation-policy.md#steady-state-memory)に従い、入力を受けてから結果を消費・返却するまで、準備済み容量内での汎用 CPU ヒープの通常確保・ゼロ初期化確保・再確保・解放をそれぞれ 0 回にする。ワーカー、履歴の再利用、接触の増減やスロットの管理も含む。

| 容量 | 単位と不足時の扱い |
|---|---|
| `bodies`（既定 1,024） | 固定・動的を合わせたスロット数。メッシュは 1 枠。問い合わせ専用の場面には `PhysicsCapacity::queries(n)` を使える。 |
| `pairs`（2,048） | 1 サブステップの候補数。箱同士は 1 組、箱対地形は候補三角形ごとに 1 組。接触に至らない候補も数える。 |
| `contacts`（1,024） | 同時に保持する接触面の数。各面は最大 4 点。開始・終了のイベント枠は 2 サブステップ分、上限の 4 倍を予約する。 |
| `joints`（64） | 同時に保持する距離ジョイントの本数。剛体を撤去するとそれに接続されたジョイントも外れる。 |
| 結果と履歴 | レイとバイト列は呼び出し側の領域を使う。`Limit::Results` の場合は出力を広げて再試行する。 |
| バッチ | 1 回の入力件数を指定する。GPU は最大 65,535 グループかつ実機の上限内。`Limit::Batch` と形状側の `Limit::Primitives`、実行中の `Busy` を区別する。 |

`step` は事前に用意した次の状態で計算する。容量不足や数値エラーでは tick、イベント、直前に受け付けた力積や床の移動先を維持する。`PhysicsError::Capacity(limit)` なら、変更境界で不足した容量を `reserve` で増やし、**失敗した操作だけ**を再試行する。力積は再投入しない。接触の切り捨て、暗黙の拡張、空き待ちは行わない。

初期化、メッシュの構築と最後の参照の解放、履歴枠の作成、外部バイト列の読み込み、ジョブチームの交換、実行先と容量の変更は準備・変更境界に置く。通常 tick でメッシュを出し入れする場合は `PreparedStaticMesh` を保持して `install` する。`add_static_mesh` はその場で索引を構築する。

形状と資産は作成・更新時に確認する。[検証方針](../guides/validation-policy.md)に従い、製品でも世代、容量、同期、完了と失敗処理を維持する。GPU は[既存の Vulkan 方針](vulkan.md)と[実装指針](../guides/vulkan-best-practices.md)に沿って領域を事前準備し、転送、演算、読み戻しと CPU 利用の完了後に再利用する。開発検証とメモリ計測は独立に有効化する。追加の方針例外はない。

<a id="acceptance"></a>

## 受け入れと再現手順

[現在の検証結果と限界](../verification/current.md#physics)に従って、物理単体、[屋外の往復](open-world-action.md#小規模な往復例の試し方)、ゲーム全体を分けて測る。旧実装との比較では接地や進行を確認し、位置と法線の差を残す。独自実装の決定性試験では許容差を使わない。

```sh
cargo test --locked -p sashiko-physics --no-default-features
cargo test --locked --release -p sashiko-physics --test steady_state -- --nocapture
cargo build --locked --release -p sashiko-physics --example physics_replay
cargo build --locked --release -p sashiko-physics --example physics_replay --target wasm32-unknown-unknown
node crates/sashiko-physics/examples/check_replay.mjs target/release/examples/physics_replay.exe target/wasm32-unknown-unknown/release/examples/physics_replay.wasm
```

最後のコマンドは Windows の例。ほかの OS では実行ファイルの `.exe` を外し、`CARGO_TARGET_DIR` を変更した場合は両方のパスを合わせる。対象の Rust ターゲットと Node.js が必要。[共通の入力](../../crates/sashiko-physics/fixtures/replay.rs)で各 tick を比較し、Wasm が出力した途中保存からネイティブで後半を再生する。期待値を変えるときは最初の差を調べ、互換性が変わる場合に規則の版を更新する。

[実機試験](../../crates/sashiko-physics/tests/compute.rs)は通常の CPU 試験から分離している。次は両 API を搭載した Windows の PowerShell での例。必要なドライバーと検証機能は[開発手順](../guides/development.md)に従う。単一 API の環境では対象 feature だけを選ぶ。

```powershell
$env:VK_LAYER_VALIDATE_SYNC = "1"
cargo test --locked --release -p sashiko-physics --features vulkan,d3d12,development-validation,memory-profiling --test compute -- --ignored --test-threads=1 --nocapture
cargo test --locked --release -p sashiko-physics --features vulkan,d3d12,memory-profiling --test compute -- --ignored --test-threads=1 --nocapture
```

[組み込みシェーダー](../../crates/sashiko-physics/shaders)の更新には固定 SDK で `python -B tools/shaders/build_physics.py --write` を使う。コードとアクセス境界をレビューし、引数なしで再生成したバイト列、SPIR-V の検証、両 API の入出力とレコード幅を照合する。`--check-package` は SDK なしでソースとバイナリの記録済みハッシュを確認する。
