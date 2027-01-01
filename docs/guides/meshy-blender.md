# Meshy と Blender で高品質なモデルを作る

Meshy で高精細な原型を作り、Blender でゲーム用の面を張り直して質感と動きを仕上げます。
一枚絵から生成したモデルをそのまま完成品にはしません。
まず、ゲームで最も近くから見る場面と、最も大きく関節を曲げる動きを一つずつ決めます。
日和なら、鈴を掲げて見上げる顔と、弓を引く指や袖口が判断の基準です。

| 対象 | 原型の作り方 | ゲーム用に仕上げる目安 |
|---|---|---|
| 主役・接写する怪異 | 高解像度の各方向の絵から作る。人型は着衣の体と頭を別に生成 | 表情や関節に合わせて手で面を張る。近くでも輪郭が保てる |
| 脇役・群れ | 複数方向から生成し、低密度版も候補にする | 通常の距離で見分けられ、歩いても服が破れなければ低密度版を利用 |
| 武器・小物 | 単体で作る。裏側を推測できる単純な形なら一方向から試せる | 握る位置や厚みを合わせる。別の人物に持たせても手から浮かない |

[キャラクター別の作り分け](#fox-models)で、最初から別に作る物を決めます。
参照画像をそろえ、無着色で形を選びます。次に原型の細部をゲーム用の面に写し、骨を動かして調整します。
最後に [Sashiko への受け渡し](#sashiko-へ渡す)と里山での確認を分けて行います。

## 準備

1. Codex で Meshy 3D プラグインが接続済みか確かめます。以下のツール名はプラグイン `1.2.0` のものです。
2. メインチェックアウトの `.tools/blender-5.2.6-windows-x64/blender.exe` を使います。
   同じチェックアウトの `task-runs/<Beads ID>/` に、参照画像、試行ごとの原型、Blender の作業用ファイルを分けて置きます。
   作業場所は一時的です。採用した原本と再現に必要な記録は、片付ける前に制作側の保管先へ渡します。
3. `get_balance` で残高、`prices`、ダウンロード枠を調べ、[費用の目安](#費用の目安)と照合します。
   Codex は部品ごとに形と質感の試行回数、追加料金、合計の上限を示します。
   **利用者が回数と上限クレジットの両方を承認してから**有料の生成を始めます。参照画像の有料生成も含め、どちらかの上限を超える前に再承認を受けます。

## 参照画像を作る

[『狐の嫁入り』の4面図](../design/fox-wedding.md#character-views)で向きと意匠を確認します。
2 × 2 のシートをそのまま渡すと、同じ人物が複数並んで見えます。日和は一方向が 627 px 四方で、全身は約 574 px、頭は約 80 px です。
切り出して拡大しても目や指の情報は増えません。主役級は次の絵を描き直します。

1. **全身**は正面、本人の左側面、背面、右側面を高解像度で一方向一枚にします。目安は各辺 2,048 px 以上です。
   無地の背景と柔らかい光で、遠近を弱め、全身を大きく収めます。武器、帽子、鈴など外せる物は写しません。
   人型は同じ T ポーズか A ポーズで脇を開き、脚と指を離します。四足の獣は立たせ、尾まで入れます。
2. **頭だけ**を同じ四方向で描きます。表情を固定し、耳、顎、髪の生え際と首のつなぎ目を見せます。
3. **手と袖口**は左右それぞれ、掌と甲から拡大して描きます。指の本数、親指の向き、手首と布の隙間を確認する資料です。
   全身、頭、手の拡大を一つの生成に混ぜません。
4. **重なりを別に作る人物**は、外した状態も描きます。花嫁は綿帽子のない頭と打掛を脱いだ全身、橋姫は髪と五徳を除いた頭と体です。
   綿帽子、打掛、髪は、それだけを写した絵を用意します。

**生成前の合格条件**は、絵を同じ縮尺で重ねると頭頂・肩・腰・膝・足裏の高さが合い、四方向を見比べて手足の形を付け根から先まで追えることです。
本人の左右で耳の色、紐の位置、衣装の重なりを照合します。合わない方向は描き直してから進みます。
[Meshy の顔・手・姿勢の注意点](https://help.meshy.ai/en/articles/16102152-fix-character-pose-face-and-hand-issues-in-meshy)

## 原型を選ぶ

[モデル一覧](https://docs.meshy.ai/en/api/v2/models)と[終了予定](https://docs.meshy.ai/en/api/deprecations)は 2027-01-01 に確認しました。
主役の原型には細部を残せる `meshy-7.5` を指定します。`latest` の指すモデルは変わります。
形の生成用の `meshy-7` は 2027-01-07、`meshy-6` は 2027-01-28 に終了予定です。質感用の `meshy-7` は継続します。

1. **同じ対象を正面から順に渡します。** プラグインの `multi_image_to_3d` には 2〜4 枚を渡します。
   公開済みの画像なら `image_urls`、手元の画像なら `create_upload` で一枚ずつ送った ID を `image_upload_ids` に並べます。
   正面を先頭に、左側面、背面、右側面の順でそろえます。一枚なら `image_to_3d` を使います。
   [API v2 の複数画像入力](https://docs.meshy.ai/en/api/v2/multi-image-to-3d)は 1〜4 枚です。各 20 MB 以下の PNG などを使います。
2. **形だけを 2〜3 回試します。** `ai_model` は `meshy-7.5`、`should_texture` と `should_remesh` はともに `false` にします。
   人型の全身では必要に応じて `pose_mode` を `t-pose` か `a-pose` に合わせます。
   人物は全身の絵から着衣の体を一体で作り、頭だけの絵を別のタスクに渡します。服の下まで続く素体は作りません。
   新しい試行ごとに `request_id` を変え、返った `task_id` を記録して `get_task` で追います。応答が途切れても新規に発注しません。
3. **灰色のまま回して選びます。** 正面の目鼻、横顔の奥行き、背中、脇の下、指の間、袖口、足裏を比べます。
   輪郭が大きく違ったり、腕と胴が広く癒着したりしたら参照画像に戻ります。小さな突起や指一本の修正で済む案を残します。
4. **採用した形にだけ質感を付けます。** `texturable` が `true` なら `texture_model` に採用した `task_id` と色見本の `texture_image_upload_id` を渡します。
   `ai_model` は `meshy-7`、`enable_pbr` は `true`、`texture_resolution` はまず `2k` とします。
   色、法線、粗さ、金属度を下地に使い、模様のずれや描き込まれた影は Blender で直します。手で塗る場合はこの課金を省けます。
   色見本を使わない場合は、代わりに `texture_prompt` で配色や素材を指定できます。[API の再着色](https://docs.meshy.ai/en/api/v2/retexture)

脇役で `add_low_poly` を `true` にする場合、プラグインでは `meshy-7.5` を明示します。
`get_task` の `low_poly_task_id` で別の結果を確認します。低密度版には UV と法線マップが付き、色は別に用意します。
一枚の絵から小物を作り、面数の目標を `target_polycount` で指定するなら [`meshy-t3`](https://docs.meshy.ai/en/api/v2/image-to-3d) も候補です。複数画像では使えません。
API v2 では複数画像でも `meshy-7.5` の `geometry_resolution` を `2k` や `4k` に上げられます。
これは原型の細かさの設定です。プラグインの `multi_image_to_3d` にはこの指定がないので、質感の解像度と取り違えないようにします。

### 原本を残す

成功したら `download_model` で無着色の原型 GLB と、採用した着色版や低密度版を別名で保存します。
入力画像と順序、モデル名、設定、各 ID、採否の理由、保存期限を添えます。署名付きリンクだけを残すと再開できません。

[API の保管期間](https://docs.meshy.ai/en/api/v2/asset-retention)は通常 3 日、Studio チームは 14 日、Enterprise は無期限です。
画像からの生成で API のリンクを使えるのは通常、完了から 3 日です。タスクの `expires_at` を優先します。
リモート MCP などを通じて Web アプリに並ぶモデルには Web 側の保管条件が適用されます。プラグインでも早めに手元に保存します。

## Blender で仕上げる

### 寸法と部品

1. `File > Import > glTF 2.0` で [GLB を読み込み](https://help.meshy.ai/en/articles/16100257-meshy-to-blender-cleanup-workflow)、原型を複製して片方を非表示で残します。
   1 単位を 1 m とし、足裏を床に置きます。日和は頭を合わせて 1.58 m になるよう全体を同じ比率で拡縮します。
   Blender では上を `+Z`、正面を `-Y` にそろえ、`Object > Apply > Rotation & Scale` で回転とスケールを適用します。原点は人物なら両足の間の床、鈴なら取り付け位置です。
2. 寸法、面数、離れた部品の数は[下の例](#合成モデルで試す)のように集計できます。
   視点を回して裏側まで調べ、浮いた破片、重複した面、体側に残った仮の頭を取り除きます。目や歯など必要な独立部品は残します。

### 面の張り直し

原型の上に小さな四角形を一枚置き、辺を押し出して面を増やします。面へのスナップや `Shrinkwrap` で原型に沿わせます。
輪郭、まぶた、口、指には手で面の列を通します。肩・肘・膝は曲がる線の両側にも列を足し、平らな背中では間引きます。
自動で面数を減らした案は、関節を曲げて輪郭がつぶれないかで採否を決めます。

- 日和の肌は頭と首、腕と手、足に分けます。衣装は小袖、裁着袴と脚絆、帯、草鞋を別の部品にします。
  腕は袖の中へ少し伸ばし、袖口を折り返すように内側にも面を張ります。見えない胴や太ももは省きます。
- 首を襟の中まで入れ、袖と手首、脚絆と足の境目も、曲げたときに隙間から背景が見えない長さにします。
  別に動かす物はここで接合せず、取り付け位置を合わせます。

[MakeHuman の既存処理](../../tools/sashiko-asset-cook/python/motion/makehuman.py)は頭や手の周辺の面を残して衣服と組み合わせています。
その頭と手を Meshy の着衣の体に合わせる案は有望ですが、**この組み合わせは未検証**です。

### UV と焼き込み

1. ゲーム用メッシュの脇や衣装の裏に `Mark Seam` で切れ目を入れ、`Unwrap` で画像を貼る座標（UV）を展開します。
   市松模様で伸びを調べ、焼き込み先の島は重ねず、縮小しても色が混ざらない余白を空けます。
   顔と手には広く割り当てます。書き出し用の複製で三角形の向きを確定し、以後は同じ分割で使います。
2. 原型とゲーム用の同じ部品だけを重ねます。ゲーム用の材質に空の画像を置き、`Image Texture` ノードを選びます。
   原型、ゲーム用の順に選択し、ゲーム用をアクティブにします。
3. [Cycles の焼き込み](https://docs.blender.org/manual/en/latest/render/cycles/baking.html)で `Selected to Active`、`Normal`、`Tangent` を選びます。
   投影の開始面（ケージ）が凹凸を包み、隣の指や袖を拾わないよう調整します。画像を保存し、光を動かして縫い目と凹凸を見ます。
4. 原型の色、粗さ、金属度も必要なら各値を一つずつ `Emission` に接続し、`Emit` で別画像に写します。
   部品ごとの投影と保存はスクリプトに任せられます。顔に別の部品が写っていないかは一枚ずつ目で確認します。

### 材質と骨

[glTF 用の材質](https://docs.blender.org/manual/en/latest/addons/scene_gltf2.html)は `Principled BSDF` で組みます。
色は `sRGB`、粗さ、金属度、法線は `Non-Color` にし、接空間法線は `Normal Map` を通します。
布や肌は金属度を 0 にし、真鍮の鈴と布を粗さでも描き分けます。白無垢は明るい場所でもひだが読めるようにします。

骨は手で置くか、[Meshy の自動骨入れ](https://docs.meshy.ai/en/api/v2/rigging)を下地にします。自動の場合は次の順に進めます。

1. 質感を付けた採用案を、`remesh_model` で三角形 300,000 面以下にします。プラグインの骨入れには Meshy で作ったモデルだけを渡せます。
   Blender で仕上げたメッシュは渡せません。
2. `check_rigging` で可否と `animation_type` を調べ、`rig_model` に渡します。身長は `height_meters` で指定します。
   人型は T ポーズか A ポーズで、弓を引く日和は `include_fingers` も `true` にします。四足は `quadruped` です。
3. 骨格を Blender に読み込んで関節の位置を直します。`Weight Paint` の `Weights > Transfer Weights` で、ウェイトをゲーム用の部品へ写します。
   転写は Blender 5.2.6 の合成モデルで確認しました。Meshy の骨格を使った一連の作業は未検証です。

手で置く場合は、骨の両端を関節の中心に合わせます。ゲーム用の部品を選び、最後に骨格を選んで [`Ctrl+P` の `With Automatic Weights`](https://docs.blender.org/manual/en/5.2/animation/armatures/skinning/parenting.html) で関連付けます。
各頂点が骨にどれだけ引かれるかをウェイトで調整します。`Pose Mode` で肩を上げ、肘を曲げ、膝を深く折ります。
袖が胴に引かれる所や布から肌が出る所は `Weight Paint` で手直しします。
`Limit Total` で 1 頂点 4 本以内に絞り、`Normalize All` で合計を 1 にします。
未割り当て頂点の検出は自動化できます。最後にもう一度ポーズを取り、接地、握り、首と袖口を確認します。

### 合成モデルで試す

次の二つの例を順に一つの `check.py` に保存します。空のシーンから始めるため、制作中のファイルでは実行しません。
一つ目はオブジェクトごとに寸法（X、Y、Z）、面数、辺でつながった部品数を表示します。
実物を調べるときは冒頭のインポートと `inspect` 関数だけを取り出し、対象のメッシュを渡します。面数と部品数はモディファイアー適用前の値です。

```python
import bpy, bmesh
from math import sin

def inspect(obj):
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    parts = 0
    for v in bm.verts:
        if v.tag:
            continue
        parts += 1
        v.tag = True
        stack = [v]
        while stack:
            a = stack.pop()
            for edge in a.link_edges:
                b = edge.other_vert(a)
                if not b.tag:
                    b.tag = True
                    stack.append(b)
    print(obj.name, tuple(round(x, 3) for x in obj.dimensions), len(bm.faces), parts)
    bm.free()

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.mesh.primitive_grid_add(x_subdivisions=64, y_subdivisions=64, size=2)
high = bpy.context.object
for v in high.data.vertices:
    v.co.z = 0.05 * sin(8 * v.co.x) * sin(8 * v.co.y)
high.data.update()
bpy.ops.mesh.primitive_plane_add(size=2)
low = bpy.context.object
bpy.context.view_layer.update()
inspect(high)
inspect(low)
```

二つ目は起伏のある格子から平面へ法線を写します。平らな法線なら赤成分はほぼ 0.5 です。
この例では 0.4 未満と 0.6 超の両方が現れることを検査します。

```python
from pathlib import Path

scene = bpy.context.scene
scene.render.engine = 'CYCLES'
scene.cycles.device = 'CPU'
scene.cycles.samples = 1
mat = bpy.data.materials.new('Target')
low.data.materials.append(mat)
nodes = mat.node_tree.nodes
tex = nodes.new('ShaderNodeTexImage')
nodes.active = tex
img = bpy.data.images.new('Normal', 128, 128)
tex.image = img
img.colorspace_settings.name = 'Non-Color'
high.select_set(True)
bpy.context.view_layer.objects.active = low
bpy.ops.object.bake(type='NORMAL', normal_space='TANGENT',
                    use_selected_to_active=True, cage_extrusion=0.1, max_ray_distance=0.3)
red = img.pixels[0::4]
print('R', min(red), max(red))
assert min(red) < 0.4 and max(red) > 0.6
img.filepath_raw = str(Path(__file__).with_name('normal.png'))
img.file_format = 'PNG'
img.save()
```

メインチェックアウトの `task-runs/<Beads ID>/` で次を実行します。同名の `normal.png` は上書きされます。

```powershell
$blender = (Resolve-Path '..\..\.tools\blender-5.2.6-windows-x64\blender.exe').Path
& $blender --background --factory-startup --disable-autoexec --python-exit-code 1 --python .\check.py
if ($LASTEXITCODE) { throw "Blender failed" }
```

Blender 5.2.6 の CPU で合成モデルを確認しました。格子は 2 × 2 × 0.1 m、4,096 面、平面は 2 × 2 × 0 m、1 面で、それぞれ 1 部品です。
`normal.png` は 128 × 128 px、赤成分は約 0.314〜0.686 でした。実際の人物での投影距離は部品ごとに調整します。

## Sashiko へ渡す

**静的な装備と骨付きモデルでは変換方法が違います。** 編集用の `.blend`、原型、焼き込んだ各画像を残します。
`File > Export > glTF 2.0` ではゲーム用の部品と必要な骨格だけを選び、`Selected Objects` と `+Y Up` を有効にします。

- **鈴や武器**は[静的な glTF 装備](../development/asset-tools.md#equipment-cook)として、三角形、法線、最初の UV セット、PNG を用意します。
  スキン、モーフ、アニメーションは外します。[glTF 材質](../design/asset-pipeline.md#gltf材質テクスチャのクック設定)の法線マップは `+Y`、画像をまとめる場合は R に遮蔽、G に粗さ、B に金属度を入れます。
- **骨付きモデル**は[動作用の GLB 読み込み](../../tools/sashiko-asset-cook/python/motion/formats.py)に合わせます。
  `Include All Bone Influences` をオフにし、1 ファイルにスキン一つ、面は三角形、上は `+Y`、正面は `+Z` とします。
  骨名は重複させず、親から子の順にたどれるようにします。各関節の基準変換に逆バインド行列を掛けた結果が全関節で一致し、鏡映にならないことを確認します。
  頂点に位置、法線、`TEXCOORD_0`、`JOINTS_0`、`WEIGHTS_0` を持たせます。
  [スキンの重み](../../crates/sashiko-asset/src/skin.rs)は有限の非負値で、全て 0 の頂点は不可です。`JOINTS_1` が出たら書き出し前に 4 本に減らします。
- **動作**はノードの行列を移動・回転・拡縮に分け、補間を `LINEAR` か `STEP` にして、骨の拡縮は動かしません。
  [レシピ](../../tools/sashiko-asset-cook/python/motion/recipes.json)にモデル、骨の役割、動作を対応付け、[骨格・メッシュ・クリップ](../design/animation.md#animation-library)に変換します。
  人型の動作をそのまま四足には移せません。新しいモデルには対応するレシピが必要です。
  [`SURSKIN2` の書き出し](../../tools/sashiko-asset-cook/python/sashiko_skin.py)は別経路で、頂点と三角形に加え、親子関係、基準姿勢、各フレームの関節行列を渡します。

動作用の GLB は各部に材質を割り当て、基本色の画像をファイル内に埋め込みます。
この経路は[変換時に接線を計算し、基本色を一枚の画像にまとめます](../../tools/sashiko-asset-cook/python/motion/encode.py)。
通常は部品ごとに 512 px 四方のうち余白を除く 504 px 四方に収めるため、原型の `4k` 画像をそのままの解像度では使えません。
法線マップ、粗さ、金属度の利用には別途、画像と材質の受け渡しが必要です。
[FBX の動作変換](../../tools/sashiko-asset-cook/python/motion/fbx.py)と [Mixamo の取り込み](../../tools/sashiko-asset-cook/python/motion/mixamo.py)は `bpy` 4.2.0 固定で、上の Blender 5.2.6 では動きません。

### 里山で見る

| 項目 | 標準描画で使えるもの | 現在の里山での扱い |
|---|---|---|
| 骨付きの人物・獣 | [GPU スキニング](../design/animation.md#gpu-スキニングとマルチパス)と通常の PBR は[仮想シャドウ](../design/implementation-policy.md#sun-vsm)と併用可能 | [『雨を曳く鹿』](../../examples/rainbound-hart/src/play/models.rs)は簡易形状を部位別に動かす。骨格の読み込み、毎フレームの姿勢の反映が必要 |
| [肌・眼球の専用材質](../design/asset-pipeline.md#character-materials) | Vulkan / D3D12 の 1 サンプル、動的照明で、太陽の影はカスケードか無効 | [里山の仮想シャドウ](../../crates/sashiko/src/landscape/render.rs)と併用不可。まず通常の PBR で作る |
| 毛・髪 | 通常のメッシュと材質で束や毛並みを表せる | Blender のヘアカーブを渡して毛を一本ずつ描く経路はない。輪郭は束の形、細部は色や法線で作る |

[『狐の嫁入り』は企画段階](../design/fox-wedding.md#エンジンの現状と足りないもの)です。
組み込み前は Blender で照明を変えて予備確認します。以下はゲームへの組み込み後の合格条件です。
同じ場所、カメラ、動作で通常の距離と接写を記録し、時刻と天候だけを変えます。

- **朝**は木陰で目と髪を見分けられ、歩いたときに足と影が離れない。
- **夕**は逆光で袖口や耳の輪郭が欠けず、白無垢のひだと左耳の朱が残る。
- **雨**は同じ時刻の晴れと比べ、濡れた髪と布の反射が区別でき、霧越しでも顔と鈴を追える。地面が濡れても衣装の材質は別に調整する。

<a id="fox-models"></a>

## 『狐の嫁入り』の作り分け

| 対象 | 最初に分ける物と作り方 | 動かして確かめる所 |
|---|---|---|
| 日和 | 着衣の体と頭。菅笠、和弓、脇差、矢筒、鈴は別に作る | 右手の弓懸と弦、左腰の鈴、腕を上げたときの袖口 |
| 白妙 | 四足用の骨を入れ、一本の尾と耳まで動かす | 座って振り返っても左耳の先だけが淡い朱色に見える |
| 花嫁 | 二足の体と狐の頭。綿帽子と打掛は最初から別々に作る | 綿帽子を上げる手と耳、歩くときの引き裾 |
| 供の狐 | 二足の共通の体に提灯、傘、長持を持たせる。`add_low_poly` も候補。肩衣は試作で問題がなければ一体でよい | 荷を担いで肩衣が崩れたら分ける |
| 鎌鼬 | 四足用の骨を入れ、前脚と裂けた右耳、鎌の爪、小柄な体で三匹を作り分ける。瓢箪は別 | 疾走中に爪が地面に刺さらない |
| 橋姫 | 体、頭、長い髪、五徳、蝋燭を最初から分ける | つかみかかっても髪が腕を貫かず、蝋燭三本が五徳に残る |
| 大蝦蟇 | Meshy で原型を作り、Blender で面を張り直して骨を入れる。後ろ脚は各 5 本指 | 喉を膨らませたときの白い肌、跳躍と着地 |
| 大百足 | 頭、脚一対を持つ胴の 1 節、尾を別々に作る。Blender で胴を 21 節並べる | 岩に巻いても節間が開かず、脚が 21 対ある。紐の結び目は左 |
| 覗き目 | `add_low_poly` も試し、枝の腕と琥珀色の両目を残す | 木陰で両目が見え、提灯をつかめる |

## 費用の目安

2027-01-01 に [API 料金表](https://docs.meshy.ai/en/api/pricing)とプラグインの `get_balance` が返す `prices` を照合しました。
単位は 1 回あたりのクレジットです。ここに挙げた共通の設定で単価は一致しました。プラグインに独立した料金欄がない項目もあります。

| 操作 | API | プラグイン |
|---|---:|---|
| `meshy-7.5` の形のみ / 標準の質感付き | 20 / 30 | `image_to_3d_untextured` は 20、`image_to_3d` は 30。複数画像も同額 |
| `meshy-7` で質感だけ追加 | `2k`・`4k` は 10、`8k` は 15 | 同額 |
| `meshy-t3` / `meshy-t2.5` の形のみ | 10 / 5 | 同額。一枚からの生成用 |
| `geometry_resolution` の `2k`・`4k` | +5 | 同額。複数画像ツールにはこの設定がない |
| `add_low_poly` | +10 | `prices` に個別の記載なし。ツールの説明では +10 |
| 面数の調整 / 骨入れの可否確認 / 骨入れ | 5 / 1 / 5 | `prices` に記載なし。`rig_model` の説明では 5 |
| 参照画像の生成 / 画像からの描き直し | モデルにより 3〜9 / 3〜12 | 既定の `text_to_image` は 9、`image_to_image` は 12 |

例として、体と頭を各 2〜3 回試し、それぞれの採用案に `2k` の質感を付けると、形 4〜6 回 × 20 ＋ 質感 2 回 × 10 で **100〜140** です。
承認を求めるときは「形は最大 6 回、質感は最大 2 回、合計 140 クレジットまで」と伝えます。参照画像、小物、低密度版、骨入れは別計算です。

## 崩れたとき

- **横顔が平たい、左右が逆になる**ときは頭だけの側面図を見直し、正面の目の高さと本人の左右をそろえます。
- **指がつながる**ときは掌と甲を見比べ、手だけ面を張り直します。手首が抜けるときは腕の重なりと袖の内側を増やします。
- **焼き込みが一色、黒い筋が出る**ときは、低密度側の UV、選択中の画像、面の表裏を確認します。隣の面が写るなら部品を分けて投影距離を詰めます。
- **曲げると布が引きつる**ときは離れた骨のウェイトを消します。まだ折り目がつぶれる所だけ面の列を足し、再び焼き込みます。
