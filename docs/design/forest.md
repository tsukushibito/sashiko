# 森林のクックと広域描画

樹木の表示範囲は地形や衝突の配信区画から独立している。遠景にある木にも少なくとも一つの表現を割り当てる。ゲームは木の種類や山ごとの切替距離を用意しない。[原型の準備](../development/production-tools.md#vegetation)・[残響の谷での使い方](../../examples/echoes-of-the-valley/docs/rendering.md#world-drawing)・[実機検証](../verification/forest.md)

単木の枝ぶり、林内の木漏れ日、尾根から見た樹冠のまとまりは[初夏の里山の景観目標](satoyama.md)を参照。

## 原型のクック

[`sashiko_vegetation_cook::cook`](../../tools/crates/sashiko-vegetation-cook/src/cook.rs) の `cook_tree` は CPU だけで実行できる。単位はメートル、上は +Y、原点は根元とする。`Surface` は非乗算アルファの sRGB 画像、線形の色係数と任意のアルファ閾値を持つ。各部品は独立した UV と材質を保つ。

| 入力 | 準備するもの | LOD 0～2 |
|---|---|---|
| `TreeSource::Generated` | 成長結果から作った `TreeAsset` と幹・葉の材質 | 生成器が作った形状 |
| `TreeSource::Static` | 同じ座標系に変換したメッシュと材質 | 元形状と、辺を縮約して作る 2 段階。境界や孤立した板を保護するため目標数を超える場合がある |
| `TreeSource::Levels` | 部品ごとの既存の 3 段階と材質 | スキャン済みの木など、すでにある形状を使用 |

`CookedTree::encode` の `.tree`（STR1）はこの 3 段階と遠景用の `Canopy` をまとめる。既存の材質やメッシュのライブラリを使う場合は `Canopy::encode` の `.canopy`（SCN2）だけを追加してもよい。谷では第 7 版のカタログを使い、生成木 52 原型と取り込み木 1 原型を用意する。ワールドで使う原型だけを GPU に送る。

- [画像生成](../../tools/crates/sashiko-vegetation-cook/src/cook/bake.rs)は LOD 0 を水平方向に 45 度ずつ 8 回、真上から 1 回、正射影する。各画素 2×2 サンプルのうちアルファテストを通る手前の色・接空間法線・深度を求める。原型の高さが幅の 2 倍を超える場合、側面に 64×256、上面に 128×128 画素を割り当てる。他の木は全方向に 128×128 画素を使う。縦長の木の横幅に合わせて画像が縮小され、縦方向の枝の細部が失われるのを抑えるため。どちらも 384×384 画素に収め、方向別に 5 段のミップを作ってマスクの被覆率を補正する。
- LOD 3 は正面と側面の交差する面と樹冠上面を深度に合わせた 256 三角形。上面の空白は近くの樹冠から深度を補う。法線画像の A に保存した深度は形状の生成にも使う。実行時の深度テストには面の投影深度を使う。
- さらに遠い単木は視点に近い方向の画像を 1 枚の板で描く。群木には、元の原型の縦横比と本数を使って表現を割り当てる。細い群木は 1 枚の板。遠くの群木は、奥行きと高さをずらした 4・8・16・32 本を一列に並べる。真上から見る場合や、読み込み待ちなどで群木が画面に大きく映る場合は、格子内に 4・16・36・81 本を散らしたメッシュを使う。格子内の幹は見る方向が変わっても移動しない。上から見たときも樹冠の下に幹が続く。板のメッシュは画像の配置と方向ごとに共有する。`Atlas` は原型ごとに作った各縮小段階を再フィルターせずにまとめる。最大 64 原型を 1 組にできる。カメラ用の不透明描画では、アトラスを指定した物体を手前 96 m まで 24 m ごとに並べ、それより遠くは 96、192、384 m と区切りを広げる。同じメッシュと材質であれば異なる原型も一度に描ける。標準 PBR の `AtlasTile` は変換レコードの末尾に入り、カメラの深度・色・影で同じ UV を使う。地形のモーフと同じ領域を使うため両指定は排他的。

## 配置と差分生成

[`Domain::cook`](../../crates/sashiko-asset/src/forest/cook.rs) にワールドの XZ 原点、一辺、世代のダイジェスト、原型表、配置列を渡す。`Prototype` は原型の中心と余白込みの幅・高さ、内容のダイジェストを持つ。`Instance` の `prototype` は原型表の添字。配置の識別子は `(authored, id)` で一意にし、`members` は 1 にする。`yaw` は +X から +Z 向きのラジアン。位置・向き・尺度は元の配置のまま保つ。

出力の `Cook::bytes` は単一の SFR1 アーカイブ。冒頭のディレクトリに世代、原型と使用有無、疎な四分木、各ページの長さと SHA-256 を収める。ページのレコードは 48 B。同じ区分・高さに 1～3 本だけある木は個別に残す。内部ノードでは 4×4 の区分と地面の高さで木をまとめ、各群の最高点を持つ原型、最も低い根元、樹冠の広がりを採用する。集約後も元の本数の和は変わらない。空の領域にも木が必要になることはない。

前回の `Archive` を渡すと、配置と使用原型の指紋、上位では子の指紋を比較し、変更がないページはハッシュを照合して再利用する。変更区画とその祖先だけを組み直す。入力の走査とアーカイブ全体の書き出しは毎回行う。谷では [公開処理](../../examples/echoes-of-the-valley/src/valley/world/forest.rs) が `world/current` を進める前に同じ世代の森林を公開する。既存のセーブにある配置変更や編集中の取り消しは、その配置から派生データを作る。衝突とゲーム進行には元の配置を使う。

## カメラから描画する

`sashiko` の `forest` 機能を有効にすると [`sashiko::vegetation::forest`](../../crates/sashiko-vegetation/src/forest.rs) を使える。原型と遠景の配置は [共通モデル](../../crates/sashiko-vegetation/src/model.rs) で読み取る。`decode_tree` は `.tree` 全体から配置用の原型情報と描画用の形状・材質を取り出す。クック時の原型表にも同じ情報を使う。アプリの初期化時に `Cards::register` をメッシュ表ごとに 1 回実行する。画像の登録関数は指定した画像と全ミップをアップロードし、準備済みの `MaterialTexture` を返す。画像の所有権はアプリが保持する。登録中の失敗は準備中の一式を破棄して扱う。

```rust
use sashiko::vegetation::forest::{Archive, Cards, Registered, View, decode_tree};

let cards = Cards::register(&mut meshes)?;
let mut models = Vec::new();
for file in tree_files {
    let (prototype, tree) = decode_tree(&std::fs::read(file)?)?;
    let model = cards.register_tree(&tree, &mut meshes, &mut materials, &mut upload)?;
    models.push((prototype, model));
}

let view = View::new(eye, forward, height_px, vertical_fov_radians);
let archive = Archive::open(path, revision)?;
let mut forest = Registered::new(archive, models, view)?;
let mut objects = Vec::with_capacity(forest.object_capacity());
// forest.templates() で必要なメッシュと材質をシーンに事前登録する。

objects.clear();
forest.render(view, &mut objects);
// 通常のシーンへ objects を渡す。
```

`models` は原型表と同じ順序の `Vec<(Prototype, Model)>`。別カメラの履歴は共有しない。`render` は出力に追記するので、他の物体と合わせた容量を確保する。風を使うときは `render_with_wind(view, &mut objects, gust)` を呼ぶ。`gust` は根元の座標から XZ 方向の変形量 `Vec2` を返す。[環境](environment.md)の `snapshot.wind.bend(root.into())` が使える。同じ更新内では同じ位置に同じ風を与える。

谷のように専用の材質、カメラ外から届く影の判定、風、選択 ID を使う場合は [下位 API の使用例](../../examples/echoes-of-the-valley/src/desktop/scene/forest/layer.rs)を参照。`Cards::model` の先頭には `ViewLayout::for_size(prototype.size)` を渡し、続いて既存のメッシュと材質のハンドルを指定する。各段階と影用メッシュの全頂点から原型の中心までの最大距離を `Placement::model_radius` に渡せば、風と遠景形状を含む単木の半径が得られる。実際の配置では最大の尺度を掛け、`Placement::center` を中心に判定する。群木の半径には `Placement::radius()` を使う。`Forest::check_models` で未読ページを含む使用原型、版、部品数を検査してから、描画更新ごとに `update` と `draw` を呼ぶ。`Visibility::ShadowOnly` なら影だけを出す。`Draw::with_wind` の引数は、`render_with_wind` と同じく根元の座標を受け取る関数。揺れが見える層だけで呼び、水平の変形量を長さ 1 以内に制限して根元を固定する。カメラ側の動く部品には配置と表現に基づくモーション ID を付ける。静止画の比較には `snapshot` を使う。全常駐時は個別の配置を選択できる。

## 表示の連続性と容量

- [単木の選択](../../crates/sashiko-vegetation/src/forest/draw.rs)は高さに対する相対誤差、焦点距離（画素）、カメラからの深度で決める。既定の許容差は 2 画素。ヒステリシスと隣接 2 段階の相補的ディザーを使う。群木の奥行きの切替は既定で投影高 128 画素を中心に前後 12% のヒステリシスを持つ。撮影方向または群木の奥行きの切替と、階層の切替はそれぞれ 15 描画更新。カメラの切替などで古い面が裏を向くか、正面から見た面積の 1/3 未満に縮むときは、新しい方向を即座に選ぶ。階層切替中は単木のディザーを重ねない。重みが半分以上の側が影を担当する。
- [常駐管理](../../crates/sashiko-vegetation/src/forest.rs)はルートを必ず準備する。予算に収まるなら全ページを読み込む。大きなワールドでは `prepare_at` に開始時のカメラを渡して初期範囲を読み込める。開始視点が不明なときは、全枠の 1/3 以内で上位の階層を一段ずつ読み込む。予算が少ないときも必須のルートを保つ。その後は視線と 21 更新先までの移動区間を考慮し、投影誤差が大きいところから細分化する。急なカメラ切替では移動予測を切る。
- 必要なモデルは GPU に常駐している。[ページのワーカー](../../crates/sashiko-vegetation/src/forest/stream.rs)は配置の検証と変換だけを行う。全ページが常駐するときはスレッドを作らない。非同期配信には OS スレッドを作成できる環境が必要。すべての子がそろうまで親を残す。遅延・キャンセル・読込失敗・予算不足でも部分的な子集合に移らない。ページごとの非同期失敗は 3 回で打ち切る。必須のルートが破損した場合や収まらない場合は初期化エラーにする。
- `Budget` の既定値は 256 ページ、CPU 64 MiB、GPU 32 MiB。`Capacity` と `StreamPool` で確保し、`StreamBudget` で各更新に投入する量を制御する。準備済み枠は親子の重なり、処理中、破棄待ちを含む。キャンセルした枠はワーカーの返却後に再利用する。実際の描画には 96 B の変換をフレームごとの領域にコピーする。モデルと画像の破棄はレンダラーの使用完了を待つ。
- `Registered::replace` で登録済みの原型を使って配置を更新できる。初回に確保した物体数を超える場合は再登録が必要。下位 API の `Forest::replace` は新旧の枠を `peak_limit` に、両方の予約を同じ `StreamPool` に計上する。新しい原型と描画容量の検査を通してから公開し、失敗時は旧版とその履歴を維持する。木を減らしても描画中のフレームが過去の変換を参照できるため、変換用の GPU 予約は登録期間内の最大値を維持する。
- `memory()` はページ管理と変換の論理予約。共有メッシュ、画像、パイプライン、OS のワーカー用スタック、ドライバーの確保を含むプロセス実測とは区別する。定常更新では履歴、要求列、返信列、描画列を準備済み容量内で使い回す。変換用の上限は配置の総数と、全枠に収まる最大レコード数の小さい方に、隣接 2 段階の最大部品数、影専用の 1 部品、フレームの複製数を織り込む。
