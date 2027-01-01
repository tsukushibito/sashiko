# 里山の橋の部材

[里の木橋と人道橋](../../../../docs/design/satoyama.md#stream-reach)を同じ部材集で組み立てる。
[Parts.blend](Parts.blend) が原本。[timber.mesh](timber.mesh) はそのゲーム用の書き出しで、
[配置](../src/lab/satoyama/valley/structures/crossings.rs)と一緒に使う。
[谷を作成](../README.md#satoyama-valley)するときはこのファイルを読み、Blender や Meshy への接続は使わない。
素材の出典、Meshy のタスク、原本と書き出しの SHA-256 は [timber.json](timber.json) にある。

## 部材を直す

Blender 5.2.6 LTS で原本を開く。数値は m。コレクションごとに、同じ番号の木と付属品をまとめて扱う。

| Profile | 形状 | 使う場所 |
| --- | --- | --- |
| 0～7 | 太い幹に細い枝を残した柱、角ほぞ、麻縄 | 下流 14 本と上流 7 本。隣と対岸で形をずらす |
| 8～13 | 皮を落とした横木 | 柱の上部の開いた二股に載せる |
| 14～15 | 外桁と中桁 | 下流 5 本、上流 3 本 |
| 16～27 | 幅や欠け方の違う横板と栓 | 里の木橋に 61 枚 |
| 28～37 | 長い割板と端の短い割板 | 上流の人道橋に 5 列、計 15 枚 |
| 38～46 | 地覆木、ほぞ穴、木栓の小口 | 片側 3 本。穴の位置は列ごとに異なる |

柱と板の見本は ImageGen の各方向を個別の 4 ファイルとして Meshy に入力した。
柱の枝元と板の割れ口を残してメッシュを減らし、幹の傾き、枝の長さ、切り口、木の反りを Blender で変えた。
橋全体の生成物から横木と桁の断面を取り、縄、柱の足、地覆木と栓は採寸した位置に合わせた。
栓は外から見える端だけを作る。中の軸は描かない。地覆木には底のある穴を彫り、柱のほぞを 90 mm 差し込む。
ほぞ先と床板の間は里の木橋で 40 mm、人道橋で 30 mm。地覆木上面の栓は床板を介して外桁に届く位置に置く。

- 部材の原点は底面中心。配置を見やすくするためのオブジェクトの位置、回転、拡縮は書き出さない。
  変形は編集モードで行い、モディファイアは適用する。付属品の原点と `Fit_m` は親材と共通。
- `Profile` は 0 からの通し番号。`Fit_m` はローカル X・Y・Z の公称寸法。
  ゲームの X・Y・Z 軸に Blender の Y・Z・X 軸が対応する。
  柱の横木の中心高はほぞ先から 710 mm。横木の径は設置時の柱幅の半分にそろえる。
- UV 層 `Fibre` は 0～1。木の繊維に沿って U を増やす。材質スロットは 0 が木肌、1 が木口、2 が木栓、3 が縄。
  [起動時のアトラス](../../../../crates/sashiko/src/landscape/render/textures/joinery.rs)で、部材ごとに木目と摩耗、当たりを変える。
  形状を表す `RMESH002` の UV0 はこの座標、UV1 は部材番号と材質スロット番号になる。
- 柱の間隔を変えるときは地覆木のほぞ穴と横栓も動かし、縦栓が板の継ぎ目を避けて外桁の上に来るか確認する。

## 書き出しと確認

リポジトリのルートから、[課題の出力先](../../../../docs/development/workflow.md#task-outputs)を
`$taskRun` に、Blender の実行ファイルを `$blender` に指定して実行する。出力ファイルには新しい名前を使う。

```powershell
$kit = 'verification/scenes/terrain/crossing'
& $blender --background --factory-startup --disable-autoexec "$kit/Parts.blend" --python-exit-code 1 --python "$kit/export.py" -- "$taskRun/timber.mesh"
if ($LASTEXITCODE) { throw 'Timber export failed' }
Get-FileHash -Algorithm SHA256 -LiteralPath "$kit/Parts.blend","$taskRun/timber.mesh"
```

原本を更新したときは書き出しを確認してから `timber.mesh` を置き換え、両方のハッシュを `timber.json` に記録する。
`cargo test --locked --release -p terrain-lab --features native structures` で、部材の配置、ほぞ穴、横木の継ぎ目、縦栓の下の板と桁を検査する。
[本編のクック](../../../../examples/rainbound-hart/README.md#ソースから起動する)で新しい出力先を指定し、
[三人称の往復と定点](../../../../docs/verification/current.md#hart-bridges)でも確認する。
