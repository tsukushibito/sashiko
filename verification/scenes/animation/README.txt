SASHIKO   /   Motion Lab

Windows 11 x64
ZIP 全体を展開して animation-lab.exe を開きます。標準は D3D12 です。
Vulkan を使う場合は animation-lab.exe --vulkan で起動します。

Q   四足型   キツネの動きをシェパードに移した例
H   人型     同じ実測データを 62 関節と 53 関節の人物に適用した例
T   目標補正 石碑への接近、踏み込み、旋回を比べる例

1 / 2 / 3   画面下に並ぶ動作を選ぶ
Space        一時停止と再生
← / →       1 コマ戻る、進む（60 コマで 1 秒）
S            速度を切り替える
R            先頭からやり直す
B            骨格を重ねて表示する
F            人型と四足型の接地補正を切り替える
W            接近または踏み込みの進路に壁を置く、外す
C            残りの位置と向きの補正を取り消す
ドラッグ     視点を回す。A と D で左右に回し、Home で戻す
ホイール     --model で開いたモデルに近づく、離れる
             Home で関節の追跡を解除し、全身が見える位置に戻す
Esc          終了

緑は足が地面に固定されている期間です。目標補正では元の軌跡を橙、
補正後の軌跡を青緑で示します。壁にぶつかると動作を中断します。

PowerShell で展開先から次のコマンドも利用できます。
.\animation-lab.exe --check
.\animation-lab.exe --warp --frame 97 --shot contact.png
.\animation-lab.exe --human --clip 2 --sequence walk

画像と連番の保存先には、まだ存在しない名前を指定します。

--model では --fov で縦の画角を 1〜120 度に設定できます（既定は 28 度）。
--distance を省くと、画角に合わせて全身が入る距離を選びます。

モデルと動作の作者、出典、変更点は motion-lab\characters\CREDITS.txt、
書体の利用条件は motion-lab\LICENSE_OFL.txt、ライブラリの情報は
notices フォルダーにあります。
