# 合成材質・材質 LOD とシェーダー

## 何を共有するか

[サーフェスの定義](../../crates/sashiko-material/src/graph.rs)を Rust と
`*.material.json` から作成できる。入力は線形 Rec.709、発光は nit、粗さは知覚的粗さ。
`MaterialGraph::compile` は一つのグラフを検証して `MaterialTemplate` に変換する。
同じテンプレートに対して `instantiate` を呼ぶたびに値を独立に保持できる。
画像と座標系はテンプレートが保持し、名前付きの値はインスタンスを通して変更する。

```rust
use sashiko_material::{Coat, Material, Scalar, Scope, texture};

let paint = Material::dielectric()
    .base_color(texture("paint"))
    .roughness(0.36)
    .coat(Coat::new().roughness(0.14)
        .weight(Scalar::parameter("wet", Scope::Instance, 0.0)));
let template = paint.compile()?;
let mut door = template.instantiate();
door.set(Scope::Instance, "wet", &[0.8])?;
```

`MaterialGraph::from_json` と `to_json` が読む形式の例を示す。辺には入力元のノード番号を使う。
番号は 0 から始まり、すべての入力は参照元より先に置く。未知の版、フィールド、型の不一致、
範囲外の値は未使用部分も含めてエラーになる。コードやバイナリを埋め込む欄はない。

```json
{
  "version": 1,
  "nodes": [
    {"op":"surface","material":{
      "roughness":0.36,
      "base_color":{"texture":{"image":"paint"},"factor":{"fixed":[1,1,1]}},
      "ao":{"texture":{"image":"cavity","uv":{"set":1}},"channel":"r","factor":{"fixed":1}},
      "ao_strength":0.75
    }},
    {"op":"layer","base":0,"layer":{
      "kind":"coat","roughness":0.14,
      "weight":{"parameter":"wet","scope":"instance","default":0}
    }}
  ],
  "output":1
}
```

## 入力と合成

- 数値と RGB のリテラルは材質ごとのデータ。構造が同じなら値や画像名が変わっても同じプログラムを使う。
  `fixed` はコンパイル時定数で、固定の重み 0 なら下地だけを残す。実行時に値を更新する場合は
  `material`、`instance`、`frame` の更新単位と名前を指定する。同じ単位、名前の入力は同じ領域を参照する。
  `set` は長さとすべての利用先の許容範囲を調べてから書き込む。初期値が 0 でも入力は残る。
- 画素単位のマップはテクセルと係数の積。色は sRGB を線形化し、アルファ、係数マップ、法線は線形で読む。
  同じ画像、解釈、サンプラー、UV の組み合わせは 1 回だけサンプルする。例えば ORM は
  R を AO、G を roughness、B を metallic に接続する。AO は間接拡散光にだけ効き、直接光や発光に乗らない。
  UV0 と UV1 はライトマップと独立し、各入力で拡縮、回転（ラジアン）、平行移動の順に適用する。
- `blend` は同一拡散モデルの下地の拡散色、F0、F90、粗さ、法線などを補間して 1 回照明を計算する。
  `mix` は面積比で二つの照明結果を混ぜる。剝げた塗料と露出した金属のように、異なるハイライトを保持したい場合に使う。
- `layer` は層を重ねる。クリアコートは独立法線を持つ GGX 反射と入出射の Fresnel 減衰を使う。
  布の光沢（sheen）は Charlie 分布で表し、下地の減衰を近似する。いずれも層の反射をそのまま加算するとエネルギーが過剰になる。
  基材は既定 IOR 1.5、鏡面強度 1、鏡面色白で、誘電体の正面反射率は 0.04。
  ディテールの色と法線には共通の重みを指定できる。
- 形状を抜く `coverage` は全体に一つ。モードは `opaque`、`mask`、`blend`。
  `opacity` はスカラー入力、`cutoff` はマスク閾値（既定 0.5）、`double_sided` は両面指定。
  閾値と等しい画素は残る。

## テクスチャの勾配

ラスタライズ時は [`material_uv_gradient`](../../crates/sashiko-renderer/shaders/material/uv_gradient.hlsli)
で UV の `ddx_coarse` と `ddy_coarse` を求める。深度、本描画、影、速度の各パスで
同じ規則を使い、アルファ判定に使うミップのずれを抑える。標準材質と合成材質の両方で、
表裏やアルファによる画素の破棄より先に勾配を計算する。

キャラクターとライトマップの UV にもこの規則を使う。仮想テクスチャのフィードバックでは
繰り返し処理の前に勾配を求め、描画解像度の違いを補正して要求するミップを選ぶ。
位置や深度から面の向きと傾きを求める微分はこの規則の対象外。
[Visibility Buffer](#visibility-buffer) の計算シェーダーでは、三角形の重心座標から求めた勾配を使う。

## 中間表現と検査

[コンパイラ](../../crates/sashiko-material/src/lower.rs)は出力から到達できる式を入力ポート順に並べ、
同一の部分式とサンプルを共有する。配列の前半に被覆判定用のマップと定数だけを集める。
`coverage_key` は深度、影、速度パスで使える。`shader_key` は全演算とレイアウトを含む。
どちらも中間表現の版と構造から作る。シェーダー実行の信頼性を保証する署名ではない。

[CPU 評価](../../crates/sashiko-material/src/reference.rs)はテンプレート単位で作業領域を一度確保する。
線形化済みのサンプルを返す関数を渡し、接線座標系で外向きの視線と光線を指定する。
直接光には入射余弦を含む。Lambert、Burley 2012、Chan 2018、EON に対応し、
[EON の補正表](../../verification/references/diffuse/eon_balance.py)は GPU 版と同時に生成する。
間接照明向けの色、法線、粗さと F0 は一つのローブへの近似で、層ごとの方向依存性は失われる。

`cargo xtask test -p sashiko-material` で入出力、正規化、パラメータ共有、合成、相反性と
正面から見た白色炉の数値積分を検査する。実機での計測は[描画の検証](../verification/renderer.md)を参照する。

## 描画方式とプログラム選択

[オフライン生成手順](../development/shaders.md#合成材質をコンパイルする)に従い、
対象プロファイルで使うパスとグラフの組だけを生成する。材質名、画像名、係数の値は
シェーダーのソースに入らない。マップの役割、UV、定数の配置、演算の構造はコードを選ぶ。
影とカメラ深度のプログラムは被覆判定が同じなら異なる色や層の材質でも共有する。
両面の影では表裏判定が不要になる。頂点ステージも必要な UV と表裏の出力で共有する。

| 方式 | 不透明・切り抜きの合成材質 | 半透明 |
| --- | --- | --- |
| Forward | 各画素で全光源を評価 | 同じ光源表を用いて合成 |
| Forward+ | タイル単位の光源選択後に評価 | 同じタイルの光源を使用 |
| Deferred | G-buffer 照明後に同じ D32 で Forward 描画 | 不透明の合成後に Forward 描画 |
| Visibility Buffer | ID と深度の記録後、見えている画素を材質ごとにまとめて計算 | 同じ D32 とタイル光源で Forward 描画 |

複数ローブの材質は単一ローブの G-buffer では直接光の応答を保存できない。
Deferred ではこの材質の描画も含めてから画面空間の AO と反射を計算する。
明示的な G-buffer の読者に渡す範囲は G-buffer へ記録した画素だけである。
追加描画で深度を変更した後は最終出力から G-buffer の参照を外す。
任意の合成材質の実行対象は Vulkan と D3D12。WebGPU で未対応のグラフを指定すると
クックまたはシェーダーの登録で失敗する。

<a id="visibility-buffer"></a>

### Visibility Buffer

`StandardConfig::technique` に `Technique::VisibilityBuffer` を指定すると、ウィンドウ表示も
ヘッドレス描画も同じ方式になる。既定は Forward+。明示した `GeometryPrograms` があれば優先する。
クックするプロファイルの指定は `visibility_buffer`。Vulkan と D3D12 の 1× が対象で、
WebGPU、4×、フラグメントで PrimitiveId が使えない Vulkan デバイスでは準備時にエラーを返す。

1. [可視面の記録](../../crates/sashiko-renderer/src/techniques/visibility.rs)では
   カメラ深度と同じ切り抜き、表裏、地形の変形、LOD のディザを評価する。
   D32 と RG32Uint をクリアし、背景の ID を 0 とする。第 1 成分の上位 22 ビットに
   1 始まりのグループ番号、下位 10 ビットに変換ページ内の位置を置く。
   通常の第 2 成分は三角形番号と裏面ビット。GPU 配置の草木は専用グループで
   個体、カード、表現の段階を保持し、速度パスと同じ風とディザを適用する。
2. 材質、頂点・索引範囲、変換ページ、ライトマップの組が同じ描画をまとめる。
   GPU で画素数を数え、排他的累積和を取り、連続した領域に画素位置を配置する。
   [集計と書き込み](../../crates/sashiko-renderer/shaders/visibility/classify.comp.hlsl)では
   8×8 画素の中で同じグループをまとめ、共通のカウンターを一度に進める。
   共有メモリの同じ場所に別のグループが重なった場合は個別に加算する。
   [間接命令](../../crates/sashiko-renderer/shaders/visibility/prefix.comp.hlsl)は 64 画素で
   1 ワークグループ、空の範囲は X が 0。CPU は画素数を読み戻さず、各組のリソースを
   明示的にバインドする。インスタンス別に異なる材質やメッシュが多いほど命令数が増える。
3. [材質の評価](../../crates/sashiko-renderer/shaders/visibility/shade_visible.hlsli)では
   各頂点の同次クリップ座標から透視補正した重心座標と画素方向の微分を求め、
   UV0、UV1、ライトマップを復元する。テクスチャの勾配は `SampleGrad` に渡す。
   Forward+ と同じサーフェス評価と光源選択を使い、画素ごとの逆引き表で HDR と
   画面空間効果の入力を元の位置に書き戻す。
4. 肌、眼、Unlit、独自の描画、GPU 内で索引範囲が決まる汎用の間接描画は、
   深度を共有する Forward パスで処理する。後処理と透明描画の順序は Forward+ に従う。
   外部から参照する G-buffer は生成しない。

画素リストは 1 画素あたり 8 B の相互参照に、出力面ごとに 8 B を加える。
HDR のみで 16 B、GTAO で 32 B、反射込みで 40 B、QA の 5 面では 48 B。
ID 画像は別に 8 B。グループごとに 256 B の制御領域と 12 B の命令領域を準備する。
これらは論理サイズであり、同時フレーム数、ドライバーによる整列、記述子、常駐メッシュ、
シェーダーの費用は別に測る。

同じメッシュ全体を繰り返す場合は `SceneAssets::reserve_repeated_pbr_instances` を使う。
既存の描画とストリーミング枠に加え、コピーは登録済みメッシュ・材質の組ごとに変換表の
各ページと変換なしの枠を予約する。個別の索引範囲・姿勢を使う場合は
`reserve_pbr_instances` で描画ごとの枠を確保する。低水準の `SceneLimits::max_visibility_groups`
は草木用の 1 組を除く上限で、省略時は `max_draws`。超過時は Graph 構築時に
必要件数を返す。容量を超えた描画を黙って捨てることはない。

## 引数と変更の寿命

1. `PbrShaderAssets::with_materials` にレビュー済みの一覧と到達可能なテンプレートを渡す。
   初期化時にバイナリのハッシュ、バインドの容量、頂点フォーマットを照合する。
   テンプレートの `requires_uv1_layout()` が真なら `MeshData::pbr_uv1` を使う。
   遠景版が UV1 を読まない場合も元の頂点幅を保つ。同じシェーダーを違う頂点幅で
   使うときはラスターパイプラインだけを分け、計算シェーダーは描画ごとの幅を使う。
   48 B の基本属性の後に UV1 の 8 B を置き、ライトマップ用の別ストリームを保持する。
2. `Materials::create_graph` でインスタンスを登録する。コールバックは各 `MapBinding`
   に対して色の解釈に合う画像を返す。同じ登録を複数インスタンスが参照できる。
   通常画像は初期化済みの mip 範囲を使い、仮想テクスチャはフレームごとに最新の版を取り込む。
3. `Materials::set_parameter` は指定した範囲だけを書き換える。メッシュと材質の組は引き続き有効で、
   被覆判定に使う値を変えた場合だけキャッシュ済みの影を更新する。フレーム用の値も呼び出し側が
   描画前に設定する。`snapshot` が保持されている間は更新できない。`duplicate` で独立した値を持てる。
   `rebind_graph_mips` は資源の差し替えなので、更新後に描画の組を再登録する。

group 0 の b1 は 16 B の仮想テクスチャ識別子と必要な float 値を 16 B 境界へ丸めた長さを取る。
値をグラフの確保済みの領域にコピーし、先行フレームの読み取りと分離する。
group 1 は t0 から連番の画像と s12 から連番のサンプラー。現行のネイティブ実装では
一つの評価に最大 12 組、定数バッファは最大 64 KiB。超過は初期化前に検出する。
[塗装材質の例](../../crates/sashiko-renderer/tests/material_graph/paint.material.json)では
UV1 を変換して被覆に使い、深度・仮想影・速度の各パスは 1 組・48 B、色パスは 6 組・176 B を読む。
仮想影では受け側と影を落とす側の双方、速度では現在の頂点の UV を使う。既に解決した画像と
先頭の定数範囲をグラフ内で共有する。マップのない不透明材質は被覆の画像を一切束縛しない。

<a id="material-lod"></a>
## 材質 LOD

メッシュの細かさと独立に、同じ形状のまま画面上で小さくなったときの照明計算を軽くする。
[クック時の方針](../../crates/sashiko-material/src/lod.rs)は材質ごとに指定する。

| JSON の `lod` | Rust の `LodPolicy` | クック結果 |
| --- | --- | --- |
| 省略または `{"mode":"auto"}` | `Auto` | 検査に通った安価な遠景版を最大一つ追加 |
| `{"mode":"manual","distant":{…}}` | `LodPolicy::manual(graph)` | 作者が指定した遠景グラフ。自動判定の数値基準を適用しない |
| `{"mode":"disabled"}` | `Disabled` | 距離に関係なく元の材質を使う |

[剝げた塗装の例](../../examples/renderer-scenes/assets/materials/paint.material.json)では、
塗膜と露出した金属を混ぜるマスクを残して両方の法線マップを省く。遠景版から別の遠景版は指定できない。
二つの版で被覆式、カットオフ、両面指定を同じにし、発光とそれを減衰させる層や合成経路を保つ。
遠景版は元の画像、解釈、UV、サンプラーの組の部分集合だけを使える。半透明や名前付きの可変入力を
持つグラフには遠景版を作らない。自動の場合は元の材質に戻し、手動の指定が矛盾していればエラーを返す。

### 自動判定

1. [候補の生成](../../crates/sashiko-material/src/lod/simplify.rs)ではディテール色を係数に平均化する。
   法線を省くときは接線平面の平均二乗成分を粗さの 4 乗に足す。粗さマップがあれば元の分布を保つ。
   一様な多層材質を一つのローブに投影する場合や、上層を取り除く場合も調べる。
   強い簡略化に失敗しても基材の法線を残す候補を試せる。
2. 正規化後のサンプル数、演算数、法線数のどれも増えず、一つ以上が減ることを求める。
   この値は命令数や GPU 時間の予測ではない。標準材質は同じシェーダーのまま、
   材質単位のフラグで未指定のマップの読み取りを省く。
3. [CPU での比較](../../crates/sashiko-material/src/lod/assess.rs)は 64 px の投影に相当する
   mip を目安に、UV0 と UV1 を独立に 8×8 区画でサンプルする。区画内の位置をずらし、
   繰り返しと格子の周期が重なるのを避ける。画像のない場合は 1 点。切り抜いた点を除き、
   各点で鏡面方向と浅い角度を含む視線と光線の 28 組を比較する。
4. 直接光、AO を掛けた間接拡散色、`F0 × (1 − 0.5 × 粗さ)` を別々に
   `x / (1 + x)` と sRGB で 0〜255 に変換し、各観測の最大成分差を取る。
   **p95 が 2 以下、最大が 8 以下**の候補を採用する。未評価の画像、空の被覆、有効な削減のない場合、
   誤差超過は元の材質を使い、理由を記録する。実際の照明、UV 密度、後処理での画素差は別に測る。

`MaterialGraph::plan_lods_with` に、変換済み UV とマップ番号から線形 RGBA を返す関数を渡す。
`plan_lods` は画像を読まずに判定できる場合に使う。どちらも元のグラフの所有権を受け取り、
判定をそのグラフに結びつけて保持する。`LodPlan::compile` で得る `MaterialLods` は
`full()`、任意の `distant()`、元の画像列への添字 `distant_maps()` と `report()` を持つ。
クック済みの[材質資産](asset-pipeline.md#gltf材質テクスチャのクック設定)を読み込むときには判定を再実行しない。
ベイクと動的プローブの材質評価には元の版を使う。

### 表示時の選択

- `Materials::create_lods` に両版と元の画像列を渡し、返されたハンドルを両方準備する。
  画像を差し替える場合は `update_lods` で両方を更新する。被覆が同じと確認できたペアでは影の
  キャッシュを共有する。マスクには同じ系統のシェーダーも必要。片方だけ差し替えると共有が外れる。
- [MaterialLod](../../crates/sashiko-renderer/src/model/material_lod.rs) を配置とビューごとに保持する。
  `draws` は元の描画と投影範囲の長辺を受け取り、最大二つの描画を返す。64 px を境に
  0.88〜1.12 倍の範囲で履歴を保持し、前後の帯域では互いに補完するディザを適用する。
  ライトマップは同じ配置を使い、直接影と間接影の代理形状はそれぞれ一つ。
  メッシュの遷移中や速度用の移動 ID がある場合は、履歴で選んだ一方だけを使う。
- `DisplayScene` ではストリーミングの更新後に `select_lods` を呼ぶ。高精細画像の別世代が
  常駐している配置はその世代を優先する。`set_material_lod` で `Auto`、`Full`、`Distant`
  を指定できる。遠景を強制しても、採用した遠景版がない配置は変わらない。
  `material_lod_stats` は遠景版のある配置を近景、遷移中、遠景、別世代に分けて数える。

[六つの材質を比較する手順](../../examples/renderer-scenes/docs/viewer.md#material-lod-gallery)と
[実機での測定](../verification/renderer.md#material-lod-measurements)を参照。

## アセットとベイク

[glTF と JSON](asset-pipeline.md#gltf材質テクスチャのクック設定) は同じ `MaterialBlob` を作る。
描画準備前の `SceneLoad::material_templates` が専用シェーダーの必要な構造を列挙し、
`PbrMaterial::pending` で分類と頂点レイアウトを決める。画像の準備後に
`PbrMaterial::from_template` で実体を作る。ストリーミング時の画像はこのマップ順で更新する。

光輸送では、クックした既定値で被覆、発光、拡散反射、F0、知覚的粗さ、AO を評価する。
層を一つの間接反射に近似し、面の法線を使う。接線空間の微細な凹凸と、実行中に変更する係数は
静的照明に焼き込まない。AO は間接光に適用する。
[GPU のベイク](../../crates/sashiko-lighting/src/gpu/material.rs)では各演算の最後の参照から
一時領域を再利用する。同時に保持できる中間結果は 8 個。明示的な GPU 指定で超過したらエラーにする。
動的プローブ用の簡易三角形は重心で材質を評価する。
