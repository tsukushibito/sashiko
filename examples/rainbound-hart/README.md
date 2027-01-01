# 雨を曳く鹿

日照りが続く山あいの里。土は乾ききっているのに、蹄の跡だけが水で満ちている。
猟師の弓を手に、初夏の里山で白い神鹿を追う三人称アクションの試作です。
人物と獣は簡易モデルで、手足や弓をプログラムで動かしています。

踏み固めた道に、二つに割れた蹄の跡が続きます。跡には澄んだ水が溜まっています。
二股の木に手すりを結わえた橋では、水の下に木目が透けます。
神鹿が引き返すと蹄の先も反対を向き、通り過ぎた板から順に雨の跡が残ります。

Windows 版は間接光に DDGI を使います。描画にはハードウェアの Ray Query に対応する GPU とドライバーが必要です。
林に入るとカメラが徐々に明るさを上げ、日なたや空に向けると露出を抑えます。表示には AgX Base sRGB を使います。
`assets` を隣に置いたまま `rainbound-hart.exe` を開きます。里山の読み込みと光線追跡の準備に時間がかかります。
集落の道が映ったら操作できます。動きを見たい場合は、実行ファイルのあるフォルダーで PowerShell から
`.\rainbound-hart.exe --demo` を実行してください。消音は `--mute`、Vulkan を使う場合は `--vulkan` を付けます。
岩峰の鞍部まで登り、浄化を終えて里へ帰るところまで見るには `.\rainbound-hart.exe --trek` を使います。

## 遊び方

| 操作 | キーまたはマウス |
| --- | --- |
| 歩く・走る | WASD・Shift を押しながら移動 |
| 見回す | マウス・方向キー |
| 次の足跡や近くの相手に注目する | F または右ボタンを押し続ける |
| 弓を引く・射る | J または左ボタンを押し、離す |
| 太刀を振る | K または中央ボタン |
| かわす | 移動方向と Space。方向を入れないと右へ回避 |
| 区間をやり直す | 結末までの間に R。倒れたときも同じ。終了すると進行は残りません |
| 休む・再開する | P。別のウィンドウに移ったときも休止 |
| 操作表示の切り替え・終了 | H・Esc |

1. **集落で弓を試す。** F と W を押し続けて濡れた蹄の跡をたどります。巻藁の的に近づいたら立ち止まり、F を押したまま J で弓を引きます。照準の下の線が水色になったら J だけ離します。手動で狙う場合は、遠くの的ほど少し上を狙います。
2. **木橋を渡る。** 山犬が詰めてきたら太刀を、動きの遅い泥人形には弓を使えます。橋の中央を通って林道を上ります。落武者には刀を振り上げたときか、振り下ろした直後に攻撃します。
3. **一頭の雨を追う。** 神鹿を追って、もう一度橋の中央を通ります。姿を見失ったら、雨音のする方を探してください。草原で赤い予告が見えたら、突進の線から横へかわします。神鹿が頭を上げたら角の赤い結び目を狙います。胴に矢を当てても浄化は進みません。
4. **雨を見届ける。** 角の黒い矢を三本とも祓うと、谷全体に雨が降ります。そのまま散策したり、F で里へ戻る道を確かめたりできます。

岩峰から谷を見渡すには、林道を上り、草の切れ目を川へ下る細い踏み跡に沿って進みます。
上流の小さな橋を渡り、沢沿いから岩壁の下のつづら折りを登ると、二つの岩峰の間に出ます。

## ソースから起動する

Windows x64 の D3D12 または Vulkan を使用します。[初回の準備](../../docs/guides/terrain-lab.md#初回の準備)を済ませ、
PowerShell 7 でリポジトリのルートから実行します。`$taskRun` は[自分の作業の出力先](../../docs/guides/getting-started.md#出力を分ける)です。
どちらの描画方式でも[谷の間接光](../../docs/design/rainbound-hart.md#谷の間接光)を計算します。`--check` は描画を省くので Ray Query は不要です。

~~~powershell
$p = 'examples/rainbound-hart'
git lfs pull --include="tools/sashiko-vegetation-studio/materials/*.png" --exclude=""
cargo xtask shaders cook
cargo xtask shaders materials --project terrain
cargo sashiko --project $p doctor
$cooked = cargo sashiko --project $p cook --output "$taskRun/hart" --json | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Satoyama cook failed" }
$assets = $cooked.assets
cargo sashiko --project $p run --assets $assets
~~~

初回は地表素材と Blender 4.5.0 の AgX Base sRGB LUT を取得して照合し、樹木・草・地形と表示用 LUT を生成します。
以前に作った谷を使っている場合は、上の手順で地形と材質を作り直してください。[二つの木橋の部材](../../verification/scenes/terrain/crossing/README.md)を含めて出力します。
同じ版を再度起動するときは、出力先の `valley/player` を `--assets` に指定すれば再生成は不要です。
[Terrain Lab の谷](../../verification/scenes/terrain/README.md#satoyama-valley)だけを公開したフォルダーには本編用の `agx-base.rgba16f` がありません。
上記の本編用クックを使ってください。元の `AgX_Base_sRGB.cube` を手元から読む場合は環境変数 `SASHIKO_AGX_CUBE` にそのパスを指定します。
変換した LUT はローカルのパッケージに含めます。原本と変換後の LUT は Git に含めていません。
出典は `assets/notices/AgX.txt` と [AgX の変換手順](../../docs/development/renderer-examples.md)に記載しています。

~~~powershell
cargo sashiko --project $p run --assets $assets -- --check
cargo sashiko --project $p run --assets $assets -- --demo --mute
cargo sashiko --project $p run --assets $assets -- --vulkan --shots "$taskRun/hart-views"
cargo sashiko --project $p package --assets $assets --output "$taskRun/hart-windows"
~~~

- `--check` は画面を作らず、実際の里山で移動、戦闘、浄化、集落への帰還までを検査します。
- 通常起動のロゴは Esc、Enter、Space で飛ばせます。`--no-splash` はロゴと起動音を省きます。里山の準備が続く間は同じ画面に作業内容を表示します。
- `--mute` は起動音にも適用します。デモ、撮影、検査ではロゴと起動音を自動で省きます。
- `--demo` は自動操作で最後まで遊び、雨を見届けて終了します。`--mute` は消音、`--vulkan` は描画方式の切り替えです。
- `--shots` は途中の描画を間引き、節目の画面を20枚、新しいディレクトリに保存します。実機を共有する場合は[共有 GPU の手順](../../docs/development/testing.md#shared-gpu)に従ってください。
- `package` はこのゲームの `cook` で得た素材を指定します。出力には実行ファイル、地形、描画プログラム、ライセンス情報が入ります。

### 三人称で岩峰まで往復する

落武者を退けた猟師が林道の分岐から人道橋を渡り、岩壁のつづら折りを歩いて登ります。
鞍部から草原を見下ろしたら、同じ道を走って下ります。神鹿は林道から木橋を渡って草原へ逃げるので、
下山後に追いつき、角の穢れを三つ祓って雨の中を集落まで戻ります。手動でも同じ登山道を歩けます。

~~~powershell
cargo sashiko --project $p run --assets $assets -- --trek --check
cargo sashiko --project $p run --assets $assets -- --trek --mute
cargo sashiko --project $p run --assets $assets -- --trek --shots "$taskRun/hart-trek" --every 60
~~~

- `--trek --check` は衝突面に沿って通常の入力で往復し、視点の遮蔽と移動量、足裏の接地を検査します。
  登山道の中心線を含まない古い谷では素材を作り直してください。
- `--trek --shots` は案内表示と音を消し、1 回の更新につき必ず 1 画面を描きます。
  保存間隔は 60 分の 1 秒単位で指定します。既定は 60 で、最初と最後の画面は常に保存します。
  `--every 1` で全画面を PNG にすると約 50 GB 必要です。保存時の実時間は再生時間より長くなります。
- 新しい出力先の `route.csv` には保存間隔にかかわらず全画面の記録が入ります。
  PNG の先頭の数字は `tick` と同じです。時刻は `(tick - 1) / 60` 秒です。
  `x,y,z` は猟師の足元、`hart_x,hart_y,hart_z` と `hart_motion` は神鹿の足元と動きです。神鹿の登場前は空欄です。
  [実機の記録](../../docs/verification/current.md#雨を曳く鹿の通しプレイ)で各列の意味と検査の範囲を確認できます。

### 撮影せずに画面の提示間隔を測る

Windows の release 版で `.\rainbound-hart.exe --trek --mute --frame-intervals <新しいファイル.json>` を実行します。
`--trek` を `--demo` に替えると本編だけを測れます。`--check`、`--shots` とは併用できません。
提示に成功するたびに前回からの時間を記録し、終了後にミリ秒の配列を JSON で保存します。
最初の値は起動時の影響を含みます。集計時は先頭 60 件を除き、残りを 61 回目の更新から対応させます。
自動操作では 1 画面に 1 回だけ進みます。毎秒 60 回の設定や録画の再生速度と、実機の提示頻度は区別してください。

### 描画せずに動作を確認する

GPU や素材がない環境では `cargo run --locked -p rainbound-hart` で、テスト用の平面を使って同じ操作と進行を確認できます。
この場合、里山の起伏、遮蔽物や橋板との衝突、画面と音は検査しません。

固定更新のヒープ操作は `cargo run --release --locked -p rainbound-hart --features memory-profiling` で計測できます。
この構成に描画用シェーダーは不要です。里山の `--check` と、描画も含める `native,memory-profiling` の使い方は
[通しプレイの検証記録](../../docs/verification/current.md#雨を曳く鹿の通しプレイ)を参照してください。

[企画とキャラクター原画](../../docs/design/rainbound-hart.md)・[4面図](../../docs/design/rainbound-hart.md#character-views)
