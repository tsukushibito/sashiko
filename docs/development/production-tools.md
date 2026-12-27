# 制作ツールの個別操作

プロジェクトの素材作成と起動は [cargo sashiko](../guides/projects.md) にまとめています。以下は個別の素材を編集・検査する操作と、ゲームへの組み込み方です。先に [作業場所](workflow.md#task-outputs)の `$taskRun` を設定してください。

<a id="vegetation"></a>

## 樹木と草花を生成して編集する

[樹形スタジオ](../../tools/sashiko-vegetation-studio/)では樹木と[草花](#ground-cover)を設計し、同じ条件で複数の個体を作れます。樹木は[スギ](../../tools/crates/sashiko-vegetation-cook/presets/sugi.json)、[ケヤキ](../../tools/crates/sashiko-vegetation-cook/presets/keyaki.json)、[アカマツ](../../tools/crates/sashiko-vegetation-cook/presets/akamatsu.json)から始められます。樹種名、[スギ林の樹形](../design/open-world-action.md#sugi-stand)、JSON のパスを `--preset` に渡せます。

[地形と共通の素材](../guides/terrain-runtime.md#林の作例を試す)は `cargo sashiko --project <案件> vegetation edit <素材ID>` で開きます。
直接起動するときは `vegetation.exe --library <案件>/assets edit --preset <素材ID> --out <出力先>` を使います。
ライブラリを指定すると原画と設計をそこから読み、保存時に同じ ID の設計を更新します。ほかの画面で設計が更新された場合は開き直してください。

<a id="woodland"></a>

### 里山の単木を作って LOD を確認する

草原の林縁に立つ一本の形を決めてから、同じ木の表示を遠くまで追います。
[ゲームの混交林](../design/forest.md#woodland)とスタジオで樹種名、設計、詳細度の段数を共有しています。

| 樹種 | `--preset` | 初期樹高 | 幹径の設定 | 見比べる部分 |
| --- | --- | ---: | ---: | --- |
| コナラ | `konara` | 12.4 m | 47 cm | 開いた主枝と、先端寄りの幅が広い鋸歯のある葉 |
| アラカシ | `arakashi` | 9.6 m | 38 cm | 低い位置から張る枝と濃い常緑の葉 |
| スギ | `sugi-ravine` | 18.5 m | 43 cm | 直立する主幹、枝の垂れ、螺旋状に付く針葉 |
| ヤマツツジ | `yamatsutsuji` | 1.75 m | 3.2 cm | 地際で分かれる枝と先端の丸い葉 |

従来の `sugi` は別の設計です。谷筋の混交林を作る場合は `sugi-ravine` を選びます。
以下ではデスクトップ版をビルドし、実行ファイルのあるディレクトリを `$bin` に設定します。

```powershell
cargo build --release -p sashiko-vegetation-studio --features desktop,capture
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$bin = Join-Path $target 'release'
& "$bin/vegetation.exe" edit --preset konara --seed 42 --lod master
```

- `7` で原本、`1`～`5` で LOD 0～4、`6` で自動表示に移ります。起動時にも
  `--lod master`、`--lod 0`～`--lod 4`、`--lod auto` を選べます。
- 樹高、幹径、樹冠幅、枝下高、葉の密度、幹の傾き、開けた側への張り出しを調整します。
  `A` で比較元を固定し、編集した後に Space で切り替えます。照明は `L`、全景への復帰は `F` です。
- Ctrl+S で設計を保存し、Ctrl+O で読み込みます。Ctrl+E は比較用の原本とゲーム用の各段を書き出します。
  ウィンドウを開かずに書き出すときは `game` を使います。

```powershell
& "$bin/vegetation.exe" game --preset konara --seed 42 --out "$taskRun/Konara"
& "$bin/vegetation.exe" batch --preset sugi-ravine --count 3 --seed 42 --habitats --out "$taskRun/Stock"
& "$bin/vegetation.exe" edit --preset arakashi --clean --study --out "$taskRun/Views/arakashi"
```

`--habitats` は開放地、林縁、林内の順に三本作ります。林縁の明るい側はローカルの +X です。
通常の `batch` は同じ生育条件で種を変えます。各個体の `preset.json` から再編集できます。
`master.gltf` は芽ごとに形を共有する原本、`tree-0.gltf`～`tree-4.gltf` は比較用のゲーム形状です。
`tree.json` で葉の本数、段ごとの三角形数とファイル名を調べられます。
`tree-0.blades` は GPU での復元実験用です。
プレイヤーが読むのは個体ごとの `model.tree` と同じ樹種で共有する `model.foliage` です。
[配布用の木の読み戻し](../../tools/sashiko-vegetation-studio/src/studio/imported.rs)は、次のように確認できます。

```powershell
& "$bin/vegetation.exe" edit --preset "$taskRun/Konara/preset.json" --tree "$taskRun/Konara/model.tree" --lod 4
```

起動時は読み取り専用の A に書き出した木を表示します。Space で編集できる B と同じ視点で切り替えます。
両方で 1～5 と 6 を使えます。原本の小枝と成長過程の骨格は B にだけあります。
A は木と同名の `.foliage` を読みます。配布版の `konara-42.tree` など、末尾に種の番号が付き、
同名の材質がない場合は `konara.foliage` を参照します。
形状に記録された樹皮と葉の色画像に一致しない材質や、不足したファイルは読み込み時にエラーになります。

[里山の作成と比較](../../verification/scenes/terrain/README.md#satoyama)では全樹種を一緒に配置します。

<a id="akamatsu-meadow"></a>

### 草原のアカマツをゲーム用に書き出す

リポジトリのルートで、植生スタジオの素材画像が Git LFS から取得済みの状態で実行します。
[草原向けの設計](../design/forest.md#akamatsu-meadow)を編集する場合は、保存した設計 JSON を `--preset` に渡します。
原木の編集画面では「草原の松」でシード 42 の初期設定を呼び出せます。
「枝と針葉」の「主幹と大枝の発達」を上げると、幹の上部にも太さが残り、最初の大枝が右上に伸びてから垂れます。
「樹形と根」の「生枝の開始高比」で分岐の高さを、「枝と針葉」の「枝の張り出しと垂れ」で枝先の広がりを調整します。
「ゲーム用出力」または Ctrl+G で現在の設計を出力先の `game` にクックします。
比較中は B に戻し、再生成が終わってから実行してください。「glTF 書き出し」は原木のまま書き出します。

```powershell
cargo build --locked --release -p sashiko-vegetation-studio
$targetDir = $env:CARGO_TARGET_DIR ?? 'target'
$veg = "$targetDir/release/vegetation.exe"
$pine = "$taskRun/akamatsu-meadow"
& $veg game --preset akamatsu-meadow --out $pine
```

- `model.tree` と `model.bark` は同時に書き出した一組で配布します。`model.bark` は新梢の計測値、樹皮の開口情報と[針葉カードの断面・葉軸](../design/forest.md#アカマツの針葉)を含む `SBD5` 形式です。旧版の組は設計 JSON から再出力して材質シェーダーとともに更新します。
  枝の選択と縮小段を更新した `45df645f` の素材はそのまま使えます。それ以前の `SBD5` は再出力してください。中景と遠景の確率判定はゲーム用シェーダーで行います。
  glTF には通常の法線と ORM を書き出します。葉軸を使った太陽光の反射と透過はゲーム用の材質で確認します。
- `akamatsu-0.gltf`、`akamatsu-1.gltf`、`akamatsu-2.gltf` は近い順です。対応する `.bin` と同じ場所の PNG を使います。
  glTF では三段とも樹皮を焼き込んだ幹を確認できます。溝の遮蔽は glTF では ORM の AO にまとめ、ゲームでは開口率を使って AO を調整します。両方とも割れ目の遮蔽は間接光だけに適用します。局所的な薄片の立体描画は [Terrain Lab](../../verification/scenes/terrain/README.md#akamatsu-meadow) で確認します。
- `tree.json` にメートル単位の樹高、胸高半径、幹の衝突用断面 `stem`、接写の基準点、各部位の三角形数、配布ファイルのサイズを記録します。
  `preset.json` は再生成用の設計です。`--preset akamatsu-master` からも同じ形式でクックできます。

<a id="akamatsu-master"></a>

### アカマツの原木を編集する

単独起動した植生スタジオの「樹木」で「アカマツ」→「高精細な原木を作る」を選びます。
シードを引き継いで[原木の初期設定](../design/forest.md#akamatsu-master)を開きます。「従来版」は従来のゲーム用プリセットを開きます。
どちらも別の設計です。保存先は案件ライブラリから独立したフォルダーを指定します。

```powershell
cargo build --locked --release -p sashiko-vegetation-studio --features capture
$veg = "target/release/vegetation.exe"
$out = "$taskRun/akamatsu"
& $veg edit --preset akamatsu-master --out $out
```

- 「樹形と根」で主幹の高さ、胸高直径、傾き、曲がり、枝張り、生枝の開始高比、根の広がりを変えます。主幹の上に新梢が伸びるため、画面下の樹高には主幹より高い値が出ることがあります。
- 「枝と針葉」で主幹と大枝の発達、枝分かれ、枝の張り出しと垂れ、針葉密度、長さ、古葉の褐変、松かさの量を変えます。数値欄をクリックすると直接入力できます。`N` で次のシード、`A` で現在の木を記録、スペースで編集結果と比較します。
- `1`〜`7` で全景、根元、樹皮、樹冠、枝先、針葉、松かさに移動します。松かさがない場合は針葉が中心になります。左ドラッグで回転、右ドラッグで移動、ホイールで拡大、`F` で全景に戻ります。
- 樹皮の同じ箇所を `8` で正面、`9` で 48 度、`0` で 72 度から見ます。これらのボタンは `3` で樹皮を選ぶと表示されます。標準照明で風を止めると、灰褐色の薄片の縁が剥がれ跡を隠す様子を比べられます。正面に戻って `L` で照明を変えると、橙褐色の面に薄く残った皮の段差が分かります。
- 「枝幹」で枝先のまとまりを外し、枝の接続を調べます。`B` で岩と土、`W` で風、`C` で曇り、`R` で濡れ、`L` で照明方向を切り替えます。
- `Ctrl+S` で `design.json` を保存し、`Ctrl+O` で開き直します。`Ctrl+E` で `gltf/` に静止モデル、材質画像、再生成用の `preset.json`、集計の `master.json` を書き出します。

根元を選び、`B` で地面を隠すと、幹の薄片が太い根まで続く様子を確認できます。
「枝幹」を選んで最下段の主枝に近づくと、幹から付け根に沿って木目が曲がる様子が見えます。
幹から枝や根へ、色と粗さが徐々に変わります。同じ枝を付け根から先へたどり、細くなる部分でも裂け目が細長い線に変わらないことを確認できます。
書き出した PNG は、幹と薄片が正方形、枝と根が縦長です。外部で確認するときも元の縦横比とメッシュの UV を使います。
大きな割れ方と薄片が残る場所は、幹の太さや形、シードに応じて生成します。
配布版には、木目の基になる `akamatsu_bark.png` と、[Pine Bark](https://polyhaven.com/a/pine_bark) の細部を使う `pine_detail.png` が入っています。素材フォルダーを自分で用意する場合は、
[原本一覧](../../tools/sashiko-vegetation-studio/materials/SHA256SUMS)にある画像を Git LFS から取得してください。
針葉、芽、松かさは手続き生成です。保存した設計を別の生成器で開くと、同じシードでも樹皮が変わります。

保存後は次のように同じ木を再生成できます。glTF を移すときは `.bin` と 18 枚の PNG も一緒に移してください。
生成器と固定素材がある環境では JSON だけで形を再現できます。風、濡れ、観察用の岩と土は書き出しに含まれません。

```powershell
& $veg generate --preset "$out/design.json" --out "$out/export"
& $veg edit --preset "$out/design.json" --out "$out/views" --clean --study --photo-samples 8
& $veg edit --preset "$out/design.json" --out $out --clean --framing tip --shot "$out/tip.png" --photo-samples 32
```

`--study` は 10 視点 × 3 照明と枝幹の全景の計 31 枚を出力します。単独の視点は
`--framing whole|roots|bark|crown|detail|tip|cone|bark-face|bark-oblique|bark-edge` で選べます。
末尾の 3 視点はキー `8`、`9`、`0` に対応します。`master.json` の `bark_patch_m` を注視し、幹の軸 `bark_axis` の周りを回ります。
角度の基準は幹の中心 `bark_m` から注視点への向きです。表面の細かい凹凸や薄片の傾きは角度の基準に含めません。
`--photo-samples` は時刻を固定し、画素内の位置と絞り内の視点をずらして 2〜256 回描画します。
細い針葉のちらつきや被写界深度を含む[静止画の確認](../verification/vegetation.md#akamatsu-master)用です。通常の操作と計測は 1 回描画です。

<a id="grass-reference"></a>

### ノシバ・チガヤ・ススキの単株と群落を編集する

植生スタジオの「草地」で **ノシバ**、**チガヤ**、**ススキ** のいずれかを選ぶと、葉長、葉幅、垂れ、ねじれ、巻き込み、硬さを調整できます。ノシバはほふく茎の節と間隔、チガヤは白い穂の量・長さ・毛の密度も変更できます。「生育」で若葉から古葉・枯れ葉の構成と傷を、「材質」で色素・葉脈・透過・粗さを変えます。単株から「群落」を開くと現在の設計を使って試験区を作れます。

| 起動用 ID | 既定の内容 |
|---|---|
| `noshiba`, `chigaya`, `susuki` | 単株、単色背景 |
| `susuki-summer`, `susuki-autumn` | 4 m 四方のススキ群落。夏は青葉、秋は穂と黄葉 |
| `turf`, `cogon` | 1 m 四方のノシバ、チガヤ |
| `mixed-grass`, `trail`, `plumes` | 4 m 四方の混生、踏み跡、白穂の多い区画 |

ススキは **Y** または季節ボタンで夏と秋を切り替えます。株の位置と葉の形を保って、葉色と出穂を切り替えます。
茎の本数と節間、葉長、垂れを調整し、秋に穂の量・長さと毛の密度を確認できます。夏の間も秋の設定は残ります。
CLI では `edit --preset susuki --season autumn --camera eye` で秋の単株を開けます。
標準の夏秋ペアをプロジェクトで開くと、Ctrl+S で両方に編集内容を保存し、各 ID の季節を保ちます。
もう片方の設計が独立している場合は開いた ID だけを更新します。単株と独自の群落は表示中の季節を保存します。

群落で密度、背の高い草の割合、塊の大きさ、境界、地面の露出、生育差、踏み跡の幅・中心・向き・踏圧を調整します。割合は場所ごとの被覆の重みです。草種ごとの株密度が異なるため、株数の比とは異なります。形態の編集は株の位置を、葉色の編集は位置とメッシュを再利用します。生成の上限は軸 175,000 本、頂点 350 万です。上限に達したら面積、密度、穂の量を下げてください。

「環境」で無風から突風までの風、太陽の方向と高度、曇天、濡れを設定します。風の時刻を動かすとその時点で停止します。「40 cm」「立ち」(1.6 m)「俯瞰」は視点の高さです。「30 cm」は単株・群落の手前の穂か葉を狙う距離です。風を止め、単色背景・土の試験区、側光・逆光で形を比較してください。glTF 出力は静止形状と標準 PBR 用の色、法線、遮蔽、粗さです。エディタ側の透過・濡れ・風を完全に再現するものではありません。

群落の中で下葉がどれだけ暗くなるか、逆光の穂に光がどう回るかは GPU 表示で確認します。
「30 cm」で順光と逆光を切り替えた後、立ち視点で株の隙間から見える地面と比較してください。
原本との比較では葉の形を確認できます。群落内の遮蔽と穂専用の散乱は GPU 表示にだけ加わります。
GPU 表示の葉では手動の濡れを草種別の水分の下限にします。雨と同時に指定しても濡れを二重にかけません。
原本、地表の投影と材質診断には手動の値を直接適用します。
実際の地形に落ちる影と土の明るさは [Terrain Lab](../guides/terrain-lab.md#ススキの夏と秋を比べる) で確認します。

#### 草原を歩いて LOD を調整する

群落の「草原を歩く」または G で、起伏のある約 256 m 四方の試験面に移ります。配布フォルダの `Prairie.cmd` は混生、`Prairie-Plumes.cmd` は白穂、`Prairie-Trail.cmd` は踏み跡、`Prairie-LOD.cmd` は色分け、`Prairie-Vulkan.cmd` は Vulkan で起動します。WASD と左ドラッグで移動・見回し、左 Shift で加速、Q/E またはホイールで地面からの高さを変えます。F は初期位置に戻ります。

| 段 | 色 | 1080p・縦画角 56° の目安 | 表現と調整 |
|---|---|---|---|
| 0 | 赤 | 1.0 m | 立体葉の分割、白穂の繊維密度 |
| 1 | 橙 | 3.2 m | 葉の分割、葉と穂の残存率 |
| 2 | 緑 | 9.5〜10.5 m | 代表株の残存率、分割、穂 |
| 3 | 水色 | 25〜29 m | 3 区間の個別葉。密度、葉幅の補正、穂 |
| 4 | 青 | 64〜84 m | 2 区間の個別葉。密度、葉幅の補正、穂 |
| 5 | 紫 | それ以遠 | 地表の被覆率補正となじみ。中景の下地にも使用 |

距離は自動切替の目安です。標準のチガヤと混生は各範囲の下端、ススキは夏秋とも上端です。LOD 3・4 の移行幅も 32〜38% に変わります。植生スタジオの表示と出力用の群落に同じ値を使います。手動で指定した項目はそちらが優先されます。

LOD 3・4 の「葉の密度」は本数だけを変えます。「葉幅の補正」で残した葉の太さを別に調整できます。
原寸は LOD 0 で確認します。GPU 表示では、横向きで画面上の幅が細くなった葉に最大 0.5 画素の範囲で補正が入ります。
両段の太さと隙間を比べるには、同じ位置で 4 と 5 を切り替えてから 0 で自動表示に戻り、左右に移動してください。
地表に移る部分は Terrain Lab でも確認できます。以前に出力した群落には以前の幅と本数が保存されているので、元の設計から再クックします。

GPU の自動表示では、混生区画でもノシバを先に地表へ移します。標準の 1080p・縦画角 56°・高さ倍率 1 では、11〜20 m で立体のノシバが減り、奥にはチガヤの輪郭が残ります。段を固定した区画ではこの距離による間引きを止め、ノシバも表示します。

1. V で色分けし、気になる場所を画面中央に合わせて「一時停止」で風を止めます。
2. 「LOD」タブの段ボタンかキー 1～6 で LOD 0～5 を固定します。草原では中央の地面を狙った区画にだけ適用されます。I でその区画だけを表示し、前後の段を同じ位置で比較します。
3. P で変更前を A に記録し、B の設定を変えて Space で比較します。表示数は元の試験区 1 つ分です。LOD 3・4 は選択された葉・穂・穂軸の本数、LOD 5 は地表の投影画像での被覆と白穂の割合です。LOD 0～4 は切替の目安と移行幅も調整できます。「戻す」で項目別に、段の下のボタンで段別に自動値に戻せます。
4. 0 で同じ場所の自動切替に戻り、往復しながら見比べます。Ctrl+Z/Y で取消・やり直し、B で Ctrl+S を押して保存します。群落には採用した単株の設計と手動設定を保存します。色分け、固定段、視点は保存しません。

群落の試験区と草原では **U** で原本と GPU 再構築を切り替えます。視点と照明を変えずに比較するには、風を止めてから切り替えます。
単株は従来どおり葉ごとに編集できます。原本表示の群落は個別の葉の動き、GPU 表示はゲームと同じ 1 m 単位の風と間接描画を使います。
編集中の画像は非圧縮です。BC3 圧縮後の見た目は[配布用ゲーム](../guides/terrain-runtime.md#ノシバとチガヤを配置する)で確認できます。
`--gpu-grass` で起動時から GPU 表示、`--prairie --benchmark --fast-route` で 200 m を横断する検査を実行します。
[接写と負荷の実測](../verification/vegetation.md#grass-gpu)も参照してください。

<a id="grass-response"></a>

#### 群落の反応を調整する

1. 群落か試験草原で「反応」を開きます。GPU 表示に切り替わります。ノシバ、チガヤ、ススキから群落に含まれる草種を選び、曲げやすさ、減衰、復元時間、踏圧耐性、保水量、乾燥速度、雨の衝撃、草擦れ音を調整します。
2. 「踏む」「雨粒」のどちらかを選んで地面をクリックします。再度ボタンを押すとカメラ操作に戻ります。「初期化」で踏み跡と濡れを消せます。
3. 雨量を 0、5、25、90 mm/h から選びます。草原では「接地歩行」を有効にして WASD で移動し、「走行」で速度を切り替えます。風を一時停止すると回復も止まります。
4. 反応設定を群落の設計として保存します。実行中の足跡や雨量は保存されません。スタジオでは衝撃を模擬します。実際の雨粒、落下するしずくと草擦れ音は[地形の歩行モード](../guides/terrain-runtime.md#ノシバとチガヤを配置する)で確認します。

#### 配布フォルダと再現手順

配布用 Windows フォルダに専用の編集案件を用意するには、下記のシェーダー準備後に次を実行します。既存案件への上書きは拒否します。

```powershell
$studio = "tools/sashiko-vegetation-studio"
python -B "$studio/package.py" "$taskRun/grass" --offline
$bundle = "$taskRun/grass/windows"
python -B "$studio/grass_project.py" $bundle
& "$bundle/Editor.cmd"
```

`project/assets` に設計と画像、`presets` に初期設計の控えがあります。単株の「群落」で作った試験区の保存先は `custom-grass` です。プリセットを切り替える前に Ctrl+S で保存してください。保存した群落は両種の設計・シード・素材 ID・版・葉原画のハッシュを内包します。単株を変更後、群落の「比較」で片方の草種を選ぶと従来の姿を A に記録して B に更新案を表示します。Space で切り替え、B で Ctrl+S を押すと採用します。Ctrl+Z で取り消し、Ctrl+O で保存済みの状態を読み込めます。他の画面から保存された場合は再読込が必要です。

```powershell
$veg = "$bundle/vegetation.exe"
& $veg design --preset noshiba --out "$taskRun/noshiba"
& $veg compare --preset chigaya --count 4 --out "$taskRun/compare"
& $veg --library "$bundle/project/assets" generate --preset turf --out "$taskRun/turf"
& $veg edit --preset mixed-grass --camera low --cloud --wet --clean --shot "$taskRun/wet.png" --out "$taskRun/still"
& $veg edit --preset plumes --camera near --lighting side --clean --shot "$taskRun/near.png" --out "$taskRun/close"
& $veg edit --preset plumes --camera eye --lod 3 --clean --shot "$taskRun/lod3.png" --out "$taskRun/levels"
& $veg edit --preset mixed-grass --prairie --clean --sequence 240 --out "$taskRun/frames"
& $veg edit --preset mixed-grass --prairie --lod-colors --clean --sequence 240 --out "$taskRun/colors"
```

`--sequence` は毎秒 30 コマの固定時刻で旋回または草原を往復し、連番 PNG を出力します。撮影ごとに別の出力先を指定してください。[画質と負荷の検証](../verification/vegetation.md#grass-reference)も参照してください。

### Windows で編集する

配布版は `vegetation-win64.zip` 全体を展開し、`vegetation.exe` を開きます。既定の保存先は実行ファイルの隣の `exports` です。ソースから起動する場合は Rust MSVC、Git LFS と[シェーダーのクック環境](shaders.md#sample-cook)を準備し、次の例をリポジトリ直下で実行します。

```powershell
$run = Join-Path $taskRun "valley"
git lfs pull --include="tools/sashiko-vegetation-studio/materials/*.png,crates/sashiko-ui/fonts/NotoSansJP-Regular.otf"
cargo xtask shaders cook
cargo xtask shaders materials --project vegetation
cargo run --release --locked -p sashiko-vegetation-studio --features desktop -- edit --preset keyaki --out "$run/design"
```

標準は D3D12 です。Vulkan で開く場合は `--vulkan` を追加します。最初の表示は `--view tree|bare|skeleton|light|normals|wire|proxy` と `--lod 0|1|2|3|impostor|auto` で指定できます。草花と検査用の形状は LOD 2 までです。`bare` と `light` は樹木、`proxy` はシダとササで使えます。

| 試すこと | 操作 |
|---|---|
| スギ林の違いを比較 | 「環境」タブの「スギ林」で「空き地」「林縁」「林内」「過密」を選ぶ。シード・太陽・障害物を保ち、枝を残す高さや隣木との距離を含む設定をまとめて切り替える |
| 樹冠の偏りを比較 | A キーで今の樹形を記録し、シードを保って「林縁」を選ぶ。Space で同じカメラのまま A と編集側 B を切り替える |
| 別の個体を作る | N でシードを進める。数値欄はクリック後に直接入力し、Enter で確定、Esc で取り消す |
| 成長の時期を変える | 「曲線」で年伸長量と頂芽優勢の制御点を上下に動かす。左端が発芽時、右端が成熟時で、その後は末尾の値を保つ |
| 枝の構成と光を確認 | 「枝幹」「骨格」「受光量」を切り替える。「環境」で太陽の方位・仰角や隣木との距離を変える。1～3 で表示用メッシュの LOD を選ぶ |
| 遠景と見比べる | 樹木の「全体」で 4 が 256 三角形の LOD 3、5 が方向別の遠景、6 が自動選択。「風揺れ」で根元を固定した揺れを切り替える |
| 葉の陰影を比べる | 「葉の法線」で「面」「枝」「樹冠」「混合」を切り替える。「法線」は選択中の LOD の頂点法線を最大 1,200 本の水色の線で表示する |
| 光の向きを変える | L または「標準」「順光」「側光」「逆光」で照明を変える。成長に使う太陽や木の形は変わらない |
| 視点を変える | 左ドラッグで回転、右ドラッグで移動、ホイールでズーム、F で全景 |
| 編集を戻す | Ctrl+Z と Ctrl+Y。連続ドラッグは 1 操作として最大 64 件保持する |
| 保存して再編集 | Ctrl+S で出力先の `design.json` に保存、Ctrl+O で再読込。別の JSON はドロップで開く。Ctrl+E で `gltf/` に書き出す |

保存と書き出しは B の生成が成功した後に行います。新しい設定で生成できない場合は前のモデルを表示し、エラーを知らせます。設定を戻すか、上限を見直してください。自動保存はありません。別の案を残すには出力先を分けます。

<a id="ground-cover"></a>

### 草花を単株から群落まで作る

「草花」でイネ科、シダ、ササ、黄花、青花を選びます。最初は「単株」で葉の付き方を調べ、「群落」で重なりを確認します。草の密度を変えるには株の広がりとワールドでの配置間隔を調整します。株の中の葉や茎の数は `shoots` で変えられます。「風揺れ」を止めると、同じ姿勢で「骨格」「ワイヤ」「法線」と LOD を見比べられます。シダとササでは「影形状」も選べます。

```powershell
$run = Join-Path $taskRun "valley"
cargo build --release --locked -p sashiko-vegetation-studio --features capture
$veg = "target/release/vegetation.exe"
& $veg edit --preset fern --height 0.65 --patch --out "$run/design"
# Ctrl+S で保存して終了
& $veg validate --preset "$run/design/design.json"
& $veg generate --preset "$run/design/design.json" --out "$run/rebuilt"
& $veg batch --preset blue-flower --petals 5 --seed 42 --count 4 --out "$run/flowers"
foreach ($kind in "grass", "fern", "sasa", "yellow-flower", "blue-flower") {
    & $veg compare --preset $kind --seed 42 --out "$run/study"
    & $veg edit --preset $kind --seed 42 --study --out "$run/study/$kind" --vulkan
}
```

- [設計 JSON](../../tools/crates/sashiko-vegetation-cook/presets/fern.json) と同名の CLI 引数で上書きできます。`height`、`spread`、`width` は m 単位の形状パラメーターです。実際の高さは成熟度や反りでも変わります。`arch`、`twist`、`maturity`、`senescence` は 0～1、開花度 `bloom` と花弁数 `petals` は野花だけに使います。[種ごとの範囲](../../tools/crates/sashiko-vegetation-cook/src/herb/parameter.rs)は編集画面と共通です。
- `compare` は GPU を使わず、シードごとの `<種類>-<シード>.png` に低い視点と斜め上から見た 3 段階の形を並べます。最終的な陰影と透過光は `edit --study` で確認します。
- `generate` は `preset.json`、高さと各ファイルを示す `herb.json`、`herb-0.gltf`～`herb-2.gltf`、バッファ、色・法線・ORM の PNG、シダとササだけに `herb-shadow.gltf` も出力します。各 `.wind` は glTF の頂点順に、正規化した高さを h として h² と h をリトルエンディアンの float32 で記録します。
- 谷に反映するには [素材の準備](../../examples/echoes-of-the-valley/docs/play.md#echoes-of-the-valley)を済ませてゲームを閉じ、`& $veg valley --herb-design "$run/design/design.json" --out "$run/game"` を実行します。種類ごとに 1 回ずつ `--herb-design` を追加できます。未指定の種類は既定値に戻ります。谷はシード 42～45 と草・シダ・ササの群落、野花の単株を使います。設定ファイルは別に保管し、`prepare.py` を再実行したら上書きを再適用してください。
- 谷で使える原型の半径は、風揺れを含めて **0.01～5 m** です。`spread` は編集時に 0.04～1.6 m の範囲で指定でき、群落の半径は株の位置やシードでも変わります。たとえばイネ科の既定値で `spread` を 0.8 m にすると、谷のシード 42 では半径が約 5.19 m になります。`valley` は出力を始める前に種類、シード、半径と許容範囲を報告して停止します。この場合は `spread` を小さくして再実行してください。

[谷の配置と描画](../design/open-world-action.md#ground-cover)・[写真との比較と描画負荷](../verification/vegetation.md#ground-cover)

### 同じ枝先で光と法線を比べる

配布版または `capture` 機能を付けたビルドで、次の例を実行します。比較用の画像を撮るには Windows と GPU が必要です。

```powershell
cargo build --release --locked -p sashiko-vegetation-studio --features capture
$veg = "target/release/vegetation.exe"
foreach ($mode in "face", "branch", "crown", "hybrid") {
    & $veg edit --preset keyaki --seed 42 --leaf-normals $mode --study --out "$run/keyaki/$mode"
}
```

- 最初に `side-0.png` で光が当たる側と陰の側を比べます。次に `side-tip.png` で枝先につながる葉柄、`back-detail.png` で逆光時の透け方を見ます。形とシードは共通です。`face` でも細部の法線マップと葉群の両面処理は有効です。
- `--study` は固定した照明 `day/front/side/back` ごとに全景の `0/1/2`、近景の樹冠 `detail` と枝先 `tip`、最後に `normals.png` を保存し、計 21 枚で終了します。同名の画像は上書きします。対話表示の初期状態は `--lighting side --framing tip` のように指定します。画角には `whole/crown/detail/tip` が使えます。
- スギ林の設定は `sugi-clearing`、`sugi-margin`、`sugi-closed`、`sugi-dense` の順に生きた枝が高い位置に残ります。`species.stem_form` はこの 4 種で `sugi` となり、胸高から上の幹が先細りになります。省略時は `pipe` で枝の荷重から太さを決めます。`--habitat` は生育環境だけを上書きします。
- `species.leaf_normals` の既定は `hybrid`（混合）です。`branch` は主枝ごと、`crown` は樹冠全体の包絡面を使います。`face` は転写を切った比較用です。[法線の生成方法](../design/open-world-action.md#leaf-cards)・[実機での比較](../verification/vegetation.md#leaf-cards)

### CLI で再生成する

CLI は既定の機能でビルドできます。GPU は不要です。`validate` は設定の範囲を検査し、材質を読み込まず、成長も実行しません。

```powershell
cargo build --release --locked -p sashiko-vegetation-studio
$veg = "target/release/vegetation.exe"
& $veg validate --preset "$run/design/design.json"
& $veg generate --preset "$run/design/design.json" --out "$run/rebuilt"
& $veg generate --preset sugi-closed --seed 43 --out "$run/closed"
& $veg generate --preset sugi-dense --seed 43 --out "$run/dense"
& $veg batch --preset akamatsu --seed 100 --count 8 --age 24 --habitat edge --out "$run/pines"
& $veg compare --preset sugi --habitat edge --seed 42 --count 20 --out "$run/study"
```

- 幹・枝・葉を合わせた 1 本あたりの上限は、LOD 0 が 10,000、LOD 1 が 4,800、LOD 2 が 1,600 三角形です。このほかに遠景用の LOD 3 と上面を含む 9 方向の画像を生成します。[三角形の配分と樹皮の凹凸](../design/open-world-action.md#vegetation)・[谷のスギ林の寸法と三角形数](../verification/vegetation.md#sugi-stand)
- `generate` は全段階を収めた `model.tree` のほかに、 `tree-0.gltf` ～ `tree-2.gltf` と外部バッファ、樹皮色・法線・ORM・枝葉の PNG、実際に使った `preset.json` と `tree.json` を保存します。外部ファイルを同じディレクトリに保ってください。`.wind` はプリミティブ順の頂点ごとに幹と枝の揺れの重みをリトルエンディアンの float32 で 2 個格納します。葉の接線と法線マップ `twigs-normal.png`、遮蔽を含む `twigs-orm.png` も出力します。一般の glTF ビューアーでは木は静止し、両面材質の裏面反転と太陽光の透過の差で Sashiko と見え方が変わります。
- `batch` は連続シードを `tree-100/` などの個別フォルダーへ出力します。`--count` は 1～1,024、シードは符号なし 64 ビットです。範囲のオーバーフローを出力前に拒否します。
- `compare` は各シードの 4 方式を `metrics.json` に記録します。先頭シードの `front.png` と `side.png` は上段が枝幹、下段が葉付きで、左から樹形規則、空間競合、日照競合、荷重まで加えた順です。`lod-front.png` と `lod-side.png` は最終方式の 3 段階、`coverage.json` は各視点で葉を含む投影画素数です。[測定結果と解釈](../verification/vegetation.md#vegetation)
- `valley --out <ディレクトリ>` は[「残響の谷」](../../examples/echoes-of-the-valley/docs/play.md#echoes-of-the-valley)専用の共有原型を生成します。ゲーム全体を準備するときは `examples/echoes-of-the-valley/pipeline/prepare.py` が呼び出します。[生成器](../../tools/crates/sashiko-vegetation-cook/src/tree.rs)は通常の 36 原型とスギ林の 16 原型に、各 1 個の[影用メッシュ](../design/open-world-action.md#tree-shadows)も出力します。カタログ・メッシュ・テクスチャをまとめて再生成してください。設計 JSON とワールド原本はそのまま使えます。

JSON の `environment.obstacles` には例えば `[{"center":[1.5,2.0,0.0],"radius":0.8}]` のように球を最大 32 個指定できます。単位は m、上向きは +Y です。障害物は枝の軸と光線に作用します。材質を差し替える場合は `--materials` で別フォルダーを指定し、`species.material` に対応する `<名前>_bark.png` と `<名前>_twigs.png` を置きます。各辺 128～4,096 px の正方形で、樹皮は RGB または RGBA、枝葉は透過を持つ RGBA を使います。枝葉の 2×2 アトラスには左上から行順に枝葉 2 種、小枝、枯れ枝を入れます。各枝の根元を下辺中央にそろえ、下端から 3～5% の位置まで葉柄を連続させてください。余白を付けた各区画の上から 95% の行で中央付近の葉柄を検出して位置を合わせます。同じ場所に `SHA256SUMS` があるときはファイルの内容を照合します。

### 取り込んだ木を比較する

静的な glTF または GLB から [森林用の原型](../design/forest.md) を作ります。幹と葉を同じモデルに含め、原点を根元に置きます。材質は不透明またはアルファマスクに対応しています。次は上で生成したスギの glTF を外部モデルとして読み直す例です。

```powershell
cargo run --release --locked -p sashiko-asset-cook -- tree "$run/closed/tree-0.gltf" "$run/import.tree"
cargo run --release --locked -p sashiko-vegetation-studio --features desktop -- edit --tree "$run/import.tree" --lod auto --out "$run/compare"
```

編集中の画面に `.tree` をドロップしても読み込めます。取り込んだ木は比較用の A に表示されます。Space で編集可能な B に戻れます。遠景用の画像を手で作る必要はありません。

### Rust で組み込む

[ライブラリ](../../tools/crates/sashiko-vegetation-cook/src/lib.rs)の `tree` と `herb` は描画とファイル入出力に依存しません。谷で使う保存形式は `cooked` にまとめています。以下は `Result` を返す関数内の例です。

```rust
use sashiko_vegetation_cook::tree::{Design, Habitat, build_asset, grow};

let mut d = Design::preset("keyaki")?;
d.growth.seed = 103;
d.environment.habitat = Habitat::Edge;
let tree = grow(&d)?;
let model = build_asset(&tree)?;
```

草花では成長後の器官を `grow`、メッシュと影を `build_asset` で生成します。

```rust
use sashiko_vegetation_cook::herb::{HerbDesign, build_asset, grow};

let mut d = HerbDesign::preset("sasa")?;
d.patch = true;
d.seed = 103;
let plant = grow(&d)?;
let patch = build_asset(&plant)?;
```

樹木で骨格だけが必要なら `tree.axes()` で始点と節を親から順に列挙します。対話操作では `grow_with_cancel` にキャンセル判定を渡せます。[成長モデル、制限とゲームへの取り込み](../design/open-world-action.md#vegetation)

配布用 ZIP は Windows x64 の Python 3.11 以降で、空の出力先を指定して `python -B tools/sashiko-vegetation-studio/package.py "$run/studio-dist"` で作ります。依存クレートを取得済みなら `--offline` を追加できます。スクリプトは展開用フォルダーでケヤキとシダを生成し、原画、両 API のシェーダー、フォント、ライセンスを含む ZIP の全ファイルを照合します。

<a id="game-audio"></a>

## 音源を取り込んで試聴する

[機能と制御の契約](../design/game-engine.md#game-audio)・[実測結果](../verification/gameplay.md#game-audio)

Python 3.11 と `tools/sashiko-audio-studio/requirements.txt` で指定した PyAV のバイナリを制作環境に用意する。Linux のデバイス出力のビルドには ALSA 開発パッケージと pkg-config が要る。
リポジトリ直下から PowerShell で実行する。出力先には [課題の作業ディレクトリ](workflow.md#task-outputs)を使う。

```powershell
$work = $taskRun
python -m pip install -r tools/sashiko-audio-studio/requirements.txt
$demo = cargo sashiko --project verification/scenes/audio cook --output "$work/audio-demo" --json | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Audio preparation failed" }
cargo sashiko --project verification/scenes/audio inspect --assets $demo.assets --json
cargo sashiko --project verification/scenes/audio run --assets $demo.assets
```

12 秒間、音源とリスナーが移動する。遮蔽と部屋の響きが変わり、ベースに重なるパートが 120 BPM の小節ごとに切り替わる。
出力デバイスを指定する場合は `AudioOutput::devices()` で名前を取得し、`connect(Some(name))` を使う。
既定デバイスに追従する場合は制御側から定期的に `follow_default()` を呼ぶ。出力がない場合も `AudioRenderer::render` でオフライン実行できる。

<a id="audio-production"></a>

### 作曲と効果音を同じ環境で制作する

[「残響の谷」の制作原本](../../examples/echoes-of-the-valley/sound/)を [produce.py](../../tools/sashiko-audio-studio/produce.py) で演奏し、試聴・編集用のファイルとゲーム用の音源をまとめて作る。プレイするだけなら [Git LFS から音源を取得](../../examples/echoes-of-the-valley/docs/play.md#echoes-of-the-valley)すればよい。

Python 3.11 の仮想環境をメインチェックアウトの `.tools` に作る。`fetch` にはネット接続と 7z のメンバーを読める `tar`（Windows 11 の標準版など）が必要。原本は [recordings.json](../../examples/echoes-of-the-valley/sound/recordings.json) の SHA-256 で照合し、`$work/source/instruments` に保存する。次回は `render` からオフラインで実行できる。出力は課題内の `audio` を専用に使う。

```powershell
$main = Split-Path (git rev-parse --path-format=absolute --git-common-dir)
$work = $taskRun
$envDir = Join-Path $main '.tools/audio-production'
py -3.11 -m venv $envDir
$py = Join-Path $envDir 'Scripts/python.exe'
& $py -m pip install -r tools/sashiko-audio-studio/production/requirements.txt
& $py -B tools/sashiko-audio-studio/produce.py --project examples/echoes-of-the-valley/sound --work $work fetch
& $py -B tools/sashiko-audio-studio/produce.py --project examples/echoes-of-the-valley/sound --work $work render
& $py -B tools/sashiko-audio-studio/produce.py --work $work verify
& $py -B tools/sashiko-audio-studio/produce.py --work $work studio
```

`$work/audio/index.html` を Chromium 系のブラウザーで開く。サーバーは不要。`preview` は試聴時に必要な FLAC をローカルで読み込むためのデータなので、移動するときは `audio` を丸ごとコピーする。`studio` の実行後は再レンダー時にページも更新する。開いているページは再読み込みする。

- **まず聴く**　「花の方角」の野原、キャンプ、響石の近くを同じ小節で切り替える。最初にフェーダーや場面を操作するとその曲のパートを展開する。M は消音、S はソロ。波形とピアノロールで移動し、反復の先頭・末尾を小節番号で指定する。「音の標本」では連続試聴と 42 本の個別試聴ができる。
- **比較・指示**　同じ開始位置で曲全体を含む手元のファイルを B に選び、マスターの実効値に合わせて A/B 切り替え。ミキサーは試聴用。試聴メモは入力を始めた時刻に結び付く。ブラウザー内の保存はファイルの場所や設定に依存するので、共有・移動時は JSON で保存する。
- **曲を直す**　[project.py](../../examples/echoes-of-the-valley/sound/project.py) に曲、目標音量、試聴の順序を置く。[楽譜](../../tools/sashiko-audio-studio/production/score.py)の `part.play(5, "B4:1.5@73 A4:.5 G4 E5 | D5:2 -:.5 A4:.5 F#4")` は第 5 小節から 2 小節を演奏する。長さは四分音符単位、`@` はベロシティ、`+` は和音、`-` は休符。移調、反行、逆行、拡大は `Phrase` を変換する。[奏法と伴奏](../../examples/echoes-of-the-valley/sound/ensemble.py)で発音の前後、速度、定位、残響を調整する。
- **効果音を直す**　[移動と衝撃](../../examples/echoes-of-the-valley/sound/foley.py)、[響石、節目の音と谷風](../../examples/echoes-of-the-valley/sound/resonance.py)の `Layers` に、録音、減衰する倍音、雑音、周波数の変化を秒単位で重ねる。反復する素材では余韻を先頭に回す。新しい名前を足したら [梱包対象](../../examples/echoes-of-the-valley/pipeline/sound.py)と[発音条件](../design/open-world-action.md#valley-audio)も更新する。

各マスター、`parts` のパート、`stems` のゲーム用レイヤー、`effects` の個別音はすべてステレオ 48 kHz / 24 bit FLAC。曲ごとに MIDI（打楽器を含む）と MusicXML（音高を持つパート）を出力する。演奏時のタイミングの揺れや残響は楽譜には含めない。ほかの作品では `--project` に信頼できる `project.py` と `recordings.json` のあるディレクトリを、`--work` には作品別の出力先を渡す。`project.py` は Python として実行される。

```powershell
# 既存のセッションで一曲または効果音を更新する
& $py -B tools/sashiko-audio-studio/produce.py --project examples/echoes-of-the-valley/sound --work $work render --only meadow
& $py -B tools/sashiko-audio-studio/produce.py --project examples/echoes-of-the-valley/sound --work $work render --only effects
# 両端を含む第 13～20 小節。木管と総奏のラウドネスをそろえて audio/A.wav と B.wav を作る
& $py -B tools/sashiko-audio-studio/produce.py --work $work cut meadow --bars 13:20 --solo Flute --solo Clarinet --reference "$work/audio/meadow.flac"
& $py -B -m unittest discover -s tools/sashiko-audio-studio -p test_production.py
```

`verify` はループ境界、無音、クリップ、4 倍補間ピーク、モノラル化、直流成分、楽譜の長さ、各パートの和とステム、ゲーム用 FLAC の復号結果を確認する。ループ前後の音楽的なつながりは反復試聴でも確認する。Playwright と Chromium があれば `python -B tools/sashiko-audio-studio/production/preview_test.py $work` でブラウザーを検査できる。別の実行ファイルには `--chromium <パス>` を使う。

### 「残響の谷」に反映して通しで聴く

採用する音源だけを `sound/banks` にコピーして Git LFS で管理する。次の例では全曲を更新する。`cook` で渡す `--ui-only` は[ゲームの素材準備](../../examples/echoes-of-the-valley/docs/play.md#echoes-of-the-valley)を済ませた `$run` に対して使う。初回は `-- --offline --ui-only` を省く。音声だけの録音に主人公の FBX、描画、出力デバイスは不要。

```powershell
$banks = 'examples/echoes-of-the-valley/sound/banks'
Copy-Item "$work/audio/banks/*.zip" -Destination $banks
& $py -B tools/sashiko-audio-studio/produce.py --work $work verify --banks $banks
$run = Join-Path $taskRun "valley"
cargo sashiko --project examples/echoes-of-the-valley cook --output $run -- --offline --ui-only
cargo run --locked --release -p echoes-of-the-valley --features audio-review -- --headless --assets "$run/game" --bounce "$work/west.wav" --record "$work/route.json"
cargo run --locked --release -p echoes-of-the-valley --features audio-review -- --headless --assets "$run/game" --bounce "$work/east.wav" --east-first
cargo run --locked --release -p echoes-of-the-valley --features audio-review -- --headless --assets "$run/game" --bounce "$work/repeat.wav" --replay "$work/route.json"
& $py -B tools/sashiko-audio-studio/produce.py --work $work analyze "$work/west.wav"
$env:SASHIKO_VALLEY_ASSETS = "$run/game"
cargo xtask test --release -p echoes-of-the-valley --features audio-review,memory-profiling --lib -- audio:: --include-ignored --test-threads=1 --nocapture
```

`--bounce` は未使用のファイル名に 32 bit float WAV を作る。最大音量のミキサーで 1 tick ごとに 800 フレームを取り出し、最後に 7 秒の余韻を残す。出力行の `mix` にはイベントの tick と秒が出る。ファイルの欠損、クリップ、発音拒否、開始通知欠落、音源フレーム不足は録音失敗とする。実際のタイトル・メニューは[画面付き QA](../../examples/echoes-of-the-valley/docs/inspection.md#valley-media-qa)で聴く。[両ルートの測定結果](../verification/gameplay.md#valley-audio)

### 取り込みと配布

```powershell
python -B tools/sashiko-audio-studio/cook.py music.ogg "$work/audio" field --region 48000 192000
cargo run --locked --release -p sashiko-asset-cook -- export --project verification/scenes/audio/sashiko-assets.toml --target demo --output "$work/dist"
```

最初のコマンドは自分の音源を変換する。モノラルかステレオの WAV、Ogg Vorbis、Opus、MP3 を受け付ける。
出力は 48 kHz・24 bit FLAC と `field.json`。区間は変換後のフレームで指定する。入力が非可逆圧縮の場合は復号後の信号を保存する。
5 秒以下は事前展開、長い音源はストリームを既定とする。`--mode resident`、`compressed`、`stream` で変更できる。
同じ名前を再変換すると変更分に新しい世代を割り当てる。配布時には JSON とその `file` が指す FLAC を同じディレクトリに置く。
二番目のコマンドは独立したデモ用プロジェクトの例で、合成した 4 トラックを `dist/audio` に出力する。
自作の変換ステップには原本と変換スクリプトを入力として登録する。ネイティブのゲームは `audio,asset` と `audio::load_package` を使える。
直接読み込む WAV は整数 PCM または 32 bit float の 1・2 チャンネルを `wave::read_wav` に渡す。
[波形編集](../../tools/sashiko-audio-studio/src/wave.rs) は常駐 PCM を読み、選択範囲とフェードを新しいクリップに適用する。
実行時には `sashiko-audio` が再生を担当し、`metrics` が有効なときだけ計測値を公開する。Audio Studio とデモは同じ `sashiko_inspector_core::audio::report` で JSON を組み立てる。

ヘッドホン向けの測定データは [MIT KEMAR](https://sound.media.mit.edu/resources/KEMAR.html) に基づく。
製品に `crates/sashiko-audio/NOTICE` を同梱し、Bill Gardner と Keith Martin のクレジットを残す。
再生成する場合は同サイトの compact.zip を `python -B xtask/audio/kemar.py compact.zip` に渡す。入力の SHA-256 を照合してから変換する。

### Tk と CLI

最初に [検証用シーン](../../verification/hosts/scene-editor/fixture.json)を使い、エディタからシーンを読み出せることを確かめる。次の例は Windows 用。

```powershell
cargo build --locked --release -p sashiko-audio-studio -p scene-editor-fixture
python -B tools/sashiko-editor/scene.py verification/hosts/scene-editor/fixture.json --inspector target/release/scene-editor-fixture.exe inspect
```

GUI を使うときは、自分のゲームのシーン JSON のパスを `$sceneFile`、そのシーンを編集できる検査用実行ファイルのパスを `$inspectorExe`、`--arena` で読み込めるゲーム本体のパスを `$gameExe` に設定する。

```powershell
python -B tools/sashiko-editor/scene.py $sceneFile --inspector $inspectorExe gui --game $gameExe
```

既存のシーンエディタで **Audio** を押し、変換先のフォルダーを選ぶ。**Import** で素材を追加し、名前で検索する。
波形を拡大して再生中にクリックするとシークする。**In** と **Out** は開始フレームと終了フレーム。
**Apply loop** でループ区間を索引に保存する。**Trim to range** では範囲を切り出し、両端に指定ミリ秒のフェードを付ける。
選択したバス、速度、音程を使い **Play** で試聴、**Export WAV** で一回分を別ファイルに書き出す。範囲編集と書き出しでは全体をメモリに展開する。
**Hot reload** は選択中の索引の変更を検知して読み直す。

ミキサーのフェーダー、Mute、Solo は再生中に反映する。下部の JSON で各バスの `parent`、`sends` と順序付き `effects` を編集し、**Apply routing / DSP** でグラフを再構築する。
**Save mix** はフォルダーの `mix.sashiko` にグラフとレベルを保存する。プロファイラーの `late` はバッファの時間を超えたコールバック数、`underruns` はデコード済み PCM が不足した音源フレーム数。

Tk と CLI は同じ `target/release/audio-studio`（Windows は `.exe`）を使う。`CARGO_TARGET_DIR` が設定されていれば Tk はその下の `release` を探す。
実行ファイルに UTF-8 の JSON を 1 行 1 件ずつ標準入力から渡せる。各行に `result` または `error` が返る。
数値や真偽値の型を誤った行には `error` が返る。接続を保ったまま次の行で修正した操作を送れる。
`tools/sashiko-audio-studio/src/` の `protocol.rs` が操作と入力素材を定義し、`session.rs` が試聴と設定を扱う。[wave.rs](../../tools/sashiko-audio-studio/src/wave.rs) は WAV の読み込みと区間編集、`offline.rs` はミックス後の波形の集計と書き出しを担当する。
`tools/sashiko-editor/audio/` の `client.py` がこの通信を受け持つ。素材、波形、ミキサーの操作はそれぞれ `assets.py`、`waveform.py`、`mixer.py` にある。

```json
{"op":"verify","path":"audio/field.json"}
{"op":"play","path":"audio/field.json","bus":1,"loop":true,"speed":0.8,"pitch":2}
{"op":"seek","frame":96000}
{"op":"audio"}
{"op":"stop","fade":480}
{"op":"export","path":"audio/field.json","out":"cut.wav","edit":{"start":48000,"end":96000,"fade_in":240,"fade_out":480}}
```

`graph`、`configure`、`mix`、`devices`、`wave`、`pause` も同じセッションで利用できる。ゲーム稼働中の診断は [Inspector の audio 操作](../design/live-inspector.md)で読み取る。
デモの場合は `cargo run --release --locked -p sashiko-audio-demo --features inspect -- "$work/audio" --inspect-stdio` で起動し、
標準入力に `{"id":"mix","op":"audio"}` を送る。標準入力を閉じると終了する。

### Web と自動試験

```powershell
rustup target add wasm32-unknown-unknown
python -m pip install playwright==1.65.0
python -m playwright install chromium --no-shell
python -B verification/scenes/audio/browser.py "$work/web" --codecs
python -B verification/scenes/audio/browser.py "$work/web" --skip-build --serve
```

`Cargo.lock` と同じ版の `wasm-bindgen` CLI を PATH に置く。自動試験は Chromium のボタン操作で AudioContext を開始し、ループ、信号、バッファ不足、停止と再開を確認する。
最後のコマンドは手動試聴用で、`http://127.0.0.1:8081/` を開く。配信先では HTTPS または localhost、`Cross-Origin-Opener-Policy: same-origin` と `Cross-Origin-Embedder-Policy: require-corp`、
FLAC の HTTP Range 要求に対する 206 応答が必要。Worker が 1,536 フレームを先行生成し、AudioWorklet が SharedArrayBuffer から取り出す。
既存のゲームに組み込む際は `crates/sashiko-audio/web` と `verification/scenes/audio/web/worker.js`、`verification/scenes/audio/src/web.rs` を参照する。

```powershell
$env:AUDIO_TEST = "$work/audio"
cargo xtask test -p sashiko-audio --release --all-features --test signal -- --include-ignored
cargo xtask test -p sashiko-audio --release --all-features --test acceptance -- --ignored --nocapture
```

最後の試験には既定の出力機器とデモ素材が必要で、10 分間再生して再接続する。短い確認では環境変数 `AUDIO_SECONDS` に秒数を指定できる。
Windows では `python -B verification/scenes/audio/verify_studio.py target/release/audio-studio.exe "$work" --device` で
一時的な素材を作り、Tk での試聴、ループ変更、差し替え、保存と書き出しまで検査できる。`--device` を外すと機器がない環境でも CLI を検査できる。

### Git を使わないプロジェクトの cook

独立したプロジェクトでは、`sashiko-asset-cook export --project sashiko-assets.toml --local --target game --output dist`
のように `--local` を選ぶ。`run`、`preview`、`gc` でも同じ指定を使う。
素材はマニフェストのディレクトリ以下に置き、LFS の実体をあらかじめ用意する。
ファイル内容で入力を識別し、プロジェクト内の `.sashiko/` に選択状態と生成物を保存する。
Git 作業ツリー間で共有する場合は `--local` を省く。Git のエラーで保存方式を暗黙に切り替えない。
