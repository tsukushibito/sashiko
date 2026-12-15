残響の谷    ECHOES OF THE VALLEY    |    1.0

谷の調査隊から、あなたに最後の仕事が届いた。
花の中に隠れた三つの紋章と、渓谷に残る五つの音。
古い石に手をかざし、谷の記憶をキャンプへ持ち帰ろう。

■ 初回の準備
Windows 11 x64 で ZIP をすべて展開します。主人公のモデルは同梱していません。
https://www.mixamo.com/ の Characters で Erika Archer を選び、スキン付きの
FBX Binary をダウンロードしてください。付属のアニメーションは読み飛ばします。
例ではファイル名を Erika Archer.fbx としています。実際の名前に置き換えてください。

Python 3.11 x64 を用意し、展開したフォルダーで PowerShell を開いて実行します。
  py -3.11 -m venv .venv
  .\.venv\Scripts\python.exe -m pip install -r .\traveller-tools\requirements.txt bpy==4.2.0
  .\.venv\Scripts\python.exe -B .\traveller-tools\prepare_traveller.py --mixamo-fbx "$HOME\Downloads\Erika Archer.fbx" --assets .\valley

初回はネット接続が必要です。動作の原本は motion-inputs に保存します。
Ready と表示されたら準備完了です。生成した valley\traveller は自分の PC で使用し、
元の FBX とともに配布用 ZIP には入れないでください。
再作成時に原本がそろっていれば最後のコマンドに --offline を付けられます。
旧版から更新する場合も、発進・停止・急旋回を含む 51 動作を本版のツールで再作成してください。

■ 起動
echoes-of-the-valley.exe を実行します。valley フォルダーを実行ファイルの隣に
置いてください。プレイ中はネット接続も Python も不要です。
標準は Direct3D 12、1920×1080。ウィンドウサイズは変更できます。
--small で 1280×720、--4k で 3840×2160 のウィンドウを開きます。
--vulkan で Vulkan、--fxaa で空間フィルターによる描画、--mute で無音になります。
--clear-sky を付けると、空の色と遠景の霞を保ったまま体積雲だけを省けます。
--post-quality low は軽量、balanced は標準、high は反射と動体ブラーを含む高品質です。
F7 で効果を比較できます。valley/postprocess.json の数値を編集した後は F6 で再読込します。
新しい効果を有効にする場合は再起動してください。--no-post では追加効果を読み込みません。
--no-vfx で光の粒、砂埃、足跡、回避の軌跡などの演出をオフにできます。
追加の草木は標準で GPU が表示範囲を判定します（--world gpu）。
--world hiz で地形や建物の裏にある草木の判定も行います。
--world cpu で表示判定を CPU に切り替え、--world off で追加の草木を省けます。

■ 解像度と画質
標準は表示と同じ解像度で描画し、時間的 AA で細い草のちらつきを抑えます。
負荷を下げたいときは、展開先で次のように起動してください。
  .\echoes-of-the-valley.exe --render-scale 67
3D の縦横を 67% で描画し、過去のフレームも使って表示サイズに復元します。
50～100 の整数を指定できます。文字と HUD は表示サイズのままです。
1920×1080 で描画して 4K に復元する場合は次のように起動します。
  .\echoes-of-the-valley.exe --4k --render-scale 50
--temporal-quality high が標準です。負荷順に high、balanced、performance から選べます。
--supersampled-history は履歴の縦横をさらに 2 倍にします。負荷とビデオメモリ使用量が増えます。
--target-gpu-ms 8 で描画時間 8 ms を目安に解像度を自動調整します。指定した倍率が上限です。
--post-quality low は通常 FXAA です。時間的 AA の画質か倍密度履歴を指定するとそちらを優先します。
--fxaa と --temporal-quality または --supersampled-history は同時に指定できません。

■ 操作                              キーボード・マウス       Xbox 互換パッド
選択、設定変更                       方向キー                 十字キー
決定、戻る                           Enter、Esc               A、B
移動、走る                           WASD、Shift              左スティック、押し込み
視点、守護者を注視                   マウス、右クリック       右スティック、押し込み
跳ぶ、回避                           Space、Ctrl              A、B
共鳴、調べる                         左クリック、E            X、Y
道しるべ、休息                       Tab、Esc                 LB、Menu

左スティックを浅く倒すと歩き、深く倒すとジョグに移ります。
WASD はジョグ、Shift を押しながら移動するとダッシュです。

■ 旅のヒント
左右の花道はどちらからでも進めます。道しるべを押すと近い目的地を示します。
花の遺跡では共鳴してから光る石を調べます。渓谷では石の高さと音が対になっています。
五つの音を覚えて順番に調べ、舟が岸に着いたら中央に乗って待ちましょう。
守護者の合図に合わせて回避し、青く光る間に近づいて共鳴します。
遺物を手にしたら神殿東の門から洞窟を抜け、調査キャンプで記録を提出します。

紋章や封印などの節目で自動保存します。休息から「記録地点から」で戻れます。
記録と設定の保存先は %LOCALAPPDATA%\sashiko\echoes-of-the-valley です。
「はじめから」を確定すると以前の旅の記録を置き換えます。
素材と依存ライブラリの情報は valley\CREDITS.txt と notices に収録しています。

地形・配置エディター（同梱版）
valley-editor.exe で谷を編集できます。通常の旅のセーブは変わりません。
WASD で移動、Shift で高速移動。C で木・岩・低木を切り替え、Q で回転、R で拡縮します。
Space で配置、X で近くの追加物を削除、Z で元に戻す、Y でやり直し。追加は最大 32 個です。
T で地形造形と配置を切り替えます。地形造形では C で隆起・掘削・平坦化・平滑化を切り替えます。
Q で強さ、R で半径を選び、水色の円の中に Space で適用、X で元の地形に近づけます。
編集できるのは上下 12 m までです。キャンプや遺跡の基礎などは保護されています。
P で保存、L で再読込、M でプレイと編集を切り替え、V で区画表示を切り替えます。
地形と配置は手動保存です。変更を残したいときは終了前に P を押してください。
保存した谷は echoes-of-the-valley.exe --layout でも探索できます。
地形と配置は layout、編集した谷の旅の記録は playtest に保存します。
