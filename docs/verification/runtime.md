# 実行基盤・並列処理と開発ツールの検証

[描画品質の検査](#visual-qa)と[クレート再配置](#crate-integration)の統合試験に加え、[共通 Runtime](#shared-runtime-and-standard-output)、[標準描画の並列化](#standard-renderer-jobs)、[物理と姿勢評価の並列処理](physics.md#physics-jobs)の個別計測を収録した。
[CPU の調査環境](#cpu-stack-profiling)には、収集にかかる時間や計測が結果に及ぼす影響も記録した。

<a id="save-web"></a>

## セーブの置き換えと中断

`sashiko-xo1z`、Windows x64。[再現手順](../development/testing.md#save-web)でファイルの旧版移行、検証、書き込みの競合、終了待ちと失敗通知を確認した。
Chrome 159.0.8154.108 と Edge 159.0.4402.78 で未保存、読み戻し、ページを開き直した後の保持、連続投入、CRC32 不一致、未来の版、アクセス拒否を確認した。
`put` 成功後も同じ取引で読み取りを続け、確定前にページを閉じると、次のページでは直前の確定値を読めた。
容量不足は例外を注入し、取引の中止は `abort()` で再現した。模擬 `pagehide` ではハンドラー内で `put` が始まることを確認した。

<a id="frame-scene"></a>

## 機能別のシーンの独立実行

`sashiko-coem`、Windows x64、GeForce RTX 3060。[手順](../guides/examples.md#frame-scene)の `cargo sashiko list` で「残響の谷」だけを、`list --verification` で 7 件のプロジェクトを検出した。谷の下からも検証一覧に切り替えられる。既存のキャラクター入力をゲーム用と検証用に分け、移設前後で LFS の全 421 件のポインターが同一であることと、Bistro の実データのハッシュを確認した。

### 準備から結果を読むまで

PowerShell の経過時間。両方とも新しい出力先にシェーダーを配置し、Release 版 `frame-scene` を `--exe` で指定した。`run` は起動・収録・終了を含む。各行は独立した 1 回の実測で、時間の合否基準には使わない。ゲームの素材取得、変換、起動は行っていない。

| D3D12 の操作 | `cook` | `run` | `summary` | 合計 |
|---|---:|---:|---:|---:|
| `qa run cut`、256×160、8 枚 | 1.21 秒 | 4.42 秒 | 1.43 秒 | 7.08 秒 |
| `profile run motion --frames 36 --warmup 8 --no-vsync` | 1.58 秒 | 15.04 秒 | 1.53 秒 | 18.15 秒 |

共通シェーダーと実行ファイルは準備済み。初回の `cargo xtask shaders cook` は両 API 合わせて 119.67 秒。Rust の初回ビルド、検証レイヤーを有効にしたときの起動時間は表に含めていない。独立した `profile` 収録は両 API で準備後の 28 枚すべてで CPU・GPU 時刻が対応した。`baseline` では同じ枚数の提示間隔を取得した。短い入力で計測経路が動作することを確認したもので、ゲームの性能を推定する結果ではない。

### 実機の観測範囲

D3D12 と Vulkan で通常版と `native,development-validation` 版の各 4 経路を単独実行した。各 8 枚、未収録・FAIL なし。開発検証版はデバイス破棄後に各 API の検証結果を確認した。[記録の検査](../../verification/scenes/frame/check.py)は対象の変化を消した入力や、カット時に履歴を再利用した入力を拒否した。

| 経路 | 共通の観測値 | QA の判定 |
|---|---|---|
| `cut` | 4、5、6 枚目の履歴再利用は 40,960、0、40,960 画素。D3D12 の通常版でこの 3 枚を再生し、色、検査用の各面、配置の差は 0 | PASS |
| `lod` | 画素の所属の変化は 1 枚あたり最大 5,018 画素 | PASS |
| `motion` | 最大移動量 15.80 px。板が折り返す 6 枚目に背景の色差を検出 | REVIEW 1 件 |
| `shadow` | 直射光の平均変化は最大 0.0141。影が移動する背景に 6～8 枚目でちらつき、6 枚目で残像の候補を検出 | REVIEW 4 件 |

移動と影は保存した画像と指摘位置を照合した。意図した変化がある境界に指摘があり、通常版と開発検証版の指摘は一致した。これらの指摘を一律に許容する設定は加えていない。

<a id="project-tools"></a>

<a id="env-scene"></a>

## 昼夜・天候・天体の軽量シーン

`sashiko-h0nu.7.9`、Windows x64、GeForce RTX 3060。[手順とキー操作](../guides/examples.md#env-scene)の Release 版、同じクック結果、TAA。谷の素材や実機プレイは使っていない。画質の検査には次の9経路を使い、D3D12 と Vulkan それぞれ 65 枚 × 9 経路を収録した。各経路の `check.py` は成立、両 API とも欠落・FAIL は 0。全経路の判定は REVIEW。

| 経路 | 実機で観測した内容 |
|---|---|
| env-cycle | 太陽高度 8〜10° から正午、日没、深夜、明け方へ。天空光は 0.00227〜13,326 lx。時刻のジャンプ後は前のビューを再利用しない |
| env-weather、env-wind | 降水帯の中心で 15 mm/h、天空光は 13,326 から約 5,730 lx。風向反転時の樹冠と草を確認 |
| env-night | 月なしの天空光は 0.0008 lx。高度 26° の満月ありで天空光 0.00501 lx、直射 0.08 lx。下表参照 |
| env-moon、env-moons | 上弦・満月・下弦、新月への復帰。青と赤の月を別々に位置・位相・直径指定 |
| env-stars、env-galaxy | 0〜65,536 個の密度切替と回転。640×360 と 1280×720 で星を確認。旧試作では天球の画像上の点が画面端で伸びた。画素座標で中心からの距離を評価する版は端でも小さな点に見えた |
| env-gi | 同じ朝の照明で環境マップからレイクエリの DDGI へ切替 |

各 API の REVIEW 97 件中、73 件は遠景の丘などの再投影深度差。例として `cargo sashiko qa inspect $out --frame 16 --view motion --pixel 1234,546 --around 1` で D3D12 の env-galaxy を調べた。対象は丘で、モーション標本の Z は 62.94 m、同画素の前回履歴は 62.78 m、履歴の緑はともに約 0.01935。星の伸びを示す信号ではない。ほかは再投影色差 11 件、残像候補 11 件、ちらつき候補 2 件。月相や天候を高速に変える場面があり、特に env-weather の 59・60 枚目の葉でちらつき候補が出た。すべての残像やちらつきが解消したという判定はしていない。

星の大きさは `check.py` で画像上端から高さの 1/3 を左右と中央に三等分し、線形 RGBA8 の RGB 最大値が 80 以上の画素を8近傍で連結して測った。両 API とも env-stars の1枚目は 0 個、65 枚目は左から 23 / 42 / 20 個。env-galaxy の32枚目は 37 / 46 / 32 個。囲む矩形の長辺の 95 パーセンタイルは全領域で 2 画素。薄いにじみは対象外。各領域で10個以上、長辺の 95 パーセンタイルが3画素以内を回帰検査の条件とした。

### 露出と見え方

D3D12、640×360、同一視点。QA の `info.exposure` は事前露出の倍率。上限を広げても月なしでは小屋や木が暗く、月ありでは自動露出が上限に達する前に抑えられた。これらは巨大な月の設定例の結果で、谷の目標値には使わない。

| 枚目 | 月 | 露出 | 倍率 | 黒判定の画素数 |
|---:|---|---|---:|---:|
| 16 | なし | 自動上限 +4 EV | 16 | 183,462 |
| 32 | なし | 自動上限 +9 EV | 512 | 7,423 |
| 48 | 満月 | 自動上限 +9 EV | 151.71 | 2,699 |
| 64 | 満月 | 固定 +4 EV | 16 | 30,148 |

### 描画時間と準備後のメモリ

`cargo sashiko --project $project profile run stars-10000 --assets $assets --api d3d12 --no-vsync --frames 130 --warmup 65 --output $out --json` のプリセットと API を切り替えた。640×360、後半65枚、各1回の GPU 全体の中央値 / 95 パーセンタイル（ms）。短い計測であり、機器のクロック変動や起動直後の影響を含む。

| プリセット | D3D12 | Vulkan |
|---|---:|---:|
| stars-0 | 0.302 / 0.304 | 0.309 / 0.558 |
| stars-1000 | 0.304 / 0.305 | 0.310 / 0.312 |
| stars-10000 | 0.311 / 0.312 | 0.318 / 0.322 |
| stars-65536 | 0.353 / 0.355 | 0.365 / 0.619 |
| env-cycle | 0.358 / 0.403 | 0.567 / 0.650 |
| env-fxaa | 0.276 / 0.305 | 0.269 / 0.301 |
| env-gi | 0.525 / 0.584 | 0.760 / 1.006 |

`stars-10000`、`env-cycle`、`env-gi` は同条件で `--mode baseline --memory` を付けて別収録した。両 API とも準備後65枚の区間で Rust のヒープ操作、VMA のホストコールバック要求、ネイティブのオブジェクト・資源作成破棄、メモリ割り当て解放、記述子割り当て解放は各0。既存プールなどのリセットは D3D12 260 回、Vulkan 323〜327 回。CPU の時刻評価は 7,201 回の準備後テストでもヒープ操作0回。起動・設定再読込・QA 収録・ドライバー内部のメモリは含まない。

<a id="rain-scene"></a>

## 雨と水面・環境音

`sashiko-h0nu.7.10`、基準 `cd28194e`。Windows x64、Core i5-14600KF、GeForce RTX 3060（32.0.16.1088）。
[手動操作と自動検査](../guides/examples.md#rain-scene)の `env-rain` を使った。谷への導入、区画移動の実機確認と昼夜の視認性調整は対象外。

### CPU の試験と費用

- `cargo xtask test --release -p sashiko-environment -p sashiko-vfx`。雨の蓄積・排水・乾燥、屋根と斜面、隣接格子の境界、二重更新、保存・復元、遅延の異なるリボンの枠の再利用を検査する。
- `cargo xtask test --release -p sashiko --features vfx --test rain`。風による傾き、接触点での停止、同じシードでの再現、720 粒同時着水、波紋の発生と消滅、回収までのヒープ操作 0 回を検査する。
- `cargo xtask test --release -p frame-scene --features native`。小屋の屋根との接触、屋内の水分と音、リセット、合成したステレオ 2 音の音量変化と個別ミュートを検査する。4 秒ループ 2 周を超えて両チャンネルを調べ、無音ブロック、クリップ、非有限値、過大な隣接差、再生失敗はなかった。オフラインミキサーまでが対象で、出力機器での試聴は含まない。

[計測専用テスト](../../crates/sashiko/tests/rain.rs)は上記の `--test rain` の後に対象の関数名と `-- --ignored --exact --nocapture` を加える。
下表は雨滴分布導入前の比較。CPU の割り当ては OS 自動。順番を毎回入れ替え、120 tick 予熱後の各回の統計値の中央値を比較した。表の単位は µs。

| 費用 | 変更前 → 変更後 | 計測 tick × 組 | p50 | p95 | p99 | p95 短縮 |
|---|---|---:|---:|---:|---:|---:|
| `rain_tick_cost` | 軌跡の逐次探索 → 再生枠別の履歴 | 2,400 × 10 | 126.70 → 53.55 | 635.55 → 119.15 | 776.20 → 149.20 | 10/10 |
| `rain_maps_cost` | 画素別の格子照会 → 行の再利用と法線の量子化の簡略化 | 1,200 × 8 | 450.05 → 325.55 | 2,038.60 → 1,649.40 | 2,415.95 → 1,995.85 | 7/8 |

雨量 24 mm/h、シード 42。前者は 4 m 四方で、最終 tick は落下中 578、着水 15、飛沫 108、拒否 0。
後者は 40×31 の格子から 128×96 の水膜・水面と 512×384 の法線を生成し、36 個の波紋が重なる。両画像の最終チェックサムは全試行で一致した。費用は描画や GPU への転送を含まない。

粒径分布導入後の同じ計測専用テストは各 1 回。粒の更新の p50 / p95 / p99 は 7.5 / 7.9 / 8.5 µs。
最終 tick の追跡粒 575、着弾 11、飛沫 101、拒否 0。マップは 168.5 / 554.6 / 743.3 µs。
空中の候補生成を GPU で行うため、描画まで含む費用は [Terrain Lab](world.md#terrain-lab) で確認した。

### 降り始めから乾燥までの実機確認

正午、視点 (0, 1.32, 7) m、俯角 9°、雨粒のシード 42。両 API の材質各 36 ステージをローカルで生成・照合した。
Release 版の `qa run env-rain`（640×360、TAA、環境マップ反射）は各 241 枚、保存 32 枚、欠落・FAIL 各 0、REVIEW 各 51 件。[検査](../../verification/scenes/frame/check.py)で次の値を得た。

| 枚目 | 観測した変化 |
|---|---|
| 17 → 65 | 局所雨量 0 → 22.39 mm/h、直射 90,000 → 5,400 lx。岩・葉・草を含む 6 組が飽和。屋根下の膜は全期間 0 |
| 90 | 追跡中 331、着弾 10、飛沫 103、波紋 21。全期間の最大は順に 349、15、103、41。発生拒否 0 |
| 113 | 降水と雨音の目標利得は 0。空中の 253 粒がその後も落下。風音の利得 0.198 |
| 173 → 205 | 水深 1.162 mm を保持し、飛沫 0、波紋 6 → 0。左右の水面で 54・6 画素が変化、比較用の土は 0 画素 |
| 225 → 241 | 6 組が乾いた後も窪地に 0.280 mm 残り、最後に膜も水深も 0。両音の出力も最後は無音 |

音声の RMS は最大 0.0663。ミキサーの供給不足、要求拒否、開始失敗はいずれも 0 回。
不透明面の線形 RGB を事前露出で割り、地面の ID が合う位置で波紋が静まる前後のいずれかのチャンネルの差が 30 を超えた画素を数えた。
225 枚目の窪地の RGB 合計の中央値は 17 枚目の 0.495 倍。29 枚目と 211 枚目は日照が近く、岩・葉・草が濡れた状態と乾いた状態を比較できる。
天空照度でも正規化し、両方で同じ物体が見える画素ごとに比を取った。中央値は岩 0.906、葉 0.882、草 0.906、白い基準板 0.997。
音の途切れ、屋根下の濡れ、粒子の拒否、残る波紋の欠落、乾燥の失敗と、受け面・波紋・地面の比較画像を同じにした計 8 ケースをメモリ上で作ると検査はそれぞれを拒否した。

雨滴分布導入前の品質収録では補助面の数に制約があるため、画面空間反射は別途 `--rain-captures` で確認した。
1280×720 の通常描画で `--no-ssr` の有無を切り替え、右の水面の矩形（左上 850,434、300×114）で表示用 sRGB 8 bit のいずれかの差が 2 を超える画素を集計。
両 API とも 17 枚目は 0、90 枚目は 923、241 枚目は 1。撮影時だけ各フレームの完了を待ち、露出測定の反映時点を揃えた。
別ビルドの `native,development-validation` でも各 241 枚を描画し、破棄後まで Vulkan のコア・同期検証、D3D12 のデバッグレイヤー・GPU 検証とも正常終了した。

通常版の 12 枚を再撮影した。D3D12 は全枚一致。Vulkan は 113 枚目の飛沫付近（X = 839〜840、Y = 464〜467）で 7 画素、最大 5 階調の差があり、再撮影分は開発検証版と全枚一致した。
D3D12 の通常版と開発検証版の間では 33・66・113 枚目に最大 1 階調の差があった。
[粒子の描画順](../../crates/sashiko-renderer-pbr/shaders/vfx/vfx_sim.comp.hlsl)は同一の距離区分内で固定されない。CPU の着水位置や発生数は再現できるが、半透明合成後の全画素一致は保証しない。

既存の `cut`、`env-weather`、`env-stars` も両 API で再検査した。カット直後の履歴再利用は 0 画素。天候と星空の REVIEW は各 23 件と 8 件。星の点像は画面左・中央・右で各 23・42・20 個、長辺の p95 はいずれも 2 画素。

### REVIEW の内訳

両 API とも深度の再投影 29 件、色変化 14 件、残像候補 8 件。判定ログと保存した描画面を照合した。
深度は降る前の 16 枚目から 8 枚ごと。32 枚目の不一致 15,064 画素のうち地面 13,133、遠景の丘 683。
丘の代表画素 (613, 98) では再投影先を整数画素に丸めると奥行きが 63.56 から 98.63 に変わる。静止した地面と丘の移動量からジッター差を引いた各軸の絶対値は最大 0.00049 画素。
色変化は 29〜34、96〜98、206〜210 枚目。残像候補のある 31〜33・207〜210 枚目の表示色を見比べ、雲量や直射の変化と葉の動きを確認した。明確な二重像は見つからなかったが、全画素の残像がないとは判定しない。検査の閾値と判定は維持した。

### 反復更新と回収

雨滴分布導入前の `native,memory-profiling` の `profile run env-rain --mode baseline --memory --no-vsync --warmup 241 --frames 482`。
241 枚の予熱後に 1 周し、最後の提示までと、そこから GPU の完了・回収までを別々に集計した。
両区間とも Rust ヒープ操作、VMA のホスト要求、描画のネイティブオブジェクトと資源の生成・破棄、メモリ・記述子の確保と解放はすべて 0 回、カウンターのあふれなし。
再利用のためのリセットは D3D12 が 964 ＋ 0、Vulkan が 1,207 ＋ 4 回。
終了時の登録済み容量は両 API とも 33,558,200 B、キャッシュは D3D12 87,311,608 B、Vulkan 85,468,408 B、退役待ちは各 0 B。初期化・録画・ドライバー内部・音声機器の接続は対象外。

<a id="rain-gi"></a>

### 濡れが DDGI の反射光に及ぼす影響

`sashiko-h0nu.7.15`、基準 `4dc82341`。上記と同じ機器で[雨の軽量シーン](../guides/examples.md#rain-gi)を比較した。
A は従来の `env-rain`（環境マップ）、B は `env-rain-gi-fixed`（乾いた交点色）、C は `env-rain-gi`（濡れ連動）。
画面の材質と雨の入力は共通。谷のシーンやその視認性は今回の対象外。

- B と C は [DDGI の方向別放射輝度](../design/ddgi.md#ddgi-rough-reflections)を使う。追跡範囲は 20 × 8 × 20 m、8 × 4 × 8 点、1 フレームに 64 点を巡回。1 点の分類 32 本、通常の照明 56 本と適応追加 56 本の予算を共通にした。実際の発射本数は分類と変化に依存する。
- C は[交点の反射率](../design/ddgi.md#ddgi-wet)を地面では 128 × 96 のマスク、道・岩・小屋・幹・葉では 5 群の倍率で変える。草の板と遠景の丘はレイの形状に含まれない。葉・幹は静止形状の近似。粗さ 0.055 の水面では鮮明な反射を SSR と環境マップが担う。
- `cargo xtask test --release -p sashiko-renderer-pbr --features vulkan,d3d12,presentation,vfx --lib` で入力範囲・バイト配置・更新拒否時の保持と版番号を検査。`frame-scene` の `native` テストで 3 経路の時計・視点・カットの一致を確認した。

#### 同じ時刻の白い板を比較する

両 API それぞれ A・B・C を 241 枚ずつ収録。欠落・FAIL は 0。C では追跡中の雨粒 349、飛沫 103、波紋 41 が最大で、A・B と一致した。B と C の各 50 件の REVIEW は再投影 29 件、色変化 14 件、残像候補 7 件。
`check.py --fixed-gi` は同一条件の B と C のうち白い板と識別された共通の画素を使う。時間 AA 前の線形 RGB 合計を事前露出で割り、画素ごとの C/B の中央値を比較した。
白い板自体は濡れない。29 枚目と 211 枚目の比較にはプローブの履歴差も入るため、従来の材質判定は A で行った。
API 違い、比較経路違い、DDGI の無効化、視点違い、反射光の差の消失を個別に与えると検査はすべて拒否した。

| API | 乾燥 17 | 雨上がり 173 | 再乾燥 241 | C の波紋による変化画素（左／右／土） |
|---|---:|---:|---:|---:|
| D3D12 | 1.000 | 0.852 | 0.966 | 53 / 6 / 0 |
| Vulkan | 1.000 | 0.853 | 0.967 | 52 / 6 / 0 |

`--rain-indirect` では光源と雲を正午の初期状態、露出を −12 EV に固定し、間接光だけを描いた。
地面と物体の水分は 1・91・241 枚目相当へ進め、各 192 枚の間は一定にした。切り替え時にプローブはリセットしていない。
1280×720 の白い板の矩形（左上 623,314、34×51）で表示用 sRGB を線形化し、輝度の平均を計算した。
各区間の最後の 4 サンプル（16 枚間隔）で C/B を平均すると、D3D12 は **1.0000 → 0.9660 → 0.9995**、Vulkan は **1.0000 → 0.9652 → 0.9998**。
濡れへの切り替えから 112 枚目のサンプルで初めて変化幅の半分を超えた。通常のシナリオとは照明の履歴も測定する描画面も異なる。

#### 表示、操作、検証レイヤー

- A・B・C の REVIEW は各 API で 49・48・47 件。C は再投影深度 29、色変化 11、残像候補 7。`qa issues` と `qa inspect` で丘 (613,98)、白い板 (309,152)、葉 (279,26) を確認した。206 枚目の板は照明変化で履歴の重み 0。209〜211 枚目の葉に明瞭な二重像は見つからなかった。検査の閾値と REVIEW は維持した。既存の `env-gi` も各 65 枚で欠落・FAIL なし、REVIEW は各 6 件。
- C の通常描画で上と同じ右の水面を SSR 有無で比較した。2 階調を超えて変わった画素は 17・90・241 枚目で D3D12 が 0・879・0、Vulkan が 0・908・0。`development-validation` でも終了・回収まで正常で、通常描画との 12 枚の差は両 API とも最大 1 階調。A の D3D12 は変更前の 12 枚と全画素一致した。
- 一時的な入力再生で雨量 18 mm/h、天候時計 3600 倍から停止し、K、I、U を各 2 回切り替えた。両 API とも水膜 100%、水深 1.16 mm を保ち、各表示が元に戻った。視点変更、再開、X での水分リセットも確認した。
- 映像は D3D12、1920×1080、60 Hz、24 秒、視点 4、シード 42、SSR 有効。比較用の一時収録では 0 始まりの番号 `i` に対し天候秒を `min(i,896) × 5/8 + clamp(i−1020,0,360) × 36`、風を `i/60` 秒、露出を `0.65 − log2((0.814 × 直射照度 + 天空照度)/π)` EV に揃えた。音声は 1 枚あたり 48 kHz ステレオ 800 サンプル。品質収録の 241 枚とは時間の進め方が異なる。

#### 計測区間と追加メモリ

`native,memory-profiling` の `--mode baseline --memory --no-vsync --warmup 241 --frames 482` で 3 経路を計測。
最後の提示までと回収までの両区間で上と同じヒープ・VMA・ネイティブ資源・記述子の操作は 0、あふれなし、退役待ちは 0 B。
C のリセットは D3D12 が 964 ＋ 0、Vulkan が 1,203 ＋ 6。B と C の登録容量は各 36,598,344 B。
CPU の準備領域と毎回の転送量は各 49,260 B（48 ＋ 5 × 12 ＋ 128 × 96 × 4）。60 Hz なら毎秒約 2.96 MB。
2 フレーム分のキャッシュ増分は両 API で 98,520 B。D3D12 は B 108,580,704 → C 108,679,224 B、Vulkan は 106,737,504 → 106,836,024 B。

#### 1 フレームあたりの時間

`cargo sashiko --project verification/scenes/frame profile run env-rain-gi --assets $assets --api d3d12 --mode frame --no-vsync --frames 723 --warmup 241 --output $out --json` の API、プリセット、出力先を変えた。
640×360、Release、CPU 割り当ては OS 自動、SSR 有効。予熱 1 周、計測 2 周（482 枚）、ABC・CBA・BCA・ACB・CAB の順。
各回の p50 / p95 / p99 の中央値で、単位は ms。DDGI は `DDGI` を含むパスの GPU 時間をフレームごとに合算し、転送も含めた。
GPU 全体は提示を除く Graph。CPU の `rain_update` は水分・粒子・音声・濡れ連動の準備を含み、ブロックやプリエンプションも経過時間に入る。

| API | 計測 | A 環境マップ | B 固定 DDGI | C 濡れ連動 |
|---|---|---:|---:|---:|
| D3D12 | GPU 全体 | 0.824 / 1.149 / 1.174 | 0.954 / 1.304 / 1.328 | 1.241 / 2.963 / 3.072 |
| D3D12 | DDGI | — | 0.138 / 0.237 / 0.258 | 0.183 / 0.365 / 0.382 |
| D3D12 | CPU 降雨更新 | 0.440 / 2.058 / 2.715 | 0.493 / 2.079 / 2.565 | 1.102 / 2.190 / 2.734 |
| D3D12 | 提示間隔 | 1.704 / 7.026 / 8.872 | 1.837 / 7.358 / 8.637 | 4.672 / 7.531 / 9.148 |
| Vulkan | GPU 全体 | 0.730 / 1.099 / 1.146 | 0.988 / 1.368 / 1.394 | 0.961 / 1.370 / 1.393 |
| Vulkan | DDGI | — | 0.121 / 0.165 / 0.371 | 0.129 / 0.177 / 0.389 |
| Vulkan | CPU 降雨更新 | 0.687 / 2.922 / 3.190 | 1.637 / 2.936 / 3.360 | 0.637 / 2.901 / 3.240 |
| Vulkan | 提示間隔 | 2.007 / 6.982 / 7.705 | 4.705 / 7.276 / 8.222 | 2.050 / 7.266 / 8.112 |

DDGI の p95 の増分目標を 0.10 ms 以内とした。中央値の差は D3D12 が **+0.128 ms** で目標を超え、Vulkan は **+0.012 ms**。
B → C の追跡パス単独の p95 は 0.036 → 0.114 ms と 0.024 → 0.025 ms。C のマスク転送は各 0.011、0.008 ms。
D3D12 の 5 組目では影、霧、時間 AA も同時に遅くなった。再試行回数と CPU 時間の変動が大きく、GPU 全体の差からマスク処理単独の費用は求められない。

CPU の条件を揃えた追加計測では同じコマンドに `--cpu performance-cores` を加え、`--warmup 723 --frames 1205` として 3 周予熱した。BC・CB・BC・CB・BC の順。
`profile compare` で各条件内の差はプリセットと `--scene` の値だけだった。全 50 回とも 482 枚すべてで CPU と GPU の時刻が対応した。

| API | 計測 | B 固定 DDGI | C 濡れ連動 | p95 の増分 |
|---|---|---:|---:|---:|
| D3D12 | GPU 全体 | 0.912 / 0.963 / 0.976 | 0.914 / 0.965 / 0.978 | +0.002 |
| D3D12 | DDGI | 0.137 / 0.187 / 0.202 | 0.139 / 0.190 / 0.204 | +0.003 |
| D3D12 | CPU 降雨更新 | 0.187 / 0.221 / 0.260 | 0.191 / 0.226 / 0.283 | +0.005 |
| D3D12 | 提示間隔 | 0.948 / 1.040 / 1.191 | 0.949 / 1.040 / 1.204 | +0.0004 |
| Vulkan | GPU 全体 | 0.893 / 0.957 / 1.097 | 0.899 / 0.965 / 1.102 | +0.008 |
| Vulkan | DDGI | 0.122 / 0.159 / 0.199 | 0.129 / 0.166 / 0.205 | +0.007 |
| Vulkan | CPU 降雨更新 | 0.191 / 0.244 / 0.323 | 0.200 / 0.252 / 0.327 | +0.008 |
| Vulkan | 提示間隔 | 1.158 / 1.233 / 1.327 | 1.165 / 1.239 / 1.284 | +0.006 |

追加計測での DDGI の p95 の差は 5 組すべて D3D12 で 0.0020〜0.0031 ms、Vulkan で 0.0063〜0.0076 ms に収まった。
CPU 割り当てと予熱時間の両方を変えたため、どちらの影響かは分離していない。既定の実行条件は変更していない。
この比較は軽量シーンの計測値であり、谷での費用は未測定。

<a id="prepared-wind"></a>

## 固定地点の天候と風

`sashiko-h0nu.7.11`。Windows x64、Core i5-14600KF、GeForce RTX 3060（32.0.16.1088）、Release、CPU の割り当ては OS 自動。
[共通の入力](../../crates/sashiko-environment/tests/queries.rs)は 40×25 地点、シード 42、移動する雨域、局所気象と谷筋を含む。
`cd28194e` に同じ計測の逐点ループを載せた版と、[空間位相を準備する版](../design/environment.md#風と費用)を順番を逆にしながら 10 組測定した。
予熱 120 tick の後に 7,200 tick。初回の地点準備は除く。各欄は各回の統計値の中央値（µs）。

| 操作 | p50 | p95 | p99 |
|---|---:|---:|---:|
| スナップショット | 0.30 → 0.80 | 1.50 → 1.50 | 2.45 → 1.65 |
| 1,000 地点 | 62.75 → 49.75 | 314.95 → 83.45 | 378.30 → 96.35 |
| 風と雲の定数準備 | 0.10 → 0.15 | 0.25 → 0.25 | 0.55 → 0.30 |

地点照会の p95 は全 10 組で短縮。範囲は 207.9〜330.0 → 24.7〜87.4 µs で、固定地点では暫定目標 200 µs を下回った。移動地点は空間位相を再利用できず、逐点評価する。
現行版での再測定は `cargo xtask test --release -p sashiko-environment --test queries query_cost -- --ignored --exact --nocapture`。環境変数 `SASHIKO_QUERY_BENCH` で `scalar`、`fixed`（既定）、`moving`、`wind`、`weather` を選ぶ。
現行版で先頭のモードを毎回変え、5 種類の処理をそれぞれ 5 回測った。p95 中央値は気象のみ 25.3 µs、風のみ 227.2 µs、逐点 347.9 µs、移動点の一括処理 309.0 µs、固定点 83.7 µs。風の計算が大きい。各値は別々の実行なので単純に足し合わせられない。

### 速度の誤差と再現性

CPU テストで同じ時刻を再評価した結果は一致した。逐点計算に対する固定点の速度差は最大 0.000003845 m/s、各地点の気象は一致。
7,201 tick の地点評価、水深の保存・復元と補間を含め、準備後のヒープ操作は 0 回。

実機では共通の `environment.hlsli` の `wind_at` を計測用 Compute から呼び、上記の 1,000 地点と追加の 408 サンプルを読み戻した。
象限境界の 387 地点は X = (kπ/2 + δ)/0.31（k は −64〜64、δ は 0 と ±0.00001、Y と Z は 0）。
残る 21 サンプルは X = 2,400、−2,500、10⁴、−10⁵、10⁶、−10⁷ m を順に反復し、Y = 3、Z = 0.11 × |X| とした。
各地点で 0〜7,200 tick を 225 tick 間隔で評価。DXC `cs_6_0 -O3`、Vulkan は `-spirv -fspv-target-env=vulkan1.1`、1 群 64 スレッド、22 群で速度を `float4` に書いた。表は GPU に対する最大速度差（逐点 → 固定、m/s）。

| 地点 | D3D12 | Vulkan |
|---|---:|---:|
| 通常の 1,000 地点 | 0.00005002 → 0.00005002 | 0.00003841 → 0.00003841 |
| 象限境界とその前後 | 0.00005504 → 0.00005504 | 0.00004076 → 0.00004076 |
| X の絶対値 10⁴ m | 0.000735 → 0.000735 | 0.000774 → 0.000774 |
| X の絶対値 10⁷ m | 0.6663 → 0.6663 | 0.5862 → 0.5862 |

遠方では GPU と CPU が単精度の角度を求める段階ですでに差がある。空間位相が大きいときは従来の直接計算に戻す。遠方での CPU・GPU の一致は保証しない。

### 軽量シーンの描画準備

[雨のシーン](#rain-scene)の `WaterGrid::advance` で 40×31 地点を評価した。
比較用には `PreparedPoints::sample_into` の直接評価の分岐を常に選ぶ版を作り、通常版と同じ Release 設定、素材、シード、入力で比較した。
コマンドは `cargo sashiko --project verification/scenes/frame profile run env-rain --assets $assets --exe $exe --api $api --mode frame --warmup 241 --frames 723 --no-vsync --output $out --json`。
640×360、1 周予熱後に 2 周。全試行とも 482 枚の CPU・GPU が対応した。
各 API で実行順を毎回入れ替えて 4 組ずつ、さらに `--cpu performance-cores` を追加して各 4 組ずつ収録。後者では予熱前にプロセスの CPU マスク 0xfff が適用された。
16 組の `profile compare` で各組の条件差は空。各回の統計値の中央値、最大のみ全試行の最大。矢印の左は逐点、右は固定地点。

| CPU の指定・API | 格子 p50（µs） | 格子 p95（µs） | 格子 p99（µs） | 最大（µs） | p95 短縮 | 雨全体 p95（ms） |
|---|---:|---:|---:|---:|---:|---:|
| OS 自動・D3D12 | 62.0 → 28.1 | 353.9 → 109.9 | 575.6 → 158.8 | 2,339 → 345 | 4/4 | 2.35 → 1.67 |
| OS 自動・Vulkan | 62.4 → 23.2 | 344.2 → 139.6 | 606.3 → 254.8 | 1,519 → 1,222 | 3/4 | 2.72 → 1.87 |
| 高速コア・D3D12 | 8.9 → 11.6 | 37.1 → 18.2 | 43.7 → 25.4 | 94.7 → 63.8 | 4/4 | 0.244 → 0.240 |
| 高速コア・Vulkan | 8.9 → 11.4 | 35.9 → 16.7 | 55.9 → 31.0 | 139.1 → 72.6 | 4/4 | 0.256 → 0.225 |

| CPU の指定・API | GPU p95（ms） | 提示間隔 p50（ms） | p95（ms） | p99（ms） | 最大（ms） | 16.67 ms 超 |
|---|---:|---:|---:|---:|---:|---:|
| OS 自動・D3D12 | 2.22 → 0.89 | 3.73 → 3.24 | 7.40 → 5.58 | 9.38 → 7.30 | 17.05 → 13.99 | 1 → 0 |
| OS 自動・Vulkan | 1.01 → 0.94 | 3.17 → 1.22 | 6.72 → 5.31 | 7.96 → 7.07 | 19.41 → 14.67 | 1 → 0 |
| 高速コア・D3D12 | 0.77 → 0.76 | 0.75 → 0.75 | 0.87 → 0.92 | 1.07 → 1.24 | 1.57 → 1.90 | 0 → 0 |
| 高速コア・Vulkan | 0.86 → 0.77 | 0.97 → 0.97 | 1.04 → 1.04 | 1.16 → 1.16 | 2.49 → 3.75 | 0 → 0 |

格子は `rain_grid`、雨全体は受け面、粒子、画像生成、音を含む `rain_update`。水面画像の生成は高速コアでも p95 約 0.18 ms を占めた。
格子の p95 は 16 組中 15 組で短縮し、固定地点に採用した。高速コアでは格子の p50 が約 3 µs 増えた。
OS 自動では同じ逐点版の Vulkan でも提示間隔 p95 が 1.64〜7.56 ms と変動した。高速コアでの D3D12 の提示間隔は p95 がやや増えており、フレーム全体の高速化は結論づけない。
同じ入力で通常描画の 12 枚を各 API 内で比較すると D3D12 は全 PNG が一致。Vulkan は 113 枚目の 3 画素に最大 1 階調（8 bit）の差があった。谷での実測は未実施。

## プロジェクトの発見・素材変換・実機操作

`sashiko-k29c` の統合確認。基準は `218cf96a`、移行後は `8c525d64` のプロジェクト設定と統合 CLI。Windows x64、Rust 1.99.0 MSVC、Python 3.11.9、GeForce RTX 3060、ドライバー 32.0.16.1088 を使用した。手順は[ゲームプロジェクトと CLI](../guides/projects.md)。配布 SDK を独立環境へインストールする受入は今後の作業。

- 谷の `src/` からの自動選択と、別プロジェクトへの明示指定を確認した。`inspector-door` の通常実行で 69 tick 後に地下室の鍵を所持。`inspect --json` は初期停止状態を返し、同じ標準入出力接続で `hello`、`step` を送ると 2 tick へ進んだ。
- 音声デモを `cook` して `audio/tone.json` を確認。Animation Lab の `package` は Windows 用の ZIP（34,431,961 B）を作成し、ステージングした実行形式による `--check` と内容検査に合格した。
- 谷では固定した `source/` を出力先へ複製し、`cargo sashiko --project examples/echoes-of-the-valley package --output DIR --json -- --offline` を実行。Windows 用 ZIP（197,106,957 B）のマニフェストと各ファイルのハッシュ、全 1,317 項目の CRC を照合し、実行形式が `echoes-of-the-valley.exe` だけであることを確認した。
- `verification/hosts/jobs-web` の `package` に `-- --experimental-rayon` を渡し、`python verification/hosts/jobs-web/verify.py DIR --experimental-rayon --channel chrome` で確認。Workers と Rayon の計算結果が一致し、並列版と単一スレッド版の最終チェックサムはいずれも `3771654336`。
- 日本語と空白を含む作業ディレクトリに、独立した `[workspace]` を持つ小さな Cargo プロジェクトを作成。`GIT_CEILING_DIRECTORIES` を親に設定し、Git がルートを検出しないことを確認した。`CARGO_NET_OFFLINE=true` で、テキスト 1 件と `package.json` を出力する 1 ステップのグラフを使用。`cook` の実行ステップ数は初回 1、同じ入力で 0、内容変更後 1。`run` から初回のデータを、`package` が作ったディレクトリの実行形式から変更後のデータを読み出せた。ツールのビルドには Sashiko のチェックアウトを使用した。

### 描画品質の移行確認

同じ固定入力から谷をオフラインで再作成。1,235 ファイルのうち `CREDITS.txt` の素材への参照先 1 行だけが変化した。比較には同一の変更前素材を使用し、新規作成した一式は別途 Vulkan で検査した。

| 確認 | 結果 |
|---|---|
| D3D12、`qa quick`、640×360 | 前後とも 100 枚検査、失敗 0、未観察 0。16・36・56・76・100 枚目の PNG が完全一致。LOD 変化は 80 枚、最大は 59 枚目の 901 画素。前進 1.892 m、戻りのずれ 0.062 m |
| 確認候補 | 両方とも `REVIEW`。`reprojection_depth` 14 件と `reprojected_color_change` 5 件の記録がバイト単位で一致。16 枚目の画素 (12, 121) は `terrain/1/3` |
| `qa replay --from 36 --frames 2` と `qa compare` | 実行形式は異なり、操作・経路・API・素材・シェーダーが一致。比較 2 枚、スキップ 0、色・保存面・配置・状態の差 0、比較判定 `PASS`。36 枚目のプレビューを `qa diff` でも許容差 0 で照合 |
| Vulkan、`qa run step` | 検査 10 枚、保存 7 枚、欠落 0、`PASS`。カメラ切り替え直後の 4 枚目の (350, 275) は `no_history`、重み 0 |

PowerShell 7 から `cargo sashiko qa open step`（プロジェクトと出力を明示）で D3D12 のセッションを開いた。別々の呼び出しで `list`、`status`、`objects`、`preview`、`pick`、`step`、`capture`、`close` を実行した。日本語と空白を含む出力先でもプロセス終了を待たずに次の操作に進み、`close` と `broker.json` はともに `PASS`、5 枚検査、4 枚保存、欠落 0 枚だった。

`quick` 自体の経過時間は変更前 26.46 秒、変更後 31.06 秒。単発の統合確認であり、ビルドとの競合や実機負荷を統制した速度比較は行っていない。再生区間だけの一致を全 100 枚の生データの同一性や、候補の解消と解釈しない。

### フレーム計測の移行確認

`profile run NAME --api API --frames 240 --warmup 60` を CPU 設定 `system`、VSync 有効、1920×1080 で各 1 走行。`valley-tour` は D3D12、`forest-flight` は Vulkan。森林の追加入力は 102,400 本、5,461 ページで、`forest-trial.sfr` の SHA-256 は `ebe9b34ddcad7b8de91d384191e6842002093885fb3f0787939a0ceacdb649ca`。異なる API と経路の性能を比較する試験ではない。

| 経路・モード | 集計 | 提示間隔 p95 (ms) | GPU 対応数 |
|---|---:|---:|---:|
| 谷、baseline | 180 | 37.29 | 計測なし |
| 谷、frame | 180 | 37.93 | 180 |
| 森林、frame | 180 | 24.10 | 180 |
| 谷、frame とメモリ | 180 | 33.12 | 180 |
| 谷、Tracy 0.14.1 | 180 | 39.48 | 180 |

`summary`、`slow`、`frame`、`timeline`、`overview`、`breakdown` と `compare` を確認。谷で最長の 145 枚目は提示間隔 49.58 ms、GPU 12.26 ms。元の FrameReport を `profile index` で取り込み直しても対応数と p95 が一致した。谷の baseline と frame の条件差はモードのみ。森林飛行との比較では経路・API・ゲーム引数・追加ファイルを区別できた。Tracy で 120 枚目の `zones` と `callers RUN valley.draw` を検索できた。

谷の移動を含む計測では Rust 確保 64 回、解放 18 回を記録した。別に両 API で `--small --frames 720 --memory-start 480 --check-camp --mute` を実行。固定キャンプの最後の 240 枚は Rust と VMA のヒープ操作、ネイティブの生成・破棄、メモリと記述子の確保・解放がすべて 0 回。リセットは D3D12 960 回、Vulkan 1,200 回。移動中や終了処理はこの定常区間に含めていない。

<a id="visual-qa"></a>

## 「残響の谷」の画素と時間履歴の検査

課題 `sashiko-0uyo`。Windows x64、GeForce RTX 3060 12 GiB（610.88）、Rust 1.99.0、release ビルド。初版での実機確認は Vulkan と D3D12 を使い、`e8d708c1` で統合した。普段の下見を短縮した `531dbcf6` は D3D12 で確認した。実行時間には読み戻し、検査、保存が入る。通常プレイの性能とは別に扱う。[検証方針](../development/testing.md#image-regression)、[収録手順](../guides/visual-qa.md)、[画素と履歴の定義](../design/live-inspector.md#visual-qa)を参照。

### 入力と再現条件

[谷の素材](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/play.md#echoes-of-the-valley)は [`cargo sashiko` の素材変換](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/docs/guides/assets.md#残響の谷)で再生成できる。Python 3.11.9 と `examples/echoes-of-the-valley/pipeline/requirements.txt` の指定版を使用し、`sources.json` の 26 ファイルと Git LFS の原画・音源から空の作業先に展開した。`doctor` と `run.json` で素材を、`device.json` で実機設定を確認した。カメラの視野角は 58 度、ポスト処理は balanced、露出設定は −15.75～−10.0、TAA は等倍、太陽影は 1536×1536 の 4 カスケード。入力と表示は 1/60 秒刻み。

| 統合後の固定入力 | SHA-256 |
|---|---|
| ゲーム素材 | `b91906f4b4f3c81b2b6e1cf4b57e85d13f28d22f1bcb58c9f0debd4b19d5b0d4` |
| ワールド索引（`game/world/current` の内容） | `20e9f2b4e45cf7c463305b22e20d342cccec8772a3071987d626eaac31c29775` |
| Vulkan 外部シェーダー | `b7a09ae56cc9f659f29a19cd7560e9774acae322792c5a3a2582fe2d25f7900d` |
| D3D12 外部シェーダー | `46b53a5b189357e94095819a291990e3cda70b63ffb43d9599900ed333e712c5` |

### 短い歩行と 1 枚の再収録

`quick --api d3d12` をビルド・素材準備後に起動した。PowerShell の `Stopwatch` で CLI 起動から結果の JSON を読み取るまでを計り、実行先の全ファイルの長さを合計した。これはこの機材での一例である。

| 条件 | 実時間 | 検査枚数 | 連続する比較 | 原寸の保存 | 保存量 |
|---|---:|---:|---:|---:|---:|
| `quick`、640×360 | 31.37 秒 | 100 | 99 組 | 0 枚 | 全ファイル 3,335,882 バイト（3.18 MiB） |
| `replay RUN --from 59 --frames 1 --extent 1920,1080` | 59.26 秒 | 59 | 58 組 | 1 枚 | 画像と配置表 181,694,455 バイト（173.28 MiB） |

- `quick` は実際のプレイ入力で静止、前進、後退を行った。16 枚目から 56 枚目の水平移動は 1.892 m、100 枚目の開始位置からのずれは 0.062 m。16、36、56、76、100 枚目には木・樹群の配置がそれぞれ 116、116、119、117、116 件、地形が 19、18、18、18、19 件映った。原寸の代わりにこの 5 時点の表示 PNG と観測情報を残した。
- `timeline RUN --from 17 --peak lod_changes --limit 1` の最大値は 59 枚目の 901 画素だった。17 枚目以降、前回と同じ配置で LOD が変わった画素があったのは 80 枚。ディザーによる変化も数える。下見の技術的な違反と未観測項目は 0。確認候補は深度の変化 14 件と表示色の変化 5 件で `REVIEW`。下見の範囲は開始地点付近に限られる。
- 再収録は、同じ歩行を最初に試した記録（29.42 秒）を使った。最終版の下見と全 100 枚の記録（処理時間を除く）、5 枚の PNG が一致した。1080p に変えて先頭から再生し、59 枚すべてで時計、プレイヤー位置、視点と向きが下見と一致した。確認候補 7 件、技術的な違反と保存漏れ 0 件。入力と時刻が同じでも解像度により LOD 変化は 13,308 画素になった。
- 1080p の `objects RUN --frame 59 --prefix forest/ --limit 1` と `inspect` で、(75, 210) は `forest/generated/16928114968433427165`、LOD 3、TAA 重み 0.923、太陽影の参照なし。`--prefix terrain/` で選んだ (465, 766) は `terrain/2/4`、LOD 0、太陽影のカスケード 0、可視率 1。TAA は (464, 767) のモーションを参照し、重みは 0.909。

通常の `open --api d3d12` は最初の 1 枚で停止した。`list --session` で確認した経路は `play` のみ。1 枚進めて閉じると `PASS`、原寸の保存は 0 枚だった。下記カット試験の `--save 4,5 --only --limit-mib 128` で保存した 2 枚は、`e8d708c1` と全画像、配置表、操作列が一致した。

### 操作と再生

[カメラカットの TOML](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/qa/step.toml) を `run --scenario` で実行した。640×360、10 枚を検査し、両 API で 7 組の時系列を比較、2～5、7～9 枚目を保存した。1、4、8 枚目は履歴がなく、カットを入れた 4 枚目は 230,400 画素すべてで `no_history`、実効重み 0。5 枚目の重みは平均 0.492 に戻った。いずれも `PASS`。

両 API の 5 枚目で `list` の全 20 ビューを `inspect` と `texel` で確認した。太陽影 4 面は 1536×1536、ほかは 640×360 の格子で画像と画素値を取得できた。4 枚目では `previous` と `previous_statistics` に対する問い合わせがともにエラーを返し、存在しない履歴は表示しなかった。

2 枚目に `objects --frame 2 --prefix forest/stand --limit 1` で遠景を調べると、両 API で (139, 78) を含む 1,489 画素を LOD 5 の樹群が覆っていた。`members` には元になった 18 本の配置があり、先頭は `forest/generated/293223222086407088`、樹種の原型は 47。合成後の 1 画素がどの 1 本に由来するかは区別できない。

同じ API 内の再現性と、API 間の一致は区別する。Vulkan と D3D12 の上記 7 枚を `compare` すると、配置表は全件一致し、色は 7 枚とも差があった。線形 RGB 8 bit のチャンネル当たり平均絶対差はフレームごとに 0.0078～0.0191、最大差は 4 枚目の 75。比較は `REVIEW` として差を報告した。

同じ TOML で `open` し、[対話例](../guides/visual-qa.md)の操作を別々の CLI 呼び出しから行った。`list --session` で機能を取得し、`status`、`preview`、`objects`、`texel`、`pick` を停止したまま実行できた。2 枚目の (350, 275) で選んだ `terrain/2/4` は 3 枚目に LOD 1、143,416 画素。仮想キーとカメラ変更後も追跡できた。`resume` と `pause` の後、同じウィンドウで `recapture --from 3 --frames 3` を実行。各 API 内で元の 3～5 枚目と再収録を `compare` すると、操作列と全画像、配置表が一致した。4 枚目はカットのため、両方とも前回履歴の 2 面を持たない。元にだけ保存した 2、7～9 枚目は `skipped` に入り、比較全体は `REVIEW` になる。

保存枠を `run --scenario examples/echoes-of-the-valley/qa/step.toml --limit-mib 164` で絞ると、両 API で 10 枚を検査し、2～4 枚目を保存、5、7、8、9 枚目が不足し、終了コード 2、`UNVERIFIED` となった。`replay RUN --missing --limit-mib 1024` で不足した 4 枚だけを回収し、`replay RUN --from 2 --frames 3` で先の 3 枚を再取得した。元の 7 枚とそれぞれの共通部分を比較し、全画像、配置表、操作列が一致した。

### 統合時の確認

`--visual-qa` と `--user`、`--layout`、`--frame-thread`、`--tour`、`--qa-dir`、`--editor`、`--shot`、`--review-session` の各組み合わせを試し、出力先を作る前に起動を拒否した。別の CLI から送った `world.edit` も拒否され、その後のコマ送りと追跡は続けられた。停止中の `objects --prefix forest/stand/ --lod 5` は、両 API とも保存画像の照会と一致した。

`6608ab09` のフレームスレッド設定と D3D12 の提示処理を統合して素材を再生成すると、`package.json` が加わり、`alphabet.txt` と `glyphs.rgba` が変わった。ほかの 1,232 ファイルは同じだった。両 API で通常・開発用検証ありの同じ構成同士を比べると、カット試験で保存した 7 枚の全画像と配置表が統合前後で一致した。素材のハッシュが変わった比較は `REVIEW` になった。

自動露出が実時間に従うと、対話操作で止めた時間が再生結果に影響した。検証セッションで `Frame::set_display_delta` に 1/60 秒を渡し、タイトル画面の雲も固定 tick に従わせた。タイトル画面で入力のない 10 枚を連続で進めた場合と 2、3 枚目でプレビューや状態を照会した場合を `compare` し、各 API 内で全画像、配置表、操作列が一致した。

#### 既存の入力テープ

[入力の受入シナリオ](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/inspect/valley.py)で新しいテープを作った。下の `$qa`、`$taskRun`、環境変数は[操作ガイド](../guides/visual-qa.md)と同じ。`$hostExe` は `visual-qa` ビルドで、`$tapeDir` は新規の出力先。

```powershell
$hostExe = Join-Path (Split-Path -Parent $qa) 'echoes-of-the-valley.exe'
$tapeDir = Join-Path $taskRun 'input'
python -B examples/echoes-of-the-valley/inspect/valley.py $hostExe $tapeDir
@'
game = "valley"
route = "play"
extent = [640, 360]
warmup = 0
frames = 173
save = [[13, 13], [44, 44], [52, 52], [126, 127], [131, 131], [173, 173]]
save_events = false
limit_mib = 1024
'@ | Set-Content -Encoding ascii "$tapeDir/script.toml"
& ./xtask/verify/exclusive_work.ps1 -Issue $env:SASHIKO_QA_ISSUE -Work {
    & $qa run --scenario "$tapeDir/script.toml" --tape "$tapeDir/tape.json" --api vulkan
}
```

`--api d3d12` でも同じテープを実行した。CPU での再生は開始前を含む 8 地点で状態が一致した。実機の両 API では、23 イベントの入力で 173 枚を検査し、歩行、ジャンプ、回避、一時停止、設定変更を経て再開した。`checks.json` で tick が 1 以上の 7 地点と `samples.ndjson` の `info.clock`、`info.state.player` を比較し、時計と位置の差は 0 だった。どちらも技術的な違反と保存漏れが 0 件、確認候補は色変化 12、深度 9、太陽影 4 の計 25 件だった。

### 検査機能の確認

`e8d708c1` の 6 パッケージの release 試験は 341 件成功（明示実行用 109 件を除く）。CLI と保存条件を変えた `531dbcf6` では `cargo test --locked --release -p sashiko-qa-core -p sashiko-qa-cli` で 30 件成功。`cargo fmt --all -- --check` と関連パッケージの Clippy、エージェント用スキルの形式検査も成功した。[合成フレームの試験](../../tools/crates/sashiko-qa-core/tests/evidence.rs)では、モーション、色、深度、影、履歴に個別の異常を与え、検査名と座標を確認した。例えば同じ場所に不正なモーションと非有限の色があれば両方を報告する。シャドウマップが偶然画面と同じ解像度でも、深度テクセルに画面上の物体 ID を付けない。静止した輪郭に 0.75 画素のジッター差を与えたときは、解決後の色差が 0 になる。

Vulkan SDK 1.4.341.1 の `python -B xtask/shaders/regenerate_standard.py --sdk C:/VulkanSDK/1.4.341.1 --verify` で品質収録用の 9 種を含む 246 モジュールを再生成し、照合に成功した。`python -B xtask/shaders/verify_pipeline_manifest.py` と Naga 30.0.0 を使った `python -B xtask/shaders/webgpu.py --validate-packaged` でも、索引と配布用 WGSL 209 モジュールを確認した。WebGPU はこの収録機能の対象外。

### 描画への影響

通常プレイ用の `desktop`、画面収録用の `capture`、従来の検査用の `qa,capture` と `visual-qa` を `cargo tree -p echoes-of-the-valley -e normal --format '{p} {f}' --features <構成>` で比較した。画質検査ライブラリ（現 `sashiko-qa-core`）と `sashiko-renderer-pbr/quality-capture` を含んだのは `visual-qa` だけだった。機能を有効にしない `capture` ビルドで、変更前後の `--assets GAME --user NEW_PATH --mute --tour --frames 4 --shot FILE.png --at 1` を照合した。Vulkan では `--vulkan` を加えた。各 API 内で先頭画像の SHA-256 は一致した。

`echoes-of-the-valley/visual-qa` だけの構成と、`echoes-of-the-valley/development-validation` を追加した構成で、カット試験をそれぞれ実行した。両 API とも 10 枚で `PASS`。開発用検証ありでは、終了時に Vulkan の Core と同期検証、D3D12 の Debug Layer、GPU-Based Validation と破棄の確認が有効で、警告・エラーがないことを監視結果から確認した。通常構成ではネイティブ検証を無効指定した。外部からの検証レイヤー注入の有無は未確認。

両構成の保存 7 枚を `compare` すると Vulkan は全項目一致した。D3D12 では 7 枚中 6 枚で差を検出した。差は画像ごとに 1～2 画素で、比較は `REVIEW` になった。表示色では 5 枚目の (301, 60) だけに差があった。`texel` で調べると、`scene` の緑は 0.6005859375 と 0.60107421875、`color` の緑は 102 と 103 だった。9 枚目の (477, 99) は `clamped` の有無が異なり、履歴重みはどちらも 0.5。配置表、物体 ID、深度、モーション、太陽影の各面はすべて一致した。

[ウィンドウ収録の試験](../../crates/sashiko-renderer-pbr/tests/window_capture/quality.rs)では、霧と太陽影を有効にして手前の 2 物体に相補的な LOD 被覆を指定し、背後の物体、動き、カット、リサイズ時の読み戻しを調べた。両 API で通常の色・深度と品質収録時の色・深度が全画素で一致した。開発用検証を無効にした準備後の 6 描画ずつでは、回収まで Rust のヒープ操作、VMA ホスト操作、描画リソースの作成がすべて 0。再利用時の `NativeEvent::Reset` は Vulkan が 30 回、D3D12 が 24 回で、通常収録と品質収録で同じ回数だった。検査ホストの画像保持、解析、PNG、ファイル書き出しは測定外。

この読み戻し処理に変更がある場合、該当する試験は `cargo test --locked --release -p sashiko-renderer-pbr --features quality-capture,vulkan,d3d12,memory-profiling --test window_capture -- captured_presenter_input --ignored --test-threads=1 --nocapture`。コンテンツの見た目を変えるときは[対象箇所の前後比較](../development/testing.md#image-regression)を使う。

<a id="crate-integration"></a>

## クレート再配置後の実行確認

### 谷の比較条件（`sashiko-v9xs`）

再編前の谷では岩の自動 LOD に必要なプログラムが足りず、追加すると Raster の初期容量を超えた。
[近景と遠景の検査](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/tests/materials.rs)は CPU だけで実行できる。`cargo test --locked -p echoes-of-the-valley --no-default-features --test materials` と、`--features desktop` を追加した場合の両方で確認した。各 API の既存 155 ステージは同一で、通常・画質検査用に計 24 ステージずつ追加した。
Vulkan で Forward+ と Visibility Buffer を起動すると準備中に最大 80 件を使った。固定枠を 64 から 96 に変更し、開発検証を有効にして上限超過時の巻き戻しを実機で確認した。

基準版はこの起動修正を加えた `7517799b`、比較対象は再編を統合した `37a55482` を起点に検証を進めた作業ツリー。Windows 11 x64、GeForce RTX 3060、同じ谷のクック結果を使用した。D3D12 の play、occlusion、weather は再編側の `checkout_dirty` が真。シナリオ、GPU、ドライバー、描画設定、素材とシェーダーのハッシュは両版で一致した。以降の `qa` と `profile` は `cargo sashiko --project examples/echoes-of-the-valley` に続けて、各回別の出力先を指定する。

#### 依存関係とビルド

[依存境界](../development/repository.md#crate-boundaries)を `cargo xtask check deps` で検査した。
`cargo tree --locked -e normal,build -p echoes-of-the-valley --features <構成>` で 21 構成を確認。既定、desktop、capture、計測、開発検証など 14 構成で制作クレートは 0 件。editor は 2 件、review-cli・review-studio・review は各 3 件、qa は 1 件、visual-qa は 2 件。audio-review はゲーム固有の WAV 出力を使う。
[最小ゲーム](../../verification/hosts/standalone/main.rs)は空白と日本語を含む課題の出力先で別ワークスペースに分けた。[検証スクリプト](../../verification/hosts/standalone/verify.py)でランタイム側全体の検査、ゲームからの地形読み込み・移動・解放、デスクトップ構成の検査をオフラインで実行した。配布 SDK のインストールは対象外。
[3 区画の往復例](../../crates/sashiko/examples/open_world.rs)も同じ保存先で 2 回実行し、いずれも帰還した。鍵の新規取得は初回に 1 個、再起動後は 0 個だった。

Windows の release 試験と同じ `vulkan,d3d12,presentation,development-validation,graph-diagnostics` で `cargo tree --no-default-features --format "{p}|{f}"` の出力を比較した。レンダラー側だけ `sashiko-renderer-pbr/shader-inventory` を補い、分割後の 2 件と 49 件の各パッケージで一括実行時と同じ機能が有効になった。

`cargo build --locked --offline --release -p echoes-of-the-valley --bin echoes-of-the-valley --features desktop` の初回と直後の再実行。依存は取得済みで、版ごとに空の `CARGO_TARGET_DIR` を指定した。各 1 回の観測で、ビルド時間にはホスト側の負荷も影響する。

| 計測 | 基準版 | 再編後 |
|---|---:|---:|
| 初回 | 33.48 秒 | 29.68 秒 |
| 再実行 | 0.18 秒 | 0.17 秒 |
| 通常版の実行ファイル | 13,132,800 B | 13,006,336 B |

[シェーダーの照合](../development/shaders.md#sample-cook)では、標準プログラムの登録済み 250 件のバイナリハッシュと WebGPU の出力が一致した。時間方向の解決処理にある QA 定数の参照先を直したため、HLSL のソースと WebGPU の入力ハッシュだけを更新した。クックした材質はネイティブの各 API で renderer 307、frame 18、谷 179、植生 40 ステージ。[合成材質](../../crates/sashiko-renderer-pbr/tests/material_graph/)は Vulkan と D3D12 各 50、WebGPU 22 ステージ。照合ファイルは Windows でも LF で保持する。

#### 操作記録と画面

`SaveSlot` で `Progress`（橋を解放、地点 4）と [Layout](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/src/valley/layout.rs) を両版で保存し、互いの版で読み込んだ。地形は (50, 190) を中心に半径 8 m、強さ 2 m の盛り上げ、配置物は低木と岩の 2 件。進行データ 190 B と地形 45 点を含む配置データ 3,734 B がそれぞれバイト単位で一致した。相手の版の保存先を `--headless --user <dir> --layout --record <file>` で指定した場合も、全目標を達成して帰還し、入力記録は同一だった。

- 谷の `--headless --assets <game> --record <file> --weather day --weather-at 09:35 --weather-speed 11 --weather-seed 1703` と、相手の版が保存した `--replay <file>` を実行した。全 4 回で 15,705 tick に全目標を達成して帰還し、41 区画を公開。進行記録と入力ファイルが一致した。入力の SHA-256 は `1b2724347b088789adcfe3f45b276279bc6e99edf536732dd4e6e29c46f7b3e1`。
- `--probe-world` で区画境界を含む 6 地点の標高と配置を照合した。天候 8 設定に対し `--weather-at 13:20 --weather-seed 4071 --probe-weather 25 2 184` の出力が風速・気温・湿度を含めて一致した。

`qa run <シナリオ> --assets <game> --api <api> --output <dir>` の結果。両版で失敗と欠落はすべて 0 件。再編前後の同じ API で、保存した計 49 組の PNG がバイト単位で一致した。

| シナリオ | API | 検査フレーム | 保存枚数 | 判定 | 確認候補の内訳 |
|---|---|---:|---:|---|---|
| step | Vulkan | 10 | 7 | PASS | なし |
| step | D3D12 | 10 | 7 | PASS | なし |
| play | D3D12 | 60 | 6 | REVIEW | 再投影後の深度 2 |
| occlusion | D3D12 | 40 | 22 | REVIEW | 再投影後の深度 5、色 5 |
| [weather](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/qa/weather.toml) | D3D12 | 7,201 | 7 | REVIEW | 再投影後の深度 1,798、日照の変化 2、色 1 |

play は既定の 1 GiB では 15 枚目を保存できず、play と occlusion の比較には両版とも `--limit-mib 3072` を使用した。weather は途中でウィンドウのサイズが変わった試行を除外し、最初から撮り直した。weather の全 7,201 フレームで表示・描画・履歴が 640×360、履歴の初期化は 1 枚目のみ。
単独の収録で `REVIEW` となった 3 シナリオを、再編後の `qa compare <基準版の収録> <再編後の収録>` で比較すると、すべて `PASS` だった。保存した 35 組で色、検査面、配置表、オブジェクトの画素に差はなく、比較のスキップも 0 件。指摘内容は全件一致した。フレーム記録の差は `submitted_ms` のみ。

`frames/*.png` をファイル名順に連結した SHA-256 を使うと再照合できる。

- Vulkan step は `b5c71d57185c1992ed0072a9ffeb3e6a1ff88662ebbf0a77a42839b7fd3feb40`。
- D3D12 step は `00df6ae7f5aa3f5090277c3bac55b168b9ccd432877608404d4c78e3e2adc4a5`。
- D3D12 play は `9d33aa36b83d0d242f38def2a8fcaad31581f80e4180f88eb5d768dc9b5aca77`。
- D3D12 occlusion は `d1462755903f12c5e3da7ad23ef213dcfd193689092fffa36c5069a92d012565`。
- D3D12 weather は `bb730e64545e42397508cf54a236d136315d24ffede945861c371a142fd690ca`。

#### 配布と起動

[谷のパッケージ作成](../guides/packaging.md)を、取得済みの入力で `--offline` を付けて実行した。通常の ZIP は 204,881,138 B、`--with-editor` は 210,487,843 B。別々に展開して各ファイルを `sashiko-package.json` と照合した。アプリ本体、素材、同梱通知など共通の 1,704 件は同一で、追加されたのは `valley-editor.exe` だけ。開発用の環境変数を外し、両方の実行ファイルで基準版の記録を `--headless --replay` で再生して 15,705 tick での帰還を確認した。

展開先のゲームに `--tour`、配置エディタに `--editor`、両方に `--user <dir> --small --mute --frames 120` を指定して起動と終了を確認。通常版は `--editor` と `--inspect-stdio` を拒否した。開発環境の `run --assets <game> --json -- --user <dir> --frames 120 --tour --small --mute` は 120 tick、地形 6 区画の設置まで実行した。

#### ワークスペースと実機

Windows で `cargo test --locked --release --tests --workspace --no-default-features --features vulkan,d3d12,memory-profiling` を実行し、1,264 件が合格した。`development-validation,graph-diagnostics` を加えると 1,278 件が合格した。いずれも失敗 0、対象外 295 件。テスト内で別プロセスから呼ぶ `package_reader` は重複計上していない。
谷の `editor` で 82 件、`qa` と `review-studio` は編集・検査用のライブラリや CLI を含めて 102 件が合格した。配置の取り消し・やり直しと再読み込み、地形の境界を含む。`qa,review-studio` の [review 統合試験](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/tests/review.rs) 16 件で部分採用、競合、公開中の旧版保持、中断からの復旧を検査した。[シーン編集ホスト](../../verification/hosts/scene-editor/verify.py) の検査も合格した。

Vulkan と D3D12 は `SASHIKO_MATERIAL_FIXTURE` に[合成材質を用意](../development/shaders.md#sample-cook)し、上の 2 構成で `-- --ignored --test-threads=1 --nocapture` を指定した。各構成で `sashiko-renderer-pbr` の `material_graph` 6 件（材質・動き・静止画）、`acceleration` 6 件（更新、DDGI、規模別の記録）、`sashiko-renderer-core` の [frame_memory](../../crates/sashiko-renderer-core/tests/frame_memory.rs) 4 件、計 32 件が合格した。定常区間は各構成で CPU 24 回、両 API のバッファと Vulkan の画像が各 48 回。回収までのヒープ操作と描画資源の生成・破棄はいずれも 0 件だった。

谷の [カメラ復帰と選択](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/tests/review_gpu.rs) は `SASHIKO_REVIEW_ASSETS` にゲーム素材、`SASHIKO_REVIEW_OUTPUT` に新規の出力先を指定し、`cargo test --locked --release --no-default-features -p echoes-of-the-valley --features review,development-validation,memory-profiling --test review_gpu -- --ignored --test-threads=1` で実行。Vulkan、D3D12 で 12 枚ずつ撮影した。最初の視点で岩・木・地形の選択と遠景の編集制限を検査し、カメラを戻した 4 組で色と選択表の一致を確認した。再編前後の同一 API で比較すると、全 24 組の `color.png`、`selection.bin`、`frame.json` がバイト単位で一致した。

両 API の選択表を比べると、両版とも `0007` の (734, 382) だけ木の縁で選択対象が異なった。D3D12 は `tree-01`、Vulkan は地形で、格納した地面の深度は同一。

[編集画面の実機試験](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/src/desktop/review/studio/tests.rs) は上のコマンドで `--test review_gpu` を `--lib <試験名>` に置き換え、`SASHIKO_REVIEW_API` に `d3d12` または `vulkan` を指定した。開発検証とメモリ計測ありの D3D12 で `integrated_review` は初回描画に基準版 307.93 秒、再編後 275.66 秒かかった。各 1 回で、いずれも撮影要求の提出前に 100 秒の制限を超えた。[以前の記録](vegetation.md#froxel)と同じく、初回描画を下記の `sashiko-okc7` で再調査した。

開発検証とメモリ計測ありの Vulkan では、標準の谷（樹木 2,094 本）の `integrated_review` 初回撮影中に Windows のコミット余力が 3,200 MiB を下回り、監視側で試験プロセスを停止した。停止を判断した標本で余力 3,174 MiB、プロセス専用メモリ 16,665 MiB。約 100 ms ごとの監視で、ピークは未確認。この試行は未完了で、下記の予約量変更後に再試験した。

D3D12 は通常構成（`--features review`）で `integrated_review`、`terrain_review`、`froxel_review` がすべて合格した。最初の試験の初回描画は 49.53 秒。それぞれ 15、15、2 枚を保存し、編集案の比較・確定、地形や道の断面、水面の前後比較、公開した経路の読み直し、霧ありの画角変更・リサイズと撮影を確認した。

WebGPU は Chrome 159.0.8154.58、NVIDIA Ampere（フォールバック無効）。`cargo xtask verify webgpu --channel chrome`、`--material-fixture <dir>`、`--ddgi` をそれぞれ通常構成と `--development-validation` で実行。各構成で Runtime 4 件、材質と DDGI 距離場が各 1 件、計 12 件が合格した。

#### 計測とメモリ

`capture,frame-profiling,memory-profiling` の release 版で `profile run valley-tour --exe <exe> --assets <game> --api <api> --frames 240 --warmup 60 --memory --output <dir>` を実行。各回 180 枚の CPU と GPU 時刻が対応した。移動中は読み込みも行う。

| API | 版 | fps | GPU 平均 / p95 (ms) | 提示間隔 p95 (ms) | 登録済み資源の論理サイズ (B) |
|---|---|---:|---:|---:|---:|
| D3D12 | 基準版 | 59.67 | 11.23 / 12.53 | 17.11 | 420,489,248 |
| D3D12 | 再編後 | 59.66 | 11.92 / 13.35 | 17.28 | 420,489,248 |
| Vulkan | 基準版 | 56.16 | 11.53 / 12.73 | 31.63 | 420,489,248 |
| Vulkan | 再編後 | 59.67 | 11.37 / 12.47 | 16.98 | 420,489,248 |

表は各 1 回。D3D12 は基準版から測定し、両版で全 180 枚がフォーカスあり。Vulkan は再編後から測定し、再編後は全枚フォーカスあり、基準版は全枚なしのため、提示間隔や fps の差を再編の効果と判定できない。Rust の確保・解放は両版とも D3D12 で 132・38 回、Vulkan で 66・19 回。Vulkan の VMA ブロックは両版とも 81 個、1,681,040,384 B。

D3D12 では両版の開始順を入れ替えながら 3 組を追加した。全試行で 180 枚ともフォーカスがなく、初回の表とは分けて集計した。以下は各回の統計量の中央値と最小～最大。初回の GPU 平均時間の差は 3 組で一貫して再現しなかった。

| D3D12 | 基準版 | 再編後 |
|---|---:|---:|
| GPU 平均 (ms) | 10.84（10.79～11.43） | 10.86（10.76～11.19） |
| GPU p95 (ms) | 11.95（11.87～12.70） | 11.95（11.86～12.35） |
| 提示間隔 p95 (ms) | 39.53（38.21～39.92） | 37.47（32.90～38.90） |
| fps | 40.91（38.74～46.89） | 49.45（41.36～55.96） |

追加の 6 回で Rust の確保・解放は各 66・19 回、登録済み資源は各 420,489,248 B。初回分を含む全 10 回で 1920×1080、240 tick、地形 6 区画の設置と終点が一致した。区画の読み込みエラーは 0 件。

定常時は別に `--small --frames 720 --memory-start 480 --check-camp --mute` で 1280×720 のキャンプを固定し、Vulkan は `--vulkan` を追加した。API 名を終了時の記録で照合した。最後の 240 枚は全 4 回で Rust・VMA のヒープ操作とネイティブ資源の生成・破棄・メモリや記述子の確保・解放が 0 回。再利用のためのリセットは D3D12 で 960 回、Vulkan で 1,200 回。

この結果は起動時やプロセス全体の使用量に対する保証ではない。再編後の Vulkan ではカウンター取得後に Windows のプロセス専用メモリが約 30.7 GB に達し、終了処理中に試験を停止した。起動時の再調査では `--frames 240 --memory-start 180` とし、250 ms ごとに確認。16 GiB 超で止めた時点で基準版 19,040 MiB、再編後 18,981 MiB。ピークは未確定。初期化時の予約とメモリの内訳を次節に示す。

### 谷の初回描画と記述子の予約

`sashiko-okc7`、`sashiko-oz2v`。上記と同じ Windows 実機、ワールド `20e9f2b4`（2,094 本、114 ページ）。
基準は `069be2e3`。計時は各試行の経過時間で、ドライバーのキャッシュや他プロセスの影響を含む。
編集画面は `review,development-validation,memory-profiling` で上記の実機試験を実行した。
撮影ごとの期限は 100 秒。Vulkan は Core と同期検証、D3D12 は Debug Layer と GBV を使用した。

#### Vulkan の初期化、リサイズと終了

ゲームは上の 720 フレームの条件で実行。準備の開始と切替の前後に VMA の割当量とブロック量、
プールの作成時に layout 別の group 数と予約組数、lease 返却時に使用組数を一時計測した。
プロセスの Private Bytes とワーキングセットを約 100 ms、Windows の GPU Process Memory を約 500 ms ごとに採取した。
表は列ごとの最大標本（MiB）。GPU の専用・共有・コミットと VMA、OS のプロセス値は別々の集計で、合算しない。

| 区間 | Private Bytes | ワーキングセット | GPU 専用 / 共有 / コミット | VMA 割当 / ブロック（準備時点） |
| --- | ---: | ---: | ---: | ---: |
| 基準版の起動から全読込の予約中断まで | 18,984 | 7,770 | 1,961 / 429 / 2,390 | 1,158 / 1,384 |
| 修正後の初期準備 | 2,198 | 1,256 | 547 / 134 / 681 | 374 / 479 |
| 再準備から全読込の切替まで | 6,876 | 3,899 | 1,333 / 429 / 1,762 | 1,158 / 1,384 |
| 切替後から計測出力まで | 9,191 | 3,423 | 1,363 / 285 / 1,646 | 1,011 / 1,237（計測終了時） |
| 計測出力から正常終了まで | 8,691 | 3,248 | 1,315 / 122 / 1,437 | 未採取 |
| 編集画面の初回撮影まで | 9,296 | 3,994 | 1,138 / 467 / 1,595 | 1,041 / 1,395 |
| 編集画面のリサイズを含む区間 | 13,568 | 7,064 | 1,319 / 470 / 1,790 | 1,186 / 1,476 |

基準版は最後のプール作成直前の 9,098 MiB から約 0.11 秒で 18,984 MiB に増え、安全のため停止した。
同じ VMA 割当量でも、Graph の全体上限を layout ごとに予約すると 1 枠の Raster set 数は初回 1,133,404、
全読込で 11,646,138 に達した。修正後は 81,183 と 421,624。Compute の 11,776 と 82,800 は別枠。
準備済み 3 枠ずつが切替時に重なるため、ゲームでこの 2 世代が同居する上限は Raster 1,508,421 set、
編集時の最大構成は 252,829 × 3 × 2 = 1,516,974 set。失敗に備えて旧世代を保持する。

[予約の規則](../design/vulkan.md)に従い、同時に存在しうる材質数と変換ページ数の積を基本に、
共有するカスケードは 1 回、別の視点を使う矩形光の各面や独立した深度パスは別々に数えた。
投影を切り替える材質は同じパスの同一 layout 間で枠を共有する。
全読込時の 48 layout のうち使用した 17 種の内訳を示す。番号はこの試行のプール内の添字で、
分母は予約組数、分子は 720 フレームでの最大使用組数。1 組に必要な set 数で分類した。

| set 数 / 組 | layout と使用組数 / 予約組数 |
| ---: | --- |
| 1 | 44 と 46 は各 1/1、50 は 1/5、59 は 24/51,730、61 は 9/405、62 は 61/258、70 は 38/13,932 |
| 2 | 34 は 3/516、77 は 4/13,932、87 は 18/13,932 |
| 4 | 36 は 1/172。各 4,644 組を予約した 75、76、79、81、84、88 は順に 2、3、2、3、5、6 組 |

同時使用は最大 273 set。観測した場面以外でも宣言した入力を扱えるよう、予約には余裕が残る。
編集画面は 15 枚の撮影、比較、確定まで完走し、システムの最小コミット残量は 4,201 MiB。
更新と描画を 4 区間で各 72 回測り、Rust と VMA のヒープ操作、描画資源の生成・破棄は 0 件。
ウィンドウイベント処理では 1 回につき確保と解放が各 1 件あった。

#### D3D12 の開発検証

`integrated_review` の最初の撮影で、基準版は初回描画が 211.41 秒、うち CPU の命令記録が
200.32 秒、`ExecuteCommandLists` の呼び出しは 0.127 秒だった。別の試行で PSO ごとに区間を
分けると、初めて呼ぶ 6 個の `SetPipelineState` に記録時間の大半が集中した。提出前の CPU 時間であり、
GPU 実行時間はこの値から求められない。

[GBV の並列準備](../design/implementation-policy.md)を有効にした試行では、初回描画 50.05 秒、
撮影提出まで 85.33 秒、読み戻しと PNG 保存に 0.34 秒。再準備を伴う biomes と split の提出は
それぞれ 72.06 秒、64.91 秒。全 15 枚と確定が 265.77 秒で完了した。4 区間で各 72 回の更新・描画中、
ヒープ操作と描画資源の生成・破棄は 0 件だった。

同じ設定の `froxel_review`（Balanced）でも初回描画 62.51 秒、撮影提出 92.81 秒、
読み戻しと保存 0.52 秒、リサイズ後の撮影を含む全体で 106.58 秒だった。
100 秒の制限は 1 回の撮影ごとに適用される。これらの時間は通常版の性能指標や他の機器での上限ではない。

#### 上限超過と復旧

`sashiko-renderer-core` の実機試験で全体上限 1 と layout 別上限 1 を個別に超え、
異なる復旧指示と未提出範囲の解放を確認した。同じ範囲を共有する 2 draw は通り、内容を変えて
3 回読み戻した HDR 画素も一致。資源またはプログラムの準備に失敗したときは旧世代を引き続き使えた。
`vulkan_owned_raster_descriptor_capacity_recovery`、`vulkan_graph_working_set_` の 2 件、
`d3d12_raster_pipeline_working_set_creation` と `frame_memory` の 4 件を開発検証あり・なしで実行。
`vulkan_graph_descriptor_exhaustion_releases_unsubmitted_leases` は Core と同期検証を必須とするため開発検証ありで確認した。

### 基盤の構成とバックエンド

[クレートとモジュールの分け方](../development/repository.md#crate-boundaries)に沿った整理の確認。`sashiko-j1zv` では Windows、Core i5-14600KF、GeForce RTX 3060 12 GiB（610.88）、Rust 1.99.0 を用いた。

ワークスペースの release CPU 試験は、通常構成（メモリ計測あり）で 1,111 件、開発検証と Graph 診断ありで 1,114 件が通った。
`sashiko-renderer-pbr` の実機試験は Vulkan と D3D12、VFX、ウィンドウ表示・撮影、メモリ計測を有効にして、開発検証と Graph 診断の有無それぞれで 111 件が通った。
`sashiko-renderer-core` の [定常フレームのメモリ試験](../../crates/sashiko-renderer-core/tests/frame_memory.rs) 4 件と HUD の静止・更新・スクロールも再確認し、計測区間のヒープ確保・再確保・解放、ネイティブ資源の生成・破棄はいずれも 0 件だった。

- 標準シェーダーの選択を統一し、Vulkan 161、D3D12 159、WebGPU 131 モジュールを生成した。この検証用配布物だけを使い、各 API で Forward・Forward+・Deferred の計 9 通りの標準パイプラインを CPU 上で準備できた。ジオメトリのみの 36 通りと不正設定 6 件も確認した。モジュール数はこのときの設定による。
- 既存 5 プロファイルの対応先 13 通りに、描画方式、光源、影、フィルム、FXAA、仮想テクスチャ等の組み合わせを加えて `sashiko-asset-cook` の選択結果を照合した。和集合は Vulkan 191、D3D12 189、WebGPU 153 モジュール。生成時・配布時の目録と SHA-256 が一致し、既存の同名バイナリとも一致した。
- [体積霧の積分](vegetation.md#froxel-integration-dispatch)は、両 API の 3 画質で起動数、画素、GPU 実行時間を比較した。
- 同一 Raster パス内で連続する同じ Program の適合判定を再利用する変更後、通常・開発検証・native 診断付き開発検証の release 実機試験で、全画面描画、Compute、Raster、MSAA、バッチ、深度読み出し、カスタム描画、管理画像を計 42 件確認した。連続使用中の Program 変更、矩形の切替、不適合からの復帰は別途 CPU 上で確認した。
- 通常構成と開発検証構成の release で、HUD を全画面に 2 回重ねた後、線形撮影の全画素を既知の RGBA16F 値と照合した。Vulkan・D3D12 とも原寸と 50% 縮小で一致した。連続撮影とカメラ切替を含む表示の露出、風の位相、撮影中に差し替えた植生ブロックの次回表示時の移動無効化も確認した。
- `scene-viewer` を開発検証付きで実行した。Bistro の `bistro-corner`（AgX、自動露出）と Sponza の `gallery`（FXAA 無効）の 1920 × 1080 画像は、Vulkan と D3D12 それぞれで変更前の `b38e2c8f` と PNG がバイト単位で一致した。Bistro の露出情報も一致し、Sponza は各 API で 5 フレーム提示した。
- [可視性試験](../../verification/scenes/renderer/tests/visibility.rs)は Sponza の `gallery` を `view-0` に指定した。Vulkan で 103 配置から画面外の影の投影元 84 件を含む 93 配置を選び、配置 ID、深度、4 段の影が全件描画と一致した。仮想テクスチャは両 API 合計 10 件が通った。
- WebGPU は Windows の Chrome 159（NVIDIA Ampere）で通常構成・開発検証構成の Runtime 4 件と DDGI 距離場 1 件をそれぞれ実行した。三角形 2 枚のシーンで Vulkan と D3D12 の DDGI 出力を比較した。距離場とハードウェアレイトレーシングの両方式で、照度と放射輝度の相対 L1 は 0、距離の相対 L1 は 2 × 10⁻⁷ 未満だった。
- 同じ Sponza の三角形 246,999 枚から間隔 0.125 m の距離場を生成し、[DDGI の実機比較](../development/testing.md#ddgi-portable)を実行した。Vulkan に対する相対 L1 の最大値（照度、距離、放射輝度の 3 項目）は D3D12 のハードウェアレイトレーシングで 0.201%、距離場で 0.393%。WebGPU の距離場は通常・開発検証とも 0.301% で、いずれも既存基準の 1% 未満だった。

Windows の release 開発検証構成で、`SceneRenderer` の移動後に `renderer_setup` と `view_pipelines` の計 12 件を実行した。Vulkan と D3D12 の実機でアセットの転送・差し替え、ビューの初期化・入れ替え、標準・カスタムパイプラインの描画と出力照合が通り、両 API の検証レポートは警告・エラーともに 0 件だった。

上位の Unlit 実装を参照するテストを移した後、Renderer Core 単体の CPU 試験は既定構成 126 件・開発検証構成 334 件、Renderer の公開 Unlit スナップショット試験は 6 件が通った。実機では Vulkan のメッシュ版の寿命、描画結果・常駐データを照合し、D3D12 ではインデックスの由来を記録する領域の容量超過を検出した後、次の描画に復帰できた。開発検証構成で 6 件、製品構成で 3 件の実機試験を実施した。

ベイク専用の 4 バリアントを照明ベイククレートへ移した後、固定 SDK で再生成した SPIR-V・DXIL とリフレクションが移動前と一致した。標準描画の 49 バリアントとベイクの 4 バリアントを各クレートのマニフェストで照合し、WebGPU の 59 モジュールも再生成して一致を確認した。照明ベイクの CPU 試験 29 件に加え、Vulkan・D3D12 の両方で CPU 参照値との比較、可視性・距離の検証、プローブを使用する描画の計 6 件が通った。

<a id="engine-integration"></a>

## ゲームエンジンへの組み込み

ヘッドレスの独立ホストで、赤の取得票を保持したまま緑の取得を放棄し、回収後に青と赤を順に読み戻した。
Windows の Vulkan は待ち時間ゼロで実際にタイムアウトした。D3D12 は同じ試行で即時完了したため、未読票の明示破棄で回収を確認した。
両 API で色は期待値と一致し、開発検証の警告・エラーは 0 件だった。

`model_views` は同一モデルの 2 個体を 48 × 24 と 12 × 6 のカメラで同じ Graph に描く。7 フレームにわたり左右の画素を照合し、前者のカメラだけ鎧が描かれること、片方だけの発光と解除、共有材質変更が両個体に反映されることを確認した。2 関節のポーズを個別に更新したときは対応する側のシルエットと 32 × 32 の方向光カスケードの被覆が変わり、元の姿勢に戻すと基準に一致した。Windows の Vulkan・D3D12 とも開発検証あり、最適化した製品構成で成功し、厳格構成の破棄までの警告・エラーは 0 件だった。製品構成で最後の 3 フレームをポーズ更新から結果返却まで計測し、Rust の確保・再確保・解放、VMA のホスト確保系イベント、Renderer 発行の native 資源・メモリの作成／破棄がそれぞれ 0 件だった。

`sashiko-8po`。シーンからの初期化を Windows の Vulkan と D3D12 で検証した。release の開発検証あり・なしで
`view_pipelines` の実機試験が各 6 件通過した。標準カメラ（8×8）と独自 Toon（4×4）を同じ Graph に記録し、
各画像の全 RGBA バイトが低水準 API で組み立てた参照描画と一致した。テクスチャ付き材質、混在材質と Bloom、
複数ビュー、リサイズを含む公開例では、準備済みフレームの記録から結果返却まで CPU／native の計測対象メモリ操作は各 0 件だった。
Core／SyncVal と Debug Layer／GBV を有効にした実機試験で、破棄までの警告・エラーは 0 件だった。

共有 Runtime の枠をホストの投入で埋めてから初期化を再試行し、ホスト画像の 16 バイトと未回収の完了を確認した。
16 バイトずつのメッシュ転送中、材質の転送後、既存メッシュの新版を準備した後に中断し、各段階で以前の登録状態に戻ることを確認した。
デバイスを作らない試験では空シーン、共有する材質・変換、257 灯と余裕枠、不正なカメラ登録・転送宣言を確認した。
Vulkan の descriptor 予約では、同じバインディングを深度付き・深度なしの両方のパスで使う場合の必要数も検査した。
この初期化経路ではウィンドウ表示と Bistro 全量シーンの比較は実行していない。

`sashiko-yp5`。ホストのウィンドウ、GPU 資源、アセット管理、複数のカメラを組み合わせる経路を対象にした。

| 確認した契約 | 比較条件と観測結果 |
|---|---|
| カメラと外部プラグイン | 一つの Graph で寸法と方式の異なるカメラを記録し、それぞれの描画結果を読んだ。投入を受理した後に一方の履歴の確定が失敗しても、同じ投入の残りを再試行できた。外部 crate の同じプラグインを CPU、Vulkan、D3D12、両 GPU の各ホストでコンパイルした。 |
| 常駐メッシュ | メッシュと材質のスナップショットを保持して描画先を 32×16 から未予約の 23×13 に変更し、HDR 画素を確認した。別の試験では更新を 128 バイトずつ転送し、新しい版が揃うまで旧版を描画できた。 |
| テクスチャと描画領域 | BC1・BC3・BC5・BC7 を含む画像の末端 mip をシェーダーで読み、BC3 の複数ブロック行はコピー後のバイト列も照合した。部分転送した mip の初期化状態と全 mip 転送時の状態を確認した。viewport と scissor は描画後の画素で有効範囲を照合した。 |
| ウィンドウと外部画像 | Windows の二つのホスト所有ウィンドウで同じ Runtime の画像を表示した。片方を閉じている間も他方で表示できた。ホスト所有テクスチャを Graph で更新し、使用中の返却拒否、退役後の返却と再登録、返却した画像の値を確認した。 |
| 照明と合成 | Forward、Forward+、Deferred の不透明・半透明で 257 番目の点光源による画素を単灯の参照と比較した。Forward+ の 129 灯ではタイルごとのマスクも照合した。標準出力のシェーダーは `renderer` への移動前後で同じ生成物を使う。 |

Windows の RTX 3060 で統合版 `7a5d119` と `sashiko-jw0` の Bistro 小規模 fixture を比較した。
Vulkan／D3D12、それぞれ開発検証あり／なしで 6 ケースずつ、計 24 ケースの HDR・SDR・深度・影など 236 キャプチャ
（1,620,422,928 バイト）が一致した。各ケースで 3 フレームの warm-up 後に 5 フレームを計測し、
Rust と VMA ホストの確保・再確保・解放、および Renderer による native 資源・メモリの作成・破棄が各 0 件だった。
点光源テーブルの画像化に伴い Forward+ 4× の 8 ケースで予約が変わった。バッファは 31 → 28 個、
27,328 → 21,136 バイト、画像は 203,884,940 → 203,891,180 バイト、転送容量は 12,768 → 13,519 バイト。
他の 16 ケースは予約量も一致した。ここでは描画結果とメモリ操作を比較した。

1,025 インスタンスと 257 灯を同時に使い、標準 3 方式で個別描画と色、深度、4 カスケードの影を照合した。
メッシュの 128 バイト単位の転送、版の切り替え、転送のない呼び出しでは、GPU 完了と結果返却まで計測対象のメモリ操作が 0 件だった。
ホストが先に作成した Vulkan デバイス・画像と D3D12 DIRECT キュー・画像をそれぞれ採用し、描画資源の返却と Runtime 破棄後のホストキュー利用を実機で確認した。
固定 SDK でシェーダーを再生成し、生成物、反射情報、35 バリアントと 12 include のマニフェストを照合した。

CPU 専用のワークスペース試験は通常構成 371 件、開発検証構成 373 件が成功した。両 GPU と Windows 表示を有効にした構成では
通常 578 件、開発検証 591 件が debug・release の両方で成功した。単独バックエンドを含む Clippy、外部プラグインの実行ファイル内のシェーダー照合、
private 項目を含む rustdoc、HTML ドキュメントのリンク検査も通過した。

全実機試験の見直しで、カラー 2 面への同時クリアを未対応とする古い Vulkan 試験と、不正なインデックスの検査に必要な Compute Program を準備していない試験を修正した。
前者では 2 面を別の色で読み戻し、後者では投入拒否後も登録済みバッファの内容・版が保たれ、正常な再投入が成功することを検証した。
これらの試験と単独バックエンドの診断ヘルパーを取り込んだ `a286943` で再検証した。実行コードは `7a5d119` と同一である。
個別プロセスで実行した core の実機・計測受入は開発検証構成 122 件、通常構成 82 件が通過した。
実ウィンドウの smoke と tour では、標準・独自 Raster の 16 実行、合計 384 フレームについて寸法、描画画素数、画像ダイジェストを照合した。
開発検証の Vulkan Core／SyncVal と D3D12 Debug Layer／GBV は破棄まで警告・エラー 0 件だった。
同じ 2 構成で `renderer` の実機試験 34 件と Bistro の 11 件、CPU 上での異種ビュー検査、公開例の 19 通りの実行がそれぞれ成功した。

## 配布ビルドと起動時のバックエンド選択

`sashiko-6yh`。WindowsのRTX 3060（610.88）で`windowed`と`bistro`のreleaseビルドを
Vulkan専用、D3D12専用、両対応で作成した。EXE中の既知のSPIR-V／DXILを元ファイルの全byte列と照合した。

| releaseビルド | `windowed`のSPIR-V／DXIL | `bistro`のSPIR-V／DXIL |
| --- | --- | --- |
| Vulkan専用 | 4／0 | 27／0 |
| D3D12専用 | 0／5 | 0／27 |
| 両対応 | 5／5 | 27／27 |

`windowed --smoke`は両単独版と同じ両対応EXEの両APIで成功した。両単独版は対象外の`--api`を
Window作成前に拒否した。両対応の厳格構成でも両APIで成功し、各runは24フレームと6遷移、
最終解放後のVulkan Core／SyncVal、D3D12 Debug Layer／GBVのwarningとerrorは0だった。
APIごとに単独版・両対応版・厳格版の24サンプルの寸法、出力digest、geometry画素数は一致した。
Vulkan専用の`headless`と`frame_loop`も各4本のSPIR-Vと0本のDXILを確認した。
D3D12専用の`bistro --fixture`は`--api`なしでD3D12を選び、64×48の描画を2フレーム完了した。

選択した形式がないCompute・Rasterを準備時に拒否し、既存の作業セットを維持することを両APIで確認した。
利用側Raster、fullscreenとindexedの混在、Vulkan単独形式のサンプリング同期も合わせ、
最適化した製品・厳格構成で各5件の実GPU回帰が成功した。CPU試験はGPU featureなし275件、
両対応の製品469件と厳格482件が成功し、CPU専用・両単独・両対応の全target Clippyとfmtも通過した。
警告をエラー扱いにしたRustdocと、mdBookのHTML・リンク検査も通過した。
検証したのは配布EXEに含まれるバイト列と、選択したAPIの準備・描画である。
物理RAMのページ常駐はこの検証の対象外とした。実行ログと実行ファイルは`.tools/backend-release/`に保存した。

<a id="shared-runtime-and-standard-output"></a>

## 共通Runtimeと標準HDR出力

`sashiko-qen`。修正前の比較元は`5c81454`。Windowsの同一RTX 3060（610.88）で、製品構成とCore＋SyncVal／Debug Layer＋GBVの厳格構成を別processで逐次実行した。
受理情報とGPU作業を分離し、受理情報を破棄した後の実行、GPU完了後のCPU結果保持、登録済み資源を保持した作業セットの交換を確認した。
Vulkanの作業セットは資源とProgramを一括で確定する。成功時は旧構成のうち再利用しない未登録資源を返し、準備中に失敗した場合は旧構成が使える。
転送時のアラインメントと可視性は各バックエンドの既存経路で扱い、物理転送容量は初期化で個別に設定する。

| 確認 | 実行条件と結果 |
| --- | --- |
| 全Bistroオフスクリーン | `full-a3`／`ibl-final`、固定`street`、1280×720、tent Bloom。ForwardはFXAAあり、DeferredはFXAAなし。両API×両構成×2経路のHDR・Bloom後HDR・D32・SDRの32ファイルが、同一APIの修正前出力とSHA-256で一致 |
| Windows表示 | `windowed --smoke`は4 run×24フレーム。入力・リサイズ・最小化・復帰を確認し、全96サンプルの寸法、出力digestとgeometry画素数が修正前と一致。全Bistroの`--window-smoke`も各24フレームを受理し、GraphがVulkanで2件、D3D12で1件未完了の状態から終了 |
| 通常フレームメモリ | オフスクリーン8 runに加え、全Bistroを1080p、VSync offで8 warmup＋48測定フレームの固定巡回として4 run実行。観測したRust確保／ゼロ初期化確保／再確保／解放、VMA host 3イベント、Renderer発行のnative作成・破棄8イベントはすべて0。native resetは別計上 |
| 実GPU回帰 | 厳格・製品が各22件。共通Runtimeの再準備、Vulkanでの準備失敗と旧資源保持、D3D12の投入所有と結果枠、両APIの表示・resize・終了、全画面描画とindexed描画の混在、Compute・Bloom・Forward+・MSAA・indirect・変動frameメモリを確認 |
| Bistro資源差し替え | 小fixtureの`--resource-checks`を両API・両構成で実行。pending中の材質差し替え、容量不足後の再試行、通常frameメモリを確認 |
| CPU・静的検査 | workspaceのCPU試験は既定275、最適化済み両API製品486、全feature507件が成功。単独／両APIとGPU featureなしの全target Clippy、fmt、warnings拒否のRustdocを確認。固定SDKで標準出力・Bistro・全画面fixtureのshader再生成とABI照合を確認 |

描画の比較は計測当時の Forward と Deferredの色変換を対象とし、GPUの描画完了とWindowsの表示処理の退役を別に確認した。
最終解放後のnative診断はwarningとerrorが0だった。通常フレームの資源計測は既存の観測範囲に従い、driver内部の確保は観測対象外である。
実行ログ、比較元・実行バイナリ、利用した各reportと生画像は`.tools/api-unification/`に保存した。

<a id="raster-constant-storage"></a>

## Rasterの定数分離と大量描画

`sashiko-7ft.14`。Rendererの比較元は`2d71116`、定数分離は`b9e75069`、計測用exampleを含む比較先は`0689ae2`。
大量シーンの比較元にも、`0689ae2`の計測用exampleだけを追加した。
Windows 11／Core i5-14600KF／RTX 3060（610.88）で、PコアとHighQoSを実行前に読戻した。
同じ設定の独立processを6組、変更前後の順を交互にして逐次実行した。各runは120 warmup＋600測定frame、2 in-flight。
大量シーンの主測定は詳細計時を無効にした最適化済み製品構成で、Graph構築からsubmit復帰までを直接測った。
Bistroの1080p実ウィンドウはForward 1×、Bloom tent、共有ジオメトリ直接描画、VSync off、計時ありで比較した。
[再現手順](../development/performance.md#raster-draw-scaling)を参照する。

| 可視オブジェクト数 | 定数ワード数 | Vulkan CPU差（ms/frame） | D3D12 CPU差（ms/frame） |
|---:|---:|---:|---:|
| 1,024 | 0 | −0.006 | −0.002 |
| 10,000 | 0 | −0.034 | −0.033 |
| 50,000 | 0 | **−0.795** | **−0.440** |
| 1,024 | 20 | +0.008 | 0.000 |
| 10,000 | 20 | −0.019 | +0.028 |
| 50,000 | 20 | −0.241 | −0.205 |

表は、組ごとのrun平均について変更後から変更前を引いた差の中央値を示す。主判定の50,000個・0ワードは
Vulkanで13.57%、D3D12で10.64%短縮し、どちらも6組すべてで短縮した。
このCPU区間の短縮率をGPU時間やBistro全体のFPSへ換算しない。
詳細計時では同条件のGraph構築がVulkanで0.350 ms、D3D12で0.197 ms短縮した。
native prepareも0.318 ms、0.086 ms短縮した。詳細計時の値は主判定の直接計測値と合算しない。

| Bistroの変更前後の差（ms/frame） | Vulkan | D3D12 |
|---|---:|---:|
| Graph構築平均 | −0.020 | −0.024 |
| Compile平均 | −0.005 | +0.005 |
| Native prepare平均 | −0.014 | −0.003 |
| Native record平均 | −0.002 | +0.028 |
| フレーム間隔p95 | +0.109 | +0.062 |
| フレーム間隔p99 | +0.012 | +0.106 |
| Graph GPU p95 | +0.006 | −0.002 |

全26条件・312 processで追試が必要な指標はなかった。CPU各区間の許容幅は0.05 msと基準値の5%の大きい方、
フレーム間隔はp95で0.20 ms、p99で0.30 msとした。主判定は組ごとの差の中央値で5%かつ0.10 ms以上の短縮と、
6組すべてでの短縮を求めた。

Windows x64ではdrawレコードが176→48 byte、バッチが48→56 byteになった。
Bistroの対象構成では7,957 drawを予約し、候補は6,364定数ワードを予約する。
対象の配列に予約する容量は1,782,368→852,984 byteで、スロットあたり約0.886 MiB減る。固定メタデータは別計上とする。
フルABI幅を既定で予約する一般入力にはこの削減率を適用しない。

同APIの変更前後で全Bistroの各96画像面は製品構成と検証付き構成ともバイト一致した。
大量シーンの50,000個についても、0／20ワードの合計12画像面が同APIで製品構成・検証付き構成ともバイト一致した。
両構成の`raster_batches`、`indexed_indirect`、`indexed_instancing`、`custom_raster`を実GPUで実行し、
検証付きではVulkan Core/SyncValとD3D12 Debug Layer/GBVが有効で、warning/errorはゼロだった。
同じ両構成の`frame_memory`では、可変draw/Program/attachment、取消、readbackとスロット返却を含む通常窓で、
Rust・VMAホストの確保／再確保／解放とRenderer発行のnative作成／破棄はゼロだった。resetは別計上した。
個別frame、実行条件、実行物のhashは`.tools/raster-constant-evaluation/performance/`に保存した。
集計`summary.json`のSHA-256は`bf1a99a6bad80bb50bcab4f14931c3882fc8cf4113a7e523cbad7ffdf723226a`。
他の機材やGPUでの性能、driver／OS内部の確保は未確認である。

<a id="standard-renderer-jobs"></a>

## 標準RendererのCPU並列化とGPUカリングの比較

Core i5-14600KF・RTX 3060・ドライバー610.88・Windows build 26200。完了FPSは計測フレーム数を最終GPU回収までの壁時計時間で割り、p95は連続するフレーム開始間隔から求めた。通常走は計時用クエリとバリデーションを無効化したRelease。高性能コアに固定して実行順を交代し、長い比較では条件ごとに独立した3プロセスで120フレーム予熱＋600フレームを測定した。[再現手順](../development/performance.md#standard-renderer-jobs)

1920×1080・5万物体・可視率50%・不透明で、GPU完了とウィンドウへの提示を含めて比較した。最終実装は直列・自動とも、同じメッシュの連続区間で資源登録をまとめる。ホストと3ワーカーを使う自動設定が両APIで3回とも勝ち、p95も短縮した。VulkanはIMMEDIATE、D3D12はPresent(0)とALLOW_TEARINGを使用した。各回600枚の提示を受理して最終回収まで測っており、パネルの走査時刻は含まない。

| API | 最終版・直列 FPS | 最終版・自動 FPS | FPS改善率 | フレーム間隔p95 直列 → 自動 | プロセスの論理CPU相当 直列 → 自動 |
|---|---:|---:|---:|---:|---:|
| Vulkan | 102.3 | **141.1** | **+38.0%** | 11.26 → 8.13 ms | 0.99 → 1.44 |
| D3D12 | 88.8 | **103.0** | **+15.9%** | 12.56 → 11.59 ms | 0.99 → 1.23 |

提示なし・512×512・同じ5万物体で、変更前のシーン処理を組み込んだ専用ベンチ（`133fc650`）と最終版の自動設定も交互に起動した。Vulkanは **71.2→146.3 FPS**、p95は16.06→7.94 ms。D3D12は **77.4→105.2 FPS**、p95は14.40→11.91 ms。これには直列処理の改善とジョブ化の両方が含まれる。最終版のプロファイルでは、メッシュをGraphへ接続する区間が約1.4〜1.5 ms、シーンの登録照合が約0.33〜0.35 ms、カメラ・影の分類がVulkanで2.17→0.63 ms、D3D12で2.18→0.80 msだった。

同じ最終バイナリの直列と自動を、512×512の可視率別に比較した。各セルは直列→自動の完了FPS中央値。全6条件で3回ともFPSが上がった。D3D12の50%ではp95が11.89→12.23 ms（+2.85%）となり、この3反復単独ではp95の採用基準を超えた。1080pで提示した場合は上表のとおり短縮した。

D3D12の50%だけを同じ実行物で追加3反復し、最初と合わせた6反復で直列91.7→自動107.0 FPS（+16.7%、6勝）、p95は11.66→10.82 ms（−7.2%）だった。追試の自動設定は109.3 FPS、ネイティブ記録まで強制した場合は114.7 FPSで、自動設定に対する上積みは4.91%だった。自動でのネイティブ記録開始は5万描画を維持した。

| API | 可視率10%・5千描画 | 可視率50%・2.5万描画 | 可視率100%・5万描画 |
|---|---:|---:|---:|
| Vulkan | 198.2 → 274.4 | 106.9 → 142.3 | 73.1 → 94.0 |
| D3D12 | 146.9 → 176.8 | 91.6 → 104.8 | 66.0 → 81.5 |

不透明なPBR材質で動く物体がカスケードの更新を引き起こすシーンでは、Vulkanが70.2→83.6 FPS（+19.2%、p95は2.5%短縮）だった。半透明の混在と静止した影には両APIとも直列を選ぶ。この選択後のFPS中央値の差は両APIで2%以内だった。D3D12のテクスチャ付き不透明PBRは、共有メッシュのインポートをまとめた後の再試験で、分類・登録の自動並列化が51.2→51.2 FPS、p95が13.2%悪化したため、直列に戻した。変更後の再試験では明示直列53.0 FPS、自動設定53.3 FPS、p95は21.46 msと20.84 msだった。

メッシュ登録をまとめる前に、同じ提示条件で三つのジョブ段階を個別に切り替えた結果を下表に示す。この比較は方式選択に用いた。

| API | 直列 FPS | ネイティブ記録のみ FPS | シーン＋Graph FPS | 3段階すべて強制 FPS | 自動 FPS | p95 直列 → 自動 | プロセスの論理CPU相当 直列 → 自動 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Vulkan | 80.9 | 77.5 | 89.2 | 98.6 | **98.7 (+22.0%)** | 14.19 → 12.64 ms | 1.00 → 1.32 |
| D3D12 | 70.7 | 70.7 | 78.6 | 83.5 | **80.7 (+14.2%)** | 16.64 → 12.82 ms | 1.00 → 1.16 |

2万5千描画・均等8バッチで、512×512のシーン＋Graphにネイティブ記録を追加すると、Vulkanは93.2→100.3 FPS（+7.7%）、D3D12は78.8→82.6 FPS（+4.8%）だった。採用条件はFPS中央値が5%以上上がり、全反復で勝ち、p95の悪化が2%以内であること。Vulkanはこの規模から自動記録を使い、D3D12は5万描画から使う。1080pのD3D12ではすべてを強制する方が自動よりFPS中央値で2.8高く、自動の方がp95は1.82 ms短かった。

標準シーンは5万物体の変換、材質、視錐台カリング、Graph構築からGPU描画までを含む。512×512・不透明・可視率50%の比較でネイティブ記録の設定を固定し、CPUの2段階だけを切り替えた。下表の「直列」は今回の実装でシーンとGraphのCPUジョブを両方無効にした対照である。

| API | 直列 FPS | Graphのみ FPS | シーン分類のみ FPS | 両方 FPS | p95 直列 → 両方 | プロセスの論理CPU相当 直列 → 両方 |
|---|---:|---:|---:|---:|---:|---:|
| Vulkan | 85.6 | 90.5 | 99.5 | 105.7 | 13.33 → 10.42 ms | 1.05 → 1.33 |
| D3D12 | 74.1 | 74.7 | 83.1 | 86.9 | 15.04 → 12.10 ms | 1.15 → 1.37 |

同じ入力の別走で、カメラと影の分類は Vulkan 2.10→0.65 ms、D3D12 2.10→0.75 ms、ネイティブ記録はそれぞれ1.11→0.48 ms、1.25→0.86 msだった。GPU時間はVulkanで約0.45 ms、D3D12で約0.24 ms。ワーカー合流でホストが待機した時間は、全段階を強制したとき1フレーム平均で0.52 msと0.32 msだった。この時点では物体とメッシュ・ポーズ・ライトマップをGraph資源へ接続する処理に約3.0 ms、シーン登録の照合に約1.5 msかかった。この計測をもとに、同じメッシュや材質が続く区間のインポートと照合をまとめた。

不透明・テクスチャ・半透明・静止／動的な影の各条件で、SDR・HDR・深度と有効な4枚の影マップを2フレームずつ照合した。開発検証とメモリ計測の別ビルドを合わせて142走・1,172画像面で一致し、うち110走は変更前のシーン処理から得た画像とも一致した。メモリ計測の対象フレームでは、Rustの確保・再確保・解放、VMAホストアロケータ、Renderer発行のネイティブ作成・破棄はすべて0。影ありの比較は両APIで5万物体中5千物体が影を落とす。

**D3D12の影用ディスクリプタ容量（2026-12-14、`sashiko-ghys`）**　RTX 3060、ドライバー610.88、Windows、Release、512×512、可視率100%、同時進行2枠。静止影と動的影を各3フレーム予熱し、4フレームを最終回収まで計測した。動的影の全件条件は別走の `--profile` で、4フレームとも4段それぞれ5万件を確認した。[再現手順](../development/performance.md#standard-renderer-jobs)

| 影生成対象 | Raster予約数 | 直近のRaster使用数 | Compute予約・使用数 |
|---|---:|---:|---:|
| 5,000件（既定） | 21 | 11 | 0 |
| 50,000件 | 21 | 11 | 0 |

数値は実行枠あたり。両枠でSRVキャッシュ配列は各2,728バイト。ハンドル間隔は32バイト。物理VRAM消費とドライバー内部の確保は未測定。
`memory-profiling` の4条件でRustの確保・再確保・解放、Renderer発行のネイティブ作成・破棄とヒープ増減はすべて0。各走のリセットは8回。別ビルドのDebug Layer＋GPU-Based Validationは警告・エラー0で、2フレーム×7画像面×4条件のハッシュが計測版と一致した。全件の動的影は通常Releaseと計測版の `--auto` でも各14画像面が直列の計測版と一致した。

単体試験で100万枚の受理と超過・算術オーバーフローの拒否を確認。D3D12実機のライブラリ試験は開発検証なし18件、あり19件が成功した。1,000,001枚の再準備失敗後に元の構成で実行し、別の試験で8描画を上限7で拒否、上限8への再準備後に登録画像を保持したまま8参照を3枚のSRVで処理した。表示・Vulkanの全件条件と処理時間の差は今回の判定外。

別途、VulkanとD3D12の開発検証付きReleaseで、スキニングしたメッシュのカメラ・影別の可視性、混在材質、矩形光源の遮蔽物の移動、影履歴とブルーム、変換したキャスターとインスタンシングの一致を確認した。既存の実GPUテスト10件がすべて成功した。

低レベルの5万描画（独立4パス×4バッチ）で、ネイティブ記録を4人に固定し、Graph構築のCPU時間を別走で測った。各欄はストリーミング登録 / 1人の一括登録 / 4人の一括登録の中央値。短縮には入力列をまとめて処理した効果と、複数人で実行した効果の両方を含む。

| API | 共有uniform・0ワード | 物体別定数・20ワード |
|---|---:|---:|
| Vulkan | 1.870 / 1.308 / 0.658 ms | 1.957 / 1.629 / 1.015 ms |
| D3D12 | 1.851 / 1.166 / 0.419 ms | 1.978 / 1.389 / 0.631 ms |

資源参照のジョブ結果を合流する区間は0.0024〜0.0034 msだった。1,024描画を16バッチに分割すると4人は速い方の直列経路より12〜14%遅くなった。5万描画のVulkanは4人の中央値で改善したが、1人の一括登録に対する最初の反復比較では0・20ワードとも3回中1回低下した。

同じ共有頂点・インデックス・材質を使う不透明な5万三角形では、GPUの可視マスク生成と間接引数のエンコードを含む経路も比較した。静止・可視率50%では、Vulkanの全範囲を直接描く経路が27,127 FPS、GPUカリングが4,998 FPS。D3D12のCPUで可視範囲を結合する経路が6,121 FPS、GPUカリングが1,428 FPS。毎フレーム500物体を更新する場合も各APIの最速のCPU直接描画が勝った。比較対象の3視点でHDRと深度を照合した。個別の変換・定数・材質を必要とする標準オブジェクトと、単一範囲に結合できるこのジオメトリでは描画条件が異なる。標準RendererはCPUカリングを用い、GPU方式は既存の明示選択に留める。

可視率50%で毎フレーム500物体を動かす場合、GPU経路には更新頂点42,000バイトに加え、境界16,000バイトと描画テンプレート400,384バイトの転送がある。安価な頂点シェーダーと共有ジオメトリでの判断であり、形状や材質の種類、頂点シェーダー、GPUを変えた場合は再計測する。

<a id="native-raster-jobs"></a>

## 5万描画のネイティブ並列記録

実装 `82048a5b`。Core i5-14600KF、RTX 3060、Windows build 26200、ドライバー610.88。512×512 の専用シーンで可視三角形5万個を個別の indexed draw として描き、2フレームを同時提出した。入力は全条件で Graph に直接登録し、ネイティブ記録を直接記録から4参加者（ホスト＋3ワーカー）に切り替えた。0ワードは共有 uniform と2カラー出力、20ワードは物体ごとの定数と1カラー出力を使う。P コアへの affinity と HighQoS を子プロセスの起動前に適用し、反復ごとに実行順を変えた。提示と読み戻しを含まない完了 FPS は最後の GPU 回収までを壁時計で測る。[実行手順](../development/performance.md#raster-draw-scaling)

各欄は同じシーンでの直接記録 → 4参加者の完了 FPS を表す。3プロセスの中央値。最初の3行は80フレーム予熱＋360フレーム測定、後半は120＋600。4パス条件では各パスが別画像をクリアして描く。順序依存条件は同じ仕事に明示的な Graph 依存を足した。

| パス × バッチ/パス | Vulkan・0ワード | Vulkan・20ワード | D3D12・0ワード | D3D12・20ワード |
|---|---:|---:|---:|---:|
| 1 × 4 | 234.3 → 291.5 | 222.6 → 291.3 | 301.8 → 342.8 | 225.0 → 207.8 |
| 独立 4 × 1 | 241.9 → 301.1 | 218.7 → 292.1 | 307.2 → 351.7 | 220.1 → 206.8 |
| 独立 4 × 4 | 241.1 → 333.0 | 223.1 → 332.8 | 303.3 → 394.8 | 221.8 → 291.0 |
| 独立 4 × 4・追試 | 243.7 → 350.9 | 228.6 → 357.3 | 315.1 → 396.6 | 232.9 → 293.3 |
| 1 × 16・追試 | 241.5 → 351.0 | 228.9 → 350.8 | 318.3 → 405.4 | 234.8 → 297.4 |
| 順序依存 4 × 1・追試 | 247.2 → 305.5 | 229.0 → 314.1 | 314.7 → 352.4 | 233.7 → 227.1 |

4パス×4バッチの長い追試でのフレーム開始間隔と、別プロセスでのCPU/GPU計時を下表に示す。記録とGPUの計時は60フレーム予熱＋180フレーム測定を3回。記録時間の中央の値は同じ16個の二次バッファ／バンドルを1人で記録した対照条件である。

| API・定数 | 開始間隔 p95（ms） | p99（ms） | CPU 記録 直接 / 1人 / 4人（ms） | Graph GPU 直接 → 4人（ms） |
|---|---:|---:|---:|---:|
| Vulkan・0 | 4.60 → 3.57 | 6.46 → 5.53 | 1.86 / 1.90 / 0.60 | 0.69 → 0.71 |
| Vulkan・20 | 4.84 → 3.29 | 6.15 → 3.77 | 2.24 / 2.27 / 0.64 | 0.84 → 0.87 |
| D3D12・0 | 3.59 → 2.79 | 5.43 → 3.40 | 1.41 / 2.06 / 0.72 | 0.14 → 0.14 |
| D3D12・20 | 4.62 → 3.73 | 6.07 → 4.36 | 2.40 / 4.95 / 1.46 | 0.44 → 0.44 |

4パス×4バッチ・0ワードで、計測区間内の1.2秒にプロセスが消費したCPU秒を壁時計で割った。1800フレーム×3回の中央値は Vulkan 0.99 → 1.68論理CPU相当、D3D12 1.00 → 1.47。4人で記録してもフレーム全体には直列区間が残る。1,024描画・同じ16バッチでは D3D12 が 8,751 → 6,720 FPS に低下した。5万描画でも D3D12 の20ワード・計4バッチでは低下したので、並列記録は準備時の明示選択とした。対象機で大量描画に使う出発点は4人・計16バッチ。パス数は描画先と依存関係から決め、同じターゲットではパス内で分割する。

製品構成と開発検証付き release の36実行・324画像面で直接記録との SHA-256 一致と全画素の期待値を確認した。順序の変化が見える半透明 MRT、予算を超える場合、D3D12 の未投入取消・枠再利用、Vulkan の貸出中再構成拒否、実際の影マップを描画して読む3フレームも検証した。Vulkan Core/SyncVal・D3D12 Debug Layer/GBV の警告・エラーは0。D3D12 の bundle は PSO を明示設定する。Reset に初期 PSO を渡すだけの試作は、GBV 実行で画像不一致となった。

別の最適化済みメモリ計測で4パス×4バッチ・5万描画の0/20ワード、直接/4人を各24フレーム予熱＋80フレーム測定した。全8走で Rust の確保・再確保・解放、VMA host callback、Renderer 発行の native 作成・破棄はすべて0。80フレームの reset は直接が両 API とも160、4人が Vulkan 1,440、D3D12 2,720。計測器に現れないドライバー内部の確保は対象外。提示、他機種、D3D12 のテクスチャ表・間接描画に対する並列化の効果は未測定。

<a id="raster-jobs"></a>

## 5万描画のパス間・パス内ジョブ

実装 `970d4688`、Windows build 26200、Core i5-14600KF、RTX 3060・610.88。512×512 の格子に可視三角形を5万個描いた。全条件が1物体につき1件の indexed draw、2フレーム同時提出。0ワードは共有 uniform・2カラー出力、20ワードは物体ごとの変換・色と1カラー出力を使う。各パスは別画像を描き、`chain` は同じ仕事に Graph の明示順序依存だけを追加する。パス数を増やすとクリアと出力画像も増える。比較は同じ行の3方式間で行う。[再現手順](../development/performance.md#raster-draw-scaling)

表は製品構成で最終 GPU 回収までに完了したフレーム/秒。各プロセスで60フレーム予熱して240フレームを計測し、3プロセスの中央値を取った。起動前に P コアと HighQoS を適用して読み戻し、参加人数の実行順を入れ替えた。直接は Graph の所有者が描画命令を生成する。1・4参加者は同じ `RasterDraw` 配列を作り、合流後に所有者が Graph に登録する。5万件の配列の予約量はどちらも12,800,000 B、直接経路は0 Bだった。

| パス × バッチ/パス・0ワード | Vulkan 直接 / 1 / 4参加者 | D3D12 直接 / 1 / 4参加者 |
|---|---:|---:|
| 1 × 1 | 245.5 / 226.5 / 228.6 | 300.0 / 301.2 / 299.2 |
| 1 × 4 | 242.4 / 231.0 / 251.8 | 300.4 / 303.9 / 295.2 |
| 独立 4 × 1 | 244.8 / 230.9 / 253.6 | 301.1 / 297.8 / 292.7 |
| 順序依存 4 × 1 | 243.9 / 234.7 / 250.5 | 304.9 / 298.9 / 330.5 |
| 独立 4 × 4 | 245.6 / 235.0 / 256.1 | 302.1 / 294.4 / 328.4 |

1パス×4バッチで、生成開始から合流までの中央値は0ワードの Vulkan で0.805 → 0.367 ms、D3D12 で0.475 → 0.277 ms。20ワードでも Vulkan で1.047 → 0.602 ms、D3D12 で0.837 → 0.431 ms だった。一方、20ワードの直接 → 4参加者の完了フレーム/秒は Vulkan 218.9 → 218.4、D3D12 226.4 → 220.8。各入力のスライスを別配列に書き、Graph 側で再度取り込む費用が残る。

別プロセスで GPU タイムスタンプとネイティブ CPU 計時を有効にした。1パス×4バッチ・直接描画のネイティブ記録中央値は、0 / 20ワードで Vulkan 1.895 / 2.191 ms、D3D12 1.392 / 2.330 ms。対応する Graph GPU 時間は Vulkan 0.680 / 0.834 ms、D3D12 0.137 / 0.438 ms だった。これらは別走の区間値である。この入力生成実験では、Graph の所有者と各バックエンドが従来順に登録・記録した。

同じ1パス×4バッチ・0ワードで描画数も変えた。1,024 draw での逐次生成 → 4参加者の完了フレーム/秒は Vulkan 10,665 → 9,994、D3D12 11,170 → 9,411。10,000 draw では Vulkan 1,288 → 1,365、D3D12 1,586 → 1,690 だった。GPU と CPU を含む完了フレーム/秒を基準にし、描画数だけで並列度を固定しない。

0ワード・5万 draw は、直接登録と4参加者を120フレーム予熱＋600フレーム測定の5反復でも比較した。下表の p95 はフレーム開始間隔。全6条件で、直接登録に対する FPS 差の符号が反復によって変わった。GPU クロック、CPU 周波数、ワーカーの起床遅延は連続測定していない。

| パス × バッチ/パス | Vulkan 完了fps 直接 → 4参加者 | Vulkan p95（ms） | D3D12 完了fps 直接 → 4参加者 | D3D12 p95（ms） |
|---|---:|---:|---:|---:|
| 1 × 4 | 246.3 → 247.3 | 4.33 → 4.93 | 306.5 → 320.5 | 3.42 → 4.27 |
| 独立 4 × 1 | 247.2 → 245.2 | 4.30 → 5.34 | 304.9 → 327.4 | 3.42 → 3.75 |
| 順序依存 4 × 1 | 246.2 → 246.9 | 4.23 → 5.07 | 302.5 → 276.5 | 3.42 → 6.07 |

直接登録を引き続き標準とする。ジョブ方式で CPU の生成時間は短縮できたが、長い測定では直接登録に対する FPS 改善が安定せず、全6条件でフレーム開始間隔 p95 の実行間中央値が増えた。後続の[ネイティブ記録の実測](#native-raster-jobs)では、描画入力を直接登録する条件を固定し、GPU API のコマンド記録を並列化した。

画像検査は計測と別に行った。分割したパスの出力を再合成し、変更前 `22744624` の同じ API・定数・フレーム入力・カラー出力と全バイトを比較した。製品構成72実行・612画像面から216面、開発検証付き release 12実行・96画像面から36面を復元し、全件一致した。Vulkan Core/SyncVal と D3D12 Debug Layer/GBV の警告・エラーは0件。重ならない三角形の画像では同じパス内の順序交換が見えないため、CPU のコマンド列を元の順序と照合し、コンパイル後の生存パス列も比較した。ヒープの確保イベント、提示を含む FPS、複雑なシェーダーや他機材での性能は今回の測定範囲外。

 に、主要180走、区間計時72走、描画数比較36走、長い追試60走の結果を収録した。各走の完了 FPS と、開始間隔 p50・p95・p99 および各処理時間の実行間中央値を含む。

<a id="job-backends"></a>

### 同じ JobScope を使うバックエンドの比較

Windows（Core i5-14600KF）と Chrome 158 の専用ホスト Worker で、並列度 1・2・4・8 の逐次／独自ワーカー／検証用 Rayon を確認した。ホストに残るスコープ本体で `Rc` を使い、入れ子のジョブ、47 姿勢のクロスフェードと端数を含む全関節行列を検査した。ブラウザでは共有メモリ内でバックエンドを明示選択し、同一入力で同じチェックサムを得た。起動失敗後はホスト以外の Worker が終了し、再生成・解放後の Worker 数も期待値に一致した。ネイティブの unwind 構成では子孫の合流、本体の panic の優先、チームの再利用が通った。[再現手順](../development/testing.md#cpu-jobs)

並列度 4 で 128 回予熱し、続く 256 スコープの全参加者の Rust ヒープを計測した。表は通常確保／ゼロ初期化確保／再確保／解放の呼び出し回数。Windows と Chrome で同じ結果だった。範囲処理は準備済みの 1,024 要素を 32 要素ずつ処理する。Rayon はホストから範囲処理全体を子ジョブ 1 件として投入し、補助ワーカー上で並列イテレータに分割する。

| ホストからの操作 | 独自ワーカー | Rayon |
|---|---:|---:|
| スコープに入り、参加者数を取得して戻る | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 |
| 借用した子ジョブを 2 件投入 | 0 / 0 / 0 / 0 | 512 / 8 / 0 / 520 |
| 一つのスライスに範囲処理を投入 | 0 / 0 / 0 / 0 | 256 / 4 / 0 / 260 |

製品構成では Rayon feature を無効にし、同機で `4269656e` と実装後の release 実行ファイルを交互に測定した。表はホスト込み 4 並列での各プロセスの p95 の中央値（µs）。連続姿勢は 12 組、その他は 4 組。全組でフレームおよび姿勢評価の Rust ヒープ 4 指標が 0 だった。

| 既定バックエンドの負荷 | 変更前 | 変更後 |
|---|---:|---:|
| 32 要素の計算 | 2.9 | 6.2 |
| 65,536 要素の計算 | 684.1 | 690.5 |
| 小さい範囲分割、16 ms 休止後 | 70.0 | 76.9 |
| 64 関節 × 256 姿勢、均一 | 28.4 | 27.0 |
| 同、先頭 1/4 ブレンド | 51.0 | 53.6 |
| 均一、16 ms 休止後 | 355.9 | 276.2 |
| 先頭 1/4 ブレンド、16 ms 休止後 | 505.0 | 551.5 |

軽い計算の p95 差を調べるため、両版のプロセスを同じ 4 論理 CPU（affinity mask `0x55`）に固定し、順序を反転してさらに 8 組を測定した。32 要素の p95 中央値は双方 5.2 µs、65,536 要素は 804.5 → 650.6 µs、休止後の小さい範囲分割は 304.6 → 312.8 µs だった。休止後に遅くなったのは 8 組中 4 組。姿勢評価の均一負荷は 39.0 → 44.8 µs（4 組で増加）、先頭ブレンドは 61.2 → 57.4 µs（2 組で増加）。32 要素の最初の差は再現しなかった。

追加の Miri 検査では、既定構成の公開スコープテスト 6 件が通った。Rayon 構成の固定 nightly の Stacked Borrows は既知の `crossbeam-epoch 0.9.21` の診断（`internal.rs:567`）で停止した。Tree Borrows で借用した子スコープのテスト本体は通り、終了時のリーク検査が 5 件を報告した。Rayon の Miri 全体の成功は未確認。依存側の調査は Beads `sashiko-adv8` で追跡する。

<a id="job-range-profile"></a>

### JobSystem の範囲取得方式と完了時間

`2c0e10cd` と新しい範囲取得方式を、上記 Windows 機の同じ 64 関節・256 姿勢で比較した。Tracy 0.14.1 で 4 並列の評価を各 1,024 回収集し、各範囲の開始位置・長さと完了時刻を記録した。変更前はブレンドを含む先頭 16 SIMD グループが 1 範囲に残った 501 回の中央値が 95.8 µs、分割された 523 回が 60.3 µs だった。変更後は全 1,024 回で先頭部分が複数の範囲に分かれた。最初の範囲の開始から最後の範囲の終了までの中央値は 82.3 → 37.4 µs、そこからスコープが戻るまでの中央値は 6.5 → 2.9 µs だった。

以下は **Tracy とスケジューラカウンタを無効**にした release 版のスコープ完了時間（p50 / p95、µs）。各条件を別プロセスで 128 回予熱し、変更前と変更後の実行順を交互にした。連続実行は各版 8 組 × 1,024 回、16 ms 休止後は各版 6 組 × 32 回。各プロセスで全関節行列が逐次 SIMD の結果と一致し、計測窓内の Rust ヒープ 4 指標は各 0 回だった。

| 参加者数 | 条件 | 変更前 | 変更後 |
|---:|---|---:|---:|
| 2 | 連続・均一 | 36.5 / 40.9 | 36.6 / 42.2 |
| 2 | 連続・先頭 1/4 ブレンド | 96.1 / 134.4 | 95.9 / 137.5 |
| 3 | 連続・均一 | 42.6 / 72.9 | 27.5 / 64.4 |
| 3 | 連続・先頭 1/4 ブレンド | 53.7 / 90.7 | 53.9 / 62.5 |
| 4 | 連続・均一 | 33.5 / 36.8 | 22.2 / 26.0 |
| 4 | 連続・先頭 1/4 ブレンド | 54.5 / 85.9 | 40.5 / 49.6 |
| 4 | 休止後・均一 | 299.2 / 378.2 | 237.5 / 341.5 |
| 4 | 休止後・先頭 1/4 ブレンド | 582.0 / 734.4 | 319.1 / 507.4 |
| 8 | 連続・均一 | 35.3 / 68.2 | 29.4 / 65.6 |
| 8 | 連続・先頭 1/4 ブレンド | 61.4 / 122.3 | 68.7 / 144.0 |
| 16 | 連続・均一 | 62.1 / 127.7 | 42.1 / 98.6 |
| 16 | 連続・先頭 1/4 ブレンド | 82.6 / 152.5 | 63.9 / 128.9 |

4 並列の連続実行は両負荷とも 8 組すべてで p50・p95 が短縮した。8 並列の再測定（同一バイナリでさらに 8 組）ではブレンドが 57.1 / 113.8 → 56.7 / 86.6 µs、均一が 32.1 / 65.4 → 30.5 / 90.4 µs で、p95 は測定回により増減した。2 並列で範囲を共有する試作は均一負荷の p50 / p95 が 36.3 / 44.2 → 38.1 / 64.7 µs になったため、製品版の 2 並列では従来の分割方式を使う。

独立した 2 配列を 4 並列で同時に更新する別の release 試験（各版 10 組 × 512 回）では、計 128 要素の加算が 3.6 / 6.8 → 2.8 / 4.9 µs、計 65,536 要素を各 64 回演算する負荷が 527.9 / 660.0 → 527.4 / 588.7 µs だった。各範囲を個別にキューへ投入した試作では軽い加算が 4.7 / 13.5 → 6.4 / 20.6 µs に悪化したため、範囲はバッチ内で取得する。

Edge の共有メモリ版では 4 スレッドすべてが参加し、逐次版・2 並列版と同じチェックサム 3771654336 を返した。256 フレームの Rust ヒープ 4 指標は各 0 回。CPU 周波数とコア割り当ては固定しておらず、ゲーム全体のフレーム時間は未計測。

<a id="valley-render-jobs"></a>

## 残響の谷の描画準備を分担する

`sashiko-hhic`。Core i5-14600KF、GeForce RTX 3060（610.88）、Windows 11 ビルド 26300。D3D12 と Vulkan の `valley-tour` を 1920×1080、等倍 TAA、VSync 有効、無音、1 枚 1 tick、主スレッドは OS 自動で収録した。各回の 121～960 枚目で、フレームごとに `scene + graph_build + compile` を合計した。単位は ms。合流待ちを含み、GPU 実行や提示待ちは含めない。プロセス列は全スレッドで消費した CPU 時間の 1 枚あたりの平均。

### 並列度を選ぶ

変更前の基準は `55de8c5b`。主スレッドを含む人数を 1→4→2→8、8→2→4→1、2→8→1→4 の順で変えた。表は各回で求めた値の 3 回の中央値。1 は同じ実行ファイルの直列処理。

| API | 本数 | 準備 p50 | p95 | p99 | プロセス | 提示間隔 p99 |
|---|---:|---:|---:|---:|---:|---:|
| D3D12 | 1 | 3.630 | 6.209 | 8.210 | 16.499 | 17.900 |
| D3D12 | 2 | 3.463 | 5.775 | 7.622 | 16.425 | 17.337 |
| D3D12 | 4 | 3.457 | 6.054 | 8.005 | 17.001 | 17.435 |
| D3D12 | 8 | 3.536 | 6.164 | 7.542 | 17.020 | 17.641 |
| Vulkan | 1 | 3.649 | 6.059 | 8.413 | 17.392 | 17.173 |
| Vulkan | 2 | 3.423 | 5.580 | 7.852 | 16.704 | 17.019 |
| Vulkan | 4 | 3.469 | 5.864 | 7.396 | 17.671 | 16.973 |
| Vulkan | 8 | 3.488 | 5.884 | 7.881 | 16.908 | 16.936 |

2 本で直列から p50 が D3D12 で 4.6%、Vulkan で 6.2%、p95 がそれぞれ 7.0%、7.9% 短くなった。D3D12 の p50 は短縮目標の 5% にわずかに届かなかった。最速から 2% 以内なら少人数を優先し、両 API とも上限 2 本を既定にした。2 本の D3D12 の各回の p50 は 3.432、3.463、5.099 ms とばらついた。全試行とも約 60 fps で、ほかの CPU や場面でも同じ改善幅になる保証はない。

最初の 2 本の走行で入力は 4,173～4,358 個。大量描画に対する [`prepare_jobs` の自動判定](#standard-renderer-jobs)は変えず、`prepare_scene_jobs` に区画の配置処理と同じチームを渡した。スケジューラの累積合流待ちの増分は 1 枚あたり D3D12 で 0.260 ms、Vulkan で 0.237 ms。上記の準備時間に含まれる。

全 24 回で各フレームの tick 数と森林 LOD 別の個数が一致した。D3D12 では区画を配信中の入力数が 687 枚目に 5 個違う試行があり、直列同士でもバッチ後の描画数に最大 5 件の差があった。走行時間の比較とは別に、画面の一致は固定入力の QA で調べた。

- D3D12 の別収録（`--mode tracy --frames 240 --warmup 60 --render-threads auto`）で、61～240 枚目のうち主スレッドの森林と補助側の区画処理が重なったのは 177 枚。両スレッドの可視判定は 177 枚、影履歴と描画順の計算は 176 枚、3 か所すべては 175 枚で重なった。`profile zones RUN 204 --thread all --top 20` で各処理を確認できる。Tracy の区間は経過時間で、速度比較の表には含めていない。
- `valley-tour` と `forest-flight` で `--memory --frames 300 --warmup 120` を使用。両 API の直列と自動、計 8 回の 121～300 枚目で Rust ヒープ操作、VMA ホスト操作、ネイティブの資源・メモリ・記述子の作成と解放はいずれも 0 回。既存プールなどのリセットは各回 D3D12 720、Vulkan 1,260 回。起動時には区画と森林の描画候補を置く領域を追加予約する。配信を伴うすべての移動区間にこの結果を広げることはできない。

[フレーム計測の準備](../guides/profiling.md#frame-profiling)後、`cargo sashiko --project examples/echoes-of-the-valley --json profile run valley-tour --api d3d12 --cpu system --render-threads 2 --frames 960 --warmup 120` の人数と API を切り替え、`render_threads` と `render_preparation_ms` を確認する。[起動時の指定](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/play.md)と[分担の仕組み](../design/game-engine.md#共通-cpu-ジョブ)も参照。

### 統合後の確認

文書と素材処理の更新後、`ae406917` の実装と並列化を取り込んだ版で同じ素材を使った。途中の `9353fd90` は文書のみの変更。素材の SHA-256 は `5c7beeb9537a92aacf7f2c8cadb78de7930a1014b00fa8697af26632c43926b7`。

`valley-tour` で変更前と最終版の直列（`--render-threads 1`）、自動（`auto`、主スレッドを含む 2 本）を各 3 回測った。最終版の 2 条件は走行順を毎回入れ替えた。各回の 840 枚で求めた値の中央値を示す。

| API | 条件 | 準備 p50 | p95 | p99 | プロセス | 提示間隔 p99 | GPU p50 |
|---|---|---:|---:|---:|---:|---:|---:|
| D3D12 | 変更前 | 3.317 | 5.254 | 8.201 | 16.257 | 17.310 | 12.031 |
| D3D12 | 直列 | 3.354 | 6.500 | 8.500 | 16.183 | 17.268 | 12.015 |
| D3D12 | 自動 | 3.170 | 5.252 | 5.949 | 16.462 | 17.194 | 12.009 |
| Vulkan | 変更前 | 3.320 | 4.672 | 8.543 | 17.336 | 16.980 | 12.623 |
| Vulkan | 直列 | 3.311 | 4.749 | 7.831 | 16.443 | 17.027 | 12.645 |
| Vulkan | 自動 | 3.171 | 3.744 | 5.537 | 17.094 | 16.871 | 12.646 |

変更前から自動にすると、準備 p50 は D3D12 で 4.44%、Vulkan で 4.48% 短縮し、両方とも目標の 5% に届かなかった。p95 はそれぞれ 0.04%、19.86% 短縮し、悪化を 2% 以内に抑える条件を満たした。最終版の直列と比べると、自動は p50 を 5.50%、4.23% 短縮し、全スレッドの合計 CPU 時間は 1.72%、3.96% 増えた。いずれも約 60 fps だった。

並列化を始める件数を決めるため、区画を持たない `forest-flight` でも 1 本と 2 本を 1 回ずつ比べた。入力は 1,593～3,450 個。p50 は D3D12 で 1.914 → 1.887 ms、Vulkan で 1.890 → 1.858 ms。p95 はそれぞれ 2.689 → 3.276 ms、3.022 → 2.609 ms。中央値の差はともに 2% 未満で、D3D12 では p95 も悪化した。そこで自動設定は 4,096 個からレンダラーの仕事を分担し、それ未満のビューでは主スレッドで判定する。人数を明示した場合はこのしきい値を使わない。区画ごとの配置処理は独立して分担する。

しきい値を反映した自動設定で両 API の最初の走行を調べると、`valley-tour` では 1 枚平均で約 10 件のジョブを発行し、累積合流待ちの増分はともに 0.237 ms だった。`forest-flight` では発行数と合流待ちの増分がともに 0 だった。両コース・両 API の自動設定でメモリ計測を再実行し、先の 8 回と同じく定常区間のヒープ操作、描画資源の作成・解放は 0 回だった。

主スレッドを `--cpu high-qos` にした谷でも各 1 回比較し、準備 p50 は D3D12 で 3.334 → 3.133 ms、Vulkan で 3.318 → 3.172 ms。`--mode baseline` の計測機能を減らした通常ツアーでは両 API とも直列と 2 本が約 60 fps だった。

同一の [QA シナリオ](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/qa/step.toml)を固定 tick、640×360 で実行。`qa run step` と `qa compare` を D3D12・Vulkan の通常版同士、開発検証版同士で行った。各 10 フレームの検査で異常はなく、保存した各 7 枚で表示色、検査用の各画像、配置の対応に差分も欠落もなかった。検証設定をまたいだ比較では D3D12 で 1 画素に 1 階調の差が出たため、設定をそろえて判定した。

<a id="frame-thread"></a>

## 描画準備がときどき長くなる原因と Windows の実行方針

`sashiko-w15o`。Core i5-14600KF（P 6 コア・12 論理 CPU、E 8 コア）、GeForce RTX 3060 12 GiB（610.88）、Windows 11（ビルド 26300）。
[ゲームスレッドの設定](../design/game-engine.md#frame-thread)を[共通 CLI](../guides/profiling.md#frame-profiling)で比較した。
1920×1080、等倍 TAA、VSync 有効、無音、1 枚 1 tick。各プロセスで 960 枚を提示し、121～960 枚目を集計。
リモートからの自動走行で、詳細記録の更新時にはウィンドウにフォーカスがなかった。
提示間隔はアプリでの成功間隔であり、実表示時刻やフォーカスのある通常プレイの結果は未確認。

### 同じ場面の CPU 速度を比較する

調査専用に `6235c87d` の release に固定演算を加えた。D3D12 の谷を OS 自動で 2 回走行し、
描画コールバック内のシーン描画の直前と直後に、64 ビット整数に 19 を加算して右に 7 ビット回転する依存演算を 8,192 回繰り返した。
入力と出力に `black_box` を使い、2 回の経過時間の平均をそのフレームの観測値とした。
主要 CPU 時間は互いに重複しない更新、グラフ構築、コンパイル、送信の経過時間の合計。待ちと中断を含む。

- フレーム番号、ドロー数、インライン転送量、森林オブジェクト数、tick 数が同じで、両走とも描画の両端が E コアだった 818 組を照合した。
  固定演算の走行間の差と各処理の差の Spearman 順位相関は、主要 CPU 時間 0.953、グラフ構築 0.944、更新 0.905、送信 0.903、GPU 描画 −0.097。
  前後 4 回とも同じ論理 CPU だった 26 組に絞ると、主要 CPU 時間は 0.981、GPU 描画は −0.105。
- 例として 143 枚目は 2 走の計 4 回とも論理 CPU 15。1,668 ドローで固定演算 4.25 / 21.40 µs、
  グラフ構築 5.21 / 19.46 ms、主要 CPU 時間 8.17 / 32.57 ms、GPU 描画 12.04 / 12.13 ms だった。
- 最初の走行で 1 秒ごとに採った Windows の `Processor Information` の `% Processor Performance` を、グラフ構築の中点を含む区間と描画開始時の論理 CPU で照合した。
  先頭と末尾の集計区間を除き、性能指標の平均が 45% 未満の 6 区間と 75% 超かつ E コア群の利用率が 67% 未満の 7 区間を比較した。
  各区間平均の中央値は性能指標 29.9 / 80.1%、固定演算 16.55 / 6.93 µs、主要 CPU 時間 25.63 / 11.59 ms。
  別のコンパイルで E コア群が混んだ試行では固定演算が速くても描画準備が遅れる例があった。
- 同じ調査用バイナリで、提示再試行中の入力ポーリングを省く、主スレッド優先度を 1 段上げる、理想プロセッサを P コアにする実験でも、提示間隔 p99 はそれぞれ 40.32、39.91、38.97 ms だった。いずれの変更も採用していない。

主な変動は同じ処理を実行する主スレッド全体の速度と連動していた。両端の CPU 番号や秒単位の性能指標からは、区間内の移動、割り込み、OS の配置理由、各フレームの実クロックを特定できない。製品や通常の詳細記録には固定演算を含めていない。

### 主スレッドの 3 方式を実機で比較する

D3D12 と Vulkan で「設定」の「CPU 設定」を左右・決定で切り替え、要求と適用状況、設定ファイルを照合した。
別のテストプロセスで許可する論理 CPU をあらかじめ制限すると、CPU Sets を選んでも既存の制限を保ち、OS 自動で動作する旨を表示した。

以下はすべて **OS 自動 / HighQoS / CPU Sets** の順。いずれもプロセスの固定と優先度変更は行わず、
CPU Sets のときはゲームの主スレッドだけに設定時点で利用できた高速コア群を指定した。HighQoS と CPU Sets は併用していない。
この PC では通常計測で CPU Sets に 5～6 個の物理コアが選ばれた。初回起動は OS 自動で、変更後は保存した希望値で起動する。

通常計測は各条件 3 走の 2,520 枚をまとめた値。25 ms は 60 FPS の 1 枚分の 1.5 倍を目安とした。

| シーンと API | 平均 FPS | 提示間隔 p99（ms） | 25 ms 超（枚） |
|---|---:|---:|---:|
| 残響の谷・D3D12 | 42.41 / 60.00 / 60.00 | 40.32 / 17.50 / 18.10 | 1,062 / 0 / 1 |
| 残響の谷・Vulkan | 53.79 / 60.00 / 59.99 | 36.90 / 17.14 / 17.77 | 396 / 0 / 3 |
| 森林飛行・D3D12 | 59.38 / 60.00 / 60.00 | 22.86 / 17.62 / 17.64 | 5 / 0 / 0 |
| 森林飛行・Vulkan | 59.95 / 60.00 / 60.00 | 24.68 / 17.04 / 17.63 | 23 / 1 / 1 |

全 4 条件で各方式 10,080 枚のうち 25 ms 超は 1,486 / 1 / 5 枚。
4 条件の合計では平均 52.85 / 60.00 / 60.00 FPS、p99 は 38.42 / 17.48 / 17.81 ms。
主スレッドが使用した CPU 時間は平均 17.74 / 16.48 / 16.44 ms。CPU Sets では大幅な遅れが減ったが、
1/30 秒を超えたものが 1 枚あり、すべてのフレームが 16.67 ms 以内に収まる保証はない。
OS 自動での遅れやすさは、特に谷の D3D12 で大きかった。3 走の平均は個別に 45.24、36.84、46.53 FPS。

#### CPU と GPU の内訳

別プロセスで詳細記録を各条件 1 走、840 枚ずつ採った。E コアはこの PC の論理 CPU 12～19。
再試行は枠や表示の準備ができるまで 1 枚あたりに繰り返した回数の平均で、提示の成功回数には含めていない。

| 詳細記録| 更新時の E コア（枚） | 主要 CPU p99（ms） | GPU 描画平均（ms） | 再試行（回/枚） |
|---|---:|---:|---:|---:|
| 残響の谷・D3D12 | 840 / 0 / 0 | 29.68 / 5.26 / 13.13 | 12.37 / 12.36 / 12.33 | 96 / 572 / 495 |
| 残響の谷・Vulkan | 838 / 0 / 0 | 37.76 / 4.82 / 16.23 | 13.15 / 13.27 / 13.13 | 40 / 494 / 398 |
| 森林飛行・D3D12 | 837 / 0 / 0 | 22.40 / 2.84 / 9.78 | 6.97 / 6.90 / 6.91 | 20 / 656 / 541 |
| 森林飛行・Vulkan | 840 / 0 / 0 | 24.43 / 2.54 / 9.50 | 7.58 / 7.87 / 7.67 | 10 / 550 / 480 |

CPU と時刻を合わせられた記録は描画 10,080 枚、提示処理 10,080 枚（各 10,080 枚中）。

OS 自動では提示間隔が 25 ms を超えた 364 枚中、345 枚で主要 CPU 時間が 16.67 ms を超えた。
谷でフレーム番号、tick、ドロー数、転送量、森林オブジェクト数、ページ数、各 LOD・クラスター数が
3 方式で一致した D3D12 の 322 組は、主要 CPU が平均 11.22 / 4.33 / 4.88 ms、GPU 描画は 12.14 / 12.13 / 12.11 ms。
Vulkan の 327 組は主要 CPU が 17.54 / 4.16 / 5.59 ms、GPU 描画は 12.93 / 13.05 / 12.92 ms。

CPU Sets では 3,360 枚での主要 CPU 時間が平均 4.20 ms でも、入力処理に 5.90 ms、提示処理に 3.77 ms を使い、
1 枚平均 479 回の再試行があった。これらの区間は待ちや中断も含む。
森林飛行・Vulkan の 717 枚目は提示間隔が 27.52 ms、主要 CPU は 2.19 ms、GPU 描画は 7.03 ms だった。
前のフレームの提示用 GPU 処理が始まったのは 717 枚目の開始から 27.20 ms 後で、提示枠の再試行は 686 回。
遅れが再試行中に発生したことはわかるが、OS やドライバー内部での理由は未特定。
このため、描画の並列化とは別に、入力を維持しながら提示枠を待つ方法にも改善の余地がある。

#### 連続飛行と同期を外した場合

森林飛行は同一プロセスで 5 往復し、最初の 1 往復を除く 3,840 枚を各条件で集計した。
D3D12 は平均 53.49 / 60.00 / 60.00 FPS、p99 は 25.59 / 17.83 / 17.90 ms、25 ms 超は 51 / 0 / 0 枚。
Vulkan は平均 56.78 / 59.97 / 60.00 FPS、p99 は 35.57 / 17.83 / 17.47 ms、25 ms 超は 65 / 3 / 1 枚。

D3D12 の OS 自動は準備後の 4 往復で 58.53、52.60、51.71、51.70 FPS だった。連続飛行は各条件 1 走で、熱や電力の影響は測っていない。

VSync を切った 1 走ずつの結果。平均だけでなく、1/60 秒を超えた枚数でも余力を確認した。
同期の有無で待ち方も変わるため、同期有効時の実表示をこの値から予測することはできない。

| シーンと API | 平均 FPS | 提示間隔 p99（ms） | 1/60 秒超（840 枚中） |
|---|---:|---:|---:|
| 残響の谷・D3D12 | 60.55 / 79.74 / 77.18 | 41.83 / 20.05 / 21.56 | 245 / 14 / 87 |
| 残響の谷・Vulkan | 60.13 / 73.27 / 71.98 | 46.37 / 19.33 / 22.95 | 188 / 18 / 51 |
| 森林飛行・D3D12 | 114.55 / 146.72 / 140.65 | 21.86 / 9.25 / 11.47 | 62 / 0 / 1 |
| 森林飛行・Vulkan | 107.73 / 123.06 / 119.28 | 22.13 / 14.84 / 13.53 | 65 / 0 / 2 |

#### D3D12 で計測中の提示枠がすべて使用中になった場合

森林の詳細記録中に、GPU の完了を待っているだけの状態で `TimingSamples / ReleaseResults` が返り、1 走が中断した。
中断分と修正前の詳細記録は上の比較に含めず、両 API の詳細記録を取り直した。通常計測は提示の時刻計測を有効にしない。

- 詳細記録と同じゲーム引数に `--present-frames 1` を加え、森林飛行を 480 枚、準備 60 枚で実行した。
  修正前は HighQoS で VSync の有無にかかわらず同じエラーが発生した。
  修正後はその 2 条件と VSync 有効時の OS 自動・CPU Sets の計 4 走が完走した。
  全 1,920 枚中 1,844 枚で空き枠を再試行し、描画と提示の GPU 時間を全 1,920 枚で回収した。
- `d3d12_windowed_resize_cancel_pending_shutdown_and_frame_memory` で、送信直後の使用中の枠と、完了結果を取り出さずに使い切った計測枠を別々に確認した。
  後者は新たな送信前に回収を求め、1 件を消費した後、同じ画像で 1 回だけ送信できた。
  [実機試験](../development/gpu-tests.md#windows-presentation)の通常区間（18 画像、36 提示）は製品相当と `frame-profiling` 付きの両方で
  ヒープ操作・ネイティブ資源やメモリの作成と破棄が各 0 回。別のデバッグレイヤー・GPU 検証付きではヒープ確保 13 回（983 バイト）、警告・エラー 0 件。

ゲーム側は森林飛行で `--mode frame --memory --frames 240 --warmup 60` を各 API・各方式で 1 走ずつ実行した。
準備後の 180 枚 × 6 走は Rust ヒープ操作、VMA のホスト用コールバック、ネイティブ資源とメモリの作成・破棄が各 0 回。
既存枠のリセットは 1 走あたり D3D12 が 720 回、Vulkan が 1,260 回。ドライバー内部は対象外。
別の `--mode tracy --frames 120 --warmup 30` では、森林飛行・D3D12・CPU Sets と谷・Vulkan・HighQoS で
キャプチャの識別情報、各 120 フレームの区間と、準備後 90 枚の時刻を照合した。

#### 再現方法

[計測 CLI の準備](../guides/profiling.md#frame-profiling)に従い、同じ課題のフォルダで
`examples/echoes-of-the-valley/pipeline/prepare.py` と `valley-forest` を実行する。通常の谷は 2,094 本・114 ページ、
2 km 四方の森林飛行は 102,400 本・5,461 ページ。
通常計測は `967633fa`、[提示枠の再試行](../design/implementation-policy.md#d3d12-presentation)を修正した詳細記録は `43b37132`。ゲーム入力の SHA-256 は `113dec74529d`、森林飛行の追加データは `ebe9b34ddcad` で始まる。
入力を作り直した後は、新しい全条件で共通のハッシュを確認する。フォント画像はゲームのソース内の文字にも依存する。

- 通常計測は `--mode baseline`、詳細記録は `--mode frame`。通常の長さは `--frames 960 --warmup 120`。各構成の release を使い回し、比較する 3 方式で `exe_sha256` を一致させる。
  CLI に `--cpu system`、`--cpu high-qos`、`--cpu cpu-sets` を指定する。プロセス全体を固定する `performance-cores` は集計に含めない。
- `--preset valley-tour` と `--preset forest-flight`、`--api d3d12` と `--api vulkan` の組み合わせで、通常計測は 3 走、詳細記録は 1 走。
  通常計測では各方式が最初、中央、最後に 1 回ずつなるよう順を変える。GPU は排他利用する。
- `summary` の `frame_thread` で希望と適用を照合し、`compare` の `conditions_changed` を確認する。
  走行を合わせるときは `frames.sqlite` の `samples` から `frame > 120` の `ns` を集め、枚数を合計秒数で割って平均 FPS、
  昇順で枚数の 99% を切り上げた位置を p99 とする。25 ms 超は `ns > 25000000` の件数。
- 連続飛行は通常計測で `--frames 4800 --warmup 960` を指定する。最初の 1 往復を除き、続く 4 往復を測る。
  同期を外す追加試験は元の 960 枚・準備 120 枚に戻し、通常計測に `--no-vsync` を足す。

<a id="frame-profiling"></a>

## フレーム計測と CPU・GPU の時刻合わせ

`sashiko-vu2h`。[収録と画像化の手順](../guides/profiling.md#frame-profiling)を Windows、Core i5-14600KF、GeForce RTX 3060 12 GiB（610.88）で確認した。開発者がホストでウィンドウを操作する手順はない。
提示要求の成功間隔、アプリ側の経過時間、OS が計上した CPU 使用時間、グラフと提示コマンドの GPU 所要時間を区別した。
Windows の画面表示完了、ドライバーの内部処理、未計装コードのスタックは観測していない。

計測実装 `47fffe2e`（霧描画の変更を含む `168c9b97` 上）。Windows の通常スケジューリング、VSync 有効、1920×1080、等倍 TAA、無音、release で実施した。
同じデータと各 API の標準シェーダーで `baseline` と `frame` を各 1 回ずつ実行。960 枚のうち先頭 120 枚を除外した。
fps と主スレッド CPU は基準 / 計測時、ほかは計測時の値。時間は ms、同期は描画 / 提示それぞれ 840 枚中の件数。

| 条件 | 平均 fps | 提示間隔 p95 / p99 | 主スレッド CPU 平均 | GPU 描画平均 | 同期枚数 |
|---|---:|---:|---:|---:|---:|
| 森林 D3D12 | 56.82 / 59.02 | 21.51 / 23.67 | 16.72 / 16.52 | 6.92 | 840 / 840 |
| 森林 Vulkan | 59.80 / 59.93 | 20.72 / 24.47 | 15.51 / 15.64 | 7.73 | 840 / 840 |
| 谷 D3D12 | 41.01 / 35.28 | 39.00 / 41.57 | 23.49 / 27.27 | 12.51 | 840 / 840 |
| 谷 Vulkan | 33.54 / 35.24 | 38.67 / 40.69 | 28.31 / 26.67 | 12.99 | 840 / 840 |

全 4 条件でウォームアップを含む各 960 件について、提出 ID の順序、グラフ ID の一意性、GPU パスと末尾処理の合計（ns への丸めを許容）を確認した。通常収録の同期に使った対応点の最大ずれは 43.4 µs、誤差見積もりの最大は 23.9 µs。森林 D3D12 の 42,396 回の再試行の内訳は DXGI 42,091 回と描画枠 305 回。再試行回数は待ち時間を表さない。

これらの差には Windows のスケジューリングと実行ごとの揺れを含む。谷の D3D12 で計測 → 基準の順を逆にしても主スレッド CPU は基準 22.90 ms、計測 25.95 ms だった。既定設定での計測費用が 0.2 ms 以内とは確認できない。
同じ区間を `--cpu performance-cores` で実行すると、VSync 有効では 60.00 / 60.00 fps、主スレッド CPU は 16.44 / 16.56 ms。さらに `--no-vsync` を指定すると 79.91 / 79.95 fps、12.43 / 12.41 ms だった。追加条件は各 1 回。CPU 割り当てによる差と計装の費用を混同せず、比較には同条件の基準実行を添える。

森林のメモリ確認は `--memory --frames 480 --warmup 120` で別に実施した。各 API とも 360 枚で Rust のヒープ操作、VMA のホスト側操作と描画資源の生成・破棄は各 0 回。プールのリセットは D3D12 1,440 回、Vulkan 2,518 回。初期準備と計測後のファイル生成は区間外。

開発用検証を有効にした谷の 120 枚も両 API で終了した。Vulkan は集計対象 90 枚すべて同期した。D3D12 は 2 区間のずれが 276,444 ns、2,828,732 ns で、基準を超えたため GPU の経過時間だけを表示した。通常・開発用検証の両構成でリサイズ、キャンセル、未回収での終了、2 ウィンドウ、画面読み戻しも実機で確認した。

森林 D3D12 の `--frames 150 --warmup 30 --stall-at 65` で 40 ms の遅延を入れると、最も遅いフレームは 65 枚目（64.39 ms）。`test_stall` は 40.88 ms、GPU 描画は 6.24 ms だった。保存された 960 枚の記録から Python 起動を含めてタイムライン PNG を 1 枚作るのに、4 条件と再生成の計 5 回で 0.44～1.43 秒かかった。

通常権限の Tracy 0.14.1 では、専用の収録 ID とフレーム数を照合し、フレーム別の自己時間、呼び出し数、ソース位置と全体の呼び出し関係を保存した。トレースの長さやイベント数で費用が変わるため、通常プレイの速度評価からは分ける。

<a id="cpu-stack-profiling"></a>

## 最適化済みCPUスタック・schedulerの調査環境

`sashiko-jat`。容量エラー・資源探索・共通形式の改善を公開した`607bdf9`を基準に、
[CPU調査CLI](../development/diagnostics.md#cpu-profiling)と、二API共通の`profile_workload`を追加した。
`profiling`はreleaseを継承し、full debug情報とstripなしだけを変更する。
最適化・assert・overflow・LTO・codegen設定を調査用に変えず、追加検証とnative metricsも独立させた。
保存したEXE/PDBをhash・GUID/ageで再確認し、source hash・toolchain・実効featureと結び付ける。
専用UUIDのWPR instanceだけを操作し、開始失敗や結果不明時には所有を推測してcancelしない。
UAC昇格やOS設定変更はCLIへ組み込まず、収集だけを管理者プロセスから実行する。
一度起動した管理者プロセスで複数runを収集でき、build・通常試験・保存済みETL解析は管理者権限を要しない。

Windows x64、Intel Core i5-14600KF、RTX 3060／driver 610.88、Rust 1.99.0。
WPR 10.0.26100.9818、WPA exporter 11.7.383.39833、xperf 10.0.26100.4654、
行解決にはLLVM 18.1.4を使用した。`CPU.Verbose`でSampledProfile・CSwitch・ReadyThreadのstackを収集した。
最初の通常権限での開始は`0xc5585011`で失敗し、OSのUAC確認後に実収集した。
raw ETL・system-wide CSV・symbolsはローカルに保持し、共有する証拠は対象processの集計に限定する。

### 実サンプルからソースまでの対応

Vulkan・256資源・8,192 frameの最終runでは、QPCの16組の実値が同じETL時刻原点に一致した。
測定窓は`0.3785166..3.4578062 s`、main TIDのrunningは3,071.8978ms、readyは7.2695ms、
未分類off-CPUは0.1223msだった。未分類をblockedやゼロへ置き換えていない。
3,061個のleaf sampleは全てCount=1で、weightは3,040.2765ms。sample数は関数の呼出回数ではない。
Events/Buffers lostはともに0。実ETLの専用BEGIN/END markerもQPC窓を囲むことを確認した。
全threadのrunning/ready/blocked合計はwallを超え得るため、main threadと分ける。
schedulerのrunningはCPUへ割り当てられた区間であり、割込み等も関わるため、
OSのcharged CPU時間やsample weightと同値とはしない。

Images表の実ロードアドレス`0x7FF668840000`は、PEのpreferred base `0x140000000`と異なる。
採取した命令アドレスから実baseを引いたRVAを対応PDBで解決し、12アドレス全てでソース行を得た。
Renderer由来の16スタックフレームでは、manifestの正規化source hashと行の存在も全て一致した。
例えば実IP `0x7FF66889E779`は`GraphWork::submitted`の`work/record.rs:280`、
`0x7FF66887C04B`は`RecycleQueue::drain_into`の`graph/cache.rs:39`へ対応する。
関数entryの代理アドレスを採取IPとして使っていない。caller stack・inline・未解決native frameも保持する。
D3D12の256資源runでも、26,461 sampleから実IP 12個を解決し、全てでソース行を確認した。
repository由来の20 inline frameもhashと行が一致し、`FrameSubmission::wait`、
`Registry::bind`／`commit`、`bounded::prepare`、Graph構築・解析・submitへ対応した。
同runの`n/a` stack 204件はCPU/selfの費用を保持してinclusiveのframeへ分割せず、欠損として記録した。
最適化による行位置の曖昧さ、driverやOSの未解決symbol、短い処理のsampling漏れは残る。

実CSVの確認で、WPAの既定groupingがprocess小計だけを出すことが分かり、leaf出力へ修正した。
また同一Old/New PID・TIDのself-switchでは過去のLastOut/Readyが残る実例があり、
このidentityを明示確認した行だけoff-CPUを0として扱う。近接時刻から推定しない。
Ready/Standby/DeferredReady、Waiting、未分類状態を分け、staleな起床時刻による二重計上を拒否する。
readying側stackとnew thread stackは列の意味を保持し、後者を待機原因と断定しない。

### ビルドと収集の費用

cleanな同一sourceのrelease／profiling archiveを使い、全条件を同じ管理者contextとした。
16 byteの可変入力を4／256資源のcopy chainへ流し、1 in-flight・yield poll・seed 42、
500ms warmup後に65,536／8,192 frameを実行した。
API×規模×通常release／非収集profiling／収集中profiling×独立3 processの計36回が成功し、
同じframe数のcontent digestと最終native validation結果も一致した。
順序を入れ替え、測定中にbuild・GPU試験・offline ETL解析を並行させなかった。
12本のヘッドレスETLのうち11本はlossゼロで、各条件に2〜3本、3,061〜26,461 sampleの有効なrunがある。
Vulkan・4資源の3回目は36,095 eventの欠落でWPA/xperfが拒否し、stack/scheduler受入から除外した。
保存停止前のWPR statusは0だったため、statusだけでlossゼロとはしない。
raw失敗記録を保持し、`-tle`／`-tti`で通したり欠落をゼロで埋めたりしなかった。
表のOS CPU counter・内容照合とETLの品質は独立した観測である。

以下はprocess累積CPU時間をframe数で割った値の、独立3 runの中央値である。
main thread CPU、QPC wall、各runのmin/maxと個別値も証拠へ残す。

| API／資源数 | 通常release | 非収集profiling | 収集中profiling | 収集中／非収集の中央値比 |
|---|---:|---:|---:|---:|
| Vulkan／4 | 51.737µs | 50.545µs | 52.929µs | 4.7% |
| Vulkan／256 | 373.840µs | 375.748µs | 379.562µs | 1.0% |
| D3D12／4 | 152.349µs | 140.429µs | 200.748µs | 43.0% |
| D3D12／256 | 957.489µs | 1,001.358µs | 1,668.930µs | 66.7% |

これらは人工的な1 in-flight転送負荷の値であり、API全般の優劣や表示FPSを示さない。
debug情報を加えた差にもrun変動があり、無費用とは主張しない。
特にD3D12は変動が大きい。4資源の非収集profilingは68.4〜170.5µs、収集中は78.4〜263.2µs、
256資源はそれぞれ988.0〜1,020.4µs／1,102.4〜3,229.1µsだった。
表の比は3 runの記述統計であり、一定の計測overheadや因果効果を保証しない。
収集中の遅さだけをRendererの不要処理と判定しない。
通常性能の比較は非収集runを使う。clock・affinity・powerと他のdesktop負荷は固定していない。
外部markerのCLI開始を含む経過時間中央値はbegin 77.6ms／end 76.8msで、QPC測定窓の外にある。
停止・ETL mergeのwall時間もRendererのCPU処理へ加算しない。
ライブラリへETW依存や毎draw/frameのmarkerは追加せず、専用文字列・collector処理はPython側だけにある。
caller exampleのphase timerと既存runtime/GPU計測、native検証、memory counterは区別した。
