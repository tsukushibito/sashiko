# 描画パイプラインと共通基盤

カメラごとに描画手法を選び、一つの Graph に記録する。依存は
アプリ → 個別の描画手法 → `sashiko-renderer` → `sashiko-renderer-core` の順とする。
個別の描画手法はほかの画風の材質・シェーダー・履歴を用意せずに使えるようにする。

## クレートの選択と移行手順

| 直接使うクレート | その層で決めること |
| --- | --- |
| `sashiko-renderer-core` | Graph、Program、リソースの寿命、容量、GPU への提出と完了 |
| `sashiko-renderer` | カメラと座標、メッシュと姿勢、個体、材質スロット、ビューの記録と確定、Unlit、Canvas、SDR 出力 |
| `sashiko-renderer-pbr` | 標準の Renderer と Frame、材質評価、ライティング、影、Forward+ と Visibility Buffer、物理露出と履歴 |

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

スキニング済みの頂点を異なるドライバーでも共有する場合、ホストは
`RefCell<FramePoses>` を一つ用意し、準備時に `reserve(meshes.pose_count())`、
Graph ごとに一度だけ `begin(graph.graph_id())` を呼ぶ。`Geometry::with_poses` と
`SceneInput::with_poses` に同じキャッシュを渡す。
[姿勢の変更と Graph の切り替え](../../crates/sashiko-renderer-pbr/tests/shared_geometry.rs)
で以前の頂点は再利用しない。

## 水彩描画を追加する場合

[Montesdeoca らの水彩表現](https://doi.org/10.1016/j.cag.2017.03.002)では、
モデルに描き込んだ制御値を形状に反映し、ラスタライズして画面上のにじみや縁の濃さにも使う。

Sashiko での実装案では、`sashiko-renderer-pbr` と同じ層に
`sashiko-renderer-watercolor` を置く。共有するのはメッシュ、姿勢、材質スロットまでとし、
顔料や紙に関する設定は `MaterialTable<WatercolorMaterial>` やビューごとの設定に持たせる。
`record` で水彩用の色と制御値を描き、にじみや縁の処理を経て `ViewImages` を返す。
これなら水彩だけのビューに PBR のライティングやトーンマッピングを用意する必要はない。
この方式は今後の候補であり、現時点の独立描画の実装例は Toon。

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
