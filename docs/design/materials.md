# 合成材質とシェーダー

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
  シーンは Charlie 分布と近似した下地の減衰を使う。いずれも層の反射をそのまま加算するとエネルギーが過剰になる。
  基材は既定 IOR 1.5、鏡面強度 1、鏡面色白で、誘電体の正面反射率は 0.04。
  ディテールの色と法線には共通の重みを指定できる。
- 形状を抜く `coverage` は全体に一つ。モードは `opaque`、`mask`、`blend`。
  `opacity` はスカラー入力、`cutoff` はマスク閾値（既定 0.5）、`double_sided` は両面指定。
  閾値と等しい画素は残る。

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
