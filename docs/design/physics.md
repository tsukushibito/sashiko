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
3. **結果を消費する。** `pose`、`velocity`、`angular_velocity`、`sleeping` と `events` は確定した結果を返す。接触の開始と終了は剛体の組ごとにまとめる。接触を更新するたびに終了を先に、次に開始を安定キー順に並べる。通常は各サブステップで更新し、同じ tick 内の反発で始まり、すぐ終わった接触も残す。[多数の箱が多軸回転する場合](#temporal)は 1 tick に 1 回更新する。描画の補間や提示の再試行で入力やイベントを重複させない。

広域では区画の整数座標と局所位置を分ける。`shift_origin` は全姿勢と床の移動先から指定量を引き、原点に `f64` で加算する。移動する tick と量を再生入力に含め、キャラクターなどワールド外の位置もゲームが合わせる。[`HeightGrid`](../../crates/sashiko-physics/src/backend/terrain.rs) は描画と同じ境界サンプルと対角線を使う。衝突と経路を同じ tick に公開し、所定の区画が間に合わなければゲームが手前の足場と入力を保持する。旧世代の読み込み結果は公開しない。

## 衝突判定と剛体の解法

- **空間検索**　静的メッシュは三角形の境界ボリューム階層（BVH）を読み込み側で構築し、ワールドは形状ごとの上位 BVH を持つ。移動後は変化した葉とその祖先の境界を更新し、編集後の同期時と計算する tick が 64 の倍数のときに再構築する。問い合わせ用の木と剛体の候補を求める木を分け、失敗した tick の移動は公開しない。
- **問い合わせ**　`ray`、`rays`、`sweep_ball`、`sweep_box`、`overlaps_box` は `Bodies` で固定・動的・両方を選べる。箱の問い合わせ側は軸に平行で、対象は回転する箱と両面の三角形。命中点と法線はワールド座標、`fraction` は変位に対する割合。箱の内側からのレイは距離と法線が 0。`box_path_may_hit` は候補の有無だけを返す。
- **[カプセル移動](open-world-action.md#移動経路足の接地)**　足元の位置と、重力・ルート移動・床の変位を合わせた要求を渡す。直立カプセルの初期の重なりを最大 4 回解消し、最大 8 回の掃引で残りを面に沿わせる。段差では頭上と着地点の支持幅を調べる。移動後に支持面を取り直し、上昇中、急斜面、崖を離れた後は接地を維持しない。ゲームは返された実移動量を一度適用し、支持面、天井との接触、滑りを消費する。カプセル自体は剛体に力積を返さない。
- **[剛体](../../crates/sashiko-physics/src/backend/solver.rs)**　箱は半寸法を指定し、動的な箱は密度 1 で質量と慣性を求める。どちらの解法も 1 tick を 2 分割し、分離軸で並進中の衝突区間を調べる。接触面を切り取り、最大 4 点の接触を保持する。回転を固定した箱同士では一番厳しい並進制約を使う。通常の解法では前回の力積を初期値に、法線方向の補正、摩擦、反発と重心間の距離ジョイントを最大 16 回反復する。摩擦係数は幾何平均、反発係数は大きい方を使う。高速の並進では到達前の制動と衝突前の速度を使った反発を分ける。接触やジョイントでつながった動的な箱をまとめて休止・復帰させる。

連続衝突判定は接触を調べる区間内で向きを固定した相対並進に適用する。

固定面で回転中の角が沈み込むのを抑えるため、区間の初めの角速度から、箱の半対角長と回転角（上限 0.4 rad）の積で角の移動距離を見積もる。通常の接触面の深さ 1 cm を超えるときは面の候補を広げる。並進だけの掃引が外れたときは、接触点での角速度を含む相対速度から隙間が接触幅まで閉じると予測した場合に限り、先に制約を置く。この予測は近似であり、回転だけで横切る薄い形状、任意の凸形状の動的剛体、変形体は対象外。球とカプセルは掃引・移動用である。

<a id="solver"></a>

### 剛体の数と接触の変化に応じた処理

[移動を含む境界](../../crates/sashiko-physics/src/backend/solver/broad.rs)に余裕を持たせ、移動方向にも広げて剛体の組を保存する。今回の移動がその中に収まる間は安定キー順の組を再利用できる。余裕の幅は候補探索だけに影響する。衝突にはその区間の移動範囲と接触幅 1 mm を使い、メッシュは該当する三角形まで絞る。境界の外へ出た剛体が全スロットの 1/16 以下なら、その剛体を含む組を木から取り直し、境界内に残った組と安定キー順に併合する。取り直した組が残りの 1/12 以下なら二分探索で挿入位置を求め、変更のない連続区間をまとめて移動する。多い場合は両方を順にたどる。仮の候補が予約枠に収まらなければ木を直接たどり、必要な組だけを数える。すでに接触している箱同士では、開始時の分離軸だけで接触面が決まる。離れている軸が見つかった場合は、全軸で並進中の重なり区間を求める。

[分離軸の判定](../../crates/sashiko-physics/src/backend/sat.rs)では、回転した箱の面の法線や辺同士の外積を 3 軸ずつ SIMD で処理する。各軸の射影はスカラー計算と同じ順で求める。並進中に接触する場合は軸の正負と判定順を保って重なる時刻の範囲を絞り、同じ時刻の候補から選ぶ面や辺が変わらないようにする。

- **[単独で解ける箱](../../crates/sashiko-physics/src/backend/solver/single.rs)**　ジョイントがなく、候補が固定または移動床の 1 面だけなら接触の生成と同じジョブで解く。回転固定なら法線力積とクーロン摩擦を直接求める。回転可能な箱にも、角速度が 0 で接触面が平ら、各点の要求速度が等しく、重心を通る合力の作用点を実際の支持面の中に置けるときに限り、この解を使う。各点への配分を非負の重心座標で求める。転倒し得る場合は角運動を含む反復解に戻る。
- **[連結した箱](../../crates/sashiko-physics/src/backend/solver/groups.rs)**　接触またはジョイントで動的な箱がつながる範囲を 1 島とする。床の共有だけでは島をつなげない。島ごとに剛体と制約を別の領域へ集め、島内の順序を保って解く。別々の島を並列実行できる。一つの大きな島でも接触生成を並列化できる。通常の解法では、島内の制約を順番に解く。
- **隣同士が触れる回転固定箱**　ジョイントのない島で、各箱が一つの固定面または移動床で支えられている場合、まず各支持面だけで得られる速度を別領域に置く。ほかのすべての接触で必要な相対法線速度を満たせば、箱同士の力積を 0 とする解が成立する。満たせない接触があれば、試した値を捨て、履歴から島全体の反復を始める。
- **[対称な接触](../../crates/sashiko-physics/src/backend/solver/groups/support.rs)**　回転がなく、運動と全接触の法線が同じ座標軸に沿い、各合力を重心の線上で支持できる場合は 1 軸の反復で解く。鏡映対称な接触点の組があり、接触に必要な速度、両端の運動と慣性が対称面を保てる場合は、組ごとに[平面内の法線と摩擦](../../crates/sashiko-physics/src/backend/solver/planar.rs)を解く。合計した力積を対の両点へ等分する。対称性が失われると、三次元の解に戻る。
- **島を並べた SIMD 計算**　処理順で連続する 4 島の剛体数・制約の接続順・接触点数がそろい、各島に回転があるとき、1 レーンに 1 島を割り当てる。[共通の平面](../../crates/sashiko-physics/src/backend/solver/planar/lanes.rs)か、[多軸回転と等方慣性](../../crates/sashiko-physics/src/backend/solver/groups/spatial.rs)の条件を満たす場合に限る。各島は剛体と接触面がそれぞれ 12 以下、接触面 2 以上、ジョイントなし。スタック上の固定長配列を使う。力積の計算順を単独実行とそろえ、収束したレーンは速度と力積をそのまま保つ。条件に合わない島は単独で解く。
- **[反復の終了](../../crates/sashiko-physics/src/backend/solver/impulse.rs)**　法線方向の有効質量と接線方向の補正幅を接触点ごとに先に求める。角運動を含む点では、逆質量と慣性から見積もった力積補正による点速度の変化の上限が 0.0005 m/s 以下なら、その点だけでは次の反復を要求しない。回転固定同士と距離ジョイントは新しい補正が 0 になることを条件にする。全制約が条件を満たした島は終了する。
- **[同じ接触が続く場合](../../crates/sashiko-physics/src/backend/solver/persistent.rs)**　全動的剛体を追跡でき、実際の候補がすべて接触し、移動床・メッシュ候補・ジョイントがない場合、同じジョブで 2 サブステップを進められる。余裕のために加わった組は、隙間を分けて両者の移動範囲を狭め、接触幅を含めても交わらないことを確認する。自由に飛んでいる剛体も追跡し、各段階の移動範囲と接触を再確認する。単独の箱ばかりで動いているのが全接触の 1/8 以下なら、範囲を出た箱のために境界を更新できる。余分な候補がなく、更新した範囲に別の剛体が入らないことを木で確認した場合だけ、確定済みの状態から一度再試行する。範囲が保てない、接触が消えた、休止状態に移る、計算が成立しないといった場合は、作業中の結果を破棄し、通常の手順でやり直す。
- **休止と無効化**　位置が変わらず、接触点・法線・面の隙間・要求速度・力積・反発予定まで再計算して一致した休止中の接触を保持する。全体が安定した後は tick の更新とイベントの消去だけを行う。力積で該当する箱を起こす。剛体の追加・撤去、姿勢・速度・材質・床の移動予約・ジョイントの編集、原点移動と復元では、前提が変わる計算計画を無効にする。索引の並べ直しやジョブ数の変更だけでは接触の意味は変わらない。

<a id="temporal"></a>

### 多数の箱が多軸回転する場合

[接触を 1 tick 共有する解法](../../crates/sashiko-physics/src/backend/solver/temporal.rs)を用意した。転倒や崩落で動的な箱の多くが一つの島になると、島の分割だけでは並列に処理できない。ワールドの tick 開始時に次の条件をすべて満たすときに使う。

- 角速度の 2 成分以上が 0 以外の動的な箱が 32 体以上ある。
- ジョイントと床の移動予約がなく、全材質の反発係数が 0。
- 各動的剛体の初速と重力を 1 tick 加えた速度の大きい方に刻みを掛けた距離が、その箱の最小半寸法以下。角速度の大きさに刻みを掛けた角度が 0.4 rad 以下。

接触面を 1 tick の並進で求め、安定キー順に、動的な端点を共有しない最初の組に振り分ける（辺彩色）。固定した床は同時に参照できる。16 色に収まらなければ作業中の結果を破棄し、同じ tick の先頭から通常の解法でやり直す。色ごとに、接触点の数と相手の種類が同じ 4 面を [SIMD の 4 レーン](../../crates/sashiko-physics/src/backend/solver/temporal/packet.rs) にまとめる。同じ色で速度を書き込む担当は動的剛体ごとに一つで、全担当が完了してから次の色に移る。色内が 24 組以上なら共通ジョブで並列に解ける。1 回の反復では、同じ色の SIMD の組を連続した範囲に分ける。範囲数の上限は参加人数の 2 倍。9 人以上では短い仕事の取り合いを抑えるため、さらに 1,024 組までは最大 8 範囲、それを超えると 128 組ごとに 1 範囲を上限に加える。範囲の長さは末尾を除き少なくとも 12 組とする。サブステップ内の連続した反復を [`JobSystem::batch`](game-engine.md#共通-cpu-ジョブ) でまとめる。

最初の反復と並行して確定済みの接触キーから開始・終了を求める。速度の更新がそろってから剛体ごとに積分し、最後に接触面ごとの出力枠へ力積を書き戻す。各サブステップで動いた剛体を記録し、両方の積分が済んでから島全体の休止可否を決める。イベントと力積を含め、いずれも tick の成功まで公開しない。

すべての動的剛体の休止カウンターが 0 なら、どの島でも最小値は 0 で、今回の接触をすべて解く。そこで、この場合だけ休止のための島の結合・集計と、接触開始によるカウンターの再設定を省く。起きている剛体でも休止までの経過を持つことがある。カウンターが一つでも正なら通常どおり島ごとに判定する。

各サブステップでは重力と直前の力積を適用し、色順の反復を 4 回行い、位置と姿勢を更新する。後半は接触面の向きと作用点の相対位置を保持し、前半終了時の接触点間の相対速度を法線に射影して隙間を更新する。休止中の接触は解法をまたいで復帰し得るので、隙間（m）と要求速度（m/s）を個別に保つ。

衝突で進行方向が変わると、予測した範囲の外で別の面にぶつかることがある。そこで最終積分時に、動いた箱と固定形状の[重なりを調べる](../../crates/sashiko-physics/src/backend/solver/temporal/stabilize.rs)。固定形状が 8 個まではその境界を直接参照し、それを超える場合は既存の木をたどる。メッシュでは候補の三角形ごとに判定する。許容幅は 1 mm と最小半寸法の 1/4 の小さい方。面の法線方向に許容幅を超えた分のうち、この tick で増えた深さだけ中心を押し戻す。同じ補正が継ぎ目で重ならないよう最大の 1 件を選び、同量なら剛体の安定キー、三角形番号の順で決める。速度は変更せず、接触枠は消費しない。

新しい接触の力積とイベントは次の tick の判定に従う。複数の面への同時接触、動的な箱同士、開始時の重なり、回転中に通り抜けた形状を含め、あらゆる貫通を許容幅に抑える保証はない。連鎖する衝突の時刻や接触の開始・終了、静止時の誤差は、毎サブステップで接触を作り直す場合と異なり得る。選択はワールド全体の状態に依存し、離れた剛体の追加でも変わり得る。ワーカー数・予約容量・履歴の有無・計算時間は選択条件に使わない。

<a id="execution"></a>

## CPU・GPU の選択と切り替え

`PhysicsWorld` は常に CPU 上にある。[`PhysicsBatch::prepare`](../../crates/sashiko-physics/src/backend/batch.rs) に `BatchConfig { backend, determinism, capacity }` を渡す。既定は `Cpu`、`Local`、4,096 件。GPU は `vulkan` または Windows の `d3d12` feature が必要。API は `GpuApi::Vulkan`、`GpuApi::D3D12` のいずれかを指定する。

| `Backend` | `rays` での一括レイ | `advance` での独立した箱 |
|---|---|---|
| `Cpu` | CPU の空間索引 | CPU で逐次または並列更新 |
| `Gpu(api)` | GPU で各レイと全形状を照合 | GPU で並列更新 |
| `Hybrid(api)` | CPU の空間索引 | GPU で並列更新。演出からゲームへの力積やイベントは発生しない。 |
| `Auto` | 準備時に Vulkan の併用、D3D12 の併用、CPU の順で選択 | 左と同じ方針で選んだ実行先を維持 |

`config()` で実行先を確認する。`Auto` が候補を見送った場合は `fallback_reason()` に理由が残る。速度の予測は行わない。明示した実行先が使えなければ準備は失敗する。CPU の並列化には `set_workers(Some(team))` で[ホストの共通ジョブ](game-engine.md#共通-cpu-ジョブ)を渡す。接触の生成、単独の箱の解決、島や色ごとの解決とレイはワールドのチーム、独立した箱はバッチのチームを使う。`None` は呼び出し元だけで処理する。ホストが物理・アニメーション・描画でワーカーを共有し、物理側が島や同じ色の接触を分割する。

候補探索を作り直すときは 512 スロット以上で分割を試みる。各範囲の組を安定キー順にまとめ、割り当てが局所的に不足したら全体の容量で探索をやり直す。接触の生成は 64 件以上、島の処理は 2 島以上かつ合計 32 制約以上で分割する。島が一つでも計算計画を再利用できる場合は、128 接触以上の再判定を分割できる。小さい仕事はその場で処理する。島ごとに反復回数が違うため、作業を参加人数より多くの範囲に分け、手が空いた参加者が残りを引き受ける。ほかの処理がチームを使用中の場合、`SharedJobs::with` は呼び出し元で進める。[同じ並列度での比較](../verification/current.md#physics-rigid-bodies)を参照。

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

CPU では候補を剛体の安定キーと三角形番号で並べる。同距離の命中にもこの順序を使う。接触面と島の計算は別の出力枠へ書き、決められた順序で反映する。島内の制約順、彩色と色順、反復上限と終了判定は人数・実行順・経過時間に依存しない。回転の積分では四元数の成分を固定した順に正規化する。入力を作る側も同じビット列を渡す。異なる三角関数で生成した姿勢、演算の再結合を許すビルド、浮動小数点の丸めや非正規化数の扱いを変えた環境には一致を拡張しない。

[独立した箱](../../crates/sashiko-physics/src/backend/independent.rs)は各自の軸平行な囲いの中で並進する。位置と速度は 1/65,536 m 単位、係数は 1/256 単位で、入力の端数は近い整数へ、丁度半分なら 0 から離れる側へ丸める。箱の半寸法を差し引いた中心の範囲は ±8,192 m。初速度は各軸 ±64 m/tick、Y 方向の加速度は ±64 m/tick² まで。重力の適用後に速度を制限する。境界に到達した軸で反射し、床では接線速度を減らす。係数との積は最大 2³⁰、整数除算は 0 方向へ切り捨てる。`fixed_motion` と `impact_faces` で整数の位置・速度と 6 面の衝突を取得する。箱同士は干渉しない。

<a id="snapshot"></a>

### スナップショットとロールバック

- **通常の履歴**　`snapshot()` で必要な tick 数だけ保存枠を準備する。静的メッシュとそのスロットが同じ間は `WorldSnapshot::capture` で再利用し、`restore` で戻す。準備済みメッシュの参照は履歴が保持する。資産を交換するときは履歴の保持期間を決め、新しい組み合わせの枠を準備する。
- **別プロセスでの再開**　`snapshot_size()` で現在の必要量を調べ、`write_snapshot` で呼び出し側のバイト列へ書く。容量不足時は出力を変更しない。読み込み時に `restore_bytes(bytes, assets)` へ対応する `PreparedStaticMesh` を渡す。内部で候補を準備し、形式、規則、決定性、刻み、重力、資産、容量、参照と値を確認する。失敗時には既存の状態とハンドルを維持する。
- **ハンドル**　復元が成功すると以前の `BodyId`、`ColliderId`、`JointId` は失効する。保持したキーから `body_id` と `joint_id`、保存した通し番号から `body_by_serial` と `joint_by_serial` を使って対応付け直す。キーの意味は同じワールドの履歴内に限る。巻き戻しで棄却した未来のキーは破棄する。

[保存形式](../../crates/sashiko-physics/src/backend/archive.rs)は `SKPH` 版 1、物理規則は `sashiko-physics/2`。単独接触の直接解、回転する角の予測、接触点の選択と対称性の扱い、接触の更新間隔、固定面での位置補正、摩擦の計算と反復の終了条件が変わり、力積の履歴も変わる。旧規則 `/1` の保存は `IncompatibleSnapshot` で拒否する。リトルエンディアンで整数幅を固定し、浮動小数点はビット列を保存する。[`state_hash`](../../crates/sashiko-physics/src/backend/digest.rs) と共通の順序で tick、原点、通し番号、全スロットと空き順、形状・姿勢・速度・床の移動先・材質・休止状態、接触点と力積・反発予定、距離ジョイント、接触中の組と直近のイベントを符号化する。メッシュは三角形列の内容ハッシュで参照し、空間索引は再構築する。ハンドルの発行元、ワーカーと予約容量は比較から除く。FNV-1a 64 ビットのチェックサムは破損検出に使う。認証機能は持たない。

ゲーム側の入力キュー、乱数、区画、操作キャラクターの状態、演出配列、消費済みイベントの位置はゲームが同じ tick で保存する。再生で確定済みの通知を二重に届けない。差を探すときは、最初に `state_hash` または問い合わせの結果が異なる tick まで戻って保存内容を比較する。

<a id="memory"></a>

## 定常時のメモリと容量不足

[通常フレームのメモリ規約](implementation-policy.md#steady-state-memory)に従い、入力を受けてから結果を消費・返却するまで、準備済み容量内での汎用 CPU ヒープの通常確保・ゼロ初期化確保・再確保・解放をそれぞれ 0 回にする。ワーカー、履歴の再利用、接触の増減やスロットの管理も含む。

| 容量 | 単位と不足時の扱い |
|---|---|
| `bodies`（既定 1,024） | 固定・動的を合わせたスロット数。メッシュは 1 枠。問い合わせ専用の場面には `PhysicsCapacity::queries(n)` を使える。 |
| `pairs`（2,048） | 1 回の探索で必要になる候補数（通常は 1 サブステップ、多軸回転時は 1 tick）。箱同士は 1 組、箱対地形は候補三角形ごとに 1 組。接触に至らない候補も数える。 |
| `contacts`（1,024） | 同時に保持する接触面の数。各面は最大 4 点。開始・終了のイベント枠は 2 サブステップ分、上限の 4 倍を予約する。 |
| `joints`（64） | 同時に保持する距離ジョイントの本数。剛体を撤去するとそれに接続されたジョイントも外れる。 |
| 結果と履歴 | レイとバイト列は呼び出し側の領域を使う。`Limit::Results` の場合は出力を広げて再試行する。 |
| バッチ | 1 回の入力件数を指定する。GPU は最大 65,535 グループかつ実機の上限内。`Limit::Batch` と形状側の `Limit::Primitives`、実行中の `Busy` を区別する。 |

`step` は事前に用意した次の状態または島別の作業領域で計算する。実際に調べる組には `pairs`、余裕を含めた候補の再利用にはその 2 倍の組のスロット番号、島別の制約は `c = contacts + joints` を予約する。島の剛体枠は `c + min(bodies, c)`。動的な剛体は一つの島だけに属し、他の島と共有する固定端は 1 制約あたり高々 1 個、両端を合わせても全体で 2c 以下となる。多軸回転時は剛体ごとの速度と角速度、接触面ごとの振り分け先、4 面ずつの SIMD 用の領域を準備する。接触上限を m とし、16 色 × 8 分類ごとの端数を含めて最大 `min(m, ⌈m/4⌉ + 128)` 組を予約する。休止中の計算を省けるかの判定や島の計算計画は再構築できるため、外部保存や指紋には含めない。容量不足や数値エラーでは tick、イベント、直前に受け付けた力積や床の移動先を維持する。`PhysicsError::Capacity(limit)` なら、変更境界で不足した容量を `reserve` で増やし、**失敗した操作だけ**を再試行する。力積は再投入しない。接触の切り捨て、暗黙の拡張、空き待ちは行わない。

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

[剛体の比較ツール](../../tools/worker-budget/examples/rigid_bodies.rs)はネイティブの最適化ビルドで動かす。引数は動的な箱の総数、並列度、試行数、場面。並列度 1 は双方を 1 にし、0 は移行時の既定設定（Rapier は Rayon の既定値、Sashiko は逐次）を使う。正の値はホストを含む Sashiko の人数と Rapier の Rayon スレッド数に指定する。毎試行で測定順を反転し、CSV に両者の結果を出す。

```sh
cargo run --locked --release -p sashiko-worker-budget --example rigid_bodies -- 4096 4 10 locked
```

[4 論理 CPU に固定した測定](../verification/current.md#physics-rigid-bodies)では、Windows 上で子プロセスに論理 CPU 0・2・4・6 のマスクを継承させた。固定は測定時だけ行う。CPU 構成が異なる場合は利用可能なマスクを選び直す。たとえば次のように同じ実行ファイルで落下中の直方体を測れる。

```powershell
cargo build --locked --release -p sashiko-worker-budget --example rigid_bodies
if ($LASTEXITCODE -ne 0) { throw "build failed" }
$process = [System.Diagnostics.Process]::GetCurrentProcess()
$mask = $process.ProcessorAffinity
try {
    $process.ProcessorAffinity = [IntPtr]0x55
    & .\target\release\examples\rigid_bodies.exe 4096 4 10 cuboids
} finally {
    $process.ProcessorAffinity = $mask
}
```

`locked` は回転固定、`free` は回転自由の単層。`stack` と `tumble` はそれぞれ回転固定・回転自由の二段積み。`stack8`、`tumble4`、`tumble8` は数字で段数を指定する。`oblique` は回転自由の二段を斜めに押す。`mixed` は回転固定の二段と単層を交互に置く。`sparse` は回転固定で 16 行おきに押す。`airborne` は加力の測定開始直前に 16 体おきに上向きの力積 9 を 1 回与える。箱は 1 m 角、列の間隔は 2 m。回転固定の `close` は 1.3 m、`packed` は 1 m で隣り合う箱が接する。重力は 9.81 m/s²、60 Hz、240 tick の予熱後に静止 90 tick、鉛直レイ 256 本を 90 回、対象すべてに毎 tick 水平力積 0.12 を与えて 90 tick。方向は +X、`oblique` は (0.8, 0, 0.6)。静止は区間の平均、レイと加力は中央値と p95 をナノ秒で出す。測定の外で面の高さと法線、変位と有限性を確認する。崩れる積み箱では、移動後に初期の高さを維持することは求めない。

方向の異なる力積での比較には次の 6 場面を使う。すべて回転自由で、各箱に固定シードで選んだ水平方向の力積 0.12 を 90 tick 与える。終了時に有限性、床からの高さと移動を確認する。静止時とレイの欄は空欄にする。

| 場面 | 段数 | 列の間隔 | 加力前の状態 |
|---|---:|---:|---|
| `scatter` / `crowd` | 1 | 2 / 1.04 m | 240 tick 後、各箱は床の上 |
| `drop2` / `drop4` / `drop8` | 2 / 4 / 8 | 2 / 1.45 / 1.16 m | 初期位置を各軸にずらし、高さ方向を約 1.18 m 間隔にして 6 tick 落下 |
| `cuboids` | 8 | 1.16 m | `drop8` の約 2/3 を幅と奥行きの異なる直方体に変更 |

上の 6 場面に `settle` を追加すると、加力を始めてから全体が休止するまで、各箱の回転後の最下点と起きている箱の数を毎 tick 調べる。加力は最初の 90 tick。床の高さは 0 m で、沈み込みは各 tick の終了時点での最大深さを測る。最初の tick を 1 とし、深さ 0 のままなら `peak_tick` は 0 とする。1,500 tick で打ち切り、`active` が正なら休止は未確認。末尾 2 列は加力 90 tick とその後の累積更新時間（ns）。姿勢と休止状態の検査を挟むので、通常の速度の表とは別に比較する。

```sh
cargo run --locked --release -p sashiko-worker-budget --example rigid_bodies -- 4096 4 1 cuboids settle
```

同じソルバーで並列処理だけを比較するには、引数の末尾に `pools` を加える。通常の `sashiko-jobs` と、物理に専有させた実験用 `JobSystem::new_rayon` を交互に実行する。どちらもホスト 1 人と残りの常駐ワーカーを使う。チームは試行の外で準備する。全試行で終了時の状態の指紋を照合する。ヒープ計数は時間計測とは別に `physics-heap` を有効にし、加力 90 tick の通常確保、ゼロ初期化確保、再確保、解放の回数を出す。

```sh
cargo run --locked --release -p sashiko-worker-budget --features physics-rayon --example rigid_bodies -- 4096 4 10 oblique pools
cargo run --locked --release -p sashiko-worker-budget --features physics-rayon,physics-heap --example rigid_bodies -- 4096 4 3 oblique pools
```

[実機試験](../../crates/sashiko-physics/tests/compute.rs)は通常の CPU 試験から分離している。次は両 API を搭載した Windows の PowerShell での例。必要なドライバーと検証機能は[開発手順](../guides/development.md)に従う。単一 API の環境では対象 feature だけを選ぶ。

```powershell
$env:VK_LAYER_VALIDATE_SYNC = "1"
cargo test --locked --release -p sashiko-physics --features vulkan,d3d12,development-validation,memory-profiling --test compute -- --ignored --test-threads=1 --nocapture
cargo test --locked --release -p sashiko-physics --features vulkan,d3d12,memory-profiling --test compute -- --ignored --test-threads=1 --nocapture
```

[組み込みシェーダー](../../crates/sashiko-physics/shaders)の更新には固定 SDK で `python -B tools/shaders/build_physics.py --write` を使う。コードとアクセス境界をレビューし、引数なしで再生成したバイト列、SPIR-V の検証、両 API の入出力とレコード幅を照合する。`--check-package` は SDK なしでソースとバイナリの記録済みハッシュを確認する。
