樹形スタジオ   |   Sashiko Vegetation

Windows x64 用です。書き込み可能なフォルダーに ZIP 全体を展開してください。
vegetation.exe を開くと D3D12 で起動します。「樹木」または「草花」を選びます。
数値はクリックして入力し Enter で確定、Esc で取り消します。曲線の点は上下に動かせます。

「草花」にはイネ科、シダ、ササ、黄花、青花があります。単株と群落を切り替え、
草丈や葉の反り、成熟度、花弁の数などを調整してください。「風揺れ」で動きを止め、
「ワイヤ」で形を確認できます。シダとササは「影形状」も選べます。

左ドラッグで回転、右ドラッグで移動、ホイールでズーム、F で全景に戻ります。
N で次の個体、1～3 で LOD 0～2、Ctrl+Z と Ctrl+Y で取り消しとやり直しができます。
A で比較元を記録し、Space でカメラを保ったまま A と編集側 B を切り替えます。
樹木の「全体」「法線」では、葉群の法線を「面」「枝」「樹冠」「混合」から選べます。
「法線」の水色の線は、葉群の頂点で光を受ける向きを表します。
L で標準・順光・側光・逆光を切り替えます。生育環境の日照は変わりません。

B の生成が終わったら Ctrl+S で exports/design.json に保存し、Ctrl+O で開きます。
JSON のドロップでも開けます。Ctrl+E で exports/gltf にモデルを書き出します。
同名の出力は上書きします。別の個体を残すときはファイルを別の場所へコピーするか、
コマンドで出力先を指定してください。終了時の自動保存はありません。

アカマツの高精細な原木

「樹木」→「アカマツ」→「高精細な原木を作る」でシードを引き継ぎ、個別の針葉を持つ木を作ります。
1～7 が全景・根元・樹皮・樹冠・枝先・針葉・松かさの各視点になります。B で岩と土、
W で風、C で曇り、R で濡れを切り替えます。「枝幹」で枝のつながりを確認できます。
3 で樹皮を選ぶと、同じ箇所を正面（8）、48 度（9）、72 度（0）から確認できます。
風を止めて正面から見ると、灰褐色の薄片の下に、薄く残った皮や橙褐色の剥がれ跡が見えます。
幹の太さやシードを変えると、亀裂や薄片の残り方も変化します。
斜めからは薄片の反りと影を、L キーで光を変えると細かな段差の陰影を確認できます。
保存は小さな設計 JSON だけです。「glTF 書き出し」では枝先と松かさを共有する静止モデル 1 点を作ります。
glTF を別の場所に移すときは、同じフォルダーの .bin と材質画像 18 枚も一緒に移します。
全景もすべての葉を描画するため、操作時のフレームレートが下がる場合があります。
幹・根・枝の細かな明暗、法線、粗さには Pine Bark （Dimitrios Savva / Poly Haven、CC0）を使用。
https://polyhaven.com/a/pine_bark
樹皮の形と色、針葉、芽、松かさはプログラムで生成します。
アカマツの幹には、節や枝の付け根に沿って灰褐色の古い外皮と橙褐色の下地が見えます。
大枝の剥離模様と古い小枝の脱落跡は先に向かって薄れます。1 の全景と 4 の樹冠で見比べられます。
「従来版」で従来のゲーム用プリセットを開きます。編集中の原木は先に保存してください。

草原のアカマツとゲーム用出力

原木の画面で「草原の松」を選ぶと、胸高直径 75 cm で横に大枝を張るシード 42 の原木に切り替わります。
「枝と針葉」の「主幹と大枝の発達」で幹の上部に残す太さと大枝の曲がり方を調整します。草原の松は 1 です。
樹形を調整して再生成が終わったら「ゲーム用出力」または Ctrl+G を押します。A を表示中は B に戻してください。
出力先の game にある model.tree と model.bark が一組です。木の周りの岩と土は含みません。
akamatsu-0.gltf、akamatsu-1.gltf、akamatsu-2.gltf は近い順の確認用です。対応する .bin と PNG を一緒に置いてください。
通常の三段には幹と太い根の凹凸を焼き込みます。接写で浮き上がる樹皮片は model.bark に分けてあります。
幹の上部では幹回りに応じて風化模様の数を減らします。幹と太い根の付け根では色、粗さ、陰影をそろえます。

PowerShell からの実行例

.\vegetation.exe edit --preset akamatsu-meadow --out .\meadow
.\vegetation.exe game --preset akamatsu-meadow --out .\meadow\game
.\vegetation.exe edit --preset akamatsu-master --out .\master
.\vegetation.exe edit --preset akamatsu-master --out .\master --framing bark-oblique
.\vegetation.exe edit --preset akamatsu-master --out .\photos --clean --study --photo-samples 8

.\vegetation.exe edit --preset keyaki --vulkan --out .\keyaki
.\vegetation.exe edit --preset keyaki --leaf-normals hybrid --study --out .\photos
.\vegetation.exe edit --preset sugi --lighting back --framing tip --out .\sugi
.\vegetation.exe generate --preset akamatsu --seed 31 --out .\pine
.\vegetation.exe batch --preset sugi --seed 1 --count 8 --out .\forest
.\vegetation.exe compare --preset keyaki --habitat edge --count 20 --out .\study
.\vegetation.exe edit --preset fern --patch --out .\fern
.\vegetation.exe generate --preset blue-flower --petals 5 --out .\blue
.\vegetation.exe compare --preset grass --seed 42 --patch --out .\meadow
.\vegetation.exe --help

谷の作業用コピーに反映する場合は、ゲームを閉じて次のように実行します。
保存した設計を種類ごとに1件ずつ --herb-design で渡します。未指定の種類は既定値になります。
谷ではシード42～45で、野花は単株、イネ科・シダ・ササは群落として生成します。
風揺れを含む半径が 0.01～5 m の範囲を外れると、種類・シード・半径を報告して出力前に停止します。
群落が大きすぎる場合は、株の広がり（spread）を小さくして再実行してください。

.\vegetation.exe valley --herb-design .\fern\design.json --out ..\game

アカマツの原木の --study は 10 視点と 3 種の照明の組み合わせに枝幹の全景を加えた 31 枚を保存します。
通常の樹木の --study は 4 種の照明で全景 3 LOD と樹冠・枝先の拡大、法線表示の計 21 枚を保存します。
同じ出力先の同名画像は上書きします。glTF の標準両面材質では裏面と透過光の見え方が変わります。

vegetation/presets に編集用 JSON、vegetation/materials に樹皮と枝葉の原画および
生成情報を収録しています。--materials で別の素材フォルダーを指定できます。
フォントの使用条件は vegetation/LICENSE_OFL.txt、依存ソフトの情報は notices を参照してください。
