# 描画パイプラインと共通基盤

カメラごとに描画手法を選び、一つの Graph に記録する。依存は
アプリ → 個別の描画手法 → `sashiko-renderer` → `sashiko-renderer-core` の順とする。
個別の描画手法はほかの画風の材質・シェーダー・履歴を用意せずに使えるようにする。

## クレートの選択と移行手順

| 直接使うクレート | その層で決めること |
| --- | --- |
| `sashiko-renderer-core` | Graph、Program、リソースの寿命、容量、GPU への提出と完了 |
| `sashiko-renderer` | カメラと座標、メッシュと姿勢、個体、材質スロット、ビューの記録と確定、[未完了フレームの管理](#frames-in-flight)、Unlit、Canvas、SDR 出力 |
| `sashiko-renderer-pbr` | 標準の Renderer と Frame、材質評価、ライティング、影、Forward+ と Visibility Buffer、物理露出と履歴 |
| [`sashiko-renderer-watercolor`](../guides/watercolor.md) | 水彩専用の材質と光、制御マップ、にじみと縁の濃淡、紙の合成 |

既存アプリで標準描画を続ける場合は Cargo の依存名・パス・機能指定を
`sashiko-renderer-pbr`、Rust の参照を `sashiko_renderer_pbr` に変更する。
`MeshData::surface` と `MeshData::skinned_surface` は共通の頂点形式を受け付ける。
[標準シーンの組み込み](../development/rendering.md#scene-materials)では
`pipeline::ViewRenderer` が `ViewRenderer<PbrScene>` を、
`view::CameraView` が照明・露出を含む `CameraView<ViewInput>` を指す。
標準の記録結果は `frame.update::<StandardPipeline>(view_id)` で取得する。
低水準の `pipeline::Draw` で半透明の並べ替え位置を指定する場合は、`RenderObject` と同様に
`sort_center = Some([x, y, z])` を使う。既定の `None` では、画面に映る半透明の個体を
並べ替えるときだけ現在のメッシュ境界の中心を求める。
画風ごとの処理を core や共通側の機能フラグに追加する必要はない。

## 独自の描画方式を追加する

1. `sashiko-renderer` に依存し、`instance::MaterialTable<T>` に専用の材質を登録する。
   `MaterialSlot` が個体と材質の対応を表す。たとえば既存の `MaterialHandle` と同じ
   スロットに `bind` すれば、同じメッシュと材質番号を別の方式から使える。
   アプリが先に `MaterialSlot::fresh()` で番号を用意する場合は、標準側でも
   `Materials::insert_pbr_at` または `create_unlit_at` でその番号に登録する。
   パラメーターや GPU 上のレイアウトは各方式が決める。
2. `GeometryScene<MaterialTable<T>>` を `ViewPipeline::Scene` に指定する。
   追加の個体入力には `Instance<E>` を使う。カメラやシーン入力自体を拡張する場合は
   `ViewScene` を実装する。共通の `Camera` に光源や露出を持たせる必要はない。
3. `reserve` で同時ビュー数分の資源を確保し、`check_object` でメッシュと材質の組を調べる。
   `record` で方式固有のパスを組み、`ViewImages` に単一サンプルの線形 RGBA16F と
   任意の D32 を返す。追加の画像や仮の履歴は方式固有の `Update` に持たせる。
4. `ViewRenderer` で `prepare_pipeline` と `register_view` を呼び、GPU 資源を準備する。
   各方式に `initialize_pipeline` を呼び出し、アップロードがあれば完了を待ってから
   `prepare_all` でシーンを登録する。材質を差し替えたときは影響する各方式に
   `prepare_scene` で変更した組を渡す。登録済みの別ビューへ切り替えるだけなら再登録は不要。
   [独立した Toon の例](../development/renderer-examples.md#independent-toon)が一連の処理を示す。

同じ `ViewScene` の方式は一つの `ViewRenderer` に登録し、カメラごとに選ぶ。
異なる入力型を使う場合はそれぞれのドライバーで `begin_host_frame` と
`finish_recording` を呼び、同じ Graph を次のドライバーへ渡す。
ホストは一度だけ提出し、それぞれの `RecordedViews::publish` に同じ受理票を渡す。
同じスロットでも方式ごとの材質登録は独立しており、自動変換は行わない。
[混在の実機試験](../../crates/sashiko-renderer-pbr/tests/view_pipelines/shared.rs)では
同じ個体配列に標準と Toon の別々の材質表を適用し、同じ Graph に記録する。

一つのドライバーで複数の `Meshes` を使うとき、`prepare_scene` と `prepare_all` は
登録元ごとの姿勢数を合算し、Graph 全体で使う CPU キャッシュを予約する。
同じ登録元を別のビューに準備しても二重に数えない。姿勢を追加したら再度準備する。
登録元の破棄は次の準備時に集計へ反映し、確保済みの領域は再利用する。
補助パスだけで使う姿勢も含める場合、`ViewRenderer::reserve_frame_poses` に
同じ Graph で使う異なる姿勢の総数を渡せる。GPU の変形と転送は
各 `Meshes::reserve_poses` で同じ `Preparation` に別途予約する。

スキニング済みの頂点を異なるドライバーでも共有する場合、ホストは
`RefCell<FramePoses>` を一つ用意する。準備時に異なる姿勢の総数を `reserve` に渡し、
Graph ごとに一度だけ `begin(graph.graph_id())` を呼ぶ。`Geometry::with_poses` と
`SceneInput::with_poses` に同じキャッシュを渡す。
[姿勢の変更と Graph の切り替え](../../crates/sashiko-renderer-pbr/tests/shared_geometry.rs)
で以前の頂点は再利用しない。

<a id="frames-in-flight"></a>

## 未完了フレームの管理

[`FramesInFlight<T>`](../../crates/sashiko-renderer/src/frames.rs) は一つの `Runtime` に
提出した描画の ID と、完了まで保持する情報 `T` を提出順に管理する。
準備時の `frames_in_flight()` と同じ上限でキューを一度確保する。
画風を切り替えても同じ描画先の上限を共有できる。

1. 表示先の取得や Graph の記録前に `try_reserve()` で空きを確保する。
   満杯なら描画を見送る。未提出の予約は破棄するだけで取り消せる。
2. 提出が受理されたら `slot.accept(&receipt, data)` で ID と情報を記録する。
   以後、公開や提示に失敗しても回収の対象に残る。
3. `wait_next(runtime, timeout)` は先頭の ID だけを待ち、完了結果と `T` を返す。
   `None` は空または未完了を表す。両者は `is_empty()` で区別できる。
   同じ ID の結果を別の場所で受け取らず、キューが空になるまで所有者を維持する。

[Windows の標準描画](../../crates/sashiko-renderer-pbr/src/frame/window.rs)は
露出の読み戻し情報を `T` に保持する。転送や別のビューの結果は消費しない。
画像の提示待ちと提示側が保持する画像の寿命は描画の完了と別に扱う。

### WebGPU の Canvas

[`frames::browser`](../../crates/sashiko-renderer/src/frames/browser.rs) は
`webgpu` を有効にした `wasm32-unknown-unknown` 向けに、読み戻しのない表示を扱う。
標準の `DEFAULT_CANVAS_FRAMES` は 2 枚。`FramesInFlight<()>` に対して次の順に呼ぶ。

- `poll_canvas(scene)` は待ち時間をゼロにして回収する。`scene` には `Runtime` を直接渡せる。
  メッシュなども回収する場合は `CanvasScene` を実装し、`collect()` でシーンの解放処理と
  `Runtime::collect_released_images` を行う。
- [ブラウザーホスト](game-engine.md#browser-host)の `ready()` では、返された状態の
  `is_idle()` を呼ぶ。`draw()` では 1 枠でも空いていれば描けるため、直接 `begin(target)` を呼ぶ。
  空きがない場合と表示サイズがゼロの場合は `None` が返る。
- 取得した `CanvasSubmission` の `submit` で、ブラウザーに制御を返す前に Graph を提出する。
  この呼び出しが ID を記録する。返された受領証で各描画方式の更新を確定する。
- サイズ変更、別の読み戻しを伴う保存、終了の前は `drain_canvas(scene).await` で
  ブラウザーに制御を返しながらすべて回収する。途中で待機を中止しても未回収の ID は残る。

<a id="watercolor"></a>

## 水彩描画の構成

[Montesdeoca らの 2017 年の研究](https://doi.org/10.1016/j.cag.2017.03.002)を参考に、
モデルに描いた制御値を下塗りと画面上の効果の両方に使う。
[水彩レンダラー](../../crates/sashiko-renderer-watercolor/src/renderer.rs)は PBR と同じ層にあり、
`ViewRenderer<WatercolorScene<E>>` が個体の `MaterialSlot` と水彩材質の対応を準備する。
影と下塗りには同じ変形済みの頂点を渡す。カメラ固有の設定は `WatercolorCamera` に持ち、
フレームごとに更新できる。過去のフレームや時刻ごとの乱数には依存しない。

| 順序 | 処理と出力 |
| --- | --- |
| 1 | 平行光 1 灯の正射影から、影を落とす個体だけを D32 に描く。中心と半径はワールド座標で指定する。 |
| 2 | 面の向きと影から色相変化と希釈を計算し、点光源があれば顔料の濃度を適用する前に照らす。下塗りを RGBA16F、制御値を RGBA8、深度を D32 に同時出力する。輪郭の変位は補間して下塗りと制御値のアルファに保存する。 |
| 3 | 2×2 画素を調べ、縁用の平均輝度と、最前面から深度許容差内の色・湿り気を求める。半解像度の各辺は切り上げ、半端な画素は端を複製する。 |
| 4、5 | 半解像度で横、縦の順に 5 点の輝度ぼかしと 21 点のにじみを計算する。縮小と各方向の出力はそれぞれ 2 枚の RGBA16F。 |
| 6 | 元の解像度で輪郭の揺らぎと紙の歪みを適用し、にじみ、縁の濃淡、谷にたまる顔料と紙の凹凸を合成する。表示用の線形 RGB と不透明のアルファを RGBA16F で返す。 |

輪郭の変位は頂点位置に加えず、紙の合成で参照位置を動かす。法線や UV が分かれた
折り目でも面の間に隙間が生じない。変位方向と逆方向の両方で参照先が元の画素より
許容差を超えて奥にある場合、細線を飛び越えないように各軸の変位を半画素までに抑え、
元の深度と制御値を使う。面の表裏と輪郭の判定には、透視投影では視点への方向、
平行投影ではカメラの前方と逆の一定方向を用いる。

縮小画像には 2×2 内の最前面の位置を 2 ビット、湿り気を 9 ビットで保持する。
合計は 0〜2047 の整数なので半精度でも正確に保存できる。比較する奥行きは
その位置の D32 を毎回読み直して線形化する。手前から届く顔料は手前の湿り気に比例させ、
受け手が乾いている場合と濡れている場合の色を別々に計算する。
元の解像度に戻すときは 4 近傍の深度を照合し、同じ面では元の画素の湿り気で補間する。
乾いた場所には縮小前の細部を残し、手前から届いた色の変化だけを加える。
縁は小さなぼかしと下塗りの輝度差から暗い側だけを濃くし、湿った側では弱める。

この実装では UV0 の線形 RGBA 制御マップで歪み、粒状感、湿り気、濃度を調整し、
画面座標から紙の傾きと高さを手続き的に生成する。顔料の物理的な移流や乾燥の時間発展は扱わない。
Vulkan、D3D12、WebGPU で不透明な面に対応する。半透明の重なりと点光源の影は対象外。

[水彩の点光源](../guides/watercolor.md#watercolor-points)はカメラごとに最大 24 灯。
平行光の影と後処理は変えず、下塗りの画素シェーダーだけを選び分ける。
0 灯なら元のプログラムと 256 バイトのビューを使う。点灯時は、同じ先頭 256 バイトに
位置と半径の二乗の逆数、強さを掛けた色を各 16 バイトで 24 組続ける。
最初の色の第 4 成分が個数で、参照はシェーダーでも 24 組に制限する。
両方を初期化時に準備し、同じビューでは同時に使わない描画数を重複して予約しない。
材質の定数、制御マップ、画像の数、パス数は変わらない。

画素から光源への単位方向と両面法線の内積の正の部分に、
距離を半径で割った値 `d` による `max(0, 1 - d²)²` を掛ける。
届く色を合算し、元の顔料を使って明度の上昇をなだらかに抑える。距離 0 では
方向が定義できないため寄与を 0 にする。照明の後に濃淡、にじみ、紙の凹凸を適用する。

WebGPU では、承認済み WGSL を初期化時に取り込み、頂点と画素のインライン定数を
グループ 0 のバインド 255 に置く。影と画面深度はシェーダー内で比較するため、
`Depth32Float` をフィルターなしの `texture_2d<f32>` として読む。
下塗りと縮小・ぼかしはサンプラー 4、紙合成は 7 を最近傍に固定する。
[Watercolor Lab](../guides/watercolor.md) では同じ個体に水彩と PBR の材質を別々に登録し、
カメラと時刻を保ったまま表示を切り替える。
ブラウザー版は共通の `Meshes` で花の GPU スキニングを指定する。
影と本描画は同じ Graph 内で変形済みの頂点を共有する。スキニング方式の選択は
シーンの準備時に行い、水彩の材質やパスに WebGPU 固有の分岐を持ち込まない。

## 分離の手順と確認項目

| Phase | 責務の境界 | 確認すること |
| --- | --- | --- |
| 0 | [既存の小規模シーン](../development/renderer-examples.md)で基準を記録 | 同じ入力、機材、構成で画素、時間、定常時の資源操作を比較できる |
| 1 | カメラの幾何・座標・容量と、標準描画の露出や影の設定を分ける | 透視・平行投影、逆行列、上限と予約が保たれる |
| 2 | メッシュ、姿勢、変換と、標準描画の入力を分ける | 変形済みストリームを同じ Graph 内で再利用できる |
| 3 | 材質の対応付けと、画風ごとの材質評価を分ける | 登録変更の失敗で以前の組が失われず、古い版を拒否できる |
| 4 | ビューの記録・提出・解放と、各手法のパス構成を分ける | カット、取消、受理後の再試行、異なるカメラの同時描画が機能する |
| 5 | 標準描画を `sashiko-renderer-pbr` に移し、利用側を更新する | シェーダーの承認、構成ごとのビルド、実機検証を維持する |
| 6 | 独自の Toon 描画で共通 API を検証する | PBR なしでビルド・描画でき、標準描画も基準を満たす |

両 API の描画結果と所要時間は[分離前後の比較](../verification/renderer.md#renderer-separation)を参照。

## 安全性と容量

メッシュと材質の適合は登録時に確認し、フレームでは借用中の入力と登録済みの版を照合する。
同じ組を使う別のカメラには、同じ Graph・同じパイプラインに束縛した結果を渡せる。
カメラごとの仮更新は GPU が受理するまで未確定とする。破棄された記録は取り消し、
受理後に一部の更新が失敗したら同じ提出結果で残りを確定する。
準備時に同時に記録するビューの容量を予約し、[定常処理のメモリ規約](memory.md)を
記録から回収まで適用する。
