樹形スタジオ   |   Sashiko Vegetation

Windows x64 用です。書き込み可能なフォルダーに ZIP 全体を展開してください。
vegetation.exe を開くと D3D12 で起動します。樹種を選び、シードや樹齢を変えてください。
数値はクリックして入力し Enter で確定、Esc で取り消します。曲線の点は上下に動かせます。

左ドラッグで回転、右ドラッグで移動、ホイールでズーム、F で全景に戻ります。
N で次の個体、1～3 で LOD 0～2、Ctrl+Z と Ctrl+Y で取り消しとやり直しができます。
A で比較元を記録し、Space でカメラを保ったまま A と編集側 B を切り替えます。
「全体」「法線」では、葉群の法線を「面」「枝」「樹冠」「混合」から選べます。
「法線」の水色の線は、葉群の頂点で光を受ける向きを表します。
L で標準・順光・側光・逆光を切り替えます。生育環境の日照は変わりません。

B の生成が終わったら Ctrl+S で exports/design.json に保存し、Ctrl+O で開きます。
JSON のドロップでも開けます。Ctrl+E で exports/gltf に 3 段階のモデルを書き出します。
同名の出力は上書きします。別の個体を残すときはファイルを別の場所へコピーするか、
コマンドで出力先を指定してください。終了時の自動保存はありません。

PowerShell からの実行例

.\vegetation.exe edit --preset keyaki --vulkan --out .\keyaki
.\vegetation.exe edit --preset keyaki --leaf-normals hybrid --study --out .\photos
.\vegetation.exe edit --preset sugi --lighting back --framing tip --out .\sugi
.\vegetation.exe generate --preset akamatsu --seed 31 --out .\pine
.\vegetation.exe batch --preset sugi --seed 1 --count 8 --out .\forest
.\vegetation.exe compare --preset keyaki --habitat edge --count 20 --out .\study
.\vegetation.exe --help

--study は 4 種の照明で全景 3 LOD と樹冠・枝先の拡大、法線表示の計 21 枚を保存して終了します。
同じ出力先の同名画像は上書きします。glTF の標準両面材質では裏面と透過光の見え方が変わります。

vegetation/presets に編集用 JSON、vegetation/materials に樹皮と枝葉の原画および
生成情報を収録しています。--materials で別の素材フォルダーを指定できます。
フォントの使用条件は vegetation/LICENSE_OFL.txt、依存ソフトの情報は notices を参照してください。
